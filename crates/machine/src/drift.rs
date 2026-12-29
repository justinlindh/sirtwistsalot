//! What many runs show together: tips that creep around their shafts, slack that grows, and a speed that is
//! too much. Every correction is small and bounded, so that no odd picture can do harm.

use serde::{Deserialize, Serialize};
use twist_types::Tips;

use crate::calibration::Slack;

/// Nothing is corrected before this many runs have shown it.
const RUNS: u32 = 3;
/// A mean of fewer angles than this says nothing yet.
const FEW: u32 = 4;
/// Later angles count at least this much, so that a mean follows what changes.
const NEWEST: f32 = 0.2;
/// A larger angle counts as this one, so that a single odd picture stays below every limit here.
const MOST_SEEN: f32 = 1.5;

/// Two microsteps in the usual setting. Smaller errors are noise.
const CREEP: f32 = 0.45;
/// The most that a tip's square is moved at once.
const CREEP_STEP: f32 = 0.9;
/// Angles of faces are measured to about a degree, and they may be off by three.
const LATE: f32 = 0.7;
const LATE_STEP: f32 = 0.5;
const PAST: f32 = 0.4;
const PAST_STEP: f32 = 0.5;

/// A motor that lost its place stands a multiple of this off, since that is how far apart its square positions
/// are.
const SLIP: f32 = 3.6;
/// This close to such a place, it did. Anywhere between two of them, the tip has turned on its shaft.
const AT_A_PLACE: f32 = 0.9;

/// How much slower to turn after a miss. The Speed step leaves the same margin.
const SLOWER: f32 = 0.7;
/// How much faster to try again, and after how many good runs.
const FASTER: f32 = 1.125;
const PATIENCE: u32 = 10;
const MOST_PATIENCE: u32 = 320;
/// A motor that misses at this speed has another problem.
const SLOW_ENOUGH: f32 = 180.0;

/// A mean that forgets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Mean {
    value: f32,
    count: u32,
}

impl Mean {
    fn add(&mut self, value: f32) {
        let value = value.clamp(-MOST_SEEN, MOST_SEEN);
        self.count = self.count.saturating_add(1);
        self.value += (value - self.value) * (1.0 / self.count as f32).max(NEWEST);
    }

    /// `None` if it's too small to mean anything.
    fn beyond(&self, least: f32) -> Option<f32> {
        (self.count >= FEW && self.value.abs() >= least).then_some(self.value)
    }
}

/// Small errors after turns, gathered over runs. In degrees.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Drift {
    /// How far each tip stood clockwise from square after turns clockwise and counterclockwise, in
    /// `Face::MOTORS` order.
    tips: [[Mean; 2]; 6],
    /// Runs since each tip's square was last corrected.
    tip_runs: [u32; 6],
    /// How far faces ended short of square, in the direction of their turn.
    late: Mean,
    /// How far tips ended past square, in the direction of their turn.
    past: Mean,
    /// Runs since the slack was last corrected.
    runs: u32,
}

impl Drift {
    /// Notes how a tip stood after its motor turned. Clockwise is positive.
    pub fn note_tip(&mut self, motor: usize, clockwise: bool, tip: f32) {
        self.tips[motor][usize::from(!clockwise)].add(tip);
        self.past.add(if clockwise { tip } else { -tip });
    }

    /// Notes how a face stood after it turned, with no other turn since that could have pushed it.
    pub fn note_face(&mut self, clockwise: bool, face: f32) {
        self.late.add(if clockwise { -face } else { face });
    }

    pub fn end_run(&mut self) {
        for runs in self.tip_runs.iter_mut().chain([&mut self.runs]) {
            *runs = runs.saturating_add(1);
        }
    }

    /// How far to move the square of a tip back, if it has crept. An error that changes sides with the
    /// direction of the turn has another reason.
    pub fn take_creep(&mut self, motor: usize) -> Option<f32> {
        let [cw, ccw] = self.tips[motor];
        let both = (cw.value + ccw.value) / 2.0;
        let sure =
            self.tip_runs[motor] >= RUNS && cw.count.min(ccw.count) >= 2 && cw.count + ccw.count >= FEW;
        if !sure || both.abs() < CREEP {
            return None;
        }
        self.restart(motor);
        Some(both.clamp(-CREEP_STEP, CREEP_STEP))
    }

    /// Forgets how this tip stood, since its square is known anew.
    pub fn restart(&mut self, motor: usize) {
        (self.tips[motor], self.tip_runs[motor]) = Default::default();
    }

    /// Slack that fits the faces and tips a little better, if they were off in the same way for several runs.
    ///
    /// `carried` says whether a ring carries the tips along with their hubs. Then a longer return leaves a tip
    /// further forward, and otherwise further back. As long as nobody knows, only the overshoot changes.
    pub fn take_slack(&mut self, now: Slack, carried: Option<bool>, tips: Tips) -> Option<Slack> {
        if self.runs < RUNS {
            return None;
        }
        let late = self.late.beyond(LATE).map_or(0.0, |v| v.clamp(-LATE_STEP, LATE_STEP));
        let past = self.past.beyond(PAST).map_or(0.0, |v| v.clamp(-PAST_STEP, PAST_STEP));
        let back = match carried {
            Some(true) => -past,
            Some(false) => past + late,
            None => 0.0,
        };
        let new = Slack { overshoot_deg: now.overshoot_deg + late, return_deg: now.return_deg + back }
            .within_reason(tips);
        if new == now {
            return None;
        }
        (self.late, self.past, self.runs) = (Mean::default(), Mean::default(), 0);
        Some(new)
    }
}

/// How far a motor stood off, in parts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Off {
    /// The motor lost its place.
    pub slipped: bool,
    /// The tip has turned on the shaft by this much.
    pub crept: f32,
}

impl Off {
    pub fn new(degrees: f32) -> Self {
        let slips = (degrees / SLIP).round();
        let rest = degrees - slips * SLIP;
        if slips != 0.0 && rest.abs() <= AT_A_PLACE {
            Off { slipped: true, crept: rest }
        } else {
            Off { slipped: false, crept: degrees }
        }
    }
}

/// A speed that was too much for these tips and this cube.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Easing {
    /// The most to turn at now, in degrees per second.
    pub limit: f32,
    /// The last limit that did well for long enough.
    safe: f32,
    good: u32,
    /// Good runs until a higher limit is tried. It doubles every time that goes wrong.
    patience: u32,
}

impl Easing {
    /// After a miss at this speed.
    pub fn after_miss(old: Option<Easing>, speed: f32) -> Option<Easing> {
        match old {
            Some(e) if e.safe < e.limit && e.safe < speed => {
                let patience = (e.patience * 2).min(MOST_PATIENCE);
                Some(Easing { limit: e.safe, good: 0, patience, ..e })
            }
            _ if speed <= SLOW_ENOUGH => old,
            _ => {
                let limit = (speed * SLOWER).max(SLOW_ENOUGH);
                Some(Easing { limit, safe: limit, good: 0, patience: old.map_or(PATIENCE, |e| e.patience) })
            }
        }
    }

    /// After a good run at the limit, or at the full speed of the profile if that is lower. `None` once the
    /// full speed has done well for long enough.
    pub fn after_good_run(mut self, full: f32) -> Option<Easing> {
        self.good += 1;
        if self.good < self.patience {
            return Some(self);
        }
        if self.limit >= full {
            return None;
        }
        Some(Easing { limit: self.limit * FASTER, safe: self.limit, good: 0, ..self })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLACK: Slack = Slack { overshoot_deg: 7.5, return_deg: 13.0 };

    #[test]
    fn creep_is_corrected_after_several_runs_and_never_by_much() {
        let mut d = Drift::default();
        for _ in 0..2 {
            d.note_tip(3, true, 5.0);
            d.note_tip(3, false, 5.0);
            d.end_run();
        }
        assert_eq!(d.take_creep(3), None, "too early");
        d.note_tip(3, true, 5.0);
        d.end_run();
        assert_eq!(d.take_creep(3), Some(0.9));
        assert_eq!(d.take_creep(3), None, "it starts over");
        assert_eq!(d.take_creep(0), None);
    }

    #[test]
    fn what_changes_sides_with_the_turn_is_no_creep() {
        let mut d = Drift::default();
        for _ in 0..10 {
            d.note_tip(1, true, 1.0);
            d.note_tip(1, false, -1.0);
            d.end_run();
        }
        assert_eq!(d.take_creep(1), None);
        let new = d.clone().take_slack(SLACK, Some(true), Tips::Corner).unwrap();
        assert_eq!((new.overshoot_deg, new.return_deg), (7.5, 12.5));
        let new = d.clone().take_slack(SLACK, Some(false), Tips::Corner).unwrap();
        assert_eq!((new.overshoot_deg, new.return_deg), (7.5, 13.5));
        assert_eq!(d.take_slack(SLACK, None, Tips::Corner), None);
    }

    #[test]
    fn one_odd_picture_changes_nothing() {
        let mut d = Drift::default();
        for n in 0..12 {
            let odd = if n == 5 { 4.0 } else { 0.1 };
            d.note_tip(2, n % 2 == 0, odd);
            d.note_face(n % 2 == 0, odd);
            d.end_run();
            assert_eq!(d.clone().take_slack(SLACK, Some(true), Tips::Corner), None, "after {n}");
        }
        assert_eq!(d.take_creep(2), None);
    }

    #[test]
    fn faces_that_end_short_get_more_overshoot_up_to_what_the_parts_allow() {
        let mut now = SLACK;
        for _ in 0..100 {
            let mut d = Drift::default();
            for n in 0..4 {
                d.note_face(n % 2 == 0, if n % 2 == 0 { -2.0 } else { 2.0 });
                d.end_run();
            }
            now = d.take_slack(now, None, Tips::Corner).unwrap_or(now);
        }
        assert_eq!(now.overshoot_deg, Slack::most(Tips::Corner).overshoot_deg);
    }

    #[test]
    fn a_motor_that_slipped_is_told_from_a_tip_that_crept() {
        for crept in [1.2, -2.4, 5.4] {
            assert_eq!(Off::new(crept), Off { slipped: false, crept });
        }
        for (degrees, crept) in [(3.6, 0.0), (-14.0, 0.4), (4.1, 0.5)] {
            let off = Off::new(degrees);
            assert!(off.slipped && (off.crept - crept).abs() < 0.001, "{off:?}");
        }
    }

    #[test]
    fn a_missed_speed_is_left_and_tried_again_ever_more_rarely() {
        // The motors are good up to 1500, and the profile asks for 2400.
        let mut easing = None;
        let (mut missed, mut speeds) = (Vec::new(), Vec::new());
        for n in 0..1000 {
            let speed = easing.map_or(2400.0, |e: Easing| e.limit.min(2400.0));
            speeds.push(speed);
            if speed > 1500.0 {
                missed.push(n);
                easing = Easing::after_miss(easing, speed);
            } else {
                easing = easing.and_then(|e| e.after_good_run(2400.0));
            }
        }
        assert!(missed.len() < 10, "{missed:?}");
        assert!(speeds[900] > 1200.0);

        // With another cube they are good at any speed.
        for _ in 0..2000 {
            easing = easing.and_then(|e| e.after_good_run(2400.0));
        }
        assert_eq!(easing, None);
    }

    #[test]
    fn a_miss_at_a_low_speed_has_another_reason() {
        assert_eq!(Easing::after_miss(None, 180.0), None);
        assert_eq!(Easing::after_miss(None, 200.0).unwrap().limit, 180.0);
    }
}
