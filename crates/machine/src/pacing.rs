//! Runs that end at a given time, and those that repeat what a person did.

use std::time::Duration;

use twist_api::{Orientation, RepeatedTurn, Timing};
use twist_cube::Step;
use twist_cube::notation::Written;
use twist_motion::{Beat, Drive, Limits, Movement, spread, turn_seconds};
use twist_protocol::LATEST_START_MS;
use twist_types::{Amount, Tips};

use crate::settings::Pace;

/// The longest time that a run can be given.
pub const LONGEST: Duration = Duration::from_millis(LATEST_START_MS as u64);
/// With time to spare, a quarter turn takes this long, in seconds. That is quiet.
const GENTLE: f32 = 1.0 / 3.0;
/// How much of the time from one turn to the next a slower turn may fill.
const FILLED: f64 = 0.8;
/// Two opposite faces that a person turned within this time were one middle turn.
const TOGETHER: Duration = Duration::from_millis(120);
/// How much later a turn may be done for the sake of a quieter one.
const HARDLY_LATER: Duration = Duration::from_millis(5);
/// Further from the given time than this is another time.
pub const CLOSE: Duration = Duration::from_millis(50);

/// What a run with a clock was asked for.
#[derive(Clone, Debug, Default)]
pub struct Timed {
    /// From the first turn to the end of the last. `None` is as fast as it goes.
    pub total: Option<Duration>,
    /// How a person wrote the turns. Empty if the machine finds its own.
    pub written: Vec<Written>,
    /// When the person had done each of them, measured from the first. Empty to spread them evenly.
    pub done: Vec<Duration>,
    /// Count down from three before the first turn.
    pub countdown: bool,
}

/// Steps with the time at which each begins.
#[derive(Clone, Debug)]
pub struct Schedule {
    /// How the faces turn, which may be slower than the speed profile.
    pub pace: Pace,
    /// From the start of the first step.
    pub starts: Vec<Duration>,
    pub total: Duration,
    wanted: Option<Duration>,
    limited: bool,
}

/// Steps as the motors do them, and as somebody wrote them.
pub struct Arranged {
    pub steps: Vec<Step>,
    pub written: Vec<RepeatedTurn>,
    /// Which of the written turns each step belongs to.
    places: Vec<u32>,
}

fn held(turn: &Written) -> Orientation {
    Orientation { up: turn.hold.up, front: turn.hold.front }
}

/// What the Pico's side of a turn depends on, besides the pace.
#[derive(Clone, Copy, Debug)]
pub struct Drives {
    pub tips: Tips,
    pub microsteps: u8,
}

impl Drives {
    /// How long the Pico takes for a turn, worked out as it does that itself. Over many turns, anything less exact
    /// adds up.
    fn lasts_us(&self, amount: Amount, pace: &Pace) -> u64 {
        let (microsteps, speed) = (self.microsteps, pace.for_pico());
        let drive = Drive::quarters(0, amount.quarters().into(), microsteps);
        let drive = drive.past(microsteps, speed.overshoot_deg, speed.return_deg);
        let rate = Limits::for_tips(self.tips).hold(speed.speed, speed.accel);
        Movement::turn(microsteps, &[drive], rate, speed.settle_ms).lasts_ns() / 1000
    }

    fn beats(&self, arranged: &Arranged, pace: &Pace) -> Vec<Beat> {
        let (quarter, half) = (self.lasts_us(Amount::Cw, pace), self.lasts_us(Amount::Half, pace));
        let is_half = |step: &Step| step.turns().any(|t| t.amount == Amount::Half);
        let beat = |(step, place): (&Step, &u32)| Beat {
            place: *place,
            lasts_us: if is_half(step) { half } else { quarter },
        };
        arranged.steps.iter().zip(&arranged.places).map(beat).collect()
    }
}

impl Timed {
    /// Joins the two halves of a middle turn, if the tips can turn two opposite faces at once.
    pub fn arrange(&self, steps: Vec<Step>, tips: Tips) -> Arranged {
        let pairs = Limits::for_tips(tips).pairs;
        if self.written.iter().map(|w| w.turns.len()).sum::<usize>() != steps.len() {
            let places = (0..steps.len() as u32).collect();
            return Arranged { steps, written: Vec::new(), places };
        }
        let mut arranged = Arranged { steps: Vec::new(), written: Vec::new(), places: Vec::new() };
        let mut turns = steps.iter().flat_map(|step| step.turns());
        for (place, w) in (0..).zip(&self.written) {
            let mut own: Vec<Step> = turns.by_ref().take(w.turns.len()).map(Step::single).collect();
            if let (true, [a, b]) = (pairs, own.as_slice())
                && let (Some(a), Some(b)) = (a.turns().next(), b.turns().next())
                && let Some(both) = Step::pair(a, b)
            {
                own = vec![both];
            }
            arranged.written.push(RepeatedTurn {
                hold: held(w),
                text: w.name.clone(),
                steps: own.len() as u32,
            });
            arranged.places.extend(own.iter().map(|_| place));
            arranged.steps.append(&mut own);
        }
        if pairs && !self.done.is_empty() {
            self.join_middle_turns(&mut arranged);
        }
        arranged
    }

    /// A smart cube tells of a middle turn as two turns of opposite faces, one right after the other.
    fn join_middle_turns(&self, arranged: &mut Arranged) {
        let mut n = 0;
        while n + 1 < arranged.steps.len() {
            let (first, second) = (arranged.places[n], arranged.places[n + 1]);
            let at = |place: u32| self.done.get(place as usize).copied().unwrap_or_default();
            let mut turns = arranged.steps[n].turns().chain(arranged.steps[n + 1].turns());
            if let (Some(a), Some(b), None) = (turns.next(), turns.next(), turns.next())
                && first != second
                && at(second) - at(first) <= TOGETHER
                && let Some(both) = Step::pair(a, b)
            {
                arranged.steps[n + 1] = both;
                arranged.steps.remove(n);
                arranged.places.remove(n);
                arranged.written[first as usize].steps = 0;
            }
            n += 1;
        }
    }

    /// Lays out the steps so that each turn is done when the person had done it, or as soon after that as it goes.
    /// What is late catches up in the next pause. Says when the last one stands still, and how late any was at most.
    fn as_done(&self, arranged: &Arranged, pace: &Pace, drives: Drives) -> (Vec<u64>, u64, u64) {
        let settle = u64::from(pace.settle_ms) * 1000;
        let beats = drives.beats(arranged, pace);
        let (mut starts, mut free, mut latest) = (Vec::new(), 0, 0);
        for turn in beats.chunk_by(|a, b| a.place == b.place) {
            let lasts = turn.iter().map(|b| b.lasts_us).sum::<u64>();
            let done = self.done.get(turn[0].place as usize).map_or(0, |t| t.as_micros() as u64);
            let first = starts.is_empty();
            free = free.max((done + settle).saturating_sub(lasts));
            for beat in turn {
                starts.push(free);
                free += beat.lasts_us;
            }
            if !first {
                latest = latest.max((free - settle).saturating_sub(done));
            }
        }
        (starts, free.saturating_sub(settle), latest)
    }

    /// The same with turns as slow as they can be without being any later.
    fn schedule_as_done(&self, arranged: &Arranged, pace: &Pace, drives: Drives) -> Schedule {
        let (_, _, latest) = self.as_done(arranged, pace, drives);
        let most = latest + HARDLY_LATER.as_micros() as u64;
        let pace = slowest(pace, |pace| self.as_done(arranged, pace, drives).2 <= most);
        let (starts, total, _) = self.as_done(arranged, &pace, drives);
        let (total, wanted) = (Duration::from_micros(total), self.done.last().copied());
        Schedule {
            pace,
            starts: starts.into_iter().map(Duration::from_micros).collect(),
            total,
            wanted,
            limited: wanted.is_some_and(|w| total > w + CLOSE),
        }
    }

    /// Says when each step begins. The steps turn at `pace`, or slower if there is time.
    pub fn schedule(&self, arranged: &Arranged, pace: &Pace, drives: Drives) -> Schedule {
        if !self.done.is_empty() && self.done.len() == arranged.written.len() {
            return self.schedule_as_done(arranged, pace, drives);
        }
        let wanted = self.total.map(|t| t.min(LONGEST));
        let pace = wanted.map_or(*pace, |wanted| gentler(arranged, pace, drives, wanted));
        let beats = drives.beats(arranged, &pace);
        let mut starts = vec![0; beats.len()];
        let settle = Duration::from_millis(pace.settle_ms.into());
        let total = wanted.unwrap_or_default().as_micros() as u64;
        let done = spread(&beats, settle.as_micros() as u64, total, &mut starts);
        Schedule {
            pace,
            starts: starts.into_iter().map(Duration::from_micros).collect(),
            total: Duration::from_micros(done.total_us),
            wanted,
            limited: wanted.is_some() && done.limited,
        }
    }
}

/// The slowest pace at which each written turn still leaves a moment before the next one.
fn gentler(arranged: &Arranged, pace: &Pace, drives: Drives, total: Duration) -> Pace {
    let (Some(first), Some(last)) = (arranged.places.first(), arranged.places.last()) else { return *pace };
    let room = total.as_micros() as f64 / f64::from(last - first + 1) * FILLED;
    let fits = |pace: &Pace| {
        let (mut longest, mut here, mut place) = (0, 0, *first);
        for beat in drives.beats(arranged, pace) {
            here = if beat.place == place { here + beat.lasts_us } else { beat.lasts_us };
            place = beat.place;
            longest = longest.max(here);
        }
        longest as f64 <= room
    };
    slowest(pace, fits)
}

/// The slowest pace that still fits, down to a quiet one.
fn slowest(pace: &Pace, fits: impl Fn(&Pace) -> bool) -> Pace {
    let fits = |by: f32| fits(&pace.slower(by));
    let slowest = GENTLE / turn_seconds(pace.speed, pace.accel, Amount::Cw);
    if slowest <= 1.0 || !fits(1.0) {
        return *pace;
    }
    if fits(slowest) {
        return pace.slower(slowest);
    }
    let (mut good, mut too_slow) = (1.0, slowest);
    for _ in 0..16 {
        let by = (good + too_slow) / 2.0;
        *(if fits(by) { &mut good } else { &mut too_slow }) = by;
    }
    pace.slower(good)
}

impl Schedule {
    /// For the Pico: when the steps from `from` on begin, if `passed` is over since the start of the first one.
    pub fn starts_ms(&self, from: usize, count: usize, passed: Duration) -> Vec<u32> {
        let left = |start: &Duration| start.saturating_sub(passed).as_millis() as u32;
        self.starts.iter().skip(from).take(count).map(left).collect()
    }

    pub fn to_api(&self) -> Timing {
        Timing {
            wanted_ms: self.wanted.map(|t| t.as_millis() as u32),
            total_ms: rounded_ms(self.total),
            starts_ms: self.starts.iter().map(|t| rounded_ms(*t)).collect(),
            limited: self.limited,
        }
    }
}

pub fn rounded_ms(time: Duration) -> u32 {
    ((time.as_micros() + 500) / 1000).min(u128::from(u32::MAX)) as u32
}

#[cfg(test)]
mod tests {
    use twist_cube::notation::written;
    use twist_types::Tips;

    use super::*;
    use crate::calibration::Slack;

    fn pace(speed: f32, accel: f32, settle_ms: u16) -> Pace {
        Pace { speed, accel, settle_ms, slack: Slack::usual(Tips::Claw) }
    }

    fn schedule(text: &str, total: f32, pace: &Pace, tips: Tips) -> (Arranged, Schedule) {
        let written = written(text).unwrap();
        let turns: Vec<_> = written.iter().flat_map(|w| w.turns.clone()).collect();
        let total = Some(Duration::from_secs_f32(total));
        let timed = Timed { total, written, ..Timed::default() };
        let arranged = timed.arrange(turns.into_iter().map(Step::single).collect(), tips);
        let schedule = timed.schedule(&arranged, pace, Drives { tips, microsteps: 8 });
        (arranged, schedule)
    }

    #[test]
    fn a_middle_turn_is_one_step_only_if_two_faces_can_turn_at_once() {
        let fast = pace(2400.0, 60_000.0, 15);
        for (tips, steps) in [(Tips::Claw, vec![0, 1, 1, 1]), (Tips::Corner, vec![0, 1, 2, 1])] {
            let (arranged, schedule) = schedule("x R M' Uw2", 30.0, &fast, tips);
            assert_eq!(arranged.written.iter().map(|w| w.steps).collect::<Vec<_>>(), steps);
            assert_eq!(arranged.steps.len() as u32, steps.iter().sum::<u32>());
            assert!(schedule.total.abs_diff(Duration::from_secs(30)) < Duration::from_millis(1));
        }
    }

    #[test]
    fn turning_the_whole_cube_takes_a_place_except_at_either_end() {
        let fast = pace(2400.0, 60_000.0, 15);
        let (_, s) = schedule("x y2 R U y R U z", 40.0, &fast, Tips::Claw);
        let gap = (s.starts[1] - s.starts[0]).as_secs_f32();
        assert!((9.8..10.0).contains(&gap), "{gap}");
        let next = (s.starts[2] - s.starts[1]).as_secs_f32();
        assert!((next - 2.0 * gap).abs() < 0.001, "{next}");
    }

    #[test]
    fn slow_runs_turn_slowly_and_quick_ones_as_fast_as_they_have_to() {
        let full = pace(4500.0, 220_000.0, 8);
        let quarter = |s: &Schedule| turn_seconds(s.pace.speed, s.pace.accel, Amount::Cw);
        let text = "R U R' U' ".repeat(5);
        assert!((quarter(&schedule(&text, 60.0, &full, Tips::Claw).1) - GENTLE).abs() < 0.001);
        let medium = quarter(&schedule(&text, 4.0, &full, Tips::Claw).1);
        assert!((0.06..0.16).contains(&medium), "{medium}");
        let (_, limited) = schedule(&text, 0.5, &full, Tips::Claw);
        assert_eq!(limited.pace, full);
        assert!(limited.limited && limited.total > Duration::from_millis(500));
        // A pace that is slow anyway stays as it is.
        let slow = pace(200.0, 800.0, 80);
        assert_eq!(schedule(&text, 60.0, &slow, Tips::Corner).1.pace, slow);
    }

    /// Turns with the moment when each was done, and when the machine has done each.
    fn as_done(text: &str, done: &[u64], pace: &Pace, tips: Tips) -> (Arranged, Schedule) {
        let written = written(text).unwrap();
        let steps = written.iter().flat_map(|w| w.turns.clone()).map(Step::single).collect();
        let done: Vec<_> = done.iter().map(|ms| Duration::from_millis(*ms)).collect();
        let timed = Timed { total: done.last().copied(), written, done, countdown: false };
        let arranged = timed.arrange(steps, tips);
        let schedule = timed.schedule(&arranged, pace, Drives { tips, microsteps: 8 });
        (arranged, schedule)
    }

    #[test]
    fn a_solve_is_repeated_with_its_own_pauses() {
        let fast = pace(2400.0, 60_000.0, 15);
        let (_, s) = as_done("R U R' U' F", &[0, 300, 700, 3000, 3400], &fast, Tips::Claw);
        assert!(!s.limited && s.total.abs_diff(Duration::from_millis(3400)) < Duration::from_millis(1));
        // The turns are as quiet as the quickest pair allows, and the pause stays a pause.
        assert!(s.pace.speed < fast.speed);
        let quarter = s.total - s.starts[4];
        let ends: Vec<u64> = s.starts.iter().map(|t| (*t + quarter).as_millis() as u64).collect();
        for (end, done) in ends[1..].iter().zip([300, 700, 3000, 3400]) {
            assert!(end.abs_diff(done) <= 5, "{ends:?}");
        }
    }

    #[test]
    fn turns_too_quick_for_the_machine_are_drawn_out_and_caught_up_with_in_the_next_pause() {
        let careful = pace(720.0, 8000.0, 60);
        // Six turns within half a second take about two, and then there is time.
        let done = [0, 100, 200, 300, 400, 500, 4000, 4500];
        let (_, s) = as_done("R U R' U' F D R U", &done, &careful, Tips::Claw);
        assert!(s.pace.speed > 0.99 * careful.speed);
        let gaps: Vec<_> = s.starts.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps[..5].iter().all(|g| *g == gaps[0]) && gaps[0] < Duration::from_millis(330));
        assert!(s.starts[6] > Duration::from_millis(3600) && !s.limited);
        // Without a pause after them, the solve takes longer and says so.
        let (_, s) = as_done("R U R' U' F D", &done[..6], &careful, Tips::Claw);
        assert!(s.limited && s.total > Duration::from_millis(1500));
    }

    #[test]
    fn a_middle_turn_from_a_smart_cube_is_one_step_if_the_tips_can_do_that() {
        let fast = pace(2400.0, 60_000.0, 15);
        let done = [0, 400, 430, 900, 1400];
        for (tips, count, steps) in
            [(Tips::Claw, 4, vec![1, 0, 1, 1, 1]), (Tips::Corner, 5, vec![1, 1, 1, 1, 1])]
        {
            // The last two came one after the other on purpose.
            let (arranged, s) = as_done("U R L' F B", &done, &fast, tips);
            assert_eq!((arranged.steps.len(), s.starts.len()), (count, count));
            assert_eq!(arranged.written.iter().map(|w| w.steps).collect::<Vec<_>>(), steps);
        }
    }

    #[test]
    fn what_is_left_of_the_schedule_counts_from_now() {
        let (_, s) = schedule("R U F D", 10.0, &pace(2400.0, 60_000.0, 15), Tips::Claw);
        let all = s.starts_ms(0, 64, Duration::ZERO);
        assert_eq!((all.len(), all[0]), (4, 0));
        let rest = s.starts_ms(1, 2, Duration::from_millis(4000));
        assert_eq!((rest.len(), rest[0]), (2, 0));
        assert_eq!(rest[1], all[2] - 4000);
    }
}
