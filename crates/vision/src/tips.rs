//! Measures how square the tips stand.
//!
//! A tip is a square bar with rounded edges, and its camera looks at one of those edges. How bright a
//! dull surface is depends smoothly on the way it faces. So this tries every angle, works out which way
//! each spot next to the edge would then face, and keeps the angle at which one smooth curve explains the
//! brightness best.

use twist_cube::Face;

use crate::color::Look;
use crate::design::{TIP_COLOR, TIP_HALF, TIP_RADIUS};
use crate::map::{Axes, Projection, seen_from_top};
use crate::sample::{Regions, sum};
use crate::{Calibration, ReadingFrames, Shots};

/// Tips further off than this can't be told from the next square position with certainty.
const REACH_DEG: f32 = 30.0;
const COARSE_DEG: f32 = 1.0;
const FINE_DEG: f32 = 0.25;
/// Angles whose error is within this factor of the best one's count too.
const NEARLY: f32 = 1.15;
/// Heights above the cube at which every tip is in view, in millimeters.
const LOWEST: f32 = 4.0;
const HIGHEST: f32 = 14.0;
const ROWS: usize = 24;
/// Samples around the tip, and how far they reach along it from the middle of the round edge.
const COLUMNS: usize = 96;
const REACH: f32 = 12.4;
/// The curve: its height at evenly spaced directions around the edge, and a slope along each flat side.
const KNOTS: usize = 25;
const TERMS: usize = KNOTS + 2;
/// The curve bends about this much from knot to knot, as a share of the brightness.
const BEND: f32 = 0.008;
/// What a slope of `FALLOFF`, or bends of `BEND`, add to the error.
const UNLIKELY: f32 = 0.004 * 0.004;
/// A side this much dimmer than the average is half as trustworthy.
const DIM: f32 = 0.1;
/// Light may fall off this much per millimeter along a side, as a share.
const FALLOFF: f32 = 0.02;
/// Samples further off the curve than this count less, since they are glints.
const GLINT: f32 = 0.2;

/// Limits for calling something a tip: how well the curve fits, how close its color is, and how much
/// better the best angle fits than the usual one.
const MOST_UNEVEN: f32 = 0.10;
const MOST_COLOR: f32 = 0.14;
const LEAST_CONTRAST: f32 = 3.0;
/// Below this the light on a tip is mostly noise.
const DARK: f32 = 0.03;

struct Fit {
    /// Mean square distance from the curve, relative to the brightness.
    error: f32,
    /// How far the color is from a tip's.
    color: f32,
    brightness: f32,
}

struct Tip<'a> {
    shots: &'a Shots,
    projection: &'a Projection,
    axes: Axes,
    /// Direction of the edge nearest to the camera, in degrees clockwise from the right.
    near: f32,
    ratio: f32,
}

impl Tip<'_> {
    /// Light in the units of the long exposure.
    fn light(&self, place: [f32; 3]) -> Option<[f32; 3]> {
        let at = self.projection.at(place);
        let (long, clipped) = self.shots.long.light(at)?;
        if !clipped {
            return Some(long);
        }
        self.shots.short.light(at).map(|(c, _)| c.map(|c| c * self.ratio))
    }

    fn fit(&self, degrees: f32) -> Option<Fit> {
        let middle = TIP_HALF - TIP_RADIUS;
        let turn = (self.near + degrees).to_radians();
        let mut levels = [0.0f32; COLUMNS];
        let mut terms = [[0.0f32; TERMS]; COLUMNS];
        let mut total = [0.0f32; 3];
        for col in 0..COLUMNS {
            // Follow the outline from one flat side around the edge to the other.
            let along = ((col as f32 + 0.5) / COLUMNS as f32 * 2.0 - 1.0) * REACH;
            let bend = (along / TIP_RADIUS).clamp(-std::f32::consts::FRAC_PI_4, std::f32::consts::FRAC_PI_4);
            let flat = along - bend * TIP_RADIUS;
            let (sin, cos) = (turn + bend).sin_cos();
            let (out_sin, out_cos) = turn.sin_cos();
            let far = middle * std::f32::consts::SQRT_2;
            let u = out_cos * far + cos * TIP_RADIUS - sin * flat;
            let v = out_sin * far + sin * TIP_RADIUS + cos * flat;
            for row in 0..ROWS {
                let height = LOWEST + (HIGHEST - LOWEST) * row as f32 / (ROWS - 1) as f32;
                let c = without_glare(self.light(self.axes.place(u, v, height))?);
                levels[col] += sum(c) / ROWS as f32;
                (0..3).for_each(|i| total[i] += c[i]);
            }
            let knot = (bend / std::f32::consts::FRAC_PI_2 + 0.5) * (KNOTS - 1) as f32;
            for (n, term) in terms[col][..KNOTS].iter_mut().enumerate() {
                *term = (1.0 - (knot - n as f32).abs()).max(0.0);
            }
            terms[col][KNOTS] = flat.max(0.0);
            terms[col][KNOTS + 1] = flat.min(0.0);
        }
        let brightness = levels.iter().sum::<f32>() / COLUMNS as f32;
        if brightness < DARK {
            return None;
        }
        // As logarithms, so that a dim side counts like a bright one, except for its noise.
        let trust = levels.map(|l| {
            let l = (l / brightness).max(0.0);
            l * l / (l * l + DIM * DIM)
        });
        levels.iter_mut().for_each(|l| *l = (*l / brightness).max(0.01).ln());
        let mut weights = trust;
        let mut error = 0.0;
        for _ in 0..3 {
            let curve = least_squares(&levels, &terms, &weights)?;
            error = 0.0;
            for (((level, terms), weight), trust) in levels.iter().zip(&terms).zip(&mut weights).zip(trust) {
                let expected: f32 = terms.iter().zip(curve).map(|(t, c)| t * c).sum();
                let off = (level - expected).abs();
                *weight = if off > GLINT { trust * GLINT / off } else { trust };
                error += trust * off.min(GLINT) * off / COLUMNS as f32;
            }
            // A steep slope along a side is unlikely, however well it fits.
            error += curve[..KNOTS].windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).powi(2)).sum::<f32>()
                / BEND.powi(2)
                * UNLIKELY
                / KNOTS as f32;
            error += (curve[KNOTS].powi(2) + curve[KNOTS + 1].powi(2)) / FALLOFF.powi(2) * UNLIKELY;
        }
        let color = Look::new(total).tone_distance(&Look::new(TIP_COLOR));
        Some(Fit { error, color, brightness })
    }

    fn angle(&self) -> Option<f32> {
        let count = (REACH_DEG / COARSE_DEG) as i32;
        let coarse: Vec<(f32, Fit)> = (-count..=count)
            .map(|n| n as f32 * COARSE_DEG)
            .filter_map(|d| self.fit(d).map(|f| (d, f)))
            .collect();
        let (near, _) = coarse.iter().min_by(|a, b| a.1.error.total_cmp(&b.1.error))?;
        let steps = (COARSE_DEG / FINE_DEG) as i32;
        let fine: Vec<(f32, Fit)> = (-3 * steps..=3 * steps)
            .map(|n| near + n as f32 * FINE_DEG)
            .filter_map(|d| self.fit(d).map(|f| (d, f)))
            .collect();
        let (_, fit) = fine.iter().min_by(|a, b| a.1.error.total_cmp(&b.1.error))?;
        // The middle of all angles that fit nearly as well, since noise decides which one is best.
        let limit = fit.error * NEARLY;
        let near_best = || fine.iter().map(|(d, f)| (d, (limit - f.error).max(0.0)));
        let best = near_best().map(|(d, w)| d * w).sum::<f32>() / near_best().map(|(_, w)| w).sum::<f32>();
        let mut errors: Vec<f32> = coarse.iter().map(|c| c.1.error).collect();
        errors.sort_unstable_by(f32::total_cmp);
        let usual = errors[errors.len() / 2];
        // At the end of the range the real best may lie beyond it.
        let seen = fit.brightness > DARK
            && best.abs() < REACH_DEG - 1.0
            && fit.error.sqrt() < MOST_UNEVEN
            && fit.color < MOST_COLOR
            && usual > fit.error * LEAST_CONTRAST;
        seen.then_some(best)
    }
}

/// A tip reflects hardly any blue, so blue shows the glare on it, which is white.
fn without_glare(c: [f32; 3]) -> [f32; 3] {
    let own = c[0] * TIP_COLOR[2] / TIP_COLOR[0];
    let glare = (c[2] - own).max(0.0).min(c[0]).min(c[1]);
    c.map(|c| c - glare)
}

/// The curve closest to the levels.
fn least_squares(
    levels: &[f32; COLUMNS],
    terms: &[[f32; TERMS]; COLUMNS],
    weights: &[f32; COLUMNS],
) -> Option<[f32; TERMS]> {
    let mut m = [[0.0f64; TERMS + 1]; TERMS];
    for ((level, t), weight) in levels.iter().zip(terms).zip(weights) {
        // Each sample touches only a few terms.
        for (i, a) in t.iter().enumerate().filter(|(_, a)| **a != 0.0) {
            for (j, b) in t.iter().enumerate().filter(|(_, b)| **b != 0.0) {
                m[i][j] += f64::from(weight * a * b);
            }
            m[i][TERMS] += f64::from(weight * a * level);
        }
    }
    let slope = COLUMNS as f32 * UNLIKELY / FALLOFF.powi(2);
    m[TERMS - 2][TERMS - 2] += f64::from(slope);
    m[TERMS - 1][TERMS - 1] += f64::from(slope);
    let stiffness = f64::from(COLUMNS as f32 * UNLIKELY / BEND.powi(2) / KNOTS as f32);
    for n in 1..KNOTS - 1 {
        for (i, a) in [(n - 1, 1.0), (n, -2.0), (n + 1, 1.0)] {
            for (j, b) in [(n - 1, 1.0), (n, -2.0), (n + 1, 1.0)] {
                m[i][j] += stiffness * a * b;
            }
        }
    }
    crate::map::solve(m).map(|s| s.map(|v| v as f32))
}

pub fn tip_errors(frames: &ReadingFrames, calibration: &Calibration) -> [Option<f32>; 6] {
    let regions = Regions::measure(frames, calibration);
    // Trying all the angles takes a while, so each tip gets its own thread.
    std::thread::scope(|scope| {
        let regions = &regions;
        let tips = Face::MOTORS.map(|face| {
            scope.spawn(move || {
                let top = seen_from_top(face);
                let axes = Axes::of(face);
                let projection = &regions.cameras[usize::from(top)];
                let shots = if top { &frames.top } else { &frames.lower };
                let near = axes.toward(projection.position);
                Tip { shots, projection, axes, near, ratio: regions.ratio }.angle()
            })
        });
        tips.map(|t| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
    })
}
