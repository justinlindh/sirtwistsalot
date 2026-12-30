//! Recognizes a cube that is remembered from before, behind tips that hide its centers.

use twist_cube::{Amount, Cube, Face, Turn};

use crate::color::Look;
use crate::faces;
use crate::map::{Axes, CROOKED, Pose, behind_corners, seen_from_top, turns_with};
use crate::orientation;
use crate::reading::{overall_gain, read, through_glare};
use crate::sample::Regions;
use crate::window::Window;
use crate::{Calibration, ReadingFrames};

/// A sticker is this close to its color, and the next color at least this much further. As for the loading photos.
const FITS: f32 = 0.13;
const CLEAR_BY: f32 = 0.03;
/// With sides in the middle of a turn, so many stickers must be clear, and this share of those in view. Two such
/// sides leave 16 or more in view.
const LEAST: usize = 8;
const MOST_OF_THEM: f32 = 0.75;
/// So many of a turning side's own stickers must be clear. Otherwise a wrong angle could hide what was turned by hand.
const LEAST_ON_IT: usize = 4;
/// If none is turning, there are 42, and almost all of them must be clear.
const ALMOST_ALL: f32 = 0.85;
/// Next to a turning side a sticker may be taken for another color. If the cube lay another way, almost half of
/// them would disagree. So among this many, one may.
const ENOUGH_FOR_ONE_WRONG: usize = 12;
/// If that one is on a turning side, so many must disagree with the same cube after a half turn of that side.
const CLEARLY_WORSE: usize = 3;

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
/// other stickers. The rest must agree, but for one. That still proves how the cube lies. If an angle can't be made
/// out for certain, the most likely ones are tried.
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
    let colors = orientation::colors_by_side(up, front)?;
    let mut answer = None;
    // The cube that fits a guess, and how many stickers agree.
    let mut guessed: Option<(usize, usize)> = None;
    faces::try_poses(frames, calibration, |found| {
        let measured = found.sure.iter().all(Option::is_some);
        let square = found.sure.iter().flatten().all(|degrees| degrees.abs() <= CROOKED);
        let strict = square.then(|| at_rest(frames, calibration, up, front, cubes, min_confidence)).flatten();
        if let Some(Recognized::This(_)) = strict {
            answer = strict;
            return true;
        }
        let fit = in_a_turn(frames, calibration, colors, &found.guess, cubes);
        match (measured, fit) {
            (true, Some(Fit { cube: Some(which), .. })) => answer = Some(Recognized::This(which)),
            (true, Some(_)) => answer = Some(Recognized::Other),
            // A wrong guess can hide the cube that is there, so if nothing fits, that proves nothing.
            (false, Some(Fit { cube: Some(which), agree })) => guessed = guessed.max(Some((agree, which))),
            _ => {}
        }
        matches!(answer, Some(Recognized::This(_)))
    });
    answer.or(guessed.map(|(_, which)| Recognized::This(which)))
}

/// Every sticker in view has to agree.
fn at_rest(
    frames: &ReadingFrames,
    calibration: &Calibration,
    up: Face,
    front: Face,
    cubes: &[Cube],
    min_confidence: f32,
) -> Option<Recognized> {
    let reading = read(frames, calibration, up, front, min_confidence);
    let cube = reading.cube.as_ref().ok()?;
    let Some(which) = cubes.iter().position(|known| known == cube) else { return Some(Recognized::Other) };
    // The reading only knows cubes whose pieces fit the centers. If the cube lies another way, the nearest of
    // these may still be the one that is remembered. Then some stickers look like another color.
    let nearest = |distances: &[f32; 6]| {
        Face::ALL.into_iter().min_by(|a, b| distances[a.index()].total_cmp(&distances[b.index()]))
    };
    let mut seen = reading.stickers.iter().enumerate().filter(|(i, s)| !s.hidden && i % 9 != 4);
    seen.all(|(_, s)| s.color == nearest(&s.distances)).then_some(Recognized::This(which))
}

struct Fit {
    /// The number of the cube that fits, if one does.
    cube: Option<usize>,
    /// So many stickers agree with the nearest one.
    agree: usize,
}

/// Goes by the pieces that don't turn, as far as no turning corner is in front of them, and by the turning sides
/// themselves, which only turn in their own plane.
fn in_a_turn(
    frames: &ReadingFrames,
    calibration: &Calibration,
    colors: [Face; 6],
    pose: &Pose,
    cubes: &[Cube],
) -> Option<Fit> {
    let regions = Regions::measure_with(frames, calibration, pose, |_, _| 0.0);
    let references = calibration.references.map(Look::new);
    let turns = |face: Face| pose[face.index()].abs() > CROOKED;
    // On the edge of a side that turns, a sticker tilts away.
    let tilted = |s: usize| {
        let own = Face::ALL[s / 9];
        !turns(own) && Face::ALL.into_iter().any(|face| turns(face) && turns_with(s, face))
    };
    let in_view = |s: usize, window: &Window| {
        let face = Face::ALL[s / 9];
        let eye = regions.cameras[usize::from(seen_from_top(face))].position;
        window.iter().all(|[u, v]| !behind_corners(Axes::of(face).place(*u, *v, 0.0), eye, pose))
    };
    let counts: Vec<bool> = (0..54)
        .map(|s| regions.windows[s].as_ref().is_some_and(|w| s % 9 != 4 && !tilted(s) && in_view(s, w)))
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
    let turning = Face::ALL.into_iter().any(turns);
    let share = if turning { MOST_OF_THEM } else { ALMOST_ALL };
    if clear.len() < LEAST || (clear.len() as f32) < all as f32 * share {
        return None;
    }
    let wrong = |cube: &Cube| -> Vec<usize> {
        clear.iter().filter(|(s, color)| colors[cube.0[*s].index()] != *color).map(|(s, _)| *s).collect()
    };
    // One on a turning side may also be all that shows a half turn by hand. Then the cube with that turn fits better.
    let unturned = |cube: &Cube, side: Face| {
        !turns(side) || wrong(&cube.turned([Turn::new(side, Amount::Half)])).len() >= CLEARLY_WORSE
    };
    let may_forgive = turning && clear.len() >= ENOUGH_FOR_ONE_WRONG;
    let misfit = |cube: &Cube| {
        let wrong = wrong(cube);
        let fits = match wrong[..] {
            [] => true,
            [s] => may_forgive && unturned(cube, Face::ALL[s / 9]),
            _ => false,
        };
        (!fits, wrong.len())
    };
    let shown = |face: Face| clear.iter().filter(|(s, _)| s / 9 == face.index()).count() >= LEAST_ON_IT;
    if !Face::ALL.into_iter().filter(|face| turns(*face)).all(shown) {
        return None;
    }
    let ((differs, wrong), nearest) = (0..cubes.len()).map(|n| (misfit(&cubes[n]), n)).min()?;
    Some(Fit { cube: (!differs).then_some(nearest), agree: clear.len() - wrong })
}
