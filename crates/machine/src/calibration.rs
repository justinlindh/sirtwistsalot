//! What has been calibrated, and what may be calibrated next.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use twist_api::{CalibrationStatus, CalibrationStep, Problem};
use twist_types::Face;
use twist_vision::{Calibration as Vision, Quad};

use crate::orientation::Orientation;
use crate::problem::problem;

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalibrationData {
    pub done: BTreeMap<CalibrationStep, Done>,
    /// Motors wired the other way round, in [`Face::MOTORS`] order.
    pub reversed: [bool; 6],
    /// Reference colors and hidden stickers are stored for a cube loaded white up, green front.
    pub vision: Vision,
    pub white_balance: [f32; 2],
    pub focus: [f32; 2],
    /// When the red button was last seen to cut the power.
    pub stop_tested_at: Option<i64>,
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
            },
            white_balance: [1.0, 1.0],
            focus: [8.0, 8.0],
            stop_tested_at: None,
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

impl CalibrationData {
    pub fn is_done(&self, step: CalibrationStep) -> bool {
        self.done.contains_key(&step)
    }

    /// The first three steps, without which only slow single turns are allowed.
    pub fn may_run(&self) -> bool {
        STEPS[..3].iter().all(|s| self.is_done(*s))
    }

    /// Whether pictures can be turned into a cube.
    pub fn can_see(&self) -> bool {
        self.is_done(CalibrationStep::Cameras) && self.is_done(CalibrationStep::Colors)
    }

    pub fn finish(&mut self, step: CalibrationStep, at: i64, result: String) {
        self.done.insert(step, Done { at, result });
        // Later steps that measured something this one has changed.
        let stale: &[CalibrationStep] = match step {
            CalibrationStep::Directions => &[CalibrationStep::Square, CalibrationStep::Speed],
            CalibrationStep::Square => &[CalibrationStep::Speed],
            CalibrationStep::Cameras => &[CalibrationStep::Colors],
            _ => &[],
        };
        for s in stale {
            self.done.remove(s);
        }
    }

    pub fn tips_changed(&mut self) {
        self.done.remove(&CalibrationStep::Square);
        self.done.remove(&CalibrationStep::Speed);
    }

    /// Why this step can't be started yet, going only by the other steps.
    pub fn gate(&self, step: CalibrationStep) -> Option<Problem> {
        let needs: &[CalibrationStep] = match step {
            CalibrationStep::Cutoffs | CalibrationStep::Cameras => &[],
            CalibrationStep::Directions => &[CalibrationStep::Cutoffs],
            CalibrationStep::Square => &STEPS[..2],
            CalibrationStep::Colors => &[CalibrationStep::Cameras],
            CalibrationStep::Speed => &STEPS[..5],
        };
        let missing = needs.iter().find(|s| !self.is_done(**s))?;
        Some(problem(
            "step_missing",
            format!("The {} step comes first.", name(*missing)),
            format!("Do the {} step, then come back.", name(*missing)),
        ))
    }

    pub fn statuses(&self, failures: &BTreeMap<CalibrationStep, Problem>) -> Vec<CalibrationStatus> {
        STEPS
            .into_iter()
            .map(|step| {
                let done = self.done.get(&step);
                let failure = failures.get(&step).map(|p| {
                    format!("Not finished. {} {}", p.message, p.fix.as_deref().unwrap_or_default())
                        .trim_end()
                        .into()
                });
                CalibrationStatus {
                    step,
                    done_at: done.map(|d| d.at),
                    result: failure.or_else(|| done.map(|d| d.result.clone())),
                    blocked: self.gate(step),
                }
            })
            .collect()
    }

    /// The calibration as the reader needs it, for a cube loaded this way.
    pub fn vision_for(&self, orientation: &Orientation, exposure_ratio: f32) -> Vision {
        let references = Face::ALL.map(|side| self.vision.references[orientation.color_at(side).index()]);
        Vision { references, exposure_ratio, ..self.vision.clone() }
    }

    /// Stores what was learned from a cube loaded this way.
    pub fn learn(&mut self, learned: Vision, orientation: &Orientation) {
        let references = Face::ALL.map(|color| learned.references[orientation.side_of(color).index()]);
        self.vision = Vision { references, ..learned };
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
    fn references_follow_the_loading() {
        let mut data = CalibrationData::default();
        let upside_down = Orientation::new(Face::D, Face::F).unwrap();
        let seen = data.vision_for(&upside_down, 8.0);
        assert_eq!(seen.references[Face::U.index()], data.vision.references[Face::D.index()]);
        let before = data.vision.clone();
        data.learn(seen, &upside_down);
        assert_eq!(data.vision, before);
    }
}
