//! The timer for solving a cube by hand. It runs here from the lifted finger to the next touch, so no wire
//! delays it. Afterwards the Pi keeps the time.
use heapless::Vec;
use twist_screen::{Against, ByHand, Case, Contest, FromScreen, Near, Race, Splits, View, Yours};

use crate::look::{Look, ScreenTimer, SplitRow};
use crate::{Request, words};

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

/// The last solve, while its page shows it.
struct Solve {
    ms: u32,
    near: Near,
    /// The machine's time for the same scramble, in a race.
    machine: Option<u32>,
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
        (self.ms, self.near) = (kept.ms, kept.near);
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
    yours?.newest.as_ref()
}

fn opponent(view: Option<&View>) -> Option<u32> {
    match view?.race {
        Some(Race::Yours { machine_ms }) => Some(machine_ms),
        _ => None,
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
            near: Near::Exact,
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

    /// This one was deleted.
    pub fn forget(&mut self, id: u32) {
        self.solve.take_if(|s| s.id == Some(id));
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
        let is_best = beats(new.ms, before);
        let mut solve = Solve {
            ms: new.ms,
            near: new.near,
            machine: new.machine_ms.or(opponent(view)),
            is_best,
            case: None,
            after: 0,
            id: None,
        };
        solve.learn(new);
        self.solve = Some(solve);
        true
    }

    pub fn look(&self, now: u64, view: Option<&View>, splits: Option<&Splits>, look: &mut Look) {
        let (state, ms) = match (self.hand, &self.solve) {
            (Hand::Resting(since), _) if now.saturating_sub(since) >= ARM_MS => (ScreenTimer::Armed, 0),
            (Hand::Resting(_), _) => (ScreenTimer::Resting, 0),
            (Hand::Solving(since), _) => (ScreenTimer::Solving, now.saturating_sub(since)),
            (Hand::Away, Some(solve)) => (ScreenTimer::Solved, solve.ms.into()),
            (Hand::Away, None) => (ScreenTimer::Ready, 0),
        };
        look.timer = state;
        words::copy(&mut look.timer_digits, &words::digits(ms));
        if let Some(solve) = &self.solve {
            if state == ScreenTimer::Solved {
                words::copy(&mut look.timer_digits, &words::nearly(solve.ms, solve.near));
            }
            if let Some(ms) = solve.machine {
                // Rounded like everywhere else.
                words::copy(&mut look.timer_machine, &words::digits(u64::from(ms) + 5));
            }
            if let Some(case) = &solve.case {
                words::join(&mut look.timer_words, &["Practice: ", case]);
            } else {
                words::verdict(&mut look.timer_words, solve.ms, solve.machine, solve.is_best);
            }
            if let Some(splits) = splits.filter(|s| Some(s.id) == solve.id) {
                bars(splits, look);
            }
        } else if let Some(machine_ms) = opponent(view) {
            words::copy(&mut look.timer_machine, &words::digits(u64::from(machine_ms) + 5));
            words::copy(&mut look.timer_words, "Your turn! Take the cube out. It has the same scramble.");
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

/// Against a solve that somebody did. The result comes from the Pi, whatever measured the time.
pub(crate) fn beat(contest: Option<&Contest>, look: &mut Look) {
    look.timer_words = [0; 97];
    let heat = contest.and_then(|c| c.now.as_ref());
    let Some((heat, Against::Solve(who))) = heat.map(|h| (h, &h.against)) else {
        return words::copy(&mut look.timer_words, "Tap Same again for another try.");
    };
    words::copy(&mut look.rival, who);
    words::copy(&mut look.timer_machine, &words::digits(heat.rival_ms.into()));
    let Some(result) = heat.result else {
        let text =
            if heat.note.is_empty() { "Take the cube out. It has the same scramble." } else { &heat.note };
        if look.timer != ScreenTimer::Solved {
            words::copy(&mut look.timer_words, text);
        }
        return;
    };
    words::copy(&mut look.timer_digits, &words::digits(result.ms.into()));
    // Times count in hundredths, so the difference does too.
    let (mine, theirs) = (result.ms / 10, heat.rival_ms / 10);
    let by = words::digits(u64::from(mine.abs_diff(theirs)) * 10);
    if mine < theirs {
        words::join(&mut look.timer_words, &["You were ", &by, "\u{a0}s faster!"]);
    } else {
        words::join(&mut look.timer_words, &[&by, "\u{a0}s more. Again?"]);
    }
}
