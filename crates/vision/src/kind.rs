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
/// The two sides of the edge must explain all but this share of what changes between the outlines.
const MOST_UNEVEN: f32 = 0.5;

/// The kind of each tip, in `Face::MOTORS` order. `None` where it can't be told.
pub fn kinds(frames: &ReadingFrames, calibration: &Calibration) -> [Option<Tips>; 6] {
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
                Outlines { left, .. } if left > MOST_LEFT => None,
                Outlines { wide, .. } if wide > CLEAR_BY => Some(Tips::Corner),
                Outlines { wide, .. } if wide < -CLEAR_BY && look(lift).is_near_square() => Some(Tips::Claw),
                _ => None,
            })
    })
}

struct Outlines {
    /// How much better a corner tip explains the picture than a claw, as a logarithm.
    wide: f32,
    /// The share of what changes there that the better one leaves unexplained.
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
            let shape = design::tip(tips);
            let width = (shape.half - shape.radius) * SQRT_2 + shape.radius;
            (-5..=5)
                .map(|n| n as f32 / 5.0 * SHIFT)
                .map(|shift| sides[0][at(width - shift)] + sides[1][at(width + shift)])
                .fold(f32::INFINITY, f32::min)
        };
        let (claw, corner) = (miss(Tips::Claw), miss(Tips::Corner));
        let all = sides[0][0] + sides[1][0];
        Some(Outlines {
            wide: ((claw + NOISE) / (corner + NOISE)).ln(),
            left: claw.min(corner) / (all + NOISE),
        })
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
