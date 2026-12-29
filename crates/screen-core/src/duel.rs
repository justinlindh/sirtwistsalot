//! A duel: two people with the same scramble, each on their own half of the screen if they have no other clock.
use core::fmt::Write;

use heapless::String;
use twist_screen::{Duel, DuelPhase};

use crate::look::{Look, ScreenDuel, ScreenTimer};
use crate::timer::{ARM_MS, LONGEST_MS, SHORTEST_MS};
use crate::words;

pub(crate) const SIDES: usize = 2;
/// So many fingers count at the same time.
pub(crate) const FINGERS: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hand {
    Away,
    /// Which finger, and since when.
    Resting(usize, u64),
    Solving(u64),
    /// So long. The Pi hasn't confirmed it yet.
    Stopped(u32),
}

pub(crate) struct Table {
    now: Option<Duel>,
    /// When that came.
    at: u64,
    hands: [Hand; SIDES],
}

/// What a finger has done to a clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Started,
    /// `None` if that was only a slip.
    Stopped(Option<u32>),
}

impl Table {
    pub const fn new() -> Self {
        Table { now: None, at: 0, hands: [Hand::Away; SIDES] }
    }

    /// The Pi is gone. Whoever is solving goes on.
    pub fn forget(&mut self) {
        if !self.is_busy() {
            *self = Table::new();
        }
    }

    pub fn phase(&self) -> Option<DuelPhase> {
        self.now.as_ref()?.phase
    }

    /// Nobody may see the cubes now, and the clocks belong to the duel.
    pub fn is_on(&self) -> bool {
        self.phase().is_some_and(|phase| phase != DuelPhase::Done)
    }

    /// The machine turns for it, which shows here and not as an ordinary run.
    pub fn is_mixing(&self) -> bool {
        matches!(self.phase(), Some(DuelPhase::Scramble | DuelPhase::Other))
    }

    /// A finger rests, or somebody solves with a clock of this screen.
    pub fn is_busy(&self) -> bool {
        self.hands.iter().any(|hand| matches!(hand, Hand::Resting(..) | Hand::Solving(_)))
    }

    /// Any clock runs, wherever it is.
    pub fn is_solving(&self, now: u64) -> bool {
        (0..SIDES).any(|side| self.time(side, now).is_some())
    }

    pub fn hear(&mut self, now: u64, duel: Option<Duel>) {
        let phase = duel.as_ref().and_then(|d| d.phase);
        for (n, hand) in self.hands.iter_mut().enumerate() {
            let known = duel.as_ref().is_some_and(|d| d.sides[n].ms.is_some());
            if phase != Some(DuelPhase::Ready) || (known && matches!(hand, Hand::Stopped(_))) {
                *hand = Hand::Away;
            }
        }
        (self.now, self.at) = (duel, now);
    }

    /// How long this side has been solving.
    fn time(&self, side: usize, now: u64) -> Option<u64> {
        if let Hand::Solving(since) = self.hands[side] {
            return Some(now.saturating_sub(since));
        }
        let duel = self.now.as_ref().filter(|_| self.is_on())?;
        let ms = duel.sides[side].running_ms.filter(|_| self.hands[side] == Hand::Away)?;
        let time = u64::from(ms) + now.saturating_sub(self.at);
        (time < LONGEST_MS).then_some(time)
    }

    /// This side can still start a clock.
    fn is_free(&self, side: usize, now: u64) -> bool {
        let done = self.now.as_ref().is_some_and(|d| d.sides[side].ms.is_some());
        self.phase() == Some(DuelPhase::Ready)
            && self.hands[side] == Hand::Away
            && !done
            && self.time(side, now).is_none()
    }

    /// Ends this side's clock. `None` if it isn't one of this screen that runs.
    pub fn stop(&mut self, now: u64, side: usize) -> Option<Event> {
        let Hand::Solving(since) = self.hands[side] else { return None };
        let ms = u32::try_from(now.saturating_sub(since)).unwrap_or(u32::MAX);
        let counts = ms >= SHORTEST_MS;
        self.hands[side] = if counts { Hand::Stopped(ms) } else { Hand::Away };
        Some(Event::Stopped(counts.then_some(ms)))
    }

    /// True if resting there means something now.
    pub fn rest(&mut self, now: u64, side: usize, finger: usize) -> bool {
        let free = self.is_free(side, now);
        if free {
            self.hands[side] = Hand::Resting(finger, now);
        }
        free
    }

    /// The side whose clock that has started.
    pub fn lift(&mut self, now: u64, finger: usize) -> Option<usize> {
        let rests = |hand: &Hand| matches!(hand, Hand::Resting(which, _) if *which == finger);
        let side = self.hands.iter().position(rests)?;
        let Hand::Resting(_, since) = self.hands[side] else { return None };
        let armed = now.saturating_sub(since) >= ARM_MS;
        self.hands[side] = if armed { Hand::Solving(now) } else { Hand::Away };
        armed.then_some(side)
    }

    /// The fingers are gone, but nobody has lifted them.
    pub fn lose(&mut self) {
        for hand in &mut self.hands {
            if matches!(hand, Hand::Resting(..)) {
                *hand = Hand::Away;
            }
        }
    }

    /// Nobody has touched it for too long.
    pub fn give_up(&mut self, now: u64) {
        for hand in &mut self.hands {
            if matches!(hand, Hand::Solving(since) if now.saturating_sub(*since) >= LONGEST_MS) {
                *hand = Hand::Away;
            }
        }
    }

    /// The Pi has turned down a time, so that side can try again.
    pub fn refused(&mut self) {
        for hand in &mut self.hands {
            if matches!(hand, Hand::Stopped(_)) {
                *hand = Hand::Away;
            }
        }
    }

    pub fn look(&self, now: u64, look: &mut Look) {
        let Some(duel) = &self.now else {
            let text = "Two people, a cube each, and the same scramble. Put the first cube in.";
            words::copy(&mut look.duel_words, text);
            for (side, name) in look.duelists.iter_mut().zip(["Player 1", "Player 2"]) {
                words::copy(&mut side.name, name);
                words::copy(&mut side.time, &words::digits(0));
            }
            return;
        };
        look.duel = match duel.phase {
            None | Some(DuelPhase::Done) => ScreenDuel::Again,
            Some(DuelPhase::Scramble | DuelPhase::Other) => ScreenDuel::Turning,
            _ if self.is_solving(now) => ScreenDuel::Running,
            Some(DuelPhase::Swap) => ScreenDuel::SecondCube,
            Some(DuelPhase::Ready) => ScreenDuel::Ready,
        };
        let mut score = String::<16>::new();
        // The highest numbers are shorter than their room.
        let _ = write!(score, "{} : {}", duel.sides[0].wins, duel.sides[1].wins);
        words::copy(&mut look.duel_score, &score);
        for (n, into) in look.duelists.iter_mut().enumerate() {
            let side = &duel.sides[n];
            words::copy(&mut into.name, &side.player);
            into.has_won = duel.phase == Some(DuelPhase::Done) && duel.winner == Some(n as u8);
            words::copy(&mut into.hint, &side.clock);
            let mut show = |clock, ms| {
                into.clock = clock;
                words::copy(&mut into.time, &words::digits(ms));
            };
            match (self.hands[n], side.ms) {
                (Hand::Resting(_, since), _) => {
                    let armed = now.saturating_sub(since) >= ARM_MS;
                    show(if armed { ScreenTimer::Armed } else { ScreenTimer::Resting }, 0);
                    words::copy(&mut into.hint, if armed { "Let go to start" } else { "Hold" });
                }
                (Hand::Solving(_), _) => {
                    show(ScreenTimer::Solving, self.time(n, now).unwrap_or(0));
                    words::copy(&mut into.hint, "Touch to stop");
                }
                (Hand::Stopped(ms), None) => show(ScreenTimer::Solved, ms.into()),
                (_, Some(ms)) => {
                    into.clock = ScreenTimer::Solved;
                    words::copy(&mut into.time, &words::nearly(ms, side.near));
                }
                (Hand::Away, None) => match self.time(n, now) {
                    Some(time) => show(ScreenTimer::Solving, time),
                    None => {
                        show(ScreenTimer::Ready, 0);
                        let free = self.is_free(n, now);
                        words::copy(&mut into.hint, if free { "Hold, then let go" } else { "" });
                    }
                },
            }
        }
        words::copy(&mut look.duel_scramble, &duel.scramble);
        if look.duel != ScreenDuel::Running {
            say(duel, &mut look.duel_words);
        }
    }
}

/// Where the duel stands.
fn say(duel: &Duel, into: &mut [u8]) {
    let [first, second] = &duel.sides;
    let (one, two) = (&*first.player, &*second.player);
    match duel.phase {
        None => words::copy(into, "That round came to nothing. The score stays."),
        Some(DuelPhase::Scramble) => words::join(into, &["It scrambles the cube for ", one, "."]),
        Some(DuelPhase::Swap) if !duel.note.is_empty() => words::copy(into, &duel.note),
        Some(DuelPhase::Swap) => {
            words::join(into, &["This one is for ", one, ". Take it out, and put in the one for ", two, "."]);
        }
        Some(DuelPhase::Other) => words::join(into, &[two, " gets the same scramble."]),
        Some(DuelPhase::Ready) => {
            words::join(into, &["The one inside is for ", two, ". Ready when you both are."]);
        }
        Some(DuelPhase::Done) => {
            let winner = duel.winner.and_then(|n| duel.sides.get(usize::from(n)));
            let (Some(winner), Some(a), Some(b)) = (winner, first.ms, second.ms) else {
                return words::copy(into, "A draw.");
            };
            // Times count in hundredths, so the difference does too.
            let apart = words::digits(u64::from((a / 10).abs_diff(b / 10)) * 10);
            words::join(into, &[&winner.player, " wins by ", &apart, "\u{a0}s."]);
        }
    }
}
