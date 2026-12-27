//! Checks how the cube was put in, from the robot caps on its four sides.

use twist_cube::Face;

use crate::map::{Map, beside_tip, seen_from_top};
use crate::sample::{Patch, sum};
use crate::{Calibration, Loading, Picture};

const SIDES: [Face; 4] = [Face::F, Face::R, Face::B, Face::L];
/// Reach of a cap from its middle, and of a sticker, as shares of a face.
const CAP_REACH: f32 = 0.07;
const STICKER_REACH: f32 = 0.08;
/// Below this the picture is too dark to say anything.
const DARK: f32 = 0.02;
/// Brightnesses to try, each this much above the last.
const FAINTEST: f32 = 0.004;
const STEP: f32 = 1.12;
const STEPS: i32 = 80;
/// Differences larger than this all count the same, so that one covered sticker can't decide.
const FAR: f32 = 0.45;
/// A cap fits its color at least this well, and the next color at least this much worse.
const FITS: f32 = 0.1;
const CLEAR_BY: f32 = 0.03;
/// Shares of the usual light that a cap may get, and how much a darker one counts against a color.
const SHADES: [f32; 8] = [1.1, 1.0, 0.9, 0.8, 0.7, 0.6, 0.5, 0.4];
const SHADE_COST: f32 = 0.05;
/// A cube shows at least this share of colored stickers. At most a quarter can be white.
const LEAST_COLORED: f32 = 0.45;
/// How different the channels of a colored sticker are.
const COLORED: f32 = 0.35;

struct Spot {
    side: usize,
    cap: bool,
    seen: [f32; 3],
    colored: bool,
    /// Expected light for each color, at an exposure of 1.
    expected: [[f32; 3]; 6],
}

impl Spot {
    /// How badly each color fits at an exposure. Bright channels are cut off, as in the picture.
    fn misfits(&self, exposure: f32) -> [f32; 6] {
        self.expected.map(|color| {
            let miss: f32 = color
                .iter()
                .zip(self.seen)
                .map(|(e, s)| ((e * exposure).min(1.0).cbrt() - s.cbrt()).powi(2))
                .sum();
            miss.sqrt().min(FAR)
        })
    }
}

pub fn check_loading(top: &Picture, lower: &Picture, calibration: &Calibration) -> Loading {
    if top.bright_end().max(lower.bright_end()) < DARK {
        return Loading::Unclear;
    }
    let spots = [(top, true), (lower, false)].map(|(picture, from_top)| look(picture, from_top, calibration));
    let stickers = || spots.iter().flatten().filter(|s| !s.cap);
    let colored = stickers().filter(|s| s.colored).count();
    if (colored as f32) < LEAST_COLORED * stickers().count() as f32 {
        return Loading::Empty;
    }
    let mut found = [None; 4];
    for spots in &spots {
        for (side, color) in caps(spots) {
            found[side] = color;
        }
    }
    let mut wrong = None;
    for (at, found) in SIDES.into_iter().zip(found) {
        match found {
            None => return Loading::Unclear,
            Some(found) if found != at => wrong = wrong.or(Some(Loading::Wrong { at, found })),
            Some(_) => {}
        }
    }
    wrong.unwrap_or(Loading::Right)
}

/// Measures every sticker and cap on the two sides that a camera sees.
fn look(picture: &Picture, from_top: bool, calibration: &Calibration) -> Vec<Spot> {
    let mut spots = Vec::with_capacity(18);
    for (side, face) in SIDES.into_iter().enumerate().filter(|(_, f)| seen_from_top(*f) == from_top) {
        let map = Map::new(&calibration.faces[face.index()]);
        for i in 0..9 {
            let sticker = face.index() * 9 + i;
            if calibration.hidden.contains(&sticker) {
                continue;
            }
            let cap = i == 4;
            let reach = if cap { CAP_REACH } else { STICKER_REACH };
            let middle = [((i % 3) as f32 + 0.5) / 3.0, ((i / 3) as f32 + 0.5) / 3.0];
            let patch = Patch::new(picture, &map, middle, reach, true, |at| cap || beside_tip(face, at));
            let [r, g, b] = patch.rgb;
            let (most, least) = (r.max(g).max(b), r.min(g).min(b));
            let light = calibration.brightness.get(sticker).copied().unwrap_or(1.0);
            spots.push(Spot {
                side,
                cap,
                seen: patch.rgb,
                colored: most - least > COLORED * most && sum(patch.rgb) > 4.0 * patch.noise,
                expected: calibration.references.map(|c| c.map(|c| c * light)),
            });
        }
    }
    spots
}

/// The color of each cap, or `None` where it isn't clear.
///
/// The exposure isn't known, so it is judged from all stickers together.
fn caps(spots: &[Spot]) -> Vec<(usize, Option<Face>)> {
    let least = |m: [f32; 6]| m.into_iter().fold(f32::INFINITY, f32::min);
    let exposure = (0..STEPS)
        .map(|n| FAINTEST * STEP.powi(n))
        .map(|e| (e, spots.iter().map(|s| least(s.misfits(e)).powi(2)).sum::<f32>()))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(1.0, |(e, _)| e);
    let caps = spots.iter().filter(|s| s.cap);
    caps.map(|cap| {
        // A cap is often in more shade than the stickers around it, but never as dark as a tip.
        let mut misfits = [f32::INFINITY; 6];
        for shade in SHADES {
            let tried = cap.misfits(exposure * shade);
            (0..6).for_each(|i| misfits[i] = misfits[i].min(tried[i] + SHADE_COST * (1.0 - shade)));
        }
        let best = Face::ALL.into_iter().min_by(|a, b| misfits[a.index()].total_cmp(&misfits[b.index()]));
        let color = best.filter(|best| {
            let fit = misfits[best.index()];
            let next = Face::ALL.into_iter().filter(|f| f != best).map(|f| misfits[f.index()]);
            fit < FITS && next.fold(f32::INFINITY, f32::min) > fit + CLEAR_BY
        });
        (cap.side, color)
    })
    .collect()
}
