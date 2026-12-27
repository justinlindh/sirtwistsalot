//! Finds the quickest turns from one cube to another.

use std::path::Path;
use std::time::Duration;

use twist_cube::{Cube, Step};

pub struct Solver {}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Search this long for something quicker. The first solution is returned even if it takes longer.
    pub budget: Duration,
    /// Turn opposite faces together where possible.
    pub pair_opposite: bool,
    /// Degrees per second, and per second squared. Solutions are ranked by their time at this speed.
    pub speed: f32,
    pub accel: f32,
    pub settle: Duration,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// Estimated time from the first movement to standing still.
    pub time: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum SolveError {
    #[error("the starting cube is impossible: {0}")]
    Start(twist_cube::check::Impossible),
    #[error("the goal is impossible: {0}")]
    Goal(twist_cube::check::Impossible),
}

impl Solver {
    /// Reads the search tables from `dir`, and creates them there if they are missing.
    pub fn load(_dir: &Path) -> std::io::Result<Self> {
        todo!("package A")
    }

    pub fn plan(&self, _start: &Cube, _goal: &Cube, _options: &Options) -> Result<Plan, SolveError> {
        todo!("package A")
    }
}
