//! Reads the whole cube.

use twist_cube::Face;
use twist_cube::check::Impossible;

use crate::assign::{Costs, assign};
use crate::color::Look;
use crate::learn::{shade_of, stay_apart};
use crate::map::{Axes, seen_from_top};
use crate::orientation;
use crate::sample::{Region, Regions};
use crate::window::whole;
use crate::{Calibration, Quad, Reading, ReadingFrames, Sticker, Unreadable};

/// How far a clean sticker's color may stray from its reference, one standard deviation.
const STRAY: f32 = 0.026;
/// How strongly noise in the light moves a color, relative to the light's brightness.
const NOISE_WEIGHT: f32 = 2.0;
/// The most that one sticker can cost, so that a single bad one can't outweigh the rest.
const COST_CAP: f32 = 12.0;
/// What it adds to a distance to explain a color with all the glare there may be.
const GLARE_COST: f32 = 0.01;
/// A sticker whose color is further than this from the reference isn't named at all.
const NO_COLOR: f32 = 0.35;
/// Below this the light is mostly noise.
const DARK_LEVEL: f32 = 0.14;
/// A picture whose brighter parts are above this is lit, whatever the cube looks like.
const LIT: f32 = 0.35;
/// How often the colors of an unusual cube are worked out from its own stickers, each time a little better.
const FITS: usize = 3;
/// Its colors may be this far from the learned ones, and its stickers this far from its own colors.
const FAR: f32 = 0.13;
const TIGHT: f32 = 0.05;

pub fn read(
    frames: &ReadingFrames,
    calibration: &Calibration,
    up: Face,
    front: Face,
    min_confidence: f32,
) -> Reading {
    let colors = orientation::colors_by_side(up, front);
    let possible = colors.is_some();
    // The color on each face of the machine.
    let colors = colors.unwrap_or(Face::ALL);
    let regions = Regions::measure(frames, calibration);
    let dark = too_dark(frames, &regions, |s| regions.windows[s].is_some());
    let first = name(&regions, calibration, colors, possible, dark, min_confidence);
    if first.cube.is_ok() || dark || !possible {
        return first;
    }
    by_its_own_colors(&regions, calibration, colors, &first, min_confidence).unwrap_or(first)
}

/// Reads a cube whose shades differ from the learned ones, or that stands in another light. Each color is on
/// nine stickers, so what they have in common shows its shade here. `None` unless everything then fits well.
fn by_its_own_colors(
    regions: &Regions,
    calibration: &Calibration,
    colors: [Face; 6],
    first: &Reading,
    min_confidence: f32,
) -> Option<Reading> {
    let learned = calibration.references.map(Look::new);
    let mut calibration = calibration.clone();
    let mut names: Vec<Option<Face>> = first.stickers.iter().map(|s| s.color).collect();
    for _ in 0..FITS {
        let mut references = calibration.references;
        for color in Face::ALL {
            let own = (0..54).filter(|s| names[*s] == Some(color) && regions.windows[*s].is_some());
            let shade = shade_of(own.map(|s| &regions.stickers[s]), calibration.references[color.index()])?;
            if Look::new(shade).tone_distance(&learned[color.index()]) > FAR {
                return None;
            }
            references[color.index()] = shade;
        }
        if !stay_apart(&references) {
            return None;
        }
        calibration.references = references;
        let reading = name(regions, &calibration, colors, true, false, min_confidence);
        let fits = |(s, sticker): (usize, &Sticker)| {
            regions.windows[s].is_none()
                || sticker.color.is_some_and(|c| sticker.distances[c.index()] < TIGHT)
        };
        if reading.cube.is_ok() && reading.stickers.iter().enumerate().all(fits) {
            return Some(reading);
        }
        names = reading.stickers.iter().map(|s| s.color).collect();
    }
    None
}

/// Finds the best cube for the measured light. `colors` are the ones on each face of the machine.
fn name(
    regions: &Regions,
    calibration: &Calibration,
    colors: [Face; 6],
    possible: bool,
    dark: bool,
    min_confidence: f32,
) -> Reading {
    let center = |s: usize| s % 9 == 4;
    let hidden = |s: usize| !center(s) && regions.windows[s].is_none();
    let references = calibration.references.map(Look::new);

    let corrected: Vec<[f32; 3]> = regions
        .stickers
        .iter()
        .enumerate()
        .map(|(s, r)| {
            let light = calibration.brightness.get(s).copied().unwrap_or(1.0).max(0.01);
            r.rgb.map(|c| c / light)
        })
        .collect();
    let gain = overall_gain(&corrected, &references, |s| !hidden(s) && !center(s));

    let mut costs: Costs = [[0.0; 6]; 54];
    let mut distances = [[0.0f32; 6]; 54];
    for s in (0..54).filter(|s| !center(*s) && !hidden(*s)) {
        let light = calibration.brightness.get(s).copied().unwrap_or(1.0).max(0.01) * gain;
        distances[s] =
            through_glare(corrected[s].map(|c| c / gain), regions.stickers[s].glare / light, &references);
        // The assignment works with places on the machine.
        let by_color = cost(&regions.stickers[s], &distances[s]);
        costs[s] = colors.map(|color| by_color[color.index()]);
    }
    let best = assign(&costs);

    let stickers: Vec<Sticker> = (0..54)
        .map(|s| {
            let color = colors[best.cube.0[s].index()];
            // Nothing was measured here, so show the color that belongs here.
            let unseen = hidden(s) || center(s);
            let reference = &references[color.index()];
            Sticker {
                color: (!dark && distances[s][color.index()] < NO_COLOR).then_some(color),
                rgb: if unseen {
                    calibration.references[color.index()]
                } else {
                    corrected[s].map(|c| (c / gain).clamp(0.0, 1.0))
                },
                distances: if unseen { references.map(|r| reference.distance(&r)) } else { distances[s] },
                confidence: if dark { 0.0 } else { confidence(best.margins[s]) },
                hidden: hidden(s),
                outline: outline(regions, s),
            }
        })
        .collect();

    let unsure = |s: &Sticker| s.color.is_none() || s.confidence < min_confidence;
    let cube = if dark {
        Err(Unreadable::TooDark)
    } else if !possible {
        Err(Unreadable::Impossible(Impossible::Centers))
    } else if stickers.iter().any(unsure) {
        Err(Unreadable::Unsure)
    } else {
        best.check.map(|()| best.cube).map_err(Unreadable::Impossible)
    };
    Reading { stickers, cube }
}

/// The measured part of a sticker in its picture, or all of it if nothing was measured.
fn outline(regions: &Regions, sticker: usize) -> Quad {
    let face = Face::ALL[sticker / 9];
    let axes = Axes::of(face);
    let camera = &regions.cameras[usize::from(seen_from_top(face))];
    let window = regions.windows[sticker].unwrap_or_else(|| whole(sticker % 9));
    window.map(|[u, v]| camera.at(axes.place(u, v, 0.0)))
}

/// The distance to each reference, if up to so much glare lies on the sticker.
pub fn through_glare(rgb: [f32; 3], glare: f32, references: &[Look; 6]) -> [f32; 6] {
    const TRIES: usize = 8;
    let most = glare.min(rgb[0]).min(rgb[1]).min(rgb[2]).max(0.0);
    let mut distances = [f32::INFINITY; 6];
    for n in 0..=TRIES {
        let share = n as f32 / TRIES as f32;
        let look = Look::new(rgb.map(|c| c - share * most));
        for (distance, reference) in distances.iter_mut().zip(references) {
            *distance = distance.min(look.distance(reference) + GLARE_COST * share);
        }
    }
    distances
}

/// Costs act like the logarithm of how unlikely a color is.
fn cost(region: &Region, distances: &[f32; 6]) -> [f32; 6] {
    let total = crate::sample::sum(region.rgb).max(1e-6);
    let noise = NOISE_WEIGHT * region.noise / total;
    // A region that is mostly covered or patchy says less.
    let patchy = if region.kept < 0.35 { 4.0 } else { 1.0 };
    let spread = (STRAY * STRAY + noise * noise) * patchy;
    distances.map(|d| (d * d / (2.0 * spread)).min(COST_CAP))
}

/// 0 when another color fits as well, and close to 1 when none comes near.
fn confidence(margin: f32) -> f32 {
    (margin / 2.0).tanh()
}

/// How much brighter all colors are than their references.
pub fn overall_gain(corrected: &[[f32; 3]], references: &[Look; 6], seen: impl Fn(usize) -> bool) -> f32 {
    let mut gains: Vec<f32> = (0..54)
        .filter(|s| seen(*s))
        .map(|s| {
            let look = Look::new(corrected[s]);
            let nearest = references
                .iter()
                .min_by(|a, b| look.tone_distance(a).total_cmp(&look.tone_distance(b)))
                .expect("there are six colors");
            look.brighter_than(nearest)
        })
        .collect();
    if gains.is_empty() {
        return 1.0;
    }
    let at = gains.len() / 2;
    *gains.select_nth_unstable_by(at, f32::total_cmp).1
}

/// Whether some face gets too little light to be read.
pub fn too_dark(frames: &ReadingFrames, regions: &Regions, seen: impl Fn(usize) -> bool) -> bool {
    let dark_face = Face::ALL.into_iter().any(|face| {
        let first = face.index() * 9;
        let mut levels: Vec<f32> =
            (first..first + 9).filter(|s| seen(*s)).map(|s| regions.stickers[s].level).collect();
        levels.sort_unstable_by(f32::total_cmp);
        levels.get(levels.len() / 2).is_some_and(|l| *l < DARK_LEVEL)
    });
    dark_face && [&frames.top.long, &frames.lower.long].iter().any(|p| p.bright_end() < LIT)
}
