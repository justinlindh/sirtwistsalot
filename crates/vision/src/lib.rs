//! Turns pictures into stickers.
//!
//! Two things are named by the letters U R F D L B here:
//!
//! - **Colors**, by the face they usually have: white is U, red R, green F, yellow D, orange L and blue B.
//!   [`Sticker::color`], [`Sticker::distances`], [`Calibration::references`] and [`Loading::Seen`] do this.
//! - **Places on the machine**, whatever color is there. [`Reading::cube`] is a cube of these: each sticker
//!   is named by the machine's face whose center has the same color. So a cube is solved when each face is
//!   one color, however it was put in, and turns found for it fit the motors.

mod assign;
mod cables;
mod color;
pub mod design;
mod faces;
mod glow;
mod kind;
mod known;
mod learn;
mod loading;
mod map;
pub mod orientation;
mod reading;
mod sample;
mod tips;
mod window;

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use twist_cube::{Cube, Face, check::Impossible};
use twist_types::Tips;

pub use cables::{Cables, cables, partner};
pub use glow::{Glow, Scene, glow};
pub use kind::{kinds, unmeasurable};
pub use known::{Recognized, recognize};
pub use loading::LoadingWatch;

/// 8-bit sRGB, row by row, with no padding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Arc<[u8]>,
}

/// Both exposures from one camera.
#[derive(Clone, Debug)]
pub struct Shots {
    pub short: Picture,
    pub long: Picture,
}

/// The top camera sees U, L and B. The lower one sees D, R and F.
#[derive(Clone, Debug)]
pub struct ReadingFrames {
    pub top: Shots,
    pub lower: Shots,
}

/// Four corners in a picture, 0 to 1 across and down, in the order of stickers 0, 2, 8 and 6.
pub type Quad = [[f32; 2]; 4];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Calibration {
    /// Where each face is in its camera's picture, in the order U R F D L B.
    pub faces: [Quad; 6],
    /// Linear RGB of each color under even light. In the order of the colors, however a cube lies.
    pub references: [[f32; 3]; 6],
    /// How bright each sticker's place is, 1 on average.
    pub brightness: Vec<f32>,
    /// Stickers behind the tips. Ones that the geometry shows to be covered count as hidden as well.
    pub hidden: Vec<usize>,
    /// How much longer the long exposure is.
    pub exposure_ratio: f32,
    /// The tips on the motors. They decide what is hidden, and what color isn't a sticker's.
    #[serde(default)]
    pub tips: Tips,
}

#[derive(Clone, Copy, Debug)]
pub struct Sticker {
    /// The color itself, and not a place on the machine.
    pub color: Option<Face>,
    /// Corrected linear RGB, 0 to 1.
    pub rgb: [f32; 3],
    /// Distance to each reference color, U R F D L B.
    pub distances: [f32; 6],
    pub confidence: f32,
    pub hidden: bool,
    /// The part of the sticker that was measured, which is less than all of it beside a tip. For hidden
    /// stickers and centers it is the whole sticker.
    pub outline: Quad,
}

#[derive(Clone, Debug)]
pub struct Reading {
    /// All 54, in cube order.
    pub stickers: Vec<Sticker>,
    /// Relative to the machine, unlike the colors of `stickers`.
    pub cube: Result<Cube, Unreadable>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unreadable {
    #[error("the pictures are too dark")]
    TooDark,
    #[error("some stickers aren't clear enough")]
    Unsure,
    #[error("the stickers don't make a possible cube: {0}")]
    Impossible(Impossible),
}

/// What the loading photos show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loading {
    Empty,
    /// The side caps can't all be seen, or don't fit together.
    Unclear,
    /// The colors on top and in front.
    Seen {
        up: Face,
        front: Face,
    },
    /// All four side caps look the same, so they can't show which way round the cube is.
    SameCaps,
}

/// Reads a cube that lies with these colors up and in front.
///
/// The centers aren't measured, since the tips cover them. [`LoadingWatch`] finds out how the cube lies.
/// `cube` is an error if any sticker's confidence is below `min_confidence`.
pub fn read(
    frames: &ReadingFrames,
    calibration: &Calibration,
    up: Face,
    front: Face,
    min_confidence: f32,
) -> Reading {
    reading::read(frames, calibration, up, front, min_confidence)
}

/// Judges how the cube lies from a single photo. [`LoadingWatch`] combines several.
///
/// Works with ordinary caps, with robot caps in the color of their side, and with robot caps of one color
/// that have a colored dot of at least 10 mm. Caps behind a tip that holds the cube can't be seen.
pub fn check_loading(frames: &ReadingFrames, calibration: &Calibration) -> Loading {
    let mut watch = LoadingWatch::new();
    watch.add(frames, calibration);
    watch.result()
}

/// How far each tip stands from square, clockwise in degrees, in `Face::MOTORS` order.
/// `None` where it can't be seen.
pub fn tip_errors(frames: &ReadingFrames, calibration: &Calibration) -> [Option<f32>; 6] {
    tips::tip_errors(frames, calibration)
}

/// How far each face of the cube stands from square, clockwise in degrees, in `Face::MOTORS` order.
/// `None` where it can't be seen.
///
/// Faces may be loose by up to 10 degrees. One of them may also stand anywhere between two positions, as
/// after a stop in the middle of a turn. Close to 45 degrees it can't be told which way it was turning.
///
/// A tip can stand at another angle than the face it turns. [`tip_errors`] measures the tips.
pub fn face_errors(frames: &ReadingFrames, calibration: &Calibration) -> [Option<f32>; 6] {
    let pose = faces::pose(frames, calibration);
    Face::MOTORS.map(|face| pose[face.index()])
}

/// Lets the learned colors follow the cube and the light a little, from pictures of a cube whose stickers are
/// known for certain. `known` are the colors in cube order.
pub fn follow_colors(frames: &ReadingFrames, calibration: &Calibration, known: &[Face; 54]) -> Calibration {
    learn::follow_colors(frames, calibration, known)
}

/// How much of the short exposure's range the brightest sticker fills, 0 to 1. At 1 it's cut off, and its color
/// can't be read.
pub fn brightest(frames: &ReadingFrames, calibration: &Calibration) -> f32 {
    learn::brightest(frames, calibration)
}

/// Learns the colors and the light from pictures of a solved cube, whichever way it lies.
pub fn learn_colors(frames: &ReadingFrames, calibration: &Calibration) -> Result<Calibration, Unreadable> {
    learn::learn_colors(frames, calibration)
}
