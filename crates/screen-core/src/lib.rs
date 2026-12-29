//! What the touchscreen does, without the drawing: it talks to the Pi, picks the page to show, and turns
//! touches into requests. The board and the browser both run it, through the C functions in [`ffi`].
//!
//! It never waits and reads no clock. Every call brings the time in milliseconds, which must not go back.
#![no_std]

use heapless::Vec;
use twist_protocol::frame::{self, Decoder};
use twist_screen::{
    Choice, FromScreen, List, Mode, Name, PROTOCOL_VERSION, Pick, Progress, Refused, SILENCE_MS, Step,
    ToScreen, View,
};
use twist_types::Tips;

pub mod ffi;
mod list;
mod look;
mod startup;
mod update;
mod words;

use list::Names;
pub use look::{Look, ScreenAct, ScreenList, ScreenMode, ScreenPage, ScreenRing, ScreenStep, ScreenTips};
use startup::Startup;
pub use update::ScreenFlash;
use update::Updates;

/// Time between two greetings, and between two heartbeats once greeted.
const HELLO_MS: u64 = 1000;
const HEARTBEAT_MS: u64 = 800;
/// An answer that takes longer than this doesn't come.
const ANSWER_MS: u64 = 2000;
/// An unanswered request shows only after this, so that the buttons don't flicker.
const ASKING_MS: u64 = 300;
/// A list with gaps is asked for again after this, and only so many times.
const LIST_MS: u64 = 1500;
const LIST_TRIES: u8 = 5;
/// Without a touch or a run for this long, the screen dims.
const DIM_MS: u64 = 5 * 60 * 1000;
/// After a page came up by itself, a touch may still be meant for the one before.
const GUARD_MS: u64 = 400;
/// A counted time may run ahead of the Pi's by this much, and then waits for it instead of jumping back.
const AHEAD_MS: u32 = 500;

/// Room for a few messages that haven't been picked up yet.
const OUT: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Link {
    /// No greeting from the Pi yet, or not since it fell silent.
    Greeting,
    Greeted,
    /// The Pi speaks another version. Only greetings and updates count.
    Mismatch,
}

struct Request {
    seq: u16,
    at: u64,
}

/// The present view, and what is needed to count on from it.
struct Seen {
    view: View,
    at: u64,
    /// The counted time never falls below this.
    floor: u32,
}

impl Seen {
    fn elapsed(&self, now: u64) -> u32 {
        now.saturating_sub(self.at).try_into().unwrap_or(u32::MAX)
    }

    fn time_ms(&self, now: u64) -> Option<u32> {
        let time = self.view.time_ms?;
        if !self.view.counting {
            return Some(time);
        }
        Some(time.saturating_add(self.elapsed(now)).max(self.floor))
    }
}

pub struct Core {
    version: Name,
    chip: u16,
    decoder: Decoder,
    out: Vec<u8, OUT>,
    seq: u16,
    link: Link,
    /// When the last message that counts arrived.
    heard: u64,
    startup: Startup,
    hello_at: Option<u64>,
    heartbeat_at: u64,
    seen: Option<Seen>,
    patterns: Names,
    speeds: Names,
    /// Since when a list has been waited for, and how often it was asked for again.
    list_since: u64,
    list_tries: u8,
    address: heapless::String<96>,
    request: Option<Request>,
    notice: Option<Refused>,
    /// The page that touches have led to. Others may cover it.
    open: ScreenPage,
    asked_tips: Tips,
    /// The last touch or run.
    awake: u64,
    /// When a page last came up by itself.
    moved: Option<u64>,
    updates: Updates,
}

impl Default for Core {
    fn default() -> Self {
        Self::new()
    }
}

impl Core {
    pub const fn new() -> Self {
        Core {
            version: Name::new(),
            chip: 0,
            decoder: Decoder::new(),
            out: Vec::new(),
            seq: 0,
            link: Link::Greeting,
            heard: 0,
            startup: Startup::new(),
            hello_at: None,
            heartbeat_at: 0,
            seen: None,
            patterns: Names::new(),
            speeds: Names::new(),
            list_since: 0,
            list_tries: 0,
            address: heapless::String::new(),
            request: None,
            notice: None,
            open: ScreenPage::Home,
            asked_tips: Tips::Claw,
            awake: 0,
            moved: None,
            updates: Updates::new(),
        }
    }

    /// Begins afresh. `chip` is the chip's revision times 100, or 0 where there is none to update.
    pub fn start(&mut self, now: u64, version: Name, chip: u16) {
        // Field by field, since a whole new one would pass over the small stack of the board.
        self.version = version;
        self.chip = chip;
        self.decoder = Decoder::new();
        self.out.clear();
        self.forget();
        self.heard = now;
        self.startup.begin(now);
        self.hello_at = None;
        self.awake = now;
        self.moved = None;
        self.updates = Updates::new();
        self.tick(now);
    }

    /// Lets the Pi replace the program. Without this every update is turned down.
    pub fn allow_updates(&mut self, now: u64, flash: ScreenFlash, on_trial: bool) {
        self.updates.allow(now, flash, on_trial);
    }

    /// Call this at least ten times a second.
    pub fn tick(&mut self, now: u64) {
        let before = self.page(now);
        if self.silent(now) {
            if self.seen.is_some() {
                self.startup.end();
            }
            self.forget();
        }
        if self.request.as_ref().is_some_and(|r| now.saturating_sub(r.at) >= ANSWER_MS) {
            self.request = None;
            self.notice = Some(note("That didn't work.", "The machine didn't answer. Try again."));
        }
        if self.link == Link::Greeted && self.seen.is_some() {
            if now.saturating_sub(self.heartbeat_at) >= HEARTBEAT_MS {
                self.heartbeat_at = now;
                self.send(&FromScreen::Heartbeat);
            }
            self.mend_lists(now);
        } else if self.hello_at.is_none_or(|at| now.saturating_sub(at) >= HELLO_MS) {
            self.hello(now);
        }
        let busy = self.seen.as_ref().is_some_and(|s| is_waiting(s.view.mode) || is_running(s.view.mode));
        if busy {
            self.awake = now;
        }
        self.updates.tick(now, busy);
        self.note_move(now, before);
    }

    /// Takes bytes from the Pi, in pieces of any size.
    pub fn receive(&mut self, now: u64, bytes: &[u8]) {
        for byte in bytes {
            // Damaged and unknown messages are dropped.
            if let Some(Ok(frame)) = self.decoder.push::<ToScreen>(*byte) {
                let before = self.page(now);
                self.on_message(now, frame.message);
                self.note_move(now, before);
            }
        }
    }

    /// Moves waiting bytes for the Pi into `into`, and says how many.
    pub fn take(&mut self, into: &mut [u8]) -> usize {
        let n = into.len().min(self.out.len());
        into[..n].copy_from_slice(&self.out[..n]);
        self.out.rotate_left(n);
        self.out.truncate(self.out.len() - n);
        n
    }

    /// A finger came down. False if the pages must not hear of it, until it lifts again.
    pub fn press(&mut self, now: u64) -> bool {
        let dimmed = self.dimmed(now);
        self.awake = now;
        !dimmed && self.moved.is_none_or(|at| now.saturating_sub(at) >= GUARD_MS)
    }

    /// Something on the page was tapped. `revision` and `index` name the entry of a list as it was drawn.
    /// Does nothing if the page that has it isn't up anymore.
    pub fn act(&mut self, now: u64, act: ScreenAct, revision: u16, index: u8) {
        use ScreenAct as A;
        use ScreenPage as P;
        self.awake = now;
        match (self.page(now), act) {
            (P::Waiting, A::Cancel) => self.send(&FromScreen::Cancel),
            (P::Running, A::Stop) => self.send(&FromScreen::Stop),
            (_, A::Dismiss) => self.notice = None,
            // It covers the page.
            _ if self.notice.is_some() => {}
            (P::Home, A::OpenMore) => self.open = P::More,
            (P::Home, A::Solve) => self.choose(now, Choice::Solve),
            (P::Home, A::Scramble) => self.choose(now, Choice::Scramble),
            (P::More, A::Back) => self.open = P::Home,
            (P::More, A::OpenPatterns) => self.open = P::Patterns,
            (P::More, A::OpenSpeed) => self.open = P::Speed,
            (P::More, A::OpenTimes) => self.open = P::Times,
            (P::More, A::OpenConnect) => self.open = P::Connect,
            (P::Patterns | P::Speed | P::Times | P::Connect, A::Back) => self.open = P::More,
            (P::Patterns, A::Pattern) => {
                if self.still_there(List::Patterns, revision, index) {
                    self.choose(now, Choice::Pattern(Pick { revision, index }));
                }
            }
            (P::Speed, A::Speed) => {
                if self.still_there(List::Speeds, revision, index) {
                    self.ask(now, &FromScreen::SetSpeed(Pick { revision, index }));
                }
            }
            (P::Speed, A::FitClaw) => self.ask_tips(Tips::Claw),
            (P::Speed, A::FitCorner) => self.ask_tips(Tips::Corner),
            (P::Tips, A::Back) => self.open = P::Speed,
            (P::Tips, A::ConfirmTips) => {
                self.ask(now, &FromScreen::SetTips(self.asked_tips));
                self.open = P::Speed;
            }
            _ => {}
        }
    }

    /// The page to show.
    pub fn page(&self, now: u64) -> ScreenPage {
        let silent = self.silent(now);
        let seen = self.seen.as_ref().filter(|_| !silent && self.link == Link::Greeted);
        match seen.map(|s| s.view.mode) {
            Some(mode) if is_waiting(mode) => ScreenPage::Waiting,
            Some(mode) if is_running(mode) => ScreenPage::Running,
            Some(_) if self.startup.is_over() => self.open,
            None if self.startup.is_over() && self.link == Link::Mismatch && !silent => ScreenPage::Mismatch,
            // What was last known of a program that ran is that it did.
            None if self.startup.is_over() || self.seen.is_some() => ScreenPage::Silent,
            _ => ScreenPage::Startup,
        }
    }

    pub fn dimmed(&self, now: u64) -> bool {
        now.saturating_sub(self.awake) >= DIM_MS
    }

    /// Fills in everything that the pages show.
    pub fn look(&self, now: u64, look: &mut Look) {
        *look = Look::EMPTY;
        look.page = self.page(now);
        look.dimmed = self.dimmed(now);
        look.asking = self.request.as_ref().is_some_and(|r| now.saturating_sub(r.at) >= ASKING_MS);
        look.asked_tips = self.asked_tips.into();
        look.patterns = self.patterns.state();
        look.speeds = self.speeds.state();
        if let Some(percent) = self.updates.progress(now) {
            look.updating = true;
            look.updated_percent = percent;
        }
        if look.page == ScreenPage::Startup {
            self.startup.look(now, look);
        }
        words::copy(&mut look.address, &self.address);
        if let Some(notice) = &self.notice {
            look.notice = true;
            words::copy(&mut look.notice_message, &notice.message);
            words::copy(&mut look.notice_fix, &notice.fix);
        }
        if let Some(seen) = &self.seen {
            let speed = seen.view.speed.and_then(|i| self.speeds.get(i));
            look.fill(&seen.view, seen.time_ms(now), seen.elapsed(now), speed);
        }
    }

    /// The name of an entry, while its list is whole.
    pub fn entry(&self, list: List, index: u8) -> Option<&str> {
        self.names(list).get(index)
    }

    fn names(&self, list: List) -> &Names {
        match list {
            List::Patterns => &self.patterns,
            List::Speeds => &self.speeds,
        }
    }

    fn silent(&self, now: u64) -> bool {
        now.saturating_sub(self.heard) >= u64::from(SILENCE_MS)
    }

    /// Drops all that the Pi has said, since none of it may still be true.
    fn forget(&mut self) {
        self.link = Link::Greeting;
        self.seen = None;
        self.patterns.clear();
        self.speeds.clear();
        self.address.clear();
        self.request = None;
        self.notice = None;
        self.open = ScreenPage::Home;
    }

    fn note_move(&mut self, now: u64, before: ScreenPage) {
        if self.page(now) != before {
            self.moved = Some(now);
        }
    }

    fn on_message(&mut self, now: u64, message: ToScreen) {
        let next = match &message {
            ToScreen::Hello { protocol, .. } => return self.on_hello(now, *protocol),
            ToScreen::Progress(progress) => return self.on_progress(now, progress),
            ToScreen::UpdateBegin { bytes, crc } => {
                // The Pi sends this only to a screen that it has heard.
                self.updates.met_the_pi();
                Some(self.updates.begin(now, *bytes, *crc))
            }
            ToScreen::UpdateChunk { offset, bytes } => Some(self.updates.chunk(now, *offset, bytes)),
            ToScreen::UpdateEnd => Some(self.updates.end(now)),
            _ => None,
        };
        if self.link != Link::Greeting && (next.is_some() || self.link == Link::Greeted) {
            self.heard = now;
        }
        if let Some(next) = next {
            return self.send(&FromScreen::Update { next });
        }
        if self.link != Link::Greeted {
            return;
        }
        match message {
            ToScreen::View(view) => self.on_view(now, view),
            ToScreen::Entry { list, revision, index, count, name } => {
                let names = match list {
                    List::Patterns => &mut self.patterns,
                    List::Speeds => &mut self.speeds,
                };
                names.add(revision, index, count, name);
            }
            ToScreen::Address { url } => self.address = url,
            ToScreen::Answer { to, refused } => {
                if self.request.as_ref().is_some_and(|r| r.seq == to) {
                    self.request = None;
                    self.notice = refused;
                }
            }
            ToScreen::Hello { .. }
            | ToScreen::Progress(_)
            | ToScreen::UpdateBegin { .. }
            | ToScreen::UpdateChunk { .. }
            | ToScreen::UpdateEnd => {}
        }
    }

    /// Counts whatever version sent it, and whether or not there was a greeting.
    fn on_progress(&mut self, now: u64, progress: &Progress) {
        // Only a program that runs has shown the machine to this screen.
        if !matches!(progress, Progress::Starting(s) if s.program == Step::Done) {
            self.forget();
        } else if self.link != Link::Greeting {
            self.heard = now;
        }
        if self.startup.on_progress(now, progress.clone()) {
            self.awake = now;
        }
    }

    fn on_hello(&mut self, now: u64, protocol: u16) {
        self.heard = now;
        self.startup.on_hello(now);
        if protocol != PROTOCOL_VERSION {
            self.forget();
            self.link = Link::Mismatch;
            self.startup.on_mismatch();
            return;
        }
        if self.link != Link::Greeted {
            self.link = Link::Greeted;
            self.list_since = now;
            self.list_tries = 0;
        }
        // Soon after our own it is the answer. Otherwise the Pi has just started, and needs ours.
        if self.hello_at.is_none_or(|at| now.saturating_sub(at) >= HELLO_MS) {
            self.patterns.clear();
            self.speeds.clear();
            self.list_since = now;
            self.list_tries = 0;
            self.hello(now);
        }
    }

    fn on_view(&mut self, now: u64, view: View) {
        // The Pi sends views only to a screen that it has heard.
        self.updates.met_the_pi();
        if !view.starting {
            self.startup.end();
        }
        let old = self.seen.as_ref();
        let expected = old.filter(|s| s.view.counting && view.counting).and_then(|s| s.time_ms(now));
        let floor = match (expected, view.time_ms) {
            (Some(shown), Some(time)) if shown > time && shown - time <= AHEAD_MS => shown,
            _ => 0,
        };
        let new_problem = view.mode == Mode::Blocked
            && old.is_some_and(|s| s.view.mode != Mode::Blocked || s.view.title != view.title);
        let covers = (is_waiting(view.mode) || is_running(view.mode)) && !same_page(old, &view);
        if covers {
            // What was asked for has happened, or no longer matters.
            self.request = None;
        }
        if covers || new_problem {
            self.notice = None;
            self.open = ScreenPage::Home;
        }
        self.seen = Some(Seen { view, at: now, floor });
    }

    /// Asks for everything again if part of a list got lost.
    fn mend_lists(&mut self, now: u64) {
        if self.patterns.is_whole() && self.speeds.is_whole() {
            self.list_since = now;
            self.list_tries = 0;
        } else if self.list_tries < LIST_TRIES && now.saturating_sub(self.list_since) >= LIST_MS {
            self.list_since = now;
            self.list_tries += 1;
            self.hello(now);
        }
    }

    fn still_there(&mut self, list: List, revision: u16, index: u8) -> bool {
        let names = self.names(list);
        if names.state().revision == revision && names.get(index).is_some() {
            return true;
        }
        self.notice = Some(note("The list has just changed.", "Pick again."));
        false
    }

    fn ask_tips(&mut self, tips: Tips) {
        if self.request.is_none() && self.seen.as_ref().is_some_and(|s| s.view.tips != tips) {
            self.asked_tips = tips;
            self.open = ScreenPage::Tips;
        }
    }

    fn choose(&mut self, now: u64, choice: Choice) {
        if self.seen.as_ref().is_some_and(|s| can_start(s.view.mode)) {
            self.ask(now, &FromScreen::Choose(choice));
        }
    }

    /// Sends a request that gets an answer, unless another one is still without.
    fn ask(&mut self, now: u64, message: &FromScreen) {
        if self.request.is_none() {
            self.send(message);
            self.request = Some(Request { seq: self.seq, at: now });
        }
    }

    fn hello(&mut self, now: u64) {
        self.hello_at = Some(now);
        self.send(&FromScreen::Hello {
            protocol: PROTOCOL_VERSION,
            version: self.version.clone(),
            chip: self.chip,
        });
    }

    fn send(&mut self, message: &FromScreen) {
        self.seq = self.seq.wrapping_add(1);
        if let Ok(frame) = frame::encode(self.seq, message) {
            // All or nothing: if nobody picks the bytes up, whole messages get lost.
            let _ = self.out.extend_from_slice(&frame);
        }
    }
}

fn is_waiting(mode: Mode) -> bool {
    mode == Mode::Waiting
}

fn is_running(mode: Mode) -> bool {
    matches!(mode, Mode::Reading | Mode::Planning | Mode::Turning | Mode::Checking)
}

fn can_start(mode: Mode) -> bool {
    matches!(mode, Mode::Ready | Mode::Done | Mode::Failed)
}

/// Whether the new view leaves the same page up as the old one.
fn same_page(old: Option<&Seen>, new: &View) -> bool {
    old.is_some_and(|s| {
        is_waiting(s.view.mode) == is_waiting(new.mode) && is_running(s.view.mode) == is_running(new.mode)
    })
}

/// Both texts are short enough to fit.
fn note(message: &str, fix: &str) -> Refused {
    Refused { message: message.try_into().unwrap_or_default(), fix: fix.try_into().unwrap_or_default() }
}

#[cfg(test)]
mod tests;
