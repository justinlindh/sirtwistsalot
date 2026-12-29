//! Turning cubes into turns and pictures into cubes, behind traits so that tests can use simple
//! stand-ins.

use std::path::Path;

use twist_api::{PracticeSet, SolveStage};
use twist_cube::{Cube, Face, check::Impossible, notation, notation::NotationError, patterns};
use twist_solver::{Options, Plan, SolveError, Solver, Stage};
use twist_types::Tips;
use twist_vision::{Calibration, Glow, Loading, LoadingWatch, Reading, ReadingFrames, Unreadable};

use crate::orientation::Orientation;

pub trait Planner: Send + Sync {
    fn check(&self, cube: &Cube) -> Result<(), Impossible>;
    fn random(&self) -> Cube;
    fn parse(&self, text: &str) -> Result<notation::Parsed, NotationError>;
    fn patterns(&self) -> Vec<patterns::Pattern>;
    /// A random cube with one of these cases, held with the last layer on top, and the case. `None` if there
    /// is no such case.
    fn practice(&self, set: PracticeSet, cases: &[String]) -> Option<(Option<&'static str>, Cube)> {
        twist_practice::deal(set, cases, &mut rand::rng())
    }
    /// Blocks for the time in `options`.
    fn plan(&self, start: &Cube, goal: &Cube, options: &Options) -> Result<Plan, SolveError>;
    /// Turns to a cube that is solved up to `stage` and no further, with the cross on this side. Blocks as
    /// well.
    fn plan_up_to(
        &self,
        start: &Cube,
        cross: Face,
        stage: SolveStage,
        options: &Options,
    ) -> Result<Plan, SolveError>;
}

pub fn stage_of(stage: SolveStage) -> Stage {
    match stage {
        SolveStage::Cross => Stage::Cross,
        SolveStage::OnePair => Stage::OnePair,
        SolveStage::TwoPairs => Stage::TwoPairs,
        SolveStage::ThreePairs => Stage::ThreePairs,
        SolveStage::F2l => Stage::FirstTwoLayers,
        SolveStage::Oll => Stage::Oriented,
    }
}

/// What the loading photos show, taken together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Empty,
    /// It isn't sure that the cube is still the way it was last seen.
    Unclear,
    /// A cube, this way round.
    Cube(Orientation),
    /// A cube whose caps all look the same, so they don't show which way round it is.
    SameCaps,
}

/// Watches a cube go in, from one opening of the lid until the lid is closed again.
pub trait Watch: Send {
    fn add(&mut self, frames: &ReadingFrames, calibration: &Calibration);
    fn result(&self) -> Seen;
}

/// How far each tip and each face stands from square, clockwise in degrees, in `Face::MOTORS` order.
/// `None` where it can't be measured.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Angles {
    pub tips: [Option<f32>; 6],
    pub faces: [Option<f32>; 6],
}

/// Everything here takes long enough to need its own thread.
pub trait Reader: Send + Sync {
    /// Stickers by their own color. The cube is relative to the machine.
    fn read(
        &self,
        frames: &ReadingFrames,
        calibration: &Calibration,
        way: &Orientation,
        min_confidence: f32,
    ) -> Reading;
    fn watch(&self) -> Box<dyn Watch>;
    fn angles(&self, frames: &ReadingFrames, calibration: &Calibration) -> Angles;
    /// Whether this is that cube, relative to the machine and lying this way. The centers are hidden, so every
    /// other sticker has to agree. `None` if the pictures aren't clear.
    fn recognize(
        &self,
        frames: &ReadingFrames,
        calibration: &Calibration,
        way: &Orientation,
        cube: &Cube,
        min_confidence: f32,
    ) -> Option<bool>;
    /// The tips alone, which is quicker.
    fn tips(&self, frames: &ReadingFrames, calibration: &Calibration) -> [Option<f32>; 6];
    /// How much light there is for the top and the lower camera.
    fn glow(&self, frames: &ReadingFrames) -> [Glow; 2];
    /// Whether the tips are too dark or too clear for their angles to be right.
    fn tips_unmeasurable(&self, frames: &ReadingFrames, calibration: &Calibration) -> bool;
    /// Which tips are on the motors, in `Face::MOTORS` order, whichever ones the calibration is for. `None`
    /// where it can't be told.
    fn kinds(&self, frames: &ReadingFrames, calibration: &Calibration) -> [Option<Tips>; 6];
    /// Moves the learned colors a little towards those of a cube that is known for certain, given by color.
    fn follow_colors(&self, frames: &ReadingFrames, calibration: &Calibration, known: &Cube) -> Calibration;
    /// How much of the short exposure's range the brightest sticker fills, 0 to 1.
    fn brightest(&self, frames: &ReadingFrames, calibration: &Calibration) -> f32;
    /// From pictures of a solved cube, any way round.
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

    fn plan_up_to(
        &self,
        start: &Cube,
        cross: Face,
        stage: SolveStage,
        options: &Options,
    ) -> Result<Plan, SolveError> {
        if let Some(plan) = self.0.plan_up_to(start, cross, stage_of(stage), options)? {
            return Ok(plan);
        }
        // Going back a little would leave next to nothing to solve, so it becomes another cube.
        let held = twist_practice::solved_up_to(stage, &mut rand::rng());
        self.0.plan(start, &Orientation::default().tipped_up(cross.opposite()).unload(&held), options)
    }
}

/// The color reader from `twist-vision`.
pub struct RealReader;

impl Watch for LoadingWatch {
    fn add(&mut self, frames: &ReadingFrames, calibration: &Calibration) {
        LoadingWatch::add(self, frames, calibration);
    }

    fn result(&self) -> Seen {
        match LoadingWatch::result(self) {
            Loading::Empty => Seen::Empty,
            Loading::Unclear => Seen::Unclear,
            Loading::Seen { up, front } => Orientation::new(up, front).map_or(Seen::Unclear, Seen::Cube),
            Loading::SameCaps => Seen::SameCaps,
        }
    }
}

impl Reader for RealReader {
    fn read(
        &self,
        frames: &ReadingFrames,
        calibration: &Calibration,
        way: &Orientation,
        min_confidence: f32,
    ) -> Reading {
        let twist_api::Orientation { up, front } = way.to_api();
        twist_vision::read(frames, calibration, up, front, min_confidence)
    }

    fn watch(&self) -> Box<dyn Watch> {
        Box::new(LoadingWatch::new())
    }

    fn angles(&self, frames: &ReadingFrames, calibration: &Calibration) -> Angles {
        Angles {
            tips: twist_vision::tip_errors(frames, calibration),
            faces: twist_vision::face_errors(frames, calibration),
        }
    }

    fn recognize(
        &self,
        frames: &ReadingFrames,
        calibration: &Calibration,
        way: &Orientation,
        cube: &Cube,
        min_confidence: f32,
    ) -> Option<bool> {
        let twist_api::Orientation { up, front } = way.to_api();
        twist_vision::recognize(frames, calibration, up, front, cube, min_confidence)
    }

    fn tips(&self, frames: &ReadingFrames, calibration: &Calibration) -> [Option<f32>; 6] {
        twist_vision::tip_errors(frames, calibration)
    }

    fn glow(&self, frames: &ReadingFrames) -> [Glow; 2] {
        twist_vision::glow(frames)
    }

    fn tips_unmeasurable(&self, frames: &ReadingFrames, calibration: &Calibration) -> bool {
        twist_vision::unmeasurable(frames, calibration)
    }

    fn kinds(&self, frames: &ReadingFrames, calibration: &Calibration) -> [Option<Tips>; 6] {
        twist_vision::kinds(frames, calibration)
    }

    fn follow_colors(&self, frames: &ReadingFrames, calibration: &Calibration, known: &Cube) -> Calibration {
        twist_vision::follow_colors(frames, calibration, &known.0)
    }

    fn brightest(&self, frames: &ReadingFrames, calibration: &Calibration) -> f32 {
        twist_vision::brightest(frames, calibration)
    }

    fn learn_colors(
        &self,
        frames: &ReadingFrames,
        calibration: &Calibration,
    ) -> Result<Calibration, Unreadable> {
        twist_vision::learn_colors(frames, calibration)
    }
}
