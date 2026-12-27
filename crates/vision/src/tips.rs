//! Measures how square the tips stand.
//!
//! A tip is a square bar, and its camera looks straight at one of its corners. When the tip turns, that
//! corner moves sideways in the picture. So this tries every angle, and keeps the one at which the two
//! sides next to the corner each look even.

use twist_cube::Face;

use crate::map::{Axes, Projection, seen_from_top};
use crate::sample::{Regions, sum};
use crate::{Calibration, ReadingFrames, Shots, TIP_HALF};

/// Tips further off than this can't be told from the next square position with certainty.
const REACH_DEG: f32 = 35.0;
const COARSE_DEG: f32 = 1.0;
const FINE_DEG: f32 = 0.1;
/// Heights above the cube at which every tip is in view, in millimeters.
const LOWEST: f32 = 4.0;
const HIGHEST: f32 = 18.0;
const ROWS: usize = 15;
/// Samples on each side of the corner, closest together at the corner. They span nearly the whole side,
/// because a part of one side looks even at any angle.
const COLUMNS: usize = 24;
const SPAN: f32 = 13.5;
/// The first sample that is surely beyond the corner's blur, and how far that blur reaches in millimeters.
const FLAT: usize = 6;
const BLUR: f32 = 0.45;
/// The most that one sample can count, so that a glint on a side can't decide.
const GLINT: f32 = 0.06;
/// Limits for calling something a tip: uneven sides, colored sides, and an edge that stands out.
const MOST_UNEVEN: f32 = 0.25;
const MOST_COLOR: f32 = 0.35;
const LEAST_CONTRAST: f32 = 2.0;

/// Below this the light on a tip is mostly noise.
const DARK: f32 = 0.03;

struct Fit {
    /// Mean square departure from even sides, relative to their brightness.
    error: f32,
    /// Largest difference between color channels, as a share of the brightness.
    color: f32,
    brightness: f32,
}

struct Tip<'a> {
    shots: &'a Shots,
    projection: Projection,
    axes: Axes,
    /// Direction of the corner nearest to the camera, in degrees clockwise from the right.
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
        let corner = |quarter: f32| {
            let (sin, cos) = (self.near + degrees + quarter * 90.0).to_radians().sin_cos();
            let far = TIP_HALF * std::f32::consts::SQRT_2;
            [cos * far, sin * far]
        };
        let here = corner(0.0);
        let mut levels = [[[0.0f32; COLUMNS]; ROWS]; 2];
        let mut total = [[0.0f32; 3]; 2];
        let distance: [f32; COLUMNS] =
            std::array::from_fn(|col| SPAN * ((col as f32 + 0.5) / COLUMNS as f32).powi(2));
        for (side, next) in [corner(-1.0), corner(1.0)].into_iter().enumerate() {
            let step = [0, 1].map(|i| (next[i] - here[i]) / (2.0 * TIP_HALF));
            for (row, line) in levels[side].iter_mut().enumerate() {
                let height = LOWEST + (HIGHEST - LOWEST) * row as f32 / (ROWS - 1) as f32;
                for (col, level) in line.iter_mut().enumerate() {
                    let along = distance[col];
                    let c = self.light(self.axes.place(
                        here[0] + step[0] * along,
                        here[1] + step[1] * along,
                        height,
                    ))?;
                    *level = sum(c);
                    if col >= FLAT {
                        (0..3).for_each(|i| total[side][i] += c[i]);
                    }
                }
            }
        }
        let mean = |side: usize, cols: std::ops::Range<usize>| {
            let count = (cols.len() * ROWS) as f32;
            levels[side].iter().map(|l| l[cols.clone()].iter().sum::<f32>()).sum::<f32>() / count
        };
        let sides = [0, 1].map(|s| mean(s, FLAT..COLUMNS).max(1e-6));
        // Relative to the brightness expected there, so that the dimmer side counts as much.
        let mut error = 0.0;
        for (side, lines) in levels.iter().enumerate() {
            for (col, along) in distance.iter().enumerate() {
                // The picture's blur mixes the two sides next to the corner.
                let own = (along / BLUR + 0.5).min(1.0);
                let expected = sides[1 - side] + (sides[side] - sides[1 - side]) * own;
                error += lines.iter().map(|l| (l[col] / expected - 1.0).powi(2).min(GLINT)).sum::<f32>();
            }
        }
        let color = total
            .iter()
            .map(|t| {
                let most = t[0].max(t[1]).max(t[2]);
                (most - t[0].min(t[1]).min(t[2])) / most.max(1e-6)
            })
            .fold(0.0, f32::max);
        let count = (2 * ROWS * COLUMNS) as f32;
        Some(Fit { error: error / count, color, brightness: (sides[0] + sides[1]) / 2.0 })
    }

    fn angle(&self) -> Option<f32> {
        let count = (REACH_DEG / COARSE_DEG) as i32;
        let coarse: Vec<(f32, Fit)> = (-count..=count)
            .map(|n| n as f32 * COARSE_DEG)
            .filter_map(|d| self.fit(d).map(|f| (d, f)))
            .collect();
        let (near, _) = coarse.iter().min_by(|a, b| a.1.error.total_cmp(&b.1.error))?;
        let steps = (COARSE_DEG / FINE_DEG) as i32;
        let (best, fit) = (-steps..=steps)
            .map(|n| near + n as f32 * FINE_DEG)
            .filter_map(|d| self.fit(d).map(|f| (d, f)))
            .min_by(|a, b| a.1.error.total_cmp(&b.1.error))?;
        let mut errors: Vec<f32> = coarse.iter().map(|c| c.1.error).collect();
        errors.sort_unstable_by(f32::total_cmp);
        let usual = errors[errors.len() / 2];
        let seen = fit.brightness > DARK
            && fit.error.sqrt() < MOST_UNEVEN
            && fit.color < MOST_COLOR
            && usual > fit.error * LEAST_CONTRAST;
        seen.then_some(best)
    }
}

pub fn tip_errors(frames: &ReadingFrames, calibration: &Calibration) -> [Option<f32>; 6] {
    let regions = Regions::measure(frames, calibration);
    let cameras = [false, true].map(|top| Projection::new(calibration, top));
    Face::MOTORS.map(|face| {
        let top = seen_from_top(face);
        let axes = Axes::of(face);
        let tip = Tip {
            shots: if top { &frames.top } else { &frames.lower },
            projection: cameras[usize::from(top)]?,
            near: axes.toward(top),
            axes,
            ratio: regions.ratio,
        };
        tip.angle()
    })
}
