//! Measures how square the tips stand.
//!
//! A tip is a square bar with rounded edges, and its camera looks at one of those edges. How bright a
//! dull surface is depends smoothly on the way it faces. So this tries every angle, works out which way
//! each spot next to the edge would then face, and keeps the angle at which one smooth curve explains the
//! brightness best.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use twist_cube::Face;

use crate::color::Look;
use crate::design::{self, TipShape};
use crate::map::{Axes, Projection, seen_from_top};
use crate::sample::{Regions, sum};
use crate::{Calibration, ReadingFrames, Shots};

/// Tips further off than this can't be told from the next square position with certainty.
const REACH_DEG: f32 = 30.0;
const COARSE_DEG: f32 = 1.0;
const FINE_DEG: f32 = 0.25;
/// Angles whose error is within this factor of the best one's count too.
const NEARLY: f32 = 1.15;
/// Places across the tip whose color counts, and how far they reach from its edge, in millimeters.
const TONE_COLUMNS: usize = 32;
const TONE_REACH: f32 = 9.0;
/// A color whose weakest channel is stronger than this next to its strongest is too gray to show glare.
const MOST_GRAY: f32 = 0.6;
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
const BEND: f32 = 0.004;
/// What a slope of `FALLOFF`, or bends of `BEND`, add to the error.
const UNLIKELY: f32 = 0.004 * 0.004;
/// A side this much dimmer than the average is half as trustworthy.
const DIM: f32 = 0.1;
/// Light may fall off this much per millimeter along a side, as a share.
const FALLOFF: f32 = 0.02;
/// Samples further off the curve than this count less, since they are glints.
const GLINT: f32 = 0.2;

/// Columns that belong to each side for sure, whichever tip it is.
const SIDE: usize = 34;
/// Anything this much brighter than the rest of a side is glare. If there is some, what is only this much
/// brighter is where it fades.
const GLARE: f32 = 1.4;
const FADING: f32 = 1.1;
/// A few bright places are noise.
const SOME: f32 = 0.01;
/// Noise in dark parts, which is no glare.
const FLICKER: f32 = 0.0075;
/// At least this share of a tip must be free of it.
const LEAST_CLEAN: f32 = 0.85;

/// How far the picture's blur spreads light along the tip, in millimeters, and how, as offsets in spreads
/// and shares.
const BLUR_SPREAD: f32 = 0.14;
const BLUR: [(f32, f32); 7] =
    [(-2.0, 0.055), (-1.33, 0.11), (-0.67, 0.21), (0.0, 0.25), (0.67, 0.21), (1.33, 0.11), (2.0, 0.055)];

/// Limits for calling something a tip: how well the curve fits, how close its color is, and how much
/// better the best angle fits than the usual one.
const MOST_UNEVEN: f32 = 0.05;
/// How far the color changes across the tip, on average.
const MOST_COLOR: f32 = 0.14;
const MOST_STRIPES: f32 = 0.12;
const LEAST_CONTRAST: f32 = 3.0;
/// Below this the light on a tip is mostly noise, or reflections of the lamps.
const DARK: f32 = 0.25;

struct Fit {
    /// Mean square distance from the curve, relative to the brightness.
    error: f32,
    /// How far the color is from a tip's.
    color: f32,
    brightness: f32,
    /// How much the brightness changes along the tip, as a share. A tip looks the same all along, unlike the
    /// pieces of a cube.
    stripes: f32,
}

struct Tip<'a> {
    shape: TipShape,
    shots: &'a Shots,
    projection: &'a Projection,
    axes: Axes,
    /// Direction of the edge nearest to the camera, in degrees clockwise from the right.
    near: f32,
    ratio: f32,
    /// Its color, as shares of its light.
    tone: [f32; 3],
}

impl Tip<'_> {
    /// The tip's own color, as shares of its light. Most of a tip has no glare, so the middle one of many places
    /// shows it.
    fn learn_tone(&mut self) -> Option<()> {
        let (sin, cos) = self.near.to_radians().sin_cos();
        let reach = self.shape.half * std::f32::consts::SQRT_2;
        let mut shares: [Vec<f32>; 3] = Default::default();
        for row in 0..ROWS {
            let height = LOWEST + (HIGHEST - LOWEST) * row as f32 / (ROWS - 1) as f32;
            for col in 0..TONE_COLUMNS {
                let across = ((col as f32 + 0.5) / TONE_COLUMNS as f32 * 2.0 - 1.0) * TONE_REACH;
                let out = reach - across.abs();
                let place = self.axes.place(cos * out - sin * across, sin * out + cos * across, height);
                let c = self.shots.light(self.projection.at(place), self.ratio)?;
                let total = sum(c).max(1e-6);
                (0..3).for_each(|i| shares[i].push(c[i] / total));
            }
        }
        let middle = shares.map(|mut s| {
            let at = s.len() / 2;
            *s.select_nth_unstable_by(at, f32::total_cmp).1
        });
        let total = sum(middle).max(1e-6);
        self.tone = middle.map(|c| c / total);
        Some(())
    }

    /// Glare is white. Where a tip's own color has much less of one channel than of another, that channel shows
    /// how much glare there is.
    fn without_glare(&self, c: [f32; 3]) -> [f32; 3] {
        let by = |a: &usize, b: &usize| self.tone[*a].total_cmp(&self.tone[*b]);
        let (Some(low), Some(high)) = ((0..3).min_by(by), (0..3).max_by(by)) else { return c };
        let ratio = self.tone[low] / self.tone[high].max(1e-6);
        if ratio > MOST_GRAY {
            return c;
        }
        let glare = (c[low] - c[high] * ratio) / (1.0 - ratio);
        let least = c.into_iter().fold(f32::INFINITY, f32::min).max(0.0);
        c.map(|c| c - glare.clamp(0.0, least))
    }

    fn fit(&self, degrees: f32) -> Option<Fit> {
        let middle = self.shape.half - self.shape.radius;
        let turn = (self.near + degrees).to_radians();
        let mut levels = [0.0f32; COLUMNS];
        let mut terms = [[0.0f32; TERMS]; COLUMNS];
        let mut total = [0.0f32; 3];
        let mut colors = [[0.0f32; 3]; COLUMNS];
        let mut stripes = 0.0f32;
        let mut grid = [[0.0f32; ROWS]; COLUMNS];
        for col in 0..COLUMNS {
            // Follow the outline from one flat side around the edge to the other.
            let along = ((col as f32 + 0.5) / COLUMNS as f32 * 2.0 - 1.0) * REACH;
            let radius = self.shape.radius;
            let bend = (along / radius).clamp(-FRAC_PI_4, FRAC_PI_4);
            let flat = along - bend * self.shape.radius;
            let (sin, cos) = (turn + bend).sin_cos();
            let (out_sin, out_cos) = turn.sin_cos();
            let far = middle * std::f32::consts::SQRT_2;
            let u = out_cos * far + cos * self.shape.radius - sin * flat;
            let v = out_sin * far + sin * self.shape.radius + cos * flat;
            for (row, level) in grid[col].iter_mut().enumerate() {
                let height = LOWEST + (HIGHEST - LOWEST) * row as f32 / (ROWS - 1) as f32;
                let c = self.without_glare(
                    self.shots.light(self.projection.at(self.axes.place(u, v, height)), self.ratio)?,
                );
                *level = sum(c);
                (0..3).for_each(|i| (total[i], colors[col][i]) = (total[i] + c[i], colors[col][i] + c[i]));
            }
            // The picture's blur mixes the light of neighboring places.
            for (offset, share) in BLUR {
                let along = along + offset * BLUR_SPREAD;
                let bend = (along / radius).clamp(-FRAC_PI_4, FRAC_PI_4);
                let flat = along - bend * radius;
                let knot = (bend / FRAC_PI_2 + 0.5) * (KNOTS - 1) as f32;
                let below = (knot as usize).min(KNOTS - 2);
                terms[col][below] += share * (1.0 - (knot - below as f32));
                terms[col][below + 1] += share * (knot - below as f32);
                terms[col][KNOTS] += share * flat.max(0.0);
                terms[col][KNOTS + 1] += share * flat.min(0.0);
            }
        }
        let limits = glare_limits(&grid);
        let mut clean = [0.0f32; COLUMNS];
        for (col, down) in grid.iter().enumerate() {
            let limit = limits[side_of(col)];
            let (sum, count) =
                down.iter().filter(|l| **l <= limit).fold((0.0, 0), |(s, n), l| (s + l, n + 1));
            clean[col] = count as f32 / ROWS as f32;
            levels[col] = if count > 0 { sum / count as f32 } else { limit };
            stripes += down.iter().filter(|l| **l <= limit).map(|l| (l - levels[col]).abs()).sum::<f32>();
        }
        let all_clean = clean.iter().sum::<f32>();
        if all_clean < LEAST_CLEAN * COLUMNS as f32 {
            return None;
        }
        let brightness = levels.iter().zip(clean).map(|(l, c)| l * c).sum::<f32>() / all_clean;
        if brightness < DARK {
            return None;
        }
        levels.iter_mut().for_each(|l| *l /= brightness);
        // Relative to the light there, so that a dim side counts like a bright one, except for its noise.
        let trust: [f32; COLUMNS] =
            std::array::from_fn(|col| clean[col] / (levels[col] * levels[col] + DIM * DIM));
        let mut weights = trust;
        let mut error = 0.0;
        for _ in 0..3 {
            let curve = least_squares(&levels, &terms, &weights)?;
            error = 0.0;
            for (((level, terms), weight), trust) in levels.iter().zip(&terms).zip(&mut weights).zip(trust) {
                let expected: f32 = terms.iter().zip(curve).map(|(t, c)| t * c).sum();
                let off = (level - expected).abs() * trust.sqrt();
                *weight = if off > GLINT { trust * GLINT / off } else { trust };
                error += off.min(GLINT) * off / all_clean;
            }
            // A steep slope along a side is unlikely, however well it fits.
            error += curve[..KNOTS].windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).powi(2)).sum::<f32>()
                / BEND.powi(2)
                * UNLIKELY
                / KNOTS as f32;
            error += (curve[KNOTS].powi(2) + curve[KNOTS + 1].powi(2)) / FALLOFF.powi(2) * UNLIKELY;
        }
        let mean = Look::new(total);
        let color = colors.iter().map(|c| Look::new(*c).tone_distance(&mean)).sum::<f32>() / COLUMNS as f32;
        let stripes = stripes / (ROWS as f32 * all_clean) / brightness;
        Some(Fit { error, color, brightness, stripes })
    }

    fn angle(mut self) -> Option<f32> {
        self.learn_tone()?;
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
            && fit.stripes < MOST_STRIPES
            && usual > fit.error * LEAST_CONTRAST;
        seen.then_some(best)
    }
}

/// The left side of a tip, the part around its edge, and the right side.
fn side_of(col: usize) -> usize {
    match col {
        0..SIDE => 0,
        _ if col >= COLUMNS - SIDE => 2,
        _ => 1,
    }
}

/// How bright each part of a tip can be without glare. A side is flat, so it's about as bright all over.
fn glare_limits(grid: &[[f32; ROWS]; COLUMNS]) -> [f32; 3] {
    let middle = |part: &[[f32; ROWS]]| {
        let mut all: Vec<f32> = part.iter().flatten().copied().collect();
        let at = all.len() / 2;
        let usual = *all.select_nth_unstable_by(at, f32::total_cmp).1;
        let above = all.iter().filter(|l| **l > usual * GLARE + FLICKER).count();
        usual * if above as f32 > all.len() as f32 * SOME { FADING } else { GLARE } + FLICKER
    };
    let (left, right) = (middle(&grid[..SIDE]), middle(&grid[COLUMNS - SIDE..]));
    [left, left.max(right), right]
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
    // Only for the ratio of the exposures, so it doesn't matter how the faces stand.
    let regions = Regions::measure_with(frames, calibration, &[0.0; 6], |_, _| 0.0);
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
                let tip = Tip {
                    shape: design::tip(calibration.tips),
                    shots,
                    projection,
                    axes,
                    near,
                    ratio: regions.ratio,
                    tone: [1.0 / 3.0; 3],
                };
                tip.angle()
            })
        });
        tips.map(|t| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
    })
}
