//! The cube that the machine last knew for certain. If the power comes on with the lid closed and the same cube
//! still inside, nobody has to open anything to show it again.
//!
//! What is remembered is never trusted by itself. One look has to show the very same cube, lying the same way.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use twist_cube::{Amount, Cube, Face, Step, Turn};
use twist_vision::Recognized;

use crate::brains::Seen;
use crate::orientation::Orientation;
use crate::owner::Owner;

/// While the power goes, the lid may seem to open for a moment. Only a machine that is still on after this has
/// really been opened.
const REALLY_OPEN: Duration = Duration::from_secs(2);
/// How often to take new pictures when they aren't clear.
const LOOKS: u32 = 2;
/// How long a program that has just started waits for its cameras before it looks.
const CAMERAS_START: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownCube {
    /// Relative to the machine.
    pub cube: String,
    /// The colors on top and in front.
    pub up: Face,
    pub front: Face,
    /// All its caps look the same, so the setting has told how it lies.
    pub same_caps: bool,
    /// What was about to be turned from there. If nothing was read since, nobody knows how much of it was done.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub run: Vec<Step>,
}

/// What to look for in a picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Expected {
    /// Any of these.
    pub cubes: Vec<Cube>,
    pub way: Orientation,
    same_caps: bool,
}

/// Every state in which these steps may have been cut off, rounded to whole quarter turns. Two opposite sides don't
/// have to be equally far.
fn on_the_way(start: Cube, steps: &[Step]) -> Vec<Cube> {
    let mut all = vec![start];
    let mut now = start;
    for step in steps {
        let mut parts = vec![now];
        for turn in step.turns() {
            let quarters = turn.amount.quarters();
            let amount = if quarters < 0 { Amount::Ccw } else { Amount::Cw };
            for from in parts.clone() {
                let mut cube = from;
                for _ in 0..quarters.unsigned_abs() {
                    cube = cube.turned([Turn::new(turn.face, amount)]);
                    parts.push(cube);
                }
            }
        }
        all.extend(&parts[1..]);
        now = now.turned(step.turns());
    }
    all
}

pub(crate) struct Memory {
    /// Nothing has been opened since.
    known: Option<KnownCube>,
    /// When to delete what is stored.
    erase_at: Option<Instant>,
    /// Looks in vain.
    looks: u32,
    /// The cube that was just put in has had its look.
    pub read_once: bool,
    cameras_until: Instant,
}

impl Memory {
    pub fn new(known: Option<KnownCube>) -> Self {
        let cameras_until = Instant::now() + CAMERAS_START;
        Memory { known, erase_at: None, looks: 0, read_once: false, cameras_until }
    }

    /// Whether a cube may be recognized as soon as the cameras have started.
    pub fn may_be_recognized(&self) -> bool {
        self.known.is_some() && Instant::now() < self.cameras_until
    }

    pub fn is_empty(&self) -> bool {
        self.known.is_none()
    }
}

impl Owner {
    /// The cube that a picture with the lid closed might show, if nothing else is known.
    pub fn expected(&self) -> Option<Expected> {
        let known = self.memory.known.as_ref().filter(|_| self.loaded == Seen::Unclear)?;
        let way = Orientation::new(known.up, known.front)?;
        // The setting may have been changed since.
        let fits = !known.same_caps || way == self.tuning().usual_orientation;
        let start = known.cube.parse().ok().filter(|_| fits)?;
        Some(Expected { cubes: on_the_way(start, &known.run), way, same_caps: known.same_caps })
    }

    /// Says what a picture showed of the expected cube. `None` if it wasn't clear. True if it's worth another
    /// look.
    pub fn compared(&mut self, expected: &Expected, found: Option<Recognized>) -> bool {
        match found {
            Some(Recognized::This(which)) => {
                self.loaded = if expected.same_caps { Seen::SameCaps } else { Seen::Cube(expected.way) };
                self.show_way(Some(expected.way));
                self.set_cube(expected.cubes.get(which).copied());
                tracing::info!("The cube inside is the one from before.");
            }
            Some(Recognized::Other) => tracing::info!("The cube inside isn't the one from before."),
            None => {
                self.memory.looks += 1;
                return self.memory.looks < LOOKS;
            }
        }
        false
    }

    /// Notes a cube that was just read. Without knowing how it lies, that means nothing.
    pub fn remember(&mut self, cube: Cube) {
        self.remember_run(cube, Vec::new());
    }

    /// Notes what is about to be turned from there. This waits for nothing. If the power goes before it's stored,
    /// the first turn is hardly under way, and the cube from before still tells how it lies.
    pub fn remember_run(&mut self, cube: Cube, run: Vec<Step>) {
        let same_caps = match self.loaded {
            Seen::Cube(_) => false,
            Seen::SameCaps => true,
            Seen::Empty | Seen::Unclear => return,
        };
        // Then somebody has to look inside first, even if the power goes and comes back.
        if self.jammed {
            return;
        }
        let twist_api::Orientation { up, front } = self.way().to_api();
        let known = KnownCube { cube: cube.to_string(), up, front, same_caps, run };
        self.memory.erase_at = None;
        if self.memory.known.as_ref() != Some(&known) {
            self.memory.known = Some(known.clone());
            self.writer.write(move |store| store.save_cube(Some(&known)));
        }
    }

    /// The machine was opened, so anything may be inside now.
    pub fn forget_soon(&mut self) {
        if self.memory.known.take().is_some() {
            self.memory.erase_at = Some(Instant::now() + REALLY_OPEN);
        }
        (self.memory.looks, self.memory.read_once) = (0, false);
    }

    /// The lid is closed, and it's known how the cube lies but not what it looks like. If the power goes now,
    /// nothing could be recognized later.
    pub fn is_unread(&self) -> bool {
        let known = matches!(self.loaded, Seen::Cube(_) | Seen::SameCaps);
        known && self.memory.is_empty() && !self.memory.read_once && !self.jammed && !self.is_wanted()
    }

    pub fn forget_cube(&mut self) {
        self.memory.known = None;
        self.memory.erase_at = None;
        self.writer.write(|store| store.save_cube(None));
    }

    /// Deletes what is stored once it's time, or at once if the machine was `closed` again.
    pub fn erase_if_due(&mut self, closed: bool) {
        if self.memory.erase_at.is_some_and(|at| closed || Instant::now() >= at) {
            self.forget_cube();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_may_have_been_cut_off_after_any_quarter_turn() {
        let turn = |face, amount| Turn::new(face, amount);
        let start = Cube::solved();
        let pair = Step::pair(turn(Face::U, Amount::Half), turn(Face::D, Amount::Ccw)).unwrap();
        let all = on_the_way(start, &[Step::single(turn(Face::R, Amount::Ccw)), pair]);
        let after = |more: &[Turn]| {
            start.turned([turn(Face::R, Amount::Ccw)].into_iter().chain(more.iter().copied()))
        };
        let (u, d) = (turn(Face::U, Amount::Cw), turn(Face::D, Amount::Ccw));
        let expected =
            [start, after(&[]), after(&[u]), after(&[u, u]), after(&[d]), after(&[u, d]), after(&[u, u, d])];
        assert_eq!(all.len(), expected.len());
        assert!(expected.iter().all(|cube| all.contains(cube)));
    }

    /// Records from before there was a run in them can still be read.
    #[test]
    fn a_record_without_a_run_is_one_at_rest() {
        let text = r#"{"cube":"U","up":"U","front":"F","same_caps":false}"#;
        let known: KnownCube = serde_json::from_str(text).unwrap();
        assert!(known.run.is_empty());
        assert_eq!(serde_json::to_string(&known).unwrap(), text);
    }
}
