//! Recognizes a cube that is remembered from before, behind tips that hide its centers.

use twist_cube::{Cube, Face};

use crate::reading::read;
use crate::{Calibration, ReadingFrames};

/// Whether this is the cube that is remembered, lying the same way. `None` if the pictures aren't clear.
///
/// `cube` is relative to the machine, as in [`crate::Reading`]. All 42 stickers that the cameras can see
/// must agree, each by itself and all of them together:
///
/// - Two stickers of a corner show which piece it is and how it's twisted, and the cameras see at least two
///   of each corner and both of each edge. So any other piece in any place shows.
/// - No cube differs in one piece alone, so any other one has at least two stickers that disagree.
/// - The same cube lying another way has its pieces in other places. So the stickers fix the way as well.
///
/// What nobody can see from here is a cube with all its edges and corners in the same places around a core
/// that is turned, which takes slice turns by hand.
pub fn recognize(
    frames: &ReadingFrames,
    calibration: &Calibration,
    up: Face,
    front: Face,
    cube: &Cube,
    min_confidence: f32,
) -> Option<bool> {
    let reading = read(frames, calibration, up, front, min_confidence);
    if reading.cube.ok()? != *cube {
        return Some(false);
    }
    // The reading only knows cubes whose pieces fit the centers. If the cube lies another way, the nearest of
    // these may still be the one that is remembered. Then some stickers look like another color.
    let nearest = |distances: &[f32; 6]| {
        Face::ALL.into_iter().min_by(|a, b| distances[a.index()].total_cmp(&distances[b.index()]))
    };
    let seen = reading.stickers.iter().enumerate().filter(|(i, s)| !s.hidden && i % 9 != 4);
    let agree = seen.into_iter().all(|(_, s)| s.color == nearest(&s.distances));
    agree.then_some(true)
}
