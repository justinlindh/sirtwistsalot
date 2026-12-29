//! What has been calibrated, and what may be calibrated next.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use twist_api::{CalibrationStatus, CalibrationStep, Problem};
use twist_types::{Face, Tips};
use twist_vision::{Calibration as Vision, Quad};

use crate::drift::{Drift, Easing};
use crate::problem::problem;
use crate::settings::profile_name;

pub const STEPS: [CalibrationStep; 6] = [
    CalibrationStep::Cutoffs,
    CalibrationStep::Directions,
    CalibrationStep::Square,
    CalibrationStep::Cameras,
    CalibrationStep::Colors,
    CalibrationStep::Speed,
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Done {
    pub at: i64,
    pub result: String,
}

/// After this many good runs in a row, a set of tips is trusted to turn without a look after each step.
pub const PROVEN: u32 = 3;

/// What makes up for the slack between a motor, its tip and its face. A turn goes past square by the
/// overshoot, which brings the face to square. Then the motor comes back by the return, which brings the
/// tip to square so that it doesn't block the next face. It always ends at its own square.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slack {
    pub overshoot_deg: f32,
    pub return_deg: f32,
}

impl Slack {
    pub const MOST: f32 = 20.0;

    /// Good enough to start with, until it has been measured.
    pub const fn usual(tips: Tips) -> Self {
        match tips {
            Tips::Claw => Slack { overshoot_deg: 3.5, return_deg: 3.5 },
            Tips::Corner => Slack { overshoot_deg: 8.0, return_deg: 13.0 },
        }
    }

    /// With 4° more play than drawn, and the return a finger's width longer. A face that needs more than this
    /// has a cracked finger or a worn cap, and no other numbers can make up for that.
    pub const fn most(tips: Tips) -> Self {
        match tips {
            Tips::Claw => Slack { overshoot_deg: 5.5, return_deg: 7.5 },
            Tips::Corner => Slack { overshoot_deg: 10.0, return_deg: 18.0 },
        }
    }

    pub fn within_reason(self, tips: Tips) -> Self {
        let most = Slack::most(tips);
        Slack {
            overshoot_deg: self.overshoot_deg.clamp(0.0, most.overshoot_deg),
            return_deg: self.return_deg.clamp(0.0, most.return_deg),
        }
    }
}

/// What belongs to one set of tips. The other set keeps its own while it isn't fitted.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TipSet {
    pub square: Option<Done>,
    /// Where each motor stands when its tip is square, clockwise in degrees, in [`Face::MOTORS`] order. Zero
    /// is the same place for both sets.
    pub square_at: Option<[f32; 6]>,
    pub speed: Option<Done>,
    /// As measured.
    pub slack: Option<Slack>,
    /// The speed profile that was last used with these tips.
    pub profile: Option<String>,
    /// Runs in a row without a problem. A new set starts from zero.
    pub good_runs: u32,
    /// Whether a ring carries the tips along with their hubs, once that has been measured.
    pub carried: Option<bool>,
    /// The highest speed of a good run so far, in degrees per second.
    pub good_speed: f32,
    pub drift: Drift,
    /// Runs left in which to look at the tips now and then, since one of them turned on its shaft.
    pub uneasy_runs: u32,
    /// An overshoot and a return that were typed into a speed profile and didn't fit.
    pub misfit: Option<Slack>,
    /// Set while the chosen speed is too much.
    pub easing: Option<Easing>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TipSets {
    pub claw: TipSet,
    pub corner: TipSet,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalibrationData {
    /// The steps that count for any tips.
    pub done: BTreeMap<CalibrationStep, Done>,
    #[serde(default)]
    pub sets: TipSets,
    /// The tips that the pictures last showed. `None` until they did for the first time.
    #[serde(default)]
    pub tips: Option<Tips>,
    /// The places that the Pico has stored as square, on the same scale as [`TipSet::square_at`].
    #[serde(default)]
    pub stored_at: [f32; 6],
    /// Other tips were put on, and they haven't been brought to square yet.
    #[serde(default)]
    pub fresh_tips: bool,
    /// Motors wired the other way round, in [`Face::MOTORS`] order.
    pub reversed: [bool; 6],
    /// Reference colors are stored by color, whichever way a cube is loaded.
    pub vision: Vision,
    pub white_balance: [f32; 2],
    pub focus: [f32; 2],
    /// By how much the exposure times are longer than set, since the light has faded or got brighter.
    #[serde(default = "as_set")]
    pub exposure: f32,
    /// The pictures have shown since the guided steps that each camera is the one it was taken for.
    #[serde(default)]
    pub cables_right: bool,
    /// Both end tips can be told apart from what is behind them, in this light and in this color.
    #[serde(default)]
    pub ends_seen: bool,
}

const fn as_set() -> f32 {
    1.0
}

impl Default for CalibrationData {
    /// Nothing done. The camera corners are only a place to start dragging from.
    fn default() -> Self {
        // The nearest corner of the cube is near the middle of each picture, and three faces meet there.
        let (left, right) = (|y| [0.13, y], |y| [0.87, y]);
        let (top, bottom) = ([0.5, 0.05], [0.5, 0.95]);
        let (seen_from_above, seen_from_below) = ([0.5, 0.45], [0.5, 0.55]);
        let faces: [Quad; 6] = [
            [seen_from_above, left(0.25), top, right(0.25)],
            [top, right(0.28), right(0.75), seen_from_below],
            [left(0.28), top, seen_from_below, left(0.75)],
            [left(0.75), seen_from_below, right(0.75), bottom],
            [seen_from_above, right(0.25), right(0.72), bottom],
            [left(0.25), seen_from_above, bottom, left(0.72)],
        ];
        CalibrationData {
            done: BTreeMap::new(),
            sets: TipSets::default(),
            tips: None,
            stored_at: [0.0; 6],
            fresh_tips: false,
            reversed: [false; 6],
            vision: Vision {
                faces,
                references: [
                    [0.80, 0.80, 0.80],
                    [0.60, 0.03, 0.03],
                    [0.02, 0.40, 0.10],
                    [0.80, 0.65, 0.02],
                    [0.80, 0.20, 0.02],
                    [0.02, 0.10, 0.50],
                ],
                brightness: vec![1.0; 54],
                hidden: expected_hidden(),
                exposure_ratio: 8.0,
                tips: Tips::Claw,
            },
            white_balance: [1.0, 1.0],
            focus: [8.0, 8.0],
            exposure: as_set(),
            cables_right: false,
            ends_seen: false,
        }
    }
}

/// The sticker of each face that its own motor hides from its camera.
fn expected_hidden() -> Vec<usize> {
    use Face::{B, D, F, L, R, U};
    [(U, [U, R, F]), (L, [D, L, F]), (B, [D, R, B]), (D, [D, L, B]), (R, [U, R, B]), (F, [U, L, F])]
        .into_iter()
        .filter_map(|(face, corner)| {
            let on = |sticker: usize| Face::ALL[sticker / 9];
            let piece = twist_cube::CORNERS.iter().find(|c| c.iter().all(|s| corner.contains(&on(*s))))?;
            piece.iter().copied().find(|s| on(*s) == face)
        })
        .collect()
}

/// Steps whose result belongs to one set of tips.
fn is_per_set(step: CalibrationStep) -> bool {
    matches!(step, CalibrationStep::Square | CalibrationStep::Speed)
}

impl CalibrationData {
    /// The tips on the motors, as far as anybody knows. Until a picture has shown them, the slow ones count,
    /// since claw speed on corner tips can break fingers or the cube.
    pub fn fitted(&self) -> Tips {
        self.tips.unwrap_or(Tips::Corner)
    }

    pub fn set(&self, tips: Tips) -> &TipSet {
        match tips {
            Tips::Claw => &self.sets.claw,
            Tips::Corner => &self.sets.corner,
        }
    }

    pub fn set_mut(&mut self, tips: Tips) -> &mut TipSet {
        match tips {
            Tips::Claw => &mut self.sets.claw,
            Tips::Corner => &mut self.sets.corner,
        }
    }

    fn slot(&mut self, step: CalibrationStep, tips: Tips) -> &mut Option<Done> {
        let set = self.set_mut(tips);
        if step == CalibrationStep::Speed { &mut set.speed } else { &mut set.square }
    }

    /// Takes over data in which these steps were stored for whichever tips were fitted, and profiles with other
    /// names.
    pub fn sort_by_set(mut self, tips: Tips) -> Self {
        for step in [CalibrationStep::Square, CalibrationStep::Speed] {
            if let Some(done) = self.done.remove(&step) {
                *self.slot(step, tips) = Some(done);
            }
        }
        for set in [&mut self.sets.claw, &mut self.sets.corner] {
            set.profile = set.profile.take().map(|name| profile_name(&name).into());
        }
        self
    }

    /// As the page shows it.
    pub fn slack_for(&self, tips: Tips) -> twist_api::Slack {
        let measured = self.set(tips).slack;
        let Slack { overshoot_deg, return_deg } = measured.unwrap_or(Slack::usual(tips));
        twist_api::Slack { overshoot_deg, return_deg, measured: measured.is_some() }
    }

    pub fn done(&self, step: CalibrationStep, tips: Tips) -> Option<&Done> {
        match step {
            CalibrationStep::Square => self.set(tips).square.as_ref(),
            CalibrationStep::Speed => self.set(tips).speed.as_ref(),
            _ => self.done.get(&step),
        }
    }

    pub fn is_done(&self, step: CalibrationStep, tips: Tips) -> bool {
        self.done(step, tips).is_some()
    }

    /// The first three steps, without which nothing turns except in the steps themselves. Once the cameras
    /// are set up, the machine finds the square of a second set by itself.
    pub fn may_run(&self, tips: Tips) -> bool {
        let square = |tips| self.is_done(CalibrationStep::Square, tips);
        let any = self.can_see() && Tips::ALL.into_iter().any(square);
        STEPS[..2].iter().all(|s| self.is_done(*s, tips)) && (square(tips) || any)
    }

    /// Whether pictures can be turned into a cube.
    pub fn can_see(&self) -> bool {
        self.done.contains_key(&CalibrationStep::Cameras) && self.done.contains_key(&CalibrationStep::Colors)
    }

    pub fn finish(&mut self, step: CalibrationStep, tips: Tips, at: i64, result: String) {
        let done = Done { at, result };
        if is_per_set(step) {
            *self.slot(step, tips) = Some(done);
        } else {
            self.done.insert(step, done);
        }
        // Later steps that measured something this one has changed.
        match step {
            CalibrationStep::Directions => {
                for set in [&mut self.sets.claw, &mut self.sets.corner] {
                    (set.square, set.speed, set.square_at) = (None, None, None);
                }
            }
            CalibrationStep::Square => {
                let set = self.set_mut(tips);
                (set.speed, set.good_runs) = (None, 0);
                set.good_speed = 0.0;
                (set.drift, set.easing, set.misfit, set.uneasy_runs) = (Drift::default(), None, None, 0);
            }
            CalibrationStep::Speed => self.set_mut(tips).easing = None,
            CalibrationStep::Cameras => drop(self.done.remove(&CalibrationStep::Colors)),
            _ => {}
        }
    }

    /// Why this step can't be started yet, going only by the other steps.
    pub fn gate(&self, step: CalibrationStep, tips: Tips) -> Option<Problem> {
        let needs: &[CalibrationStep] = match step {
            CalibrationStep::Cutoffs | CalibrationStep::Cameras => &[],
            CalibrationStep::Directions => &[CalibrationStep::Cutoffs],
            CalibrationStep::Square => &STEPS[..2],
            CalibrationStep::Colors => &[CalibrationStep::Cameras],
            CalibrationStep::Speed => &STEPS[..5],
        };
        let missing = needs.iter().find(|s| !self.is_done(**s, tips))?;
        Some(problem(
            "step_missing",
            format!("The {} step comes first.", name(*missing)),
            format!("Do the {} step, then come back.", name(*missing)),
        ))
    }

    pub fn statuses(
        &self,
        tips: Tips,
        failures: &BTreeMap<CalibrationStep, Problem>,
    ) -> Vec<CalibrationStatus> {
        STEPS
            .into_iter()
            .map(|step| {
                let done = self.done(step, tips);
                let failure = failures.get(&step).map(|p| {
                    let text =
                        format!("Not finished. {} {}", p.message, p.fix.as_deref().unwrap_or_default());
                    text.trim_end().to_string()
                });
                CalibrationStatus {
                    step,
                    done_at: done.map(|d| d.at),
                    result: failure.or_else(|| done.map(|d| d.result.clone())),
                    blocked: self.gate(step, tips),
                }
            })
            .collect()
    }
}

pub fn name(step: CalibrationStep) -> &'static str {
    match step {
        CalibrationStep::Cutoffs => "Cutoffs",
        CalibrationStep::Directions => "Directions",
        CalibrationStep::Square => "Square",
        CalibrationStep::Cameras => "Cameras",
        CalibrationStep::Colors => "Colors",
        CalibrationStep::Speed => "Speed",
    }
}

/// Whether the four corners make a face that isn't folded over, mirrored or too small to read.
pub fn quad_is_sound(quad: &Quad) -> bool {
    let inside = quad.iter().flatten().all(|v| (0.0..=1.0).contains(v));
    let corner = |i: usize| {
        let [a, b, c] = [quad[i], quad[(i + 1) % 4], quad[(i + 2) % 4]];
        (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
    };
    // Every corner bends the same way, clockwise in a picture whose second axis points down.
    inside && (0..4).all(|i| corner(i) > 0.002)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_stickers_match_the_spec() {
        let mut hidden = expected_hidden();
        hidden.sort_unstable();
        assert_eq!(hidden, [8, 11, 18, 33, 44, 51]);
    }

    #[test]
    fn the_starting_corners_are_sound() {
        assert!(CalibrationData::default().vision.faces.iter().all(quad_is_sound));
        let q = CalibrationData::default().vision.faces[0];
        assert!(!quad_is_sound(&[q[1], q[0], q[2], q[3]]));
        assert!(!quad_is_sound(&[q[3], q[2], q[1], q[0]]));
    }

    #[test]
    fn each_set_of_tips_keeps_its_own_steps() {
        let mut data = CalibrationData::default();
        for step in STEPS {
            data.finish(step, Tips::Claw, 1, "Good.".into());
        }
        assert!(data.may_run(Tips::Claw) && !data.is_done(CalibrationStep::Square, Tips::Corner));
        data.finish(CalibrationStep::Square, Tips::Corner, 2, "Good too.".into());
        assert!(data.may_run(Tips::Corner) && data.is_done(CalibrationStep::Speed, Tips::Claw));
        // Turning a motor's direction around spoils both.
        data.finish(CalibrationStep::Directions, Tips::Corner, 3, String::new());
        assert!(!data.may_run(Tips::Claw) && !data.may_run(Tips::Corner));
    }

    #[test]
    fn a_second_set_can_run_at_once_if_the_cameras_can_find_its_square() {
        let mut data = CalibrationData::default();
        STEPS[..3].iter().for_each(|step| data.finish(*step, Tips::Claw, 1, String::new()));
        assert!(!data.may_run(Tips::Corner));
        STEPS[3..5].iter().for_each(|step| data.finish(*step, Tips::Claw, 1, String::new()));
        assert!(data.may_run(Tips::Corner));
    }

    #[test]
    fn steps_stored_without_a_set_go_to_the_fitted_one() {
        let mut old = CalibrationData::default();
        old.done.insert(CalibrationStep::Square, Done { at: 5, result: String::new() });
        let mut json = serde_json::to_value(&old).unwrap();
        json.as_object_mut().unwrap().retain(|k, _| k != "sets");
        let new = serde_json::from_value::<CalibrationData>(json).unwrap().sort_by_set(Tips::Corner);
        assert!(new.sets.corner.square.is_some() && new.sets.claw.square.is_none() && new.done.is_empty());
    }
}
