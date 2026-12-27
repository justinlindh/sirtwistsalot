//! Reads turns as people write them.

use crate::{Face, Turn};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    /// Face turns only. Wide turns, slices and rotations have been converted.
    pub turns: Vec<Turn>,
    /// Which colors end up on top and in front, if the text rotated the whole cube.
    pub hold: Option<Hold>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hold {
    pub up: Face,
    pub front: Face,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct NotationError {
    /// Characters from the start of the text.
    pub at: usize,
    pub message: String,
}

pub fn parse(_text: &str) -> Result<Parsed, NotationError> {
    todo!("package A")
}
