//! Turns pictures into stickers.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use twist_cube::{Cube, Face, check::Impossible};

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
    /// Linear RGB of each color under even light, in the same order.
    pub references: [[f32; 3]; 6],
    /// How bright each sticker's place is, 1 on average.
    pub brightness: Vec<f32>,
    /// Stickers behind the tips.
    pub hidden: Vec<usize>,
    /// How much longer the long exposure is.
    pub exposure_ratio: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Sticker {
    pub color: Option<Face>,
    /// Corrected linear RGB, 0 to 1.
    pub rgb: [f32; 3],
    /// Distance to each reference color, U R F D L B.
    pub distances: [f32; 6],
    pub confidence: f32,
    pub hidden: bool,
    pub outline: Quad,
}

#[derive(Clone, Debug)]
pub struct Reading {
    /// All 54, in cube order.
    pub stickers: Vec<Sticker>,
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
    /// The side caps can't all be seen.
    Unclear,
    Right,
    /// This cap is on the wrong side.
    Wrong {
        at: Face,
        found: Face,
    },
}

pub fn read(_frames: &ReadingFrames, _calibration: &Calibration, _min_confidence: f32) -> Reading {
    todo!("package C")
}

/// Checks the four side caps while the lid is open.
pub fn check_loading(_top: &Picture, _lower: &Picture, _calibration: &Calibration) -> Loading {
    todo!("package C")
}

/// How far each tip stands from square, clockwise in degrees, in `Face::MOTORS` order.
/// `None` where it can't be seen.
pub fn tip_errors(_frames: &ReadingFrames, _calibration: &Calibration) -> [Option<f32>; 6] {
    todo!("package C")
}

/// Learns the colors and the light from pictures of a solved cube.
pub fn learn_colors(_frames: &ReadingFrames, _calibration: &Calibration) -> Result<Calibration, Unreadable> {
    todo!("package C")
}
