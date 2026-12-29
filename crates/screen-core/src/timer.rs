//! The timer for solving a cube by hand. It runs here from the lifted finger to the next touch, so no wire
//! delays it. Afterwards the Pi keeps the time.
use heapless::Vec;
use twist_screen::{ByHand, FromScreen, Race, Splits, View, Yours};

use crate::look::{Look, ScreenTimer, SplitRow};
use crate::{Request, can_start, words};

/// A finger has to rest this long before letting go starts the timer.
pub(crate) const ARM_MS: u64 = 500;
/// Nobody solves a cube faster, so the finger has slipped.
pub(crate) const SHORTEST_MS: u32 = 1000;
/// By then nobody is there anymore.
pub(crate) const LONGEST_MS: u64 = 60 * 60 * 1000;
/// A time without an answer goes out again after this.
pub(crate) const AGAIN_MS: u64 = 2000;
/// Times that wait for the Pi. More than these get lost.
const WAITING: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hand {
    Away,
    Resting(u64),
    Solving(u64),
}

/// What the machine is compared by.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Against {
    /// The same scramble.
    Race,
    Average,
    Best,
}

type Case = heapless::String<12>;

/// The last solve, while its page shows it.
struct Solve {
    ms: u32,
    machine: Option<(Against, u32)>,
    is_best: bool,
    /// If it was practice.
    case: Option<Case>,
    /// The newest one that the Pi had before, and what it calls this one.
    after: u32,
    id: Option<u32>,
}

impl Solve {
    /// Takes over what the Pi made of it. A mat may have measured the same solve, and its time counts.
    fn learn(&mut self, kept: &ByHand) {
        self.id = Some(kept.id);
        self.ms = kept.ms;
        self.case.clone_from(&kept.case);
        // Practice has nothing to do with whole solves.
        if self.case.is_some() {
            (self.is_best, self.machine) = (false, None);
        }
    }
}

/// A time that the Pi doesn't have yet.
struct Unsaved {
    number: u16,
    ms: u32,
    ended: u64,
}

pub struct Timer {
    hand: Hand,
    solve: Option<Solve>,
    unsaved: Vec<Unsaved, WAITING>,
    number: u16,
    asked: Option<Request>,
    /// The session, and the newest time in it that the Pi has told of.
    known: Option<(u32, u32)>,
}

fn newest(yours: Option<&Yours>) -> Option<&ByHand> {
    yours?.recent.first()
}

/// What of the machine a new time is compared with.
fn opponent(view: Option<&View>) -> Option<(Against, u32)> {
    let view = view?;
    match view.race {
        Some(Race::Yours { machine_ms }) => Some((Against::Race, machine_ms)),
        _ => {
            let average = view.average_of_5_ms.map(|ms| (Against::Average, ms));
            average.or(view.best_ms.map(|ms| (Against::Best, ms)))
        }
    }
}

fn beats(ms: u32, yours: Option<&Yours>) -> bool {
    yours.and_then(|y| y.best_ms).is_some_and(|best| ms < best)
}

impl Timer {
    pub const fn new() -> Self {
        Timer { hand: Hand::Away, solve: None, unsaved: Vec::new(), number: 0, asked: None, known: None }
    }

    /// Nothing may come between a person and the cube now.
    pub fn is_busy(&self) -> bool {
        self.hand != Hand::Away
    }

    pub fn is_solving(&self) -> bool {
        matches!(self.hand, Hand::Solving(_))
    }

    pub fn rest(&mut self, now: u64) {
        if !self.is_busy() {
            self.hand = Hand::Resting(now);
        }
    }

    pub fn lift(&mut self, now: u64) {
        if let Hand::Resting(since) = self.hand {
            self.hand = Hand::Away;
            if now.saturating_sub(since) >= ARM_MS {
                self.hand = Hand::Solving(now);
                self.solve = None;
            }
        }
    }

    /// The finger is gone, but nobody has lifted it.
    pub fn lose(&mut self) {
        if !self.is_solving() {
            self.hand = Hand::Away;
        }
    }

    /// Nobody has touched it for too long.
    pub fn give_up(&mut self, now: u64) {
        if matches!(self.hand, Hand::Solving(since) if now.saturating_sub(since) >= LONGEST_MS) {
            self.hand = Hand::Away;
        }
    }

    /// Ends a solve. False if there is none.
    pub fn stop(&mut self, now: u64, view: Option<&View>, yours: Option<&Yours>) -> bool {
        let Hand::Solving(since) = self.hand else { return false };
        self.hand = Hand::Away;
        let ms = u32::try_from(now.saturating_sub(since)).unwrap_or(u32::MAX);
        let counts = ms >= SHORTEST_MS;
        self.solve = Some(Solve {
            ms,
            machine: opponent(view.filter(|_| counts)),
            is_best: counts && beats(ms, yours),
            case: None,
            after: newest(yours).map_or(0, |s| s.id),
            id: None,
        });
        if counts {
            self.number = self.number.wrapping_add(1);
            let _ = self.unsaved.push(Unsaved { number: self.number, ms, ended: now });
        }
        true
    }

    pub fn clear(&mut self) {
        self.solve = None;
    }

    /// The time to send now, if one is due.
    pub fn due(&self, now: u64) -> Option<FromScreen> {
        let waits = self.asked.as_ref().is_some_and(|r| now.saturating_sub(r.at) < AGAIN_MS);
        self.unsaved.first().filter(|_| !waits).map(|u| FromScreen::ByHand {
            number: u.number,
            ms: u.ms,
            ago_ms: u32::try_from(now.saturating_sub(u.ended)).unwrap_or(u32::MAX),
        })
    }

    pub fn sent(&mut self, seq: u16, now: u64) {
        self.asked = Some(Request { seq, at: now });
    }

    /// True if this was the answer to a time.
    pub fn answered(&mut self, to: u16) -> bool {
        let fits = self.asked.as_ref().is_some_and(|r| r.seq == to);
        if fits {
            self.asked = None;
            self.unsaved.remove(0);
        }
        fits
    }

    /// Learns what the Pi calls the last solve. True if there is a new one that something else has measured,
    /// such as a mat. Then the page shows that one. `before` is what the Pi had said until now.
    pub fn on_yours(&mut self, yours: &Yours, before: Option<&Yours>, view: Option<&View>) -> bool {
        let new = newest(Some(yours));
        let id = new.map_or(0, |n| n.id);
        let known = self.known.filter(|(session, _)| *session == yours.session).map(|(_, id)| id);
        self.known = Some((yours.session, known.map_or(id, |known| known.max(id))));
        let Some(new) = new else { return false };
        let all_kept = self.unsaved.is_empty();
        if let Some(solve) = &mut self.solve
            && solve.ms >= SHORTEST_MS
        {
            let is_this = match solve.id {
                Some(id) => new.id == id,
                None => new.id > solve.after && (new.ms == solve.ms || all_kept),
            };
            if is_this {
                solve.learn(new);
                return false;
            }
        }
        if self.is_busy() || !all_kept || known.is_none_or(|known| new.id <= known) {
            return false;
        }
        let raced = new.machine_ms.map(|ms| (Against::Race, ms));
        let is_best = beats(new.ms, before);
        let mut solve =
            Solve { ms: new.ms, machine: raced.or(opponent(view)), is_best, case: None, after: 0, id: None };
        solve.learn(new);
        self.solve = Some(solve);
        true
    }

    /// What the Pi calls the solve on the page.
    pub fn shown_id(&self) -> Option<u32> {
        self.solve.as_ref()?.id
    }

    /// `left_out` is the solve that was just deleted.
    pub fn look(
        &self,
        now: u64,
        view: Option<&View>,
        splits: Option<&Splits>,
        left_out: Option<u32>,
        look: &mut Look,
    ) {
        let race = view.and_then(|v| v.race);
        let (state, ms) = match (self.hand, &self.solve) {
            (Hand::Resting(since), _) if now.saturating_sub(since) >= ARM_MS => (ScreenTimer::Armed, 0),
            (Hand::Resting(_), _) => (ScreenTimer::Resting, 0),
            (Hand::Solving(since), _) => (ScreenTimer::Solving, now.saturating_sub(since)),
            (Hand::Away, Some(solve)) => (ScreenTimer::Solved, solve.ms.into()),
            (Hand::Away, None) => (ScreenTimer::Ready, 0),
        };
        look.timer = state;
        words::copy(&mut look.timer_digits, &words::digits(ms));
        look.can_undo = left_out.is_some();

        if let Some(solve) = &self.solve {
            let deleted = left_out.is_some() && solve.id == left_out;
            look.can_delete = solve.id.is_some() && !deleted;
            if let Some((against, ms)) = solve.machine {
                let name = match against {
                    Against::Race | Against::Best => "The machine",
                    Against::Average => "The machine, on average",
                };
                let name = if against == Against::Best { "The machine's best" } else { name };
                words::copy(&mut look.timer_machine_name, name);
                // Rounded like everywhere else.
                words::copy(&mut look.timer_machine, &words::digits(u64::from(ms) + 5));
            }
            if deleted {
                words::copy(&mut look.timer_words, "Deleted.");
            } else if let Some(case) = &solve.case {
                words::join(&mut look.timer_words, &["Practice: ", case]);
            } else {
                words::verdict(&mut look.timer_words, solve.ms, solve.machine.map(|m| m.1), solve.is_best);
            }
            if let Some(splits) = splits.filter(|s| Some(s.id) == solve.id && !deleted) {
                bars(splits, look);
            }
        } else if let Some(Race::Yours { machine_ms }) = race {
            let time = words::time(Some(machine_ms));
            words::join(
                &mut look.timer_words,
                &["Your turn! The machine took ", &time, " for this scramble. Take the cube out."],
            );
        }
        if let Some(view) = view.filter(|v| (race.is_none() || self.solve.is_some()) && !can_start(v.mode)) {
            words::join(&mut look.timer_why, &["No race yet. ", &view.title, "."]);
        }
    }
}

fn bars(splits: &Splits, look: &mut Look) {
    let longest = u64::from(splits.parts.iter().map(|p| p.ms).max().unwrap_or(0).max(1));
    let percent = |ms: u32| u8::try_from((u64::from(ms) * 100 + longest / 2) / longest).unwrap_or(100);
    look.parts = splits.parts.len() as u8;
    for (part, row) in splits.parts.iter().zip(&mut look.splits) {
        let looked = part.look_ms.unwrap_or(0).min(part.ms);
        *row = SplitRow::EMPTY;
        words::copy(&mut row.name, &part.name);
        words::copy(&mut row.time, &words::digits(part.ms.into()));
        (row.looking, row.turning) = (percent(looked), percent(part.ms - looked));
    }
}
