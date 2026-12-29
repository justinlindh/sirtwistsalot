//! Recognizes a cube that is remembered from before, behind tips that hide its centers.

use twist_cube::{Cube, Face};

use crate::color::Look;
use crate::faces;
use crate::map::{Axes, FAR_OFF, Pose, behind_corners, seen_from_top, turns_with};
use crate::orientation;
use crate::reading::{overall_gain, read, through_glare};
use crate::sample::Regions;
use crate::window::Window;
use crate::{Calibration, ReadingFrames};

/// A sticker is this close to its color, and the next color at least this much further. As for the loading photos.
const FITS: f32 = 0.13;
const CLEAR_BY: f32 = 0.03;
/// With sides in the middle of a turn, so many stickers must be clear, and this share of those in view. Two such
/// sides leave 16 or more in view, and about 9 if one side can't be measured.
const LEAST: usize = 8;
const MOST_OF_THEM: f32 = 0.75;
/// A side this far off can keep the cube from being read the usual way.
const CROOKED: f32 = 5.0;
/// Next to a turning side a sticker may be taken for another color. If the cube lay another way, almost half of
/// them would disagree. So among this many, one may.
const ENOUGH_FOR_ONE_WRONG: usize = 12;

/// What the pictures show of cubes that may be inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recognized {
    /// None of them, or another way round.
    Other,
    /// The one with this number.
    This(usize),
}

/// Whether one of these cubes is inside, lying the same way. `None` if the pictures aren't clear.
///
/// The cubes are relative to the machine, as in [`crate::Reading`]. All 42 stickers that the cameras can see
/// must agree, each by itself and all of them together:
///
/// - Two stickers of a corner show which piece it is and how it's twisted, and the cameras see at least two
///   of each corner and both of each edge. So any other piece in any place shows.
/// - No cube differs in one piece alone, so any other one has at least two stickers that disagree.
/// - The same cube lying another way has its pieces in other places. So the stickers fix the way as well.
///
/// The power may have gone in the middle of a turn. Then a side or two opposite ones stand between positions, and
/// belong to the cube with which they line up after an eighth of a turn at most. Their corners hide some of the
/// other stickers. The rest must agree, but for one. That still proves how the cube lies.
///
/// What nobody can see from here is a cube with all its edges and corners in the same places around a core
/// that is turned, which takes slice turns by hand.
pub fn recognize(
    frames: &ReadingFrames,
    calibration: &Calibration,
    up: Face,
    front: Face,
    cubes: &[Cube],
    min_confidence: f32,
) -> Option<Recognized> {
    let pose = faces::pose(frames, calibration);
    let furthest = pose.iter().flatten().fold(0.0f32, |far, degrees| far.max(degrees.abs()));
    let reading = (furthest <= FAR_OFF).then(|| read(frames, calibration, up, front, min_confidence));
    let Some(cube) = reading.as_ref().and_then(|reading| reading.cube.as_ref().ok()) else {
        let colors = orientation::colors_by_side(up, front).filter(|_| furthest > CROOKED)?;
        let found = in_a_turn(frames, calibration, colors, &pose, cubes);
        // Whatever stands in front of the others may be a side that couldn't be measured, so that proves nothing.
        return found.filter(|found| *found != Recognized::Other || pose.iter().all(Option::is_some));
    };
    let Some(which) = cubes.iter().position(|known| known == cube) else { return Some(Recognized::Other) };
    // The reading only knows cubes whose pieces fit the centers. If the cube lies another way, the nearest of
    // these may still be the one that is remembered. Then some stickers look like another color.
    let nearest = |distances: &[f32; 6]| {
        Face::ALL.into_iter().min_by(|a, b| distances[a.index()].total_cmp(&distances[b.index()]))
    };
    let seen = reading
        .iter()
        .flat_map(|reading| &reading.stickers)
        .enumerate()
        .filter(|(i, s)| !s.hidden && i % 9 != 4);
    let agree = seen.into_iter().all(|(_, s)| s.color == nearest(&s.distances));
    agree.then_some(Recognized::This(which))
}

/// Goes by the pieces that don't turn, as far as no turning corner is in front of them, and by the turning sides
/// themselves, which only turn in their own plane. A side that couldn't be measured is left out.
fn in_a_turn(
    frames: &ReadingFrames,
    calibration: &Calibration,
    colors: [Face; 6],
    measured: &[Option<f32>; 6],
    cubes: &[Cube],
) -> Option<Recognized> {
    let pose: &Pose = &measured.map(Option::unwrap_or_default);
    let regions = Regions::measure_with(frames, calibration, pose, |_, _| 0.0);
    let references = calibration.references.map(Look::new);
    let turns = |face: Face| pose[face.index()].abs() > CROOKED;
    // On the edge of a side that turns, a sticker tilts away.
    let tilted = |s: usize| {
        let own = Face::ALL[s / 9];
        !turns(own) && Face::ALL.into_iter().any(|face| turns(face) && turns_with(s, face))
    };
    let unknown = |s: usize| Face::ALL.into_iter().any(|f| measured[f.index()].is_none() && turns_with(s, f));
    let in_view = |s: usize, window: &Window| {
        let face = Face::ALL[s / 9];
        let eye = regions.cameras[usize::from(seen_from_top(face))].position;
        window.iter().all(|[u, v]| !behind_corners(Axes::of(face).place(*u, *v, 0.0), eye, pose))
    };
    let counts: Vec<bool> = (0..54)
        .map(|s| {
            regions.windows[s]
                .as_ref()
                .is_some_and(|w| s % 9 != 4 && !tilted(s) && !unknown(s) && in_view(s, w))
        })
        .collect();
    let light = |s: usize| calibration.brightness.get(s).copied().unwrap_or(1.0).max(0.01);
    let corrected: Vec<[f32; 3]> =
        regions.stickers.iter().enumerate().map(|(s, r)| r.rgb.map(|c| c / light(s))).collect();
    let gain = overall_gain(&corrected, &references, |s| counts[s]);
    let name = |s: usize| {
        let glare = regions.stickers[s].glare / (light(s) * gain);
        let distances = through_glare(corrected[s].map(|c| c / gain), glare, &references);
        let mut order = Face::ALL;
        order.sort_by(|a, b| distances[a.index()].total_cmp(&distances[b.index()]));
        let [near, next] = [order[0], order[1]].map(|f| distances[f.index()]);
        (near < FITS && next > near + CLEAR_BY).then_some((s, order[0]))
    };
    let all = counts.iter().filter(|c| **c).count();
    let clear: Vec<(usize, Face)> = (0..54).filter(|s| counts[*s]).filter_map(name).collect();
    if clear.len() < LEAST || (clear.len() as f32) < all as f32 * MOST_OF_THEM {
        return None;
    }
    let wrong = |cube: &Cube| clear.iter().filter(|(s, color)| colors[cube.0[*s].index()] != *color).count();
    let best = (0..cubes.len()).map(|n| (wrong(&cubes[n]), n)).min()?;
    Some(if best.0 <= usize::from(clear.len() >= ENOUGH_FOR_ONE_WRONG) {
        Recognized::This(best.1)
    } else {
        Recognized::Other
    })
}
