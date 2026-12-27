//! Turning cubes into turns and pictures into cubes, behind traits so that tests can use simple
//! stand-ins.

use std::path::Path;

use twist_cube::{Cube, check::Impossible, notation, notation::NotationError, patterns};
use twist_solver::{Options, Plan, SolveError, Solver};
use twist_vision::{Calibration, Loading, Picture, Reading, ReadingFrames, Unreadable};

pub trait Planner: Send + Sync {
    fn check(&self, cube: &Cube) -> Result<(), Impossible>;
    fn random(&self) -> Cube;
    fn parse(&self, text: &str) -> Result<notation::Parsed, NotationError>;
    fn patterns(&self) -> Vec<patterns::Pattern>;
    /// Blocks for the time in `options`.
    fn plan(&self, start: &Cube, goal: &Cube, options: &Options) -> Result<Plan, SolveError>;
}

/// Everything here takes long enough to need its own thread.
pub trait Reader: Send + Sync {
    fn read(&self, frames: &ReadingFrames, calibration: &Calibration, min_confidence: f32) -> Reading;
    fn check_loading(&self, top: &Picture, lower: &Picture, calibration: &Calibration) -> Loading;
    fn tip_errors(&self, frames: &ReadingFrames, calibration: &Calibration) -> [Option<f32>; 6];
    fn learn_colors(
        &self,
        frames: &ReadingFrames,
        calibration: &Calibration,
    ) -> Result<Calibration, Unreadable>;
}

/// The solver and notation from `twist-solver` and `twist-cube`.
pub struct RealPlanner(Solver);

impl RealPlanner {
    pub fn load(tables: &Path) -> std::io::Result<Self> {
        Solver::load(tables).map(RealPlanner)
    }
}

impl Planner for RealPlanner {
    fn check(&self, cube: &Cube) -> Result<(), Impossible> {
        cube.check()
    }

    fn random(&self) -> Cube {
        Cube::random(&mut rand::rng())
    }

    fn parse(&self, text: &str) -> Result<notation::Parsed, NotationError> {
        notation::parse(text)
    }

    fn patterns(&self) -> Vec<patterns::Pattern> {
        patterns::all()
    }

    fn plan(&self, start: &Cube, goal: &Cube, options: &Options) -> Result<Plan, SolveError> {
        self.0.plan(start, goal, options)
    }
}

/// The color reader from `twist-vision`.
pub struct RealReader;

impl Reader for RealReader {
    fn read(&self, frames: &ReadingFrames, calibration: &Calibration, min_confidence: f32) -> Reading {
        twist_vision::read(frames, calibration, min_confidence)
    }

    fn check_loading(&self, top: &Picture, lower: &Picture, calibration: &Calibration) -> Loading {
        twist_vision::check_loading(top, lower, calibration)
    }

    fn tip_errors(&self, frames: &ReadingFrames, calibration: &Calibration) -> [Option<f32>; 6] {
        twist_vision::tip_errors(frames, calibration)
    }

    fn learn_colors(
        &self,
        frames: &ReadingFrames,
        calibration: &Calibration,
    ) -> Result<Calibration, Unreadable> {
        twist_vision::learn_colors(frames, calibration)
    }
}
