//! What the touchscreen does, without the drawing: it talks to the Pi, picks the page to show, and turns
//! touches into requests. The board and the browser both run it, through the C functions in [`ffi`].
//!
//! It never waits and reads no clock. Every call brings the time in milliseconds, which must not go back.
#![no_std]

use heapless::Vec;
use twist_protocol::frame::{self, Decoder};
use twist_screen::{
    Choice, FromScreen, Health, List, Mode, Name, PROTOCOL_VERSION, Pick, Progress, Race, Refused,
    SILENCE_MS, Splits, Step, ToScreen, View, Yours,
};
use twist_types::Ring;

pub mod ffi;
mod gadgets;
mod health;
mod list;
mod look;
mod startup;
mod timer;
mod update;
mod words;

use list::Names;
use look::ListState;
pub use look::{
    HealthRow, Look, ScreenAct, ScreenGadget, ScreenHealth, ScreenList, ScreenMode, ScreenPage, ScreenRing,
    ScreenStep, ScreenTimer, ScreenTips, SolveRow, SplitRow,
};
use startup::Startup;
use timer::Timer;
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
/// Without a touch or a run for this long, the turning cube comes up and the light goes down a little.
const IDLE_MS: u64 = 3 * 60 * 1000;
/// Then it goes down further, and in the end out. So nothing glows all night, or burns into the panel.
const DIM_MS: u64 = 20 * 60 * 1000;
const DARK_MS: u64 = 60 * 60 * 1000;
/// How bright each of these looks, in percent.
const IDLE_LIGHT: u8 = 70;
const DIM_LIGHT: u8 = 30;
/// After a page came up by itself, a touch may still be meant for the one before.
const GUARD_MS: u64 = 400;
/// A counted time may run ahead of the Pi's by this much, and then waits for it instead of jumping back.
const AHEAD_MS: u32 = 500;

/// What the turning cube looks like until the machine has seen one: solved.
const SOLVED: [u8; 54] = {
    let mut cube = [0; 54];
    let mut i = 0;
    while i < 54 {
        cube[i] = (i / 9) as u8;
        i += 1;
    }
    cube
};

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
    sessions: Names,
    /// Since when a list has been waited for, and how often it was asked for again.
    list_since: u64,
    list_tries: u8,
    address: heapless::String<96>,
    request: Option<Request>,
    notice: Option<Refused>,
    /// The page that touches have led to. Others may cover it.
    open: ScreenPage,
    timer: Timer,
    yours: Option<Yours>,
    /// Of the newest of these, if it has any.
    splits: Option<Splits>,
    /// Counts the changes to `yours`, so that a tap never deletes what has moved under the finger.
    yours_revision: u16,
    /// The page that led to the last times.
    yours_from: ScreenPage,
    /// The solve that was deleted last, until its page closes.
    left_out: Option<u32>,
    health: Option<Health>,
    gadgets: gadgets::Watch,
    /// As the machine last knew it, however long ago.
    cube: [u8; 54],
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
            sessions: Names::new(),
            list_since: 0,
            list_tries: 0,
            address: heapless::String::new(),
            request: None,
            notice: None,
            open: ScreenPage::Home,
            timer: Timer::new(),
            yours: None,
            splits: None,
            yours_revision: 0,
            yours_from: ScreenPage::Timer,
            left_out: None,
            health: None,
            gadgets: gadgets::Watch::new(),
            cube: SOLVED,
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
        self.open = ScreenPage::Home;
        self.timer = Timer::new();
        self.cube = SOLVED;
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
            if let Some(time) = self.timer.due(now) {
                self.send(&time);
                self.timer.sent(self.seq, now);
            }
        } else if self.hello_at.is_none_or(|at| now.saturating_sub(at) >= HELLO_MS) {
            self.hello(now);
        }
        let busy = self.seen.as_ref().is_some_and(|s| is_running(s.view.mode));
        self.timer.give_up(now);
        let solving = self.timer.is_busy();
        if busy || solving {
            self.awake = now;
        }
        self.updates.tick(now, busy || solving);
        let covered = busy || solving || self.notice.is_some() || !self.is_in_use(now);
        if self.gadgets.tick(now, covered) {
            self.awake = now;
        }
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
        // Wherever it is.
        if self.timer.stop(now, self.seen.as_ref().map(|s| &s.view), self.yours.as_ref()) {
            self.awake = now;
            return false;
        }
        let asleep = self.light(now) < 100;
        self.awake = now;
        !asleep && self.moved.is_none_or(|at| now.saturating_sub(at) >= GUARD_MS)
    }

    /// The finger lifted.
    pub fn lift(&mut self, now: u64) {
        self.timer.lift(now);
        if self.timer.is_solving() {
            self.left_out = None;
        }
    }

    /// The finger is gone, but nobody has lifted it.
    pub fn lose_finger(&mut self) {
        self.timer.lose();
    }

    /// Something on the page was tapped. `revision` and `index` name the entry of a list as it was drawn.
    /// Does nothing if the page that has it isn't up anymore.
    pub fn act(&mut self, now: u64, act: ScreenAct, revision: u16, index: u8) {
        use ScreenAct as A;
        use ScreenPage as P;
        self.awake = now;
        match (self.page(now), act) {
            (P::Running, A::Stop) => self.send(&FromScreen::Stop),
            (_, A::Dismiss) => self.notice = None,
            (_, A::News) => {
                if self.gadgets.tapped() {
                    self.open = P::Timer;
                }
            }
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
            (P::More, A::OpenTimer) => self.open = P::Timer,
            (P::More, A::OpenHealth) => self.open = P::Health,
            (P::Timer | P::Times, A::OpenYours) => {
                self.yours_from = self.open;
                self.open = P::Yours;
            }
            (P::Yours, A::Back) => {
                self.left_out = None;
                self.open = self.yours_from;
            }
            (P::Timer, A::Back) => {
                self.left_out = None;
                self.timer.clear();
                self.open = P::More;
            }
            (P::Patterns | P::Speed | P::Times | P::Connect | P::Health, A::Back) => self.open = P::More,
            (P::Timer, A::OpenSessions) => self.open = P::Sessions,
            (P::Sessions, A::Back) => self.open = P::Timer,
            (P::Timer, A::Rest) => self.timer.rest(now),
            (P::Timer, A::Race) => self.choose(now, Choice::Race),
            (P::Timer, A::DeleteLast) => {
                if let Some(id) = self.timer.shown_id() {
                    self.leave_out(now, id);
                }
            }
            (P::Yours, A::Delete) if revision == self.yours_revision => {
                let entry = self.yours.as_ref().and_then(|y| y.recent.get(usize::from(index)));
                if let Some(id) = entry.map(|s| s.id) {
                    self.leave_out(now, id);
                }
            }
            (P::Timer | P::Yours, A::Undo) => {
                if let Some(id) = self.left_out
                    && self.ask(now, &FromScreen::Keep { id, keep: true })
                {
                    self.left_out = None;
                }
            }
            (P::Patterns, A::Pattern) => {
                if self.still_there(List::Patterns, revision, index) {
                    self.choose(now, Choice::Pattern(Pick { revision, index }));
                }
            }
            (P::Speed, A::Speed) if self.still_there(List::Speeds, revision, index) => {
                self.ask(now, &FromScreen::SetSpeed(Pick { revision, index }));
            }
            (P::Sessions, A::Session)
                if self.still_there(List::Sessions, revision, index)
                    && self.ask(now, &FromScreen::SetSession(Pick { revision, index })) =>
            {
                // The last time belongs to the session before.
                self.timer.clear();
                self.left_out = None;
                self.open = P::Timer;
            }
            _ => {}
        }
    }

    /// The page to show.
    pub fn page(&self, now: u64) -> ScreenPage {
        use ScreenPage as P;
        // It needs nobody, and nobody may disturb it.
        if self.timer.is_busy() {
            return P::Timer;
        }
        match self.page_in_use(now) {
            // The timer works without the Pi as well.
            P::Silent if self.open == P::Timer => P::Timer,
            page @ (P::Startup | P::Silent | P::Mismatch | P::Running) => page,
            _ if self.idle_for(now) >= IDLE_MS => P::Idle,
            page => page,
        }
    }

    fn page_in_use(&self, now: u64) -> ScreenPage {
        let silent = self.silent(now);
        let seen = self.seen.as_ref().filter(|_| !silent && self.link == Link::Greeted);
        match seen.map(|s| s.view.mode) {
            Some(mode) if is_running(mode) => ScreenPage::Running,
            Some(_) if self.startup.is_over() => self.open,
            None if self.startup.is_over() && self.link == Link::Mismatch && !silent => ScreenPage::Mismatch,
            // What was last known of a program that ran is that it did.
            None if self.startup.is_over() || self.seen.is_some() => ScreenPage::Silent,
            _ => ScreenPage::Startup,
        }
    }

    /// Neither starting, nor waiting for the Pi. A page may have been dimmed.
    fn is_in_use(&self, now: u64) -> bool {
        use ScreenPage as P;
        !matches!(self.page_in_use(now), P::Startup | P::Silent | P::Mismatch)
    }

    fn idle_for(&self, now: u64) -> u64 {
        now.saturating_sub(self.awake)
    }

    /// How bright the panel is to look, in percent.
    pub fn light(&self, now: u64) -> u8 {
        match self.idle_for(now) {
            // In the dark, a start that needs somebody would look like a machine without power.
            DARK_MS.. if !self.startup.is_under_way() => 0,
            DIM_MS.. => DIM_LIGHT,
            IDLE_MS.. => IDLE_LIGHT,
            _ => 100,
        }
    }

    /// Fills in everything that the pages show.
    pub fn look(&self, now: u64, look: &mut Look) {
        *look = Look::EMPTY;
        look.page = self.page(now);
        look.light = self.light(now);
        look.asking = self.request.as_ref().is_some_and(|r| now.saturating_sub(r.at) >= ASKING_MS);
        look.patterns = self.patterns.state();
        look.speeds = self.speeds.state();
        look.sessions = self.sessions.state();
        if let Some(percent) = self.updates.progress(now) {
            look.updating = true;
            look.updated_percent = percent;
        }
        if look.page == ScreenPage::Startup {
            self.startup.look(now, look);
        }
        words::copy(&mut look.address, &self.address);
        let asleep = look.page == ScreenPage::Idle;
        if let Some(notice) = self.notice.as_ref().filter(|_| !asleep && !self.timer.is_busy()) {
            look.notice = true;
            words::copy(&mut look.notice_message, &notice.message);
            words::copy(&mut look.notice_fix, &notice.fix);
        }
        if let Some(seen) = &self.seen {
            let speed = seen.view.speed.and_then(|i| self.speeds.get(i));
            look.fill(&seen.view, seen.time_ms(now), speed);
            if let Some(health) = &self.health {
                health::look(health, &seen.view, look);
            }
            if let Some(clock) = seen.view.clock {
                words::copy(&mut look.idle_clock, &words::clock(clock));
            }
            if seen.view.mode == Mode::Blocked && seen.view.ring == Ring::Red {
                words::copy(&mut look.idle_trouble, &seen.view.title);
            }
        }
        if asleep {
            look.has_cube = true;
            look.cube = self.cube;
        }
        if let Some(yours) = &self.yours {
            look.yours = ListState { revision: self.yours_revision, count: yours.recent.len() as u8 };
            look.your_solves = yours.solves;
            words::copy(&mut look.your_last, &words::by_hand(yours.recent.first().map(|s| s.ms)));
            words::copy(&mut look.your_best, &words::by_hand(yours.best_ms));
            words::copy(&mut look.your_average, &words::by_hand(yours.average_of_5_ms));
            let averages = (yours.average_of_5_ms, yours.average_of_12_ms);
            words::averages(&mut look.your_averages, averages.0, averages.1, yours.best_ms);
            if let Some(name) = self.sessions.get(yours.entry) {
                look.session = yours.entry.into();
                words::copy(&mut look.session_name, name);
            }
        }
        if self.is_in_use(now) {
            self.gadgets.look(look);
            look.signs = !asleep && !look.notice && !self.timer.is_busy();
        }
        if look.page == ScreenPage::Timer {
            let view = self.seen.as_ref().map(|s| &s.view);
            self.timer.look(now, view, self.splits.as_ref(), self.left_out, look);
        }
        look.can_undo = self.left_out.is_some();
    }

    /// One of the last times that were taken by hand.
    pub fn solve(&self, index: u8) -> Option<SolveRow> {
        let solve = self.yours.as_ref()?.recent.get(usize::from(index))?;
        let mut row = SolveRow { time: [0; 25], about: [0; 49] };
        words::copy(&mut row.time, &words::by_hand(Some(solve.ms)));
        if let Some(case) = &solve.case {
            words::copy(&mut row.about, case);
        } else if let Some(ms) = solve.machine_ms {
            words::join(&mut row.about, &["Race. The machine: ", &words::time(Some(ms))]);
        }
        Some(row)
    }

    /// The name of an entry, while its list is whole.
    pub fn entry(&self, list: List, index: u8) -> Option<&str> {
        self.names(list).get(index)
    }

    fn names(&self, list: List) -> &Names {
        match list {
            List::Patterns => &self.patterns,
            List::Speeds => &self.speeds,
            List::Sessions => &self.sessions,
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
        self.sessions.clear();
        self.address.clear();
        self.request = None;
        self.notice = None;
        self.yours = None;
        self.splits = None;
        self.health = None;
        self.gadgets.forget();
        self.left_out = None;
        self.go_home_but_to_the_timer();
    }

    /// Whoever solves by hand opens the lid, and may let the machine scramble in between.
    fn go_home_but_to_the_timer(&mut self) {
        self.open = match self.open {
            ScreenPage::Timer | ScreenPage::Sessions => ScreenPage::Timer,
            _ => ScreenPage::Home,
        };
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
                    List::Sessions => &mut self.sessions,
                };
                names.add(revision, index, count, name);
            }
            ToScreen::Address { url } => self.address = url,
            ToScreen::Yours(yours) => self.on_yours(now, yours),
            ToScreen::Splits(splits) => self.splits = Some(splits),
            ToScreen::Health(health) => self.health = Some(health),
            ToScreen::Gadgets(gadgets) => self.gadgets.hear(now, &gadgets, self.timer.is_solving()),
            ToScreen::Answer { to, refused } => {
                if self.timer.answered(to) {
                    self.notice = refused;
                    // What the Pi made of it may have come first.
                    if let Some(yours) = self.yours.clone() {
                        self.on_yours(now, yours);
                    }
                } else if self.request.as_ref().is_some_and(|r| r.seq == to) {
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
            self.open = ScreenPage::Home;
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
            self.sessions.clear();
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
        let is_news = old.is_some_and(|s| s.view.mode != view.mode || s.view.title != view.title);
        let new_problem = is_news && view.mode == Mode::Blocked;
        let covers = is_running(view.mode) && !same_page(old, &view);
        let failed = view.mode == Mode::Failed && !same_page(old, &view);
        let raced = old.is_some_and(|s| s.view.race == Some(Race::Machine));
        if is_news {
            self.awake = now;
        }
        if covers {
            // What was asked for has happened, or no longer matters.
            self.request = None;
        }
        if covers || new_problem {
            self.notice = None;
            self.go_home_but_to_the_timer();
        }
        if failed {
            self.open = ScreenPage::Home;
        }
        if raced && matches!(view.race, Some(Race::Yours { .. })) {
            self.open = ScreenPage::Timer;
            self.timer.clear();
            self.left_out = None;
        }
        if let Some(cube) = look::cube_of(&view) {
            self.cube = cube;
        }
        self.seen = Some(Seen { view, at: now, floor });
    }

    fn on_yours(&mut self, now: u64, yours: Yours) {
        if self.yours.as_ref() != Some(&yours) {
            self.yours_revision = self.yours_revision.wrapping_add(1);
        }
        let view = self.seen.as_ref().map(|s| &s.view);
        if self.timer.on_yours(&yours, self.yours.as_ref(), view) {
            self.left_out = None;
            self.awake = now;
        }
        self.yours = Some(yours);
    }

    fn leave_out(&mut self, now: u64, id: u32) {
        if self.left_out != Some(id) && self.ask(now, &FromScreen::Keep { id, keep: false }) {
            self.left_out = Some(id);
        }
    }

    /// Asks for everything again if part of a list got lost.
    fn mend_lists(&mut self, now: u64) {
        if [&self.patterns, &self.speeds, &self.sessions].iter().all(|l| l.is_whole()) {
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

    fn choose(&mut self, now: u64, choice: Choice) {
        if self.seen.as_ref().is_some_and(|s| can_start(s.view.mode)) {
            self.ask(now, &FromScreen::Choose(choice));
        }
    }

    /// Sends a request that gets an answer. False if another one is still without, or nobody is there.
    fn ask(&mut self, now: u64, message: &FromScreen) -> bool {
        let free = self.request.is_none() && self.link == Link::Greeted && !self.silent(now);
        if free {
            self.send(message);
            self.request = Some(Request { seq: self.seq, at: now });
        }
        free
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

fn is_running(mode: Mode) -> bool {
    matches!(mode, Mode::Reading | Mode::Planning | Mode::Turning | Mode::Checking)
}

fn can_start(mode: Mode) -> bool {
    matches!(mode, Mode::Ready | Mode::Done | Mode::Failed)
}

/// Whether the new view leaves the same page up as the old one.
fn same_page(old: Option<&Seen>, new: &View) -> bool {
    old.is_some_and(|s| is_running(s.view.mode) == is_running(new.mode))
}

/// Both texts are short enough to fit.
fn note(message: &str, fix: &str) -> Refused {
    Refused { message: message.try_into().unwrap_or_default(), fix: fix.try_into().unwrap_or_default() }
}

#[cfg(test)]
mod tests;
