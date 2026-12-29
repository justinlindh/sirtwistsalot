//! Turning cubes into turns and pictures into cubes, behind traits so that tests can use simple
//! stand-ins.

use std::path::Path;

use twist_api::{PracticeSet, SolveStage};
use twist_cube::{Cube, Face, check::Impossible, notation, notation::NotationError, patterns};
use twist_solver::{Options, Plan, SolveError, Solver, Stage};
use twist_types::Tips;
use twist_vision::{
    Cables, Calibration, Glow, Loading, LoadingWatch, Reading, ReadingFrames, Recognized, Unreadable,
};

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
    /// Whether the cube still lies as it did in the first photo that showed one.
    fn stayed(&self) -> bool;
    /// Whether layers between two positions hide how the cube lies.
    fn is_crooked(&self) -> bool;
}

/// How far each tip and each face stands from square, clockwise in degrees, in `Face::MOTORS` order.
/// `None` where it can't be measured.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Angles {
    pub tips: [Option<f32>; 6],
    pub faces: [Option<f32>; 6],
}

/// A tip never stands further from its face than this, whatever the slack. If it seems to, its angle is wrong.
const MOST_APART: f32 = 12.0;
const QUARTER: f32 = 90.0;

impl Angles {
    /// Far into a turn, a tip shows its camera another edge and can seem to stand nearly square. The lines
    /// between the pieces show how the face stands at any angle, so a tip that contradicts its face counts as
    /// not measured.
    pub fn agreeing(mut tips: [Option<f32>; 6], faces: [Option<f32>; 6]) -> Self {
        for (tip, face) in tips.iter_mut().zip(faces) {
            if let (Some(t), Some(f)) = (*tip, face) {
                let apart = t - f;
                *tip = tip.filter(|_| (apart - (apart / QUARTER).round() * QUARTER).abs() <= MOST_APART);
            }
        }
        Angles { tips, faces }
    }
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
    /// Whether this is one of these cubes, relative to the machine and lying this way. The centers are hidden, so
    /// every other sticker has to agree. `None` if the pictures aren't clear.
    fn recognize(
        &self,
        frames: &ReadingFrames,
        calibration: &Calibration,
        way: &Orientation,
        cubes: &[Cube],
        min_confidence: f32,
    ) -> Option<Recognized>;
    /// The tips alone, which is quicker.
    fn tips(&self, frames: &ReadingFrames, calibration: &Calibration) -> [Option<f32>; 6];
    /// How much light there is for the top and the lower camera.
    fn glow(&self, frames: &ReadingFrames) -> [Glow; 2];
    /// Whether the tips are too dark or too clear for their angles to be right.
    fn tips_unmeasurable(&self, frames: &ReadingFrames, calibration: &Calibration) -> bool;
    /// Which tips are on the motors, in `Face::MOTORS` order, whichever ones the calibration is for. `None`
    /// where it can't be told.
    fn kinds(&self, frames: &ReadingFrames, calibration: &Calibration) -> [Option<Tips>; 6];
    /// Whether the pictures show that the cameras' cables are swapped. `seen` is what `kinds` said about them, and
    /// `open` whether the lid may be open.
    fn cables(
        &self,
        _seen: &[Option<Tips>; 6],
        _frames: &ReadingFrames,
        _calibration: &Calibration,
        _open: bool,
    ) -> Cables {
        Cables::Unknown
    }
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

    fn stayed(&self) -> bool {
        LoadingWatch::stayed(self)
    }

    fn is_crooked(&self) -> bool {
        LoadingWatch::is_crooked(self)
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
        Angles::agreeing(
            twist_vision::tip_errors(frames, calibration),
            twist_vision::face_errors(frames, calibration),
        )
    }

    fn recognize(
        &self,
        frames: &ReadingFrames,
        calibration: &Calibration,
        way: &Orientation,
        cubes: &[Cube],
        min_confidence: f32,
    ) -> Option<Recognized> {
        let twist_api::Orientation { up, front } = way.to_api();
        twist_vision::recognize(frames, calibration, up, front, cubes, min_confidence)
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

    fn cables(
        &self,
        seen: &[Option<Tips>; 6],
        frames: &ReadingFrames,
        calibration: &Calibration,
        open: bool,
    ) -> Cables {
        twist_vision::cables(seen, frames, calibration, open)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tip_that_contradicts_its_face_is_not_measured() {
        let agree = |tip, face| {
            let one = |it| [it, None, None, None, None, None];
            Angles::agreeing(one(tip), one(face)).tips[0].is_some()
        };
        // Within the slack, also across the middle of a turn.
        assert!(agree(Some(5.0), Some(-2.0)) && agree(Some(44.0), Some(-43.0)));
        assert!(!agree(Some(1.3), Some(-41.9)) && !agree(Some(-27.6), Some(18.2)));
        // Without a face there is nothing to compare it with.
        assert!(agree(Some(20.0), None) && !agree(None, Some(0.0)));
    }
}
