//! One connection to a cube: what it says, as turns without gaps.
//!
//! Does nothing by itself. The caller hands in packets and the time, sends what [`Session::outgoing`] gives,
//! and calls [`Session::tick`] when [`Session::due`] says so. Times are milliseconds on the caller's own clock.

use std::collections::VecDeque;

use twist_cube::Cube;
use twist_types::{Amount, Face, Turn};

use crate::packet::{Ask, Generation, Said};
use crate::{Address, Cipher};

/// How long after the last turn to ask if any was missed.
const QUIET_MS: u64 = 1000;
/// How long an answer may take before asking again.
const ANSWER_MS: u64 = 1000;
/// The same for turns, which hold up the picture until they are there.
const EARLIER_MS: u64 = 300;
const TRIES: u32 = 3;
const BATTERY_MS: u64 = 5 * 60_000;
/// Beyond this many turns, looking at the whole cube is better than asking for each.
const LARGEST_GAP: u8 = 32;
/// The cubes measure the time between two turns in 16 bits.
const LONGEST_PAUSE_MS: u64 = 65_000;
/// Unreadable packets before another key is tried, and before giving up.
const BAD_BEFORE_NEXT_KEY: u32 = 3;
const BAD_BEFORE_THE_END: u32 = 12;

#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Turned(Turned),
    /// The cube is like this, and nobody knows by which turns. The first report about the cube is one, and
    /// others mean that turns were lost for good.
    Is(Cube),
    /// See [`Said::Held`].
    Held([f32; 4]),
    /// In percent, when it has changed.
    Battery(u8),
    /// It's about to go to sleep.
    Goodbye,
    /// Nothing that it says makes sense, so it's no cube of a known kind.
    Unreadable,
}

/// A quarter turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turned {
    pub turn: Turn,
    /// When, on the cube's own clock in milliseconds. Its zero means nothing, but the differences are exact.
    pub clock: u64,
    /// The turn is certain, but `clock` lies somewhere between its neighbors.
    pub guessed: bool,
    /// The cube after it, as the cube itself believes.
    pub cube: Cube,
}

struct Waiting {
    counter: u8,
    turn: Turn,
    /// `None` for a turn that was asked for again.
    clock: Option<u32>,
}

struct Open {
    /// When to ask again.
    due: u64,
    tries: u32,
}

pub struct Session {
    generation: Generation,
    keys: Vec<Cipher>,
    /// Which of them is in use.
    key: usize,
    /// Something has made sense that can't do so by chance.
    understood: bool,
    bad: u32,
    /// `None` until the cube has said it, and again after turns were lost.
    cube: Option<Cube>,
    /// Of the last turn that was reported.
    counter: Option<u8>,
    /// Turns that came after a gap.
    waiting: VecDeque<Waiting>,
    /// What closes the gap was asked for.
    gap: Option<Open>,
    /// The state was asked for.
    state: Option<Open>,
    /// The last turn on the cube's clock, counted from our own at the first one.
    clock: Option<u64>,
    /// The same as the cube gave it, if it has such a clock.
    raw_clock: Option<u32>,
    heard_turn: u64,
    /// When to see if any turn was missed.
    check: Option<u64>,
    /// The cube has already said once that it's different.
    doubt: bool,
    battery: Option<u8>,
    battery_due: u64,
    outgoing: Vec<Vec<u8>>,
    reports: Vec<Report>,
}

impl Session {
    /// `addresses` may have made the key, the likeliest first. Asks for the state and the battery at once.
    pub fn new(generation: Generation, addresses: &[Address], now: u64) -> Self {
        let mut session = Session {
            generation,
            keys: addresses.iter().map(|a| Cipher::new(*a)).collect(),
            key: 0,
            understood: false,
            bad: 0,
            cube: None,
            counter: None,
            waiting: VecDeque::new(),
            gap: None,
            state: None,
            clock: None,
            raw_clock: None,
            heard_turn: 0,
            check: None,
            doubt: false,
            battery: None,
            battery_due: 0,
            outgoing: Vec::new(),
            reports: Vec::new(),
        };
        session.begin(now);
        session
    }

    fn begin(&mut self, now: u64) {
        self.ask_state(now, 0);
        self.ask_battery(now);
    }

    /// Encrypted packets for the cube, in order.
    pub fn outgoing(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.outgoing)
    }

    pub fn reports(&mut self) -> Vec<Report> {
        std::mem::take(&mut self.reports)
    }

    /// When to call [`Session::tick`] at the latest.
    pub fn due(&self) -> u64 {
        let open = [&self.gap, &self.state].into_iter().flatten().map(|o| o.due);
        open.chain(self.check).chain([self.battery_due]).min().unwrap_or(self.battery_due)
    }

    fn send(&mut self, ask: Ask) {
        let packet = self.generation.ask(ask);
        self.outgoing.extend(self.keys.get(self.key).and_then(|k| k.encrypt(&packet)));
    }

    fn ask_state(&mut self, now: u64, tries: u32) {
        self.check = None;
        self.state = Some(Open { due: now + ANSWER_MS, tries: tries + 1 });
        self.send(Ask::State);
    }

    fn ask_battery(&mut self, now: u64) {
        self.battery_due = now + BATTERY_MS;
        self.send(Ask::Battery);
    }

    pub fn tick(&mut self, now: u64) {
        if self.gap.as_ref().is_some_and(|o| o.due <= now) {
            self.ask_earlier(now);
        }
        if let Some(open) = self.state.take_if(|o| o.due <= now) {
            // Without a state there is nothing to report, so never give up then. A mere check can wait for the
            // next turn.
            if self.cube.is_none() || open.tries < TRIES {
                self.ask_state(now, open.tries);
            }
        }
        if self.check.is_some_and(|due| due <= now) {
            self.ask_state(now, 0);
        }
        if self.battery_due <= now {
            self.ask_battery(now);
        }
    }

    /// Takes a packet as it came from the air.
    pub fn receive(&mut self, packet: &[u8], now: u64) {
        let plain = self.keys.get(self.key).and_then(|k| k.decrypt(packet));
        let Some(said) = plain.and_then(|p| self.generation.read(&p)) else {
            self.unreadable(now);
            return;
        };
        for one in said {
            // The wrong key may turn anything into one of these.
            self.understood |= !matches!(one, Said::Battery(_) | Said::Goodbye | Said::Held(_));
            if self.understood {
                self.hear(one, now);
            }
        }
        self.tick(now);
    }

    fn unreadable(&mut self, now: u64) {
        if self.understood {
            return;
        }
        self.bad += 1;
        if self.bad == BAD_BEFORE_THE_END {
            self.reports.push(Report::Unreadable);
        } else if self.bad.is_multiple_of(BAD_BEFORE_NEXT_KEY) && self.keys.len() > 1 {
            self.key = (self.key + 1) % self.keys.len();
            self.outgoing.clear();
            self.begin(now);
        }
    }

    fn hear(&mut self, said: Said, now: u64) {
        match said {
            Said::Recent { counter, turns } => self.recent(counter, turns, now),
            Said::Turned { counter, turn, clock } => self.live(counter, turn, clock, now),
            Said::Earlier { counter, turns } => self.earlier(counter, &turns, now),
            Said::State { counter, cube } => self.compare(counter, cube, now),
            Said::Held(way) => self.reports.push(Report::Held(way)),
            Said::Battery(percent) => {
                if self.battery.replace(percent) != Some(percent) {
                    self.reports.push(Report::Battery(percent));
                }
            }
            Said::Goodbye => self.reports.push(Report::Goodbye),
        }
    }

    // ---- Turns ----

    fn turned(&mut self, turn: Turn, counter: u8, clock: u64, guessed: bool) {
        self.counter = Some(counter);
        self.clock = Some(clock);
        if let Some(cube) = &mut self.cube {
            cube.turn(turn);
            self.reports.push(Report::Turned(Turned { turn, clock, guessed, cube: *cube }));
        }
    }

    fn turns_heard(&mut self, now: u64) {
        self.heard_turn = now;
        self.doubt = false;
        if self.cube.is_some() {
            // Whatever the state says now may be older than the turns.
            self.state = None;
            self.check = Some(now + QUIET_MS);
        }
    }

    /// Each packet repeats the last turns, so nothing is lost until seven in a row are.
    fn recent(&mut self, counter: u8, turns: [(Turn, u16); 7], now: u64) {
        let Some(last) = self.counter else { return };
        let new = usize::from(counter.wrapping_sub(last));
        if new == 0 {
            return;
        }
        if new > turns.len() {
            self.lost(now);
            self.counter = Some(counter);
            return;
        }
        let rest: u64 = turns[..new - 1].iter().map(|(_, since)| u64::from(*since)).sum();
        for i in (0..new).rev() {
            let (turn, since) = turns[i];
            let since = u64::from(since);
            let clock = match self.clock {
                None => now.saturating_sub(rest),
                Some(before) if i + 1 == new => {
                    let pause = now.saturating_sub(self.heard_turn + rest);
                    // After a long pause the cube says nothing useful about it.
                    let unsaid = pause >= LONGEST_PAUSE_MS || (since == 0 && pause >= QUIET_MS);
                    before + if unsaid { pause } else { since }
                }
                Some(before) => before + since,
            };
            self.turned(turn, counter.wrapping_sub(i as u8), clock, false);
        }
        self.turns_heard(now);
    }

    /// A single turn. If the counter has jumped, it waits for those before it.
    fn live(&mut self, counter: u8, turn: Turn, clock: u32, now: u64) {
        let newest = self.waiting.back().map(|w| w.counter).or(self.counter);
        // A turn that was already heard counts as far ahead.
        let ahead = newest.map_or(1, |n| counter.wrapping_sub(n));
        if ahead == 0 {
            return;
        }
        let gap = self.counter.map_or(1, |last| counter.wrapping_sub(last));
        if ahead > LARGEST_GAP || gap > LARGEST_GAP {
            self.lost(now);
            self.counter = Some(counter);
            return;
        }
        self.waiting.push_back(Waiting { counter, turn, clock: Some(clock) });
        self.turns_heard(now);
        self.pass_on(now);
        if !self.waiting.is_empty() && self.gap.is_none() {
            self.ask_earlier(now);
        }
    }

    /// Reports whatever isn't behind a gap.
    fn pass_on(&mut self, now: u64) {
        while let Some(first) = self.waiting.front() {
            if self.counter.is_some_and(|last| first.counter != last.wrapping_add(1)) {
                return;
            }
            // Turns without a time are spread evenly up to the next one that has it.
            let untimed = self.waiting.iter().take_while(|w| w.clock.is_none()).count();
            let raw = self.waiting.get(untimed).and_then(|w| w.clock);
            let until = match (self.clock, self.raw_clock, raw) {
                (Some(clock), Some(before), Some(raw)) => {
                    // A clock that runs backwards was started anew.
                    let passed = raw.wrapping_sub(before);
                    clock + if passed > u32::MAX / 2 { 0 } else { u64::from(passed) }
                }
                (Some(clock), _, _) => clock,
                (None, _, _) => now,
            };
            let from = self.clock.unwrap_or(until);
            for n in 1..=untimed + 1 {
                let Some(w) = self.waiting.pop_front() else { break };
                let clock = from + (until - from) * n as u64 / (untimed as u64 + 1);
                self.turned(w.turn, w.counter, clock, w.clock.is_none());
            }
            self.raw_clock = raw.or(self.raw_clock);
        }
        self.gap = None;
    }

    fn ask_earlier(&mut self, now: u64) {
        let tries = self.gap.as_ref().map_or(0, |o| o.tries);
        let (Some(last), Some(head)) = (self.counter, self.waiting.front().map(|w| w.counter)) else {
            self.gap = None;
            return;
        };
        if tries >= TRIES {
            let newest = self.waiting.back().map(|w| w.counter);
            self.lost(now);
            self.counter = newest;
            return;
        }
        self.gap = Some(Open { due: now + EARLIER_MS, tries: tries + 1 });
        // The cubes answer in pairs that end with an odd number, and make up turns beyond the counter's start.
        let missing = head.wrapping_sub(last).wrapping_sub(1);
        let counter = if head.is_multiple_of(2) { head.wrapping_sub(1) } else { head };
        let count = (missing + 1).next_multiple_of(2).min(counter.saturating_add(1));
        self.send(Ask::Earlier { counter, count });
    }

    fn earlier(&mut self, counter: u8, turns: &[Turn], now: u64) {
        let Some(last) = self.counter else { return };
        let mut found = false;
        for (i, turn) in turns.iter().enumerate() {
            let counter = counter.wrapping_sub(i as u8);
            let Some(head) = self.waiting.front().map(|w| w.counter) else { break };
            if counter == head.wrapping_sub(1) && counter != last {
                self.waiting.push_front(Waiting { counter, turn: *turn, clock: None });
                found = true;
            }
        }
        if found {
            self.gap = None;
            self.pass_on(now);
            if !self.waiting.is_empty() {
                self.ask_earlier(now);
            }
        }
    }

    // ---- The whole cube ----

    /// Turns are gone for good, so only the whole cube helps.
    fn lost(&mut self, now: u64) {
        self.waiting.clear();
        self.gap = None;
        self.cube = None;
        self.heard_turn = now;
        self.ask_state(now, 0);
    }

    fn compare(&mut self, counter: u16, cube: Cube, now: u64) {
        // Some cubes always say 0, so that tells nothing.
        let counter = (counter != 0 || self.generation == Generation::Two).then_some(counter as u8);
        let Some(ours) = self.cube else {
            if self.waiting.is_empty() {
                (self.cube, self.state) = (Some(cube), None);
                self.counter = counter.or(self.counter);
                self.reports.push(Report::Is(cube));
                // A turn heard before may or may not be part of it.
                self.check = self.clock.map(|_| now + QUIET_MS);
            }
            return;
        };
        if self.gap.is_some() || now < self.heard_turn + QUIET_MS / 2 {
            // It may be older than the last turn.
            return;
        }
        self.state = None;
        if cube == ours {
            self.doubt = false;
            return;
        }
        if !std::mem::replace(&mut self.doubt, true) {
            self.check = Some(now + EARLIER_MS);
            return;
        }
        self.doubt = false;
        let missed = between(&ours, &cube).unwrap_or_default();
        let last = self.counter;
        for (i, turn) in missed.iter().enumerate() {
            let at = self.clock.unwrap_or(now) + 1;
            let number = last.unwrap_or(0).wrapping_add(i as u8 + 1);
            self.turned(*turn, number, at, true);
        }
        if missed.is_empty() {
            self.cube = Some(cube);
            self.reports.push(Report::Is(cube));
        }
        // If the cube's own counter is of no use and turns were lost, the next turn starts it anew.
        self.counter = counter.or(self.counter.filter(|_| last.is_some() && !missed.is_empty()));
    }
}

/// Up to three quarter turns that lead from one cube to the other.
fn between(from: &Cube, to: &Cube) -> Option<Vec<Turn>> {
    fn search(cube: &Cube, to: &Cube, left: usize) -> Option<Vec<Turn>> {
        if left == 0 {
            return (cube == to).then(Vec::new);
        }
        let mut all = Face::ALL.into_iter().flat_map(|f| [Amount::Cw, Amount::Ccw].map(|a| Turn::new(f, a)));
        all.find_map(|turn| {
            let mut rest = search(&cube.turned([turn]), to, left - 1)?;
            rest.insert(0, turn);
            Some(rest)
        })
    }
    (1..=3).find_map(|count| search(from, to, count))
}
