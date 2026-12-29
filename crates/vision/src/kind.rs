//! Tells which tips are on the motors by how wide they are, whatever color they have.
//!
//! Its camera sees a tip from in front of one of its edges, between two outlines. They stand further apart on a
//! corner tip. So this looks for the pair of outlines that parts the picture best into tip and background, once
//! at the width of each kind.

use std::f32::consts::SQRT_2;

use twist_cube::Face;
use twist_types::Tips;

use crate::design::{self, LEVER_TRAVEL};
use crate::map::{Axes, Projection, seen_from_top};
use crate::sample::cameras;
use crate::{Calibration, ReadingFrames, Shots};

/// So much further out than `HIGHEST`, only a tip that stands back can be seen.
const BEYOND: f32 = 8.0;
/// Heights above the cube at which every tip is in view, in millimeters.
const LOWEST: f32 = 4.0;
const HIGHEST: f32 = 14.0;
const ROWS: usize = 16;
/// Where the outlines are looked for, on either side of the tip's axis.
const FROM: f32 = 8.0;
const TO: f32 = 15.0;
const OUTSIDE: usize = 56;
/// The part of a tip that is always between its outlines.
const INSIDE: usize = 80;
const BETWEEN: f32 = 9.0;
/// How far the outlines may be from where the calibration puts them, both to the same side.
const SHIFT: f32 = 0.6;
/// Noise, as a mean square, so that a perfect fit counts no more than a good one.
const NOISE: f32 = 0.0008;
/// The outlines must explain all but this share of what changes there.
const MOST_LEFT: f32 = 0.4;
/// How much better one width must do than the other, as a logarithm.
const CLEAR_BY: f32 = 0.25;
/// A corner tip that is further off square than about 14° looks as narrow as a claw. Its edge is then this far
/// from the middle.
const MOST_ASIDE: f32 = 2.85;
/// Below this the lights are the problem, and not the tips.
const DIM: f32 = 0.3;
/// Black plastic is darker than this in the short exposure, all channels together. The next darkest is about
/// three times as bright.
const BLACK: f32 = 0.05;
/// Light changes this much along a tip that something behind it shows through, as a share.
const SEEN_THROUGH: f32 = 0.035;
/// The part of a tip that is in view however it's turned, and how little its light changes along its axis.
const TIP_MIDDLE: f32 = 5.0;
const SAME: f32 = 0.04;
/// The two sides of the edge must explain all but this share of what changes between the outlines.
const MOST_UNEVEN: f32 = 0.5;

/// The kind of each tip, in `Face::MOTORS` order. `None` where it can't be told.
pub fn kinds(frames: &ReadingFrames, calibration: &Calibration) -> [Option<Tips>; 6] {
    if is_dim(frames) {
        return [None; 6];
    }
    let cameras = cameras(frames, calibration);
    Face::MOTORS.map(|face| {
        let top = seen_from_top(face);
        let look = |lift| Look {
            shots: if top { &frames.top } else { &frames.lower },
            camera: &cameras[usize::from(top)],
            axes: Axes::of(face),
            ratio: calibration.exposure_ratio.max(1.0),
            lift,
        };
        // The lever moves the four side motors away from the cube.
        let lifts: &[f32] = if matches!(face, Face::U | Face::D) { &[0.0] } else { &[0.0, LEVER_TRAVEL] };
        lifts
            .iter()
            .filter_map(|lift| look(*lift).outlines().map(|o| (o, *lift)))
            .min_by(|(a, _), (b, _)| a.left.total_cmp(&b.left))
            .and_then(|(outlines, lift)| match outlines {
                Outlines { left, lead, .. } if left > MOST_LEFT || lead < CLEAR_BY => None,
                // Turned a little, a wider kind looks as narrow as this one.
                Outlines { best, .. } if best != widest() && !look(lift).is_near_square() => None,
                Outlines { best, .. } => Some(best),
            })
    })
}

/// Whether the lever is open, so that this side motor and its tip stand away from the cube.
///
/// Then the plastic at the outer end of a tip in place goes on beyond that end, where there is only the slim hub
/// otherwise. That holds however the tip is turned.
pub fn stands_back(shots: &Shots, camera: &Projection, face: Face, calibration: &Calibration) -> bool {
    let ratio = calibration.exposure_ratio.max(1.0);
    let reach = design::CLAW.half * SQRT_2;
    let line = |lift| {
        let look = Look { shots, camera, axes: Axes::of(face), ratio, lift };
        look.line::<INSIDE>(ROWS - 1, -TIP_MIDDLE, TIP_MIDDLE, |across| reach - across.abs())
    };
    let (Some(on), Some(beyond)) = (line(0.0), line(BEYOND)) else { return false };
    let power = |line: &[[f32; 3]]| line.iter().flatten().map(|c| c * c).sum::<f32>();
    let change: Vec<[f32; 3]> =
        on.iter().zip(&beyond).map(|(a, b)| std::array::from_fn(|i| a[i] - b[i])).collect();
    power(&change) < power(&on) * SAME
}

/// In a well lit picture something is always bright, such as the machine's white plates.
fn is_dim(frames: &ReadingFrames) -> bool {
    frames.top.long.bright_end().max(frames.lower.long.bright_end()) < DIM
}

/// Whether the angles of these tips can't be right, since they are so dark that reflections of the lamps outshine
/// them, or let through what is behind them.
pub fn unmeasurable(frames: &ReadingFrames, calibration: &Calibration) -> bool {
    if is_dim(frames) {
        return false;
    }
    let cameras = cameras(frames, calibration);
    let ratio = calibration.exposure_ratio.max(1.0);
    let reach = design::CORNER.half * SQRT_2;
    let (mut lights, mut patterns) = (Vec::with_capacity(6), Vec::with_capacity(6));
    for face in Face::MOTORS {
        let top = seen_from_top(face);
        let shots = if top { &frames.top } else { &frames.lower };
        let look = Look { shots, camera: &cameras[usize::from(top)], axes: Axes::of(face), ratio, lift: 0.0 };
        let lines: Option<Vec<[[f32; 3]; INSIDE]>> = (0..ROWS)
            .map(|row| look.line(row, -TIP_MIDDLE, TIP_MIDDLE, |across| reach - across.abs()))
            .collect();
        let Some(lines) = lines else { continue };
        // In units of the short exposure, all channels together.
        let light = |c: [f32; 3]| c.iter().map(|c| c * c).sum::<f32>() / ratio;
        let mean = lines.iter().flatten().map(|c| light(*c)).sum::<f32>() / (ROWS * INSIDE) as f32;
        // Along its axis an opaque tip looks the same.
        let along: f32 = (0..INSIDE)
            .map(|col| {
                let column: Vec<f32> = lines.iter().map(|line| light(line[col])).collect();
                let middle = column.iter().sum::<f32>() / ROWS as f32;
                column.iter().map(|l| (l - middle).abs()).sum::<f32>()
            })
            .sum();
        lights.push(mean);
        patterns.push(along / (ROWS * INSIDE) as f32 / mean.max(1e-6));
    }
    let middle = |mut of: Vec<f32>| {
        let at = of.len() / 2;
        (!of.is_empty()).then(|| *of.select_nth_unstable_by(at, f32::total_cmp).1)
    };
    middle(lights).is_some_and(|l| l < BLACK) || middle(patterns).is_some_and(|p| p > SEEN_THROUGH)
}

/// Half the distance between the outlines of a square tip.
fn width(tips: Tips) -> f32 {
    let shape = design::tip(tips);
    (shape.half - shape.radius) * SQRT_2 + shape.radius
}

fn widest() -> Tips {
    Tips::ALL.into_iter().max_by(|a, b| width(*a).total_cmp(&width(*b))).unwrap_or_default()
}

struct Outlines {
    /// The kind whose width explains the picture best.
    best: Tips,
    /// How much better than the next one, as a logarithm.
    lead: f32,
    /// The share of what changes there that it leaves unexplained.
    left: f32,
}

/// One tip.
struct Look<'a> {
    shots: &'a Shots,
    camera: &'a Projection,
    axes: Axes,
    ratio: f32,
    /// How much further out it stands than while it holds the cube.
    lift: f32,
}

impl Look<'_> {
    /// Light at evenly spaced places on a line across the tip, in a scale on which noise is about even.
    /// `out` says how far each place is from the axis towards the camera.
    fn line<const N: usize>(
        &self,
        row: usize,
        from: f32,
        to: f32,
        out: impl Fn(f32) -> f32,
    ) -> Option<[[f32; 3]; N]> {
        let height = self.lift + LOWEST + (HIGHEST - LOWEST) * row as f32 / (ROWS - 1) as f32;
        let (sin, cos) = self.axes.toward(self.camera.position).to_radians().sin_cos();
        let mut line = [[0.0; 3]; N];
        for (n, light) in line.iter_mut().enumerate() {
            let across = from + (to - from) * (n as f32 + 0.5) / N as f32;
            let out = out(across);
            let place = self.axes.place(cos * out - sin * across, sin * out + cos * across, height);
            *light = self.shots.light(self.camera.at(place), self.ratio)?.map(|c| c.max(0.0).sqrt());
        }
        Some(line)
    }

    /// `None` if the tip isn't in the picture.
    fn outlines(&self) -> Option<Outlines> {
        let mut sides = [[0.0; OUTSIDE + 1]; 2];
        for (side, misses) in [-1.0, 1.0].into_iter().zip(&mut sides) {
            for row in 0..ROWS {
                part(&self.line::<OUTSIDE>(row, side * FROM, side * TO, |_| 0.0)?, misses);
            }
        }
        let at = |away: f32| ((away - FROM) / (TO - FROM) * OUTSIDE as f32).round() as usize;
        let miss = |tips: Tips| {
            let width = width(tips);
            (-5..=5)
                .map(|n| n as f32 / 5.0 * SHIFT)
                .map(|shift| sides[0][at(width - shift)] + sides[1][at(width + shift)])
                .fold(f32::INFINITY, f32::min)
        };
        let mut misses = Tips::ALL.map(|tips| (miss(tips), tips));
        misses.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let [(least, best), (next, _), ..] = misses;
        let all = sides[0][0] + sides[1][0];
        Some(Outlines { best, lead: ((next + NOISE) / (least + NOISE)).ln(), left: least / (all + NOISE) })
    }

    /// Whether the edge that points at the camera is near the middle.
    fn is_near_square(&self) -> bool {
        let mut misses = [0.0; INSIDE + 1];
        let reach = design::CORNER.half * SQRT_2;
        for row in 0..ROWS {
            let line = self.line::<INSIDE>(row, -BETWEEN, BETWEEN, |across| reach - across.abs());
            let Some(line) = line else { return false };
            part(&line, &mut misses);
        }
        let best = (0..=INSIDE).min_by(|a, b| misses[*a].total_cmp(&misses[*b])).unwrap_or(0);
        let aside = (best as f32 / INSIDE as f32 * 2.0 - 1.0) * BETWEEN;
        aside.abs() < MOST_ASIDE && misses[best] < misses[0] * MOST_UNEVEN
    }
}

/// Adds how badly the line parts into two even pieces at each place, as a mean square.
fn part(line: &[[f32; 3]], misses: &mut [f32]) {
    let each = 1.0 / (line.len() * ROWS) as f32;
    for (at, miss) in misses.iter_mut().enumerate() {
        *miss += (spread(&line[..at]) + spread(&line[at..])) * each;
    }
}

/// The sum of squared distances from the mean.
fn spread(line: &[[f32; 3]]) -> f32 {
    let count = line.len().max(1) as f32;
    let channel = |i: usize| {
        let mean = line.iter().map(|c| c[i]).sum::<f32>() / count;
        line.iter().map(|c| (c[i] - mean).powi(2)).sum::<f32>()
    };
    channel(0) + channel(1) + channel(2)
}
