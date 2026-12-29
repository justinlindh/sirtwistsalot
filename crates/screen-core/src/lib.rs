//! What the touchscreen does, without the drawing: it talks to the Pi, picks the page to show, and turns
//! touches into requests. The board and the browser both run it, through the C functions in [`ffi`].
//!
//! It never waits and reads no clock. Every call brings the time in milliseconds, which must not go back.
#![no_std]

use core::fmt::Write;

use heapless::Vec;
use twist_protocol::frame::{self, Decoder};
use twist_screen::{
    Again, AgainPage, Against, Choice, Contest, CubeClock, Duel, DuelPhase, Famous, FromScreen, Health, How,
    List, Mark, Mode, Name, PROTOCOL_VERSION, Pace, Phase, Pick, Practice, Progress, Refused, SILENCE_MS,
    Shown, Splits, Step, Table, Tag, ToScreen, View, Wifi, Yours, Yourself,
};
use twist_types::Ring;

mod duel;
mod famous;
pub mod ffi;
mod gadgets;
mod health;
mod list;
mod look;
mod practice;
mod puppet;
mod race;
mod startup;
mod timer;
mod twist;
mod update;
mod wifi;
mod words;
mod yourself;

use list::Shelf;
pub use look::{
    DuelLook, HealthRow, Look, RowLook, ScreenAct, ScreenDuel, ScreenHealth, ScreenList, ScreenMode,
    ScreenPage, ScreenPlace, ScreenRace, ScreenRing, ScreenStep, ScreenTimer, ScreenTips, ScreenWord,
    SplitRow,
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
/// A refusal goes by itself, a long one later.
const REFUSAL_MS: u64 = 5000;
const LONG_REFUSAL_MS: u64 = 8000;
const LONG_REFUSAL: usize = 60;
/// Without a touch or a run for this long, the turning cube comes up and the light goes down a little.
const IDLE_MS: u64 = 3 * 60 * 1000;
/// Then it goes down further, and in the end out. So nothing glows all night, or burns into the panel.
const DIM_MS: u64 = 20 * 60 * 1000;
const DARK_MS: u64 = 60 * 60 * 1000;
/// A cube that somebody has put down half solved doesn't keep the screen awake for longer.
const FORGOTTEN_MS: u64 = 15 * 60 * 1000;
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

const ALL_LISTS: [List; 7] =
    [List::Patterns, List::Speeds, List::Sessions, List::Times, List::Cases, List::Groups, List::Solves];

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

/// The time that was deleted last. It stays in the list until its page closes, so that it can be taken back.
struct LeftOut {
    id: u32,
    ms: u32,
    /// The list that it was deleted from, and its place there.
    table: Table,
    index: u16,
}

impl LeftOut {
    /// Whether it has to be put back between the rows of this list, because the Pi has left it out by now.
    fn is_missing_in(&self, table: &Table) -> bool {
        table.revision != self.table.revision && self.fits(table)
    }

    /// Nothing else has changed since.
    fn fits(&self, table: &Table) -> bool {
        table.about == self.table.about
            && (table.revision == self.table.revision || table.count.checked_add(1) == Some(self.table.count))
    }
}

/// What stands beside the lists of the library.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Aside {
    /// The chosen one.
    Solve,
    /// How to add one.
    Adding,
    /// Where the results are from.
    Notice,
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
    patterns: Shelf,
    speeds: Shelf,
    sessions: Shelf,
    times: Shelf,
    cases: Shelf,
    groups: Shelf,
    solves: Shelf,
    /// Counts the changes to any rows.
    rows: u32,
    address: heapless::String<96>,
    request: Option<Request>,
    refusal: Option<(Refused, u64)>,
    /// The page that touches have led to. Others may cover it.
    open: ScreenPage,
    timer: Timer,
    yours: Option<Yours>,
    /// Of the newest time, if it has any.
    splits: Option<Splits>,
    left_out: Option<LeftOut>,
    practice: Option<Practice>,
    /// The run whose case somebody has asked for.
    told: Option<u32>,
    again: Option<Again>,
    famous: Option<Famous>,
    notice: heapless::String<240>,
    aside: Aside,
    shown: Option<Shown>,
    contest: Option<Contest>,
    /// When that came.
    contest_at: u64,
    cube_clock: CubeClock,
    /// When that was said.
    clock_at: u64,
    /// Somebody has put the running one away.
    clock_away: bool,
    /// The page to come back to after a run that was just asked for.
    next: Option<ScreenPage>,
    health: Option<Health>,
    gadgets: gadgets::Watch,
    /// As the machine last knew it, however long ago.
    cube: [u8; 54],
    twister: twist::Twister,
    puppet: puppet::Pair,
    duel: duel::Table,
    /// The Pi has told of it since its greeting.
    duel_heard: bool,
    /// Somebody has tapped Stop on the page of what still turns.
    stopped_here: bool,
    yourself: Option<Yourself>,
    /// Another one that was picked, and isn't here yet.
    picked_time: Option<u32>,
    wifi: Option<Wifi>,
    /// Since when the word about the machine's own network has been up.
    wifi_word: Option<u64>,
    /// It was said already that this one is open.
    wifi_told: bool,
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
            patterns: Shelf::new(),
            speeds: Shelf::new(),
            sessions: Shelf::new(),
            times: Shelf::new(),
            cases: Shelf::new(),
            groups: Shelf::new(),
            solves: Shelf::new(),
            rows: 0,
            address: heapless::String::new(),
            request: None,
            refusal: None,
            open: ScreenPage::Home,
            timer: Timer::new(),
            yours: None,
            splits: None,
            left_out: None,
            practice: None,
            told: None,
            again: None,
            famous: None,
            notice: heapless::String::new(),
            aside: Aside::Solve,
            shown: None,
            contest: None,
            contest_at: 0,
            cube_clock: CubeClock::Off,
            clock_at: 0,
            clock_away: false,
            next: None,
            health: None,
            gadgets: gadgets::Watch::new(),
            cube: SOLVED,
            twister: twist::Twister::new(twist::TURN_MS),
            puppet: puppet::Pair::new(),
            duel: duel::Table::new(),
            duel_heard: false,
            stopped_here: false,
            yourself: None,
            picked_time: None,
            wifi: None,
            wifi_word: None,
            wifi_told: false,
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
        self.duel = duel::Table::new();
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
            self.next = None;
            self.refuse(now, note("That didn't work.", "The machine didn't answer. Try again."));
        }
        if self.link == Link::Greeted && self.seen.is_some() {
            if now.saturating_sub(self.heartbeat_at) >= HEARTBEAT_MS {
                self.heartbeat_at = now;
                self.send(&FromScreen::Heartbeat);
            }
            self.ask_for_rows(now);
            if let Some(time) = self.timer.due(now) {
                self.send(&time);
                self.timer.sent(self.seq, now);
            }
        } else if self.hello_at.is_none_or(|at| now.saturating_sub(at) >= HELLO_MS) {
            self.hello(now);
        }
        let busy = self.seen.as_ref().is_some_and(|s| is_running(s.view.mode));
        self.timer.give_up(now);
        self.duel.give_up(now);
        let solving = self.timer.is_busy()
            || self.duel.is_busy()
            || self.duel.is_solving(now)
            || self.other_time(now).is_some();
        if busy || solving {
            self.awake = now;
        }
        self.updates.tick(now, busy || solving);
        if self.refusal.as_ref().is_some_and(|(r, at)| now.saturating_sub(*at) >= lasts(r)) {
            self.refusal = None;
        }
        if self.wifi_word.is_some_and(|at| now.saturating_sub(at) >= LONG_REFUSAL_MS) {
            self.wifi_word = None;
        }
        let covered =
            busy || self.wifi_word.is_some() || solving || self.refusal.is_some() || !self.is_in_use(now);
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
        if self.timer.stop(now, self.yours.as_ref()) {
            self.awake = now;
            self.tell_clock(false);
            return false;
        }
        let guarded = self.moved.is_some_and(|at| now.saturating_sub(at) < GUARD_MS);
        if self.other_time(now).is_some() {
            self.clock_away = !guarded;
            self.awake = now;
            return false;
        }
        let asleep = self.light(now) < 100;
        self.awake = now;
        !asleep && !guarded
    }

    /// The finger lifted.
    pub fn lift(&mut self, now: u64) {
        self.timer.lift(now);
        if self.timer.is_solving() {
            // What the Pi says of a clock is about this one now.
            self.clock_away = true;
            self.tell_clock(true);
        }
    }

    /// In a race, the machine begins with the person's clock.
    fn tell_clock(&mut self, running: bool) {
        let heat = self.contest.as_ref().and_then(|c| c.now.as_ref());
        if heat.is_some_and(|h| race::waits(h) || h.phase == Phase::Going) {
            self.send(&FromScreen::Clock { running, ago_ms: 0, side: None });
        }
    }

    /// One of two fingers came down on the page of a duel, in this half of it. `on_clock` if it's on the large
    /// area with the time. True if it was for a clock, so the pages must not hear of it until it lifts.
    pub fn press_half(&mut self, now: u64, finger: usize, half: usize, on_clock: bool) -> bool {
        if finger >= duel::FINGERS || half >= duel::SIDES || self.page(now) != ScreenPage::Duel {
            return false;
        }
        if let Some(event) = self.duel.stop(now, half) {
            self.awake = now;
            self.tell_duel(now, half, event);
            return true;
        }
        let guarded = self.moved.is_some_and(|at| now.saturating_sub(at) < GUARD_MS);
        if !on_clock || guarded || self.light(now) < 100 || !self.duel.rest(now, half, finger) {
            return false;
        }
        self.awake = now;
        true
    }

    /// A finger for which [`Core::press_half`] was true has lifted.
    pub fn lift_half(&mut self, now: u64, finger: usize) {
        if let Some(half) = self.duel.lift(now, finger) {
            self.tell_duel(now, half, duel::Event::Started);
        }
    }

    fn tell_duel(&mut self, now: u64, half: usize, event: duel::Event) {
        let side = Some(half as u8);
        self.send(&FromScreen::Clock { running: event == duel::Event::Started, ago_ms: 0, side });
        if let duel::Event::Stopped(Some(ms)) = event {
            self.timer.keep(now, ms, side);
        }
    }

    /// The fingers are gone, but nobody has lifted them.
    pub fn lose_finger(&mut self) {
        self.timer.lose();
        self.duel.lose();
    }

    /// Something on the page was tapped. `revision` and `index` name the entry of a list as it was drawn.
    /// Does nothing if the page that has it isn't up anymore.
    pub fn act(&mut self, now: u64, act: ScreenAct, revision: u16, index: u16) {
        use ScreenAct as A;
        use ScreenPage as P;
        self.awake = now;
        let page = self.page(now);
        let pick = Pick { revision, index };
        match (page, act) {
            (P::Running, A::Stop) => self.send(&FromScreen::Stop),
            (P::Running, A::Skip) => self.send(&FromScreen::Skip),
            // These cover everything, and have nothing else to tap.
            _ if page.place() == ScreenPlace::Nowhere => {}
            (_, A::GoHome) => self.go(P::Home),
            (_, A::GoPractice) => self.go(P::Practice),
            (_, A::GoTimer) => self.go(P::Timer),
            (_, A::GoPlay) => self.go(P::Play),
            (_, A::Word) => {
                if self.refusal.take().is_none() {
                    if self.wifi_word.take().is_some() {
                        self.go(P::Wifi);
                    } else if self.gadgets.tapped() {
                        self.go(P::Timer);
                    }
                }
            }
            (P::Home, A::OpenSettings) => self.go(P::Settings),
            (P::Settings, A::OpenWifi) if self.wifi.is_some() => self.go(P::Wifi),
            (P::Wifi, A::UseOwnNet) => {
                self.ask(now, &FromScreen::UseOwnNet);
            }
            (P::Home, A::OpenPart) => self.go(P::Part),
            (P::Practice, A::OpenPick) => self.go(P::Pick),
            (P::Timer, A::OpenTimes) => self.go(P::Times),
            (P::Play, A::OpenPatterns) => self.go(P::Patterns),
            (P::Play | P::Shown | P::Beat, A::OpenFamous) => self.go(P::Famous),
            (P::Home, A::Solve) => {
                self.choose(now, Choice::Solve);
            }
            (P::Home, A::Scramble) => {
                self.choose(now, Choice::Scramble);
            }
            (P::Timer, A::Scramble) => {
                self.choose(now, Choice::Next);
            }
            (P::Home, A::Again) => {
                if let Some(page) = self.again.as_ref().map(|a| practice::open(a.page)) {
                    self.show(now, Choice::Again, page);
                }
            }
            (P::Part, A::Stage) => {
                if let Some(stop) = practice::STOPS.get(usize::from(index)) {
                    self.choose(now, Choice::SolveUpTo(*stop));
                }
            }
            (P::Practice, A::Set) => {
                if let Some(set) = practice::SETS.get(usize::from(index)) {
                    // With the lid open, the cases of another kind can be picked all the same.
                    if self.can_start() {
                        self.choose(now, Choice::Practice(*set));
                    } else {
                        self.ask(now, &FromScreen::SetPractice(*set));
                    }
                }
            }
            (P::Practice | P::Pick, A::NextCase) => {
                if let Some(set) = self.practice.as_ref().map(|p| p.set) {
                    self.choose(now, Choice::Practice(set));
                }
            }
            (P::Practice, A::Which) => {
                let run = self.practice.as_ref().and_then(|p| p.left.as_ref()).map(|l| l.run);
                self.told = if self.told == run { None } else { run };
            }
            // The Pi knows best what a row stands for, and each pick changes the list.
            (P::Pick, A::Case) if index < self.cases.state().count => {
                self.ask(now, &FromScreen::PickCase(pick));
            }
            (P::Pick, A::ClearCases) => {
                self.ask(now, &FromScreen::ClearCases);
            }
            (P::Play, A::OpenRace) => self.go(P::Race),
            (P::Play, A::OpenDuel) => self.go(P::Duel),
            (P::Duel, A::Duel) => self.show(now, Choice::Duel, P::Duel),
            (P::Duel, A::SecondCube) => self.show(now, Choice::SecondCube, P::Duel),
            (P::Duel, A::LeaveDuel) if self.ask(now, &FromScreen::LeaveDuel) => self.go(P::Play),
            (P::Puppet | P::Duel, A::Stop) => {
                self.stopped_here = self.is_turning();
                self.send(&FromScreen::Stop);
            }
            (P::Play, A::OpenYourself) => {
                self.picked_time = None;
                self.go(P::Yourself);
            }
            (P::Times, A::OpenTime) => {
                let Some(id) = self.time_at(revision, index) else { return };
                if self.ask(now, &FromScreen::PickTime(id)) {
                    self.picked_time = Some(id);
                    self.go(P::Yourself);
                }
            }
            (P::Yourself, A::Watch | A::Slow | A::Fast) => {
                let pace = match act {
                    A::Slow => Pace::Slow,
                    A::Fast => Pace::Double,
                    _ => Pace::Real,
                };
                if let Some(id) = self.own_solve().map(|s| s.id) {
                    self.show(now, Choice::Yourself(pace, id), P::Yourself);
                }
            }
            (P::Play, A::OpenPuppet) => self.go(P::Puppet),
            (P::Puppet, A::Puppet) => self.show(now, Choice::Puppet, P::Puppet),
            (P::Race, A::OpenTimes) => self.go(P::Times),
            (P::Race, A::Race) if self.can_race() => {
                if self.ask(now, &FromScreen::Choose(Choice::Race)) {
                    self.next = Some(P::Race);
                }
            }
            (P::Race, A::OtherCube) => self.show(now, Choice::OtherCube, P::Race),
            (P::Race, A::Level | A::Cubes) => {
                if let Some(contest) = &self.contest {
                    let (mut level, mut two_cubes) = (contest.level, contest.two_cubes);
                    match race::LEVELS.get(usize::from(index)) {
                        Some(chosen) if act == A::Level => level = *chosen,
                        _ if act == A::Cubes => two_cubes = !two_cubes,
                        _ => return,
                    }
                    self.ask(now, &FromScreen::SetRace { level, two_cubes });
                }
            }
            (P::Race, A::Stop) => self.send(&FromScreen::Stop),
            (P::Race, A::Rest) => match race::not_yet(self.contest.as_ref()) {
                Some(why) => self.refuse(now, note(why, "")),
                None => self.timer.rest(now),
            },
            (P::Timer | P::Beat, A::Rest) => self.timer.rest(now),
            (P::Famous, A::Way) => {
                if let Some(way) = famous::WAYS.get(usize::from(index)) {
                    self.aside = Aside::Solve;
                    self.ask(now, &FromScreen::LookBy(*way));
                }
            }
            (P::Famous, A::Group) if self.still_there(now, List::Groups, pick) => {
                self.aside = Aside::Solve;
                self.ask(now, &FromScreen::PickGroup(pick));
            }
            (P::Famous, A::FamousSolve) if self.still_there(now, List::Solves, pick) => {
                self.aside = Aside::Solve;
                self.ask(now, &FromScreen::PickSolve(pick));
            }
            (P::Famous, A::AddSolve) => self.aside = Aside::Adding,
            (P::Famous, A::Notice) => self.aside = Aside::Notice,
            (P::Famous, A::Surprise) => {
                self.aside = Aside::Solve;
                // Without a cube inside, there is still one to look at.
                if self.can_start() && self.famous.as_ref().is_some_and(|f| f.can_surprise) {
                    self.show(now, Choice::Surprise, P::Shown);
                } else {
                    self.ask(now, &FromScreen::PickAny);
                }
            }
            (P::Famous, A::Watch | A::Slow | A::Beat) => {
                let solve = self.famous.as_ref().and_then(|f| f.solve.as_ref());
                match solve.map(|s| (s.number, s.turns.is_some(), s.has_scramble)) {
                    Some((number, _, true)) if act == A::Beat => {
                        self.show(now, Choice::Beat(number), P::Beat);
                    }
                    Some((number, true, true)) if act == A::Watch => {
                        self.show(now, Choice::Play(How::Watch, number), P::Shown);
                    }
                    Some((number, true, true)) if act == A::Slow => {
                        self.show(now, Choice::Play(How::Slow, number), P::Shown);
                    }
                    _ => {}
                }
            }
            (P::Shown, A::Beat | A::Repeat | A::Other) => {
                let Some((number, how, surprise)) =
                    self.shown.as_ref().map(|s| (s.number, s.how, s.surprise))
                else {
                    return;
                };
                match (act, how) {
                    (A::Beat, _) => self.show(now, Choice::Beat(number), P::Beat),
                    (A::Repeat, _) => self.show(now, Choice::Play(how, number), P::Shown),
                    (_, How::Own) => self.show(now, Choice::Play(How::Watch, number), P::Shown),
                    _ if surprise => self.show(now, Choice::Surprise, P::Shown),
                    _ => self.show(now, Choice::Play(How::Own, number), P::Shown),
                }
            }
            (P::Beat, A::Again) if self.again.as_ref().is_some_and(|a| a.page == AgainPage::Beat) => {
                self.show(now, Choice::Again, P::Beat);
            }
            (P::Patterns, A::Pattern) if self.still_there(now, List::Patterns, pick) => {
                self.choose(now, Choice::Pattern(pick));
            }
            (P::Settings, A::Speed) if self.still_there(now, List::Speeds, pick) => {
                self.ask(now, &FromScreen::SetSpeed(pick));
            }
            (P::Times, A::Session) if self.still_there(now, List::Sessions, pick) => {
                let chosen = self.sessions.table().and_then(|t| t.chosen);
                if chosen != Some(index) && self.ask(now, &FromScreen::SetSession(pick)) {
                    self.change_session();
                }
            }
            (P::Times, A::NewSession) if self.ask(now, &FromScreen::NewSession) => self.change_session(),
            (P::Times, A::Delete) => self.leave_out(now, revision, index),
            (P::Times, A::Undo) => {
                if let Some(id) = self.left_out.as_ref().map(|l| l.id)
                    && self.ask(now, &FromScreen::Keep { id, keep: true })
                {
                    self.left_out = None;
                    self.rows = self.rows.wrapping_add(1);
                }
            }
            _ => {}
        }
    }

    fn go(&mut self, page: ScreenPage) {
        if page != ScreenPage::Times {
            self.left_out = None;
        }
        if page == ScreenPage::Wifi {
            self.wifi_word = None;
        }
        self.aside = Aside::Solve;
        self.open = page;
    }

    /// The last time belongs to the session before.
    fn change_session(&mut self) {
        self.timer.clear();
        self.left_out = None;
    }

    /// The page to show.
    pub fn page(&self, now: u64) -> ScreenPage {
        use ScreenPage as P;
        // It needs nobody, and nobody may disturb it.
        if self.timer.is_busy() {
            // The running clock looks the same everywhere.
            return if self.timer.is_solving() { P::Timer } else { self.open };
        }
        if self.duel.is_busy() {
            return P::Duel;
        }
        if self.other_time(now).is_some() {
            return P::Timer;
        }
        match self.page_in_use(now) {
            // The timer works without the Pi as well.
            P::Silent if matches!(self.open, P::Timer | P::Beat | P::Race) => self.open,
            page @ (P::Startup | P::Silent | P::Mismatch | P::Running) => page,
            _ if self.idle_for(now) >= IDLE_MS => P::Idle,
            page => page,
        }
    }

    fn page_in_use(&self, now: u64) -> ScreenPage {
        let silent = self.silent(now);
        let seen = self.seen.as_ref().filter(|_| !silent && self.link == Link::Greeted);
        match seen.map(|s| s.view.mode) {
            Some(mode) if is_running(mode) && self.puppet.is_on() => ScreenPage::Puppet,
            // The scramble stays a secret.
            Some(mode) if is_running(mode) && self.duel.is_mixing() => ScreenPage::Duel,
            Some(mode) if is_running(mode) && !self.is_beside() => ScreenPage::Running,
            Some(_) if self.startup.is_over() => self.open,
            None if self.startup.is_over() && self.link == Link::Mismatch && !silent => ScreenPage::Mismatch,
            // What was last known of a program that ran is that it did.
            None if self.startup.is_over() || self.seen.is_some() => ScreenPage::Silent,
            _ => ScreenPage::Startup,
        }
    }

    /// In a race with two cubes the machine turns while the person has the page.
    fn is_beside(&self) -> bool {
        self.open == ScreenPage::Race && race::heat(self.contest.as_ref()).is_some_and(race::is_beside)
    }

    fn is_turning(&self) -> bool {
        self.seen.as_ref().is_some_and(|s| is_running(s.view.mode))
    }

    /// Whoever wants the next race needn't wait until the machine has finished its cube.
    fn can_race(&self) -> bool {
        let over = race::heat(self.contest.as_ref()).is_some_and(|h| h.phase == Phase::Done);
        self.can_start() || (over && self.is_turning())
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
        look.place = look.page.place();
        look.is_inside = look.place != ScreenPlace::Nowhere && !look.page.is_top();
        look.asking = self.request.as_ref().is_some_and(|r| now.saturating_sub(r.at) >= ASKING_MS);
        look.patterns = self.patterns.state();
        look.speeds = self.speeds.state();
        look.sessions = self.sessions.state();
        look.times = self.times.state();
        look.cases = self.cases.state();
        look.groups = self.groups.state();
        look.solves = self.solves.state();
        if self.times.table().zip(self.left_out.as_ref()).is_some_and(|(t, l)| l.is_missing_in(t)) {
            look.times.count += 1;
        }
        look.rows = self.rows;
        if let Some(percent) = self.updates.progress(now) {
            look.updating = true;
            look.updated_percent = percent;
        }
        if look.page == ScreenPage::Startup {
            self.startup.look(now, look);
        }
        words::copy(&mut look.address, &self.address);
        if let Some(wifi) = &self.wifi {
            wifi::look(wifi, look);
        }
        let asleep = look.page == ScreenPage::Idle;
        if let Some(seen) = &self.seen {
            look.fill(&seen.view, seen.time_ms(now));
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
            look.cube = if self.duel.is_on() { SOLVED } else { self.cube };
        }
        if look.page == ScreenPage::Running
            && let Some(pose) = self.twister.pose(now)
        {
            (look.cube, look.behind) = (pose.cube, pose.behind);
        }
        if matches!(look.page, ScreenPage::Puppet | ScreenPage::Play) {
            self.puppet.look(now, look);
        }
        if let Some(practice) = &self.practice
            && matches!(look.page, ScreenPage::Practice | ScreenPage::Pick | ScreenPage::Part)
        {
            practice::look(practice, self.told, look);
        }
        if let Some(famous) = &self.famous {
            famous::look(famous, self.aside, look);
        }
        words::copy(&mut look.notice, &self.notice);
        if look.page == ScreenPage::Duel {
            self.duel.look(now, look);
        }
        if matches!(look.page, ScreenPage::Yourself | ScreenPage::Play)
            && let Some(solve) = self.own_solve()
        {
            yourself::look(solve, look);
        }
        if look.page == ScreenPage::Shown
            && let Some(shown) = &self.shown
        {
            famous::shown(shown, look);
        }
        if let Some(again) = &self.again {
            practice::again(again, look);
        }
        if let Some(yours) = &self.yours {
            look.your_solves = yours.solves;
            words::copy(&mut look.session_name, &yours.name);
            words::copy(&mut look.your_best, &words::by_hand(yours.best_ms));
            let numbers = [yours.best_ms, yours.average_of_5_ms, yours.average_of_12_ms];
            for (into, ms) in look.your_numbers.iter_mut().zip(numbers) {
                match ms {
                    Some(ms) => words::copy(into, &words::digits(ms.into())),
                    None => words::copy(into, "\u{2013}"),
                }
            }
            words::averages(&mut look.your_averages, numbers[1], numbers[2], numbers[0]);
        }
        let solving = self.timer.is_busy() || self.duel.is_busy() || self.duel.is_solving(now);
        if look.place != ScreenPlace::Nowhere && !solving && self.other_time(now).is_none() {
            self.gadgets.look(look);
            look.signs = true;
            if self.wifi_word.is_some() {
                look.word_about = ScreenWord::Wifi;
                words::copy(&mut look.word, "The machine has opened its own Wi-Fi. Tap here to join it.");
            }
            if let Some((refusal, _)) = &self.refusal {
                look.word_about = ScreenWord::Refusal;
                words::join(&mut look.word, &[&refusal.message, " ", &refusal.fix]);
            }
        }
        if matches!(look.page, ScreenPage::Timer | ScreenPage::Beat | ScreenPage::Race) {
            self.timer.look(now, self.splits.as_ref(), look);
        }
        look.cube_is_ready = self.cube_clock == CubeClock::Ready;
        if let Some(time) = self.other_time(now) {
            look.timer = ScreenTimer::Solving;
            look.stops_by_itself = self.cube_time(now).is_some();
            look.runs_elsewhere = !look.stops_by_itself;
            words::copy(&mut look.timer_digits, &words::digits(time));
        }
        if look.timer == ScreenTimer::Solving
            && let Some(time) = self.other_time(now).or(self.timer.time(now))
        {
            race::bar(self.contest.as_ref(), time, look);
        }
        if look.page == ScreenPage::Race
            && let Some(contest) = &self.contest
        {
            race::look(contest, look);
            look.can_race = self.can_race();
            look.turns_beside = self.is_turning();
        }
        if look.page == ScreenPage::Beat {
            timer::beat(self.contest.as_ref(), look);
        }
    }

    /// One row of a list. Without it here, the Pi is asked at once, and `Look::rows` changes when it comes.
    pub fn row(&mut self, now: u64, list: List, index: u16) -> Option<RowLook> {
        let mut out = RowLook::EMPTY;
        let mut index = index;
        if let (List::Times, Some(left_out)) = (list, &self.left_out) {
            let table = self.times.table()?;
            if left_out.fits(table) && index == left_out.index {
                words::copy(&mut out.time, &words::digits(left_out.ms.into()));
                out.deleted = true;
                return Some(out);
            }
            if left_out.is_missing_in(table) && index > left_out.index {
                index -= 1;
            }
        }
        let found = self.shelf(list).row(index).map(|row| {
            words::copy(&mut out.name, &row.name);
            words::copy(&mut out.note, &row.note);
            if let Some(ms) = row.ms {
                words::copy(&mut out.time, &words::nearly(ms, row.near));
            }
            out.picked = row.mark == Mark::Picked;
            out.partly = row.mark == Mark::Partly;
            out.is_new = row.mark == Mark::New;
            out.plays = row.plays;
            out.is_first = matches!(row.tag, Some(Tag::FirstUnder(_)));
            match row.tag {
                Some(Tag::FirstUnder(s)) => {
                    let mut text = heapless::String::<16>::new();
                    let _ = write!(text, "First under {s}");
                    words::copy(&mut out.tag, &text);
                }
                Some(Tag::OneHanded) => words::copy(&mut out.tag, "One-handed"),
                Some(Tag::Average) => words::copy(&mut out.tag, "Average of 5"),
                None => {}
            }
            if let Some(stickers) = row.picture.and_then(|p| p.stickers()) {
                out.has_picture = true;
                out.picture = stickers.map(|f| f.index() as u8);
            }
            out
        });
        self.ask_for_rows(now);
        found
    }

    fn shelf(&mut self, list: List) -> &mut Shelf {
        match list {
            List::Patterns => &mut self.patterns,
            List::Speeds => &mut self.speeds,
            List::Sessions => &mut self.sessions,
            List::Times => &mut self.times,
            List::Cases => &mut self.cases,
            List::Groups => &mut self.groups,
            List::Solves => &mut self.solves,
        }
    }

    fn ask_for_rows(&mut self, now: u64) {
        if self.link != Link::Greeted || self.silent(now) {
            return;
        }
        for list in ALL_LISTS {
            while let Some(want) = self.shelf(list).due(now) {
                self.send(&want);
            }
        }
    }

    fn silent(&self, now: u64) -> bool {
        now.saturating_sub(self.heard) >= u64::from(SILENCE_MS)
    }

    /// Drops all that the Pi has said, since none of it may still be true.
    fn forget(&mut self) {
        self.link = Link::Greeting;
        self.seen = None;
        self.twister.forget();
        self.puppet.forget();
        self.duel.forget();
        self.duel_heard = false;
        self.stopped_here = false;
        self.yourself = None;
        self.picked_time = None;
        self.wifi = None;
        self.wifi_word = None;
        self.clear_lists();
        self.address.clear();
        self.request = None;
        self.refusal = None;
        self.yours = None;
        self.splits = None;
        self.practice = None;
        self.again = None;
        self.famous = None;
        self.notice.clear();
        self.aside = Aside::Solve;
        self.shown = None;
        self.contest = None;
        self.cube_clock = CubeClock::Off;
        self.next = None;
        self.health = None;
        self.gadgets.forget();
        self.left_out = None;
        self.leave_the_page(false);
    }

    fn clear_lists(&mut self) {
        for list in ALL_LISTS {
            self.shelf(list).clear();
        }
    }

    /// Whoever solves by hand opens the lid, and has the machine turn in between. So those pages stay.
    fn leave_the_page(&mut self, for_a_run: bool) {
        self.open = match self.open {
            ScreenPage::Timer | ScreenPage::Times => ScreenPage::Timer,
            ScreenPage::Practice | ScreenPage::Pick => ScreenPage::Practice,
            ScreenPage::Part => ScreenPage::Part,
            // Somebody may choose first, and then put the cube in.
            page @ (ScreenPage::Famous
            | ScreenPage::Shown
            | ScreenPage::Beat
            | ScreenPage::Race
            | ScreenPage::Puppet
            | ScreenPage::Yourself
            | ScreenPage::Duel)
                if !for_a_run =>
            {
                page
            }
            _ => ScreenPage::Home,
        };
        self.left_out = None;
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
            ToScreen::Table(table) => {
                self.shelf(table.list).on_table(table);
                if table.list == List::Times && self.left_out.as_ref().is_some_and(|l| !l.fits(&table)) {
                    self.left_out = None;
                }
            }
            ToScreen::Rows(rows) => {
                if self.shelf(rows.list).on_rows(rows) {
                    self.rows = self.rows.wrapping_add(1);
                }
            }
            ToScreen::Address { url } => self.address = url,
            ToScreen::Yours(yours) => self.on_yours(now, yours),
            ToScreen::Splits(splits) => self.splits = Some(splits),
            ToScreen::Practice(practice) => self.practice = Some(practice),
            ToScreen::Again(again) => self.again = again,
            ToScreen::Famous(famous) => self.famous = Some(famous),
            ToScreen::Notice(notice) => self.notice = notice,
            ToScreen::Shown(shown) => {
                // Something else has happened to the cube since.
                if shown.is_none() && !self.is_turning() && self.open == ScreenPage::Shown {
                    self.open = ScreenPage::Famous;
                }
                self.shown = shown;
            }
            ToScreen::Contest(contest) => self.on_contest(now, contest),
            ToScreen::Wifi(wifi) => self.on_wifi(now, wifi),
            ToScreen::Duel(duel) => self.on_duel(now, duel),
            ToScreen::Yourself(solve) => {
                self.picked_time.take_if(|id| solve.as_ref().is_some_and(|s| s.id == *id));
                self.yourself = solve;
            }
            ToScreen::Puppet(puppet) => self.puppet.hear(now, puppet),
            ToScreen::CubeClock(clock) => self.on_cube_clock(now, clock),
            ToScreen::Health(health) => self.health = Some(health),
            ToScreen::Gadgets(gadgets) => {
                let solving = self.timer.is_solving() || self.duel.is_solving(now);
                self.gadgets.hear(now, &gadgets, solving);
            }
            ToScreen::Answer { to, refused } => {
                if self.timer.answered(to) {
                    if refused.is_some() {
                        self.duel.refused();
                    }
                    self.answered(now, refused);
                    // What the Pi made of it may have come first.
                    if let Some(yours) = self.yours.clone() {
                        self.on_yours(now, yours);
                    }
                } else if self.request.as_ref().is_some_and(|r| r.seq == to) {
                    self.request = None;
                    self.answered(now, refused);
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
        }
        // Soon after our own it is the answer. Otherwise the Pi has just started, and needs ours.
        if self.hello_at.is_none_or(|at| now.saturating_sub(at) >= HELLO_MS) {
            self.clear_lists();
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
        let covers = is_running(view.mode) && !same_page(old, &view) && !self.is_beside();
        let failed = view.mode == Mode::Failed && !same_page(old, &view) && !self.is_beside();
        if is_news {
            self.awake = now;
        }
        if covers {
            // What was asked for has happened, or no longer matters.
            self.request = None;
        }
        if covers {
            self.timer.clear();
        }
        if covers || new_problem {
            self.refusal = None;
            self.leave_the_page(covers);
        }
        if covers && let Some(next) = self.next.take() {
            self.open = next;
        }
        // A fault has to be seen. An open lid is none.
        if new_problem && view.ring == Ring::Red && self.open != ScreenPage::Timer {
            self.open = ScreenPage::Home;
        }
        // Whoever has ended it on its own page needn't read that on Home.
        if failed && !self.stopped_here {
            self.open = ScreenPage::Home;
        }
        self.stopped_here &= is_running(view.mode);
        match look::cube_of(&view) {
            Some(cube) => {
                self.twister.stands(now, &cube);
                self.cube = cube;
            }
            None => self.twister.forget(),
        }
        self.seen = Some(Seen { view, at: now, floor });
    }

    fn on_wifi(&mut self, now: u64, wifi: Option<Wifi>) {
        let open = wifi.as_ref().is_some_and(|w| w.own_open && w.own.is_some());
        if !open {
            (self.wifi_told, self.wifi_word) = (false, None);
        } else if !self.wifi_told {
            // Its own page says it already.
            (self.wifi_told, self.wifi_word) = (true, (self.open != ScreenPage::Wifi).then_some(now));
        }
        self.wifi = wifi;
    }

    fn on_cube_clock(&mut self, now: u64, clock: CubeClock) {
        let runs = |c: CubeClock| matches!(c, CubeClock::Running { .. });
        let shown = self.cube_time(now).is_some();
        match (runs(self.cube_clock), runs(clock)) {
            (false, true) => {
                self.clock_away = false;
                self.awake = now;
                self.timer.clear();
            }
            (true, false) if shown => {
                self.awake = now;
                // Its time comes next. These pages have a place for it.
                use ScreenPage as P;
                if !matches!(self.open, P::Timer | P::Beat | P::Practice | P::Part) {
                    self.open = P::Timer;
                }
            }
            _ => {}
        }
        (self.cube_clock, self.clock_at) = (clock, now);
    }

    /// What the clock of a smart cube shows, if it has the screen now.
    fn cube_time(&self, now: u64) -> Option<u64> {
        let CubeClock::Running { ms } = self.cube_clock else { return None };
        let time = u64::from(ms) + now.saturating_sub(self.clock_at);
        let free = !self.clock_away && !self.timer.is_busy() && !self.duel.is_on() && self.is_in_use(now);
        (free && !self.is_turning() && time < FORGOTTEN_MS).then_some(time)
    }

    /// The clock that runs without this screen, if it has the page now.
    fn other_time(&self, now: u64) -> Option<u64> {
        self.cube_time(now).or_else(|| {
            let heat = self.contest.as_ref()?.now.as_ref().filter(|h| h.phase == Phase::Going)?;
            let time = u64::from(heat.clock_ms?) + now.saturating_sub(self.contest_at);
            let open = matches!(self.open, ScreenPage::Race | ScreenPage::Beat);
            let free = open && !self.clock_away && !self.timer.is_busy() && self.is_in_use(now);
            (free && time < FORGOTTEN_MS).then_some(time)
        })
    }

    fn on_contest(&mut self, now: u64, contest: Contest) {
        let phase = |c: &Contest| c.now.as_ref().map(|h| h.phase);
        let is_turn = |phase| matches!(phase, Some(Phase::Swap | Phase::Ready));
        if let Some(before) = self.contest.as_ref().map(phase)
            && !self.timer.is_busy()
        {
            let after = phase(&contest);
            if before != Some(Phase::Going) && after == Some(Phase::Going) {
                self.clock_away = false;
            }
            // Wherever it was asked for, the person needs this page now.
            if is_turn(after) && !is_turn(before) {
                let against = contest.now.as_ref().map(|h| &h.against);
                let beat = matches!(against, Some(Against::Solve(_)));
                self.open = if beat { ScreenPage::Beat } else { ScreenPage::Race };
                self.next = None;
                self.left_out = None;
                self.timer.clear();
                self.awake = now;
            }
        }
        (self.contest, self.contest_at) = (Some(contest), now);
    }

    fn on_duel(&mut self, now: u64, duel: Option<Duel>) {
        let is_turn = |phase| matches!(phase, Some(DuelPhase::Swap | DuelPhase::Ready));
        let (before, after) = (self.duel.phase(), duel.as_ref().and_then(|d| d.phase));
        // Wherever it was asked for, both need this page now. At the first word, it may be long under way.
        if after != before && is_turn(after) && self.duel_heard && !self.timer.is_busy() {
            self.open = ScreenPage::Duel;
            (self.next, self.left_out) = (None, None);
            self.awake = now;
        }
        if after != before && after == Some(DuelPhase::Done) {
            self.awake = now;
        }
        self.duel_heard = true;
        self.duel.hear(now, duel);
    }

    fn on_yours(&mut self, now: u64, yours: Yours) {
        if self.timer.on_yours(&yours, self.yours.as_ref()) {
            self.awake = now;
        }
        self.yours = Some(yours);
    }

    /// The solve that the machine can repeat, once it's the one that was picked.
    fn own_solve(&self) -> Option<&Yourself> {
        self.yourself.as_ref().filter(|_| self.picked_time.is_none())
    }

    /// The number of the time that was drawn there, if its turns are known.
    fn time_at(&mut self, revision: u16, index: u16) -> Option<u32> {
        let table = self.times.table().copied()?;
        // The one that was deleted last may still take up a row.
        let before = self.left_out.as_ref().filter(|l| l.is_missing_in(&table)).map(|l| l.index);
        let index = if before.is_some_and(|b| index > b) { index - 1 } else { index };
        self.times.picked(revision, index).filter(|row| row.plays).map(|row| row.id)
    }

    fn leave_out(&mut self, now: u64, revision: u16, index: u16) {
        let Some(table) = self.times.table().copied() else { return };
        // The one that was deleted before may still take up a row.
        let before = self.left_out.as_ref().filter(|l| l.is_missing_in(&table)).map(|l| l.index);
        if before == Some(index) {
            return;
        }
        let index = if before.is_some_and(|b| index > b) { index - 1 } else { index };
        let Some((id, ms)) = self.times.picked(revision, index).and_then(|r| Some((r.id, r.ms?))) else {
            return;
        };
        if self.left_out.as_ref().is_none_or(|l| l.id != id)
            && self.ask(now, &FromScreen::Keep { id, keep: false })
        {
            self.left_out = Some(LeftOut { id, ms, table, index });
            self.timer.forget(id);
            self.rows = self.rows.wrapping_add(1);
        }
    }

    /// Whether the entry is still what was drawn there.
    fn still_there(&mut self, now: u64, list: List, pick: Pick) -> bool {
        let shelf = self.shelf(list);
        if shelf.picked(pick.revision, pick.index).is_some() {
            return true;
        }
        if shelf.table().is_some_and(|t| t.revision != pick.revision) {
            self.refuse(now, note("The list has just changed.", "Pick again."));
        }
        false
    }

    fn refuse(&mut self, now: u64, why: Refused) {
        self.refusal = Some((why, now));
    }

    fn answered(&mut self, now: u64, refused: Option<Refused>) {
        if let Some(why) = refused {
            // It wasn't deleted after all.
            self.left_out = None;
            self.next = None;
            self.picked_time = None;
            self.refuse(now, why);
        }
    }

    fn can_start(&self) -> bool {
        self.seen.as_ref().is_some_and(|s| can_start(s.view.mode))
    }

    /// True if it's on its way.
    fn choose(&mut self, now: u64, choice: Choice) -> bool {
        self.can_start() && self.ask(now, &FromScreen::Choose(choice))
    }

    /// Afterwards comes this page.
    fn show(&mut self, now: u64, choice: Choice, page: ScreenPage) {
        if self.choose(now, choice) {
            self.next = Some(page);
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

/// How long a refusal can be read.
fn lasts(refused: &Refused) -> u64 {
    let long = refused.message.len() + refused.fix.len() > LONG_REFUSAL;
    if long { LONG_REFUSAL_MS } else { REFUSAL_MS }
}

/// Both texts are short enough to fit.
fn note(message: &str, fix: &str) -> Refused {
    Refused { message: message.try_into().unwrap_or_default(), fix: fix.try_into().unwrap_or_default() }
}

#[cfg(test)]
mod tests;
