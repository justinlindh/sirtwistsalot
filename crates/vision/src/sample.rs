//! Measures the light that comes from one region of a picture.

use std::sync::LazyLock;

use twist_cube::Face;

use crate::faces;
use crate::map::{Axes, Pose, Projection, seen_from_top};
use crate::window::{Covers, Window, holds, square};
use crate::{Calibration, Picture, ReadingFrames, Shots};

/// Linear light for each 8-bit sRGB value.
pub(crate) static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let s = i as f32 / 255.0;
        if s <= 0.040_45 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    })
});

/// Above this a pixel may be cut off, so its color can't be trusted.
const CLIPPED: u8 = 249;
/// The long exposure is used unless more than this share of a region is cut off. What is left then is
/// free of glare.
const MOST_CLIPPED: f32 = 0.65;
/// Noise that averaging doesn't remove, at the lowest sensor gain.
const FLOOR: f32 = 0.0025;
/// Reach of a cap's color from its middle, in millimeters. It must fit in the dot of a robot cap.
pub(crate) const CAP_REACH: f32 = 3.0;
/// Samples along each side of a region.
const GRID: usize = 20;

impl Picture {
    /// The pixel at a place 0 to 1 across and down. `None` outside the picture.
    fn pixel(&self, [x, y]: [f32; 2]) -> Option<[u8; 3]> {
        let (x, y) = (x * self.width as f32, y * self.height as f32);
        if !(x >= 0.0 && y >= 0.0 && x < self.width as f32 && y < self.height as f32) {
            return None;
        }
        let at = (y as usize * self.width as usize + x as usize) * 3;
        self.rgb.get(at..at + 3).map(|p| [p[0], p[1], p[2]])
    }

    /// Linear light, smoothly between pixels.
    pub(crate) fn light(&self, [x, y]: [f32; 2]) -> Option<([f32; 3], bool)> {
        let (x, y) = (x * self.width as f32 - 0.5, y * self.height as f32 - 0.5);
        if !(x >= 0.0 && y >= 0.0 && x < self.width as f32 - 1.0 && y < self.height as f32 - 1.0) {
            return None;
        }
        let (left, top) = (x as usize, y as usize);
        let (dx, dy) = (x.fract(), y.fract());
        let mut sum = [0.0; 3];
        let mut clipped = false;
        for (col, row, share) in [
            (left, top, (1.0 - dx) * (1.0 - dy)),
            (left + 1, top, dx * (1.0 - dy)),
            (left, top + 1, (1.0 - dx) * dy),
            (left + 1, top + 1, dx * dy),
        ] {
            let at = (row * self.width as usize + col) * 3;
            let p = self.rgb.get(at..at + 3)?;
            for i in 0..3 {
                sum[i] += share * LINEAR[p[i] as usize];
                clipped |= p[i] >= CLIPPED;
            }
        }
        Some((sum, clipped))
    }

    /// The brightness that only a few percent of the picture exceed.
    pub(crate) fn bright_end(&self) -> f32 {
        let mut levels: Vec<u8> =
            self.rgb.as_chunks::<3>().0.iter().step_by(97).map(|p| p[0].max(p[1]).max(p[2])).collect();
        if levels.is_empty() {
            return 0.0;
        }
        let at = levels.len() * 95 / 100;
        LINEAR[*levels.select_nth_unstable(at).1 as usize]
    }
}

pub(crate) fn sum(c: [f32; 3]) -> f32 {
    c[0] + c[1] + c[2]
}

/// What one exposure shows in a region.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Patch {
    /// Mean linear light of the sticker, without glare.
    pub rgb: [f32; 3],
    /// Share of the region that this mean stands for.
    pub kept: f32,
    /// Share of the region that was cut off at the bright end.
    pub clipped: f32,
    /// How far off `rgb` may be from noise alone.
    pub noise: f32,
    /// White light that comes and goes across the region. As much again may lie on all of it.
    pub glare: f32,
}

impl Shots {
    /// Linear light in the units of the long exposure, from the short one where the long one is cut off.
    pub(crate) fn light(&self, at: [f32; 2], ratio: f32) -> Option<[f32; 3]> {
        match self.long.light(at)? {
            (long, false) => Some(long),
            _ => self.short.light(at).map(|(c, _)| c.map(|c| c * ratio)),
        }
    }
}

impl Patch {
    /// Nothing seen at all.
    const NONE: Patch = Patch { rgb: [0.0; 3], kept: 0.0, clipped: 0.0, noise: FLOOR, glare: 0.0 };

    /// Measures one window of a face.
    pub fn new(picture: &Picture, camera: &Projection, axes: &Axes, window: &Window) -> Self {
        let reach = [0, 1].map(|i| {
            let along = window.map(|p| p[i]);
            (along.into_iter().fold(f32::MAX, f32::min), along.into_iter().fold(f32::MIN, f32::max))
        });
        let mut good: Vec<[f32; 3]> = Vec::with_capacity(GRID * GRID);
        let (mut all, mut clipped) = (0, 0);
        // Differences between neighbors show the noise, whatever the light does across the region.
        let mut steps = [0.0f32; 3];
        let mut pairs = 0;
        for row in 0..GRID {
            let mut last: Option<[f32; 3]> = None;
            for col in 0..GRID {
                let at =
                    |n: usize, (low, high): (f32, f32)| low + (high - low) * (n as f32 + 0.5) / GRID as f32;
                let place = [at(col, reach[0]), at(row, reach[1])];
                if !holds(window, place) {
                    last = None;
                    continue;
                }
                all += 1;
                let at = camera.at(axes.place(place[0], place[1], 0.0));
                let Some(p) = picture.pixel(at) else { continue };
                let cut = p.iter().any(|v| *v >= CLIPPED);
                clipped += usize::from(cut);
                if cut {
                    last = None;
                    continue;
                }
                let c = p.map(|v| LINEAR[v as usize]);
                if let Some(l) = last {
                    (0..3).for_each(|i| steps[i] += (c[i] - l[i]).abs());
                    pairs += 1;
                }
                last = Some(c);
                good.push(c);
            }
        }
        let all = all.max(1) as f32;
        let clipped = clipped as f32 / all;
        // The quietest channel, so that an edge in the region doesn't count as noise.
        let quiet = steps.into_iter().fold(f32::MAX, f32::min) / pairs.max(1) as f32;
        let noise = FLOOR.max(quiet * 0.5);
        if good.is_empty() {
            return Patch { clipped, noise, ..Patch::NONE };
        }
        // Glare only ever adds light, so the darker part of a sticker shows its color best.
        good.sort_unstable_by(|a, b| sum(*a).total_cmp(&sum(*b)));
        let sixth = good.len() / 6;
        let clean = sum(good[sixth]);
        let mean = |part: &[[f32; 3]]| {
            let total = part.iter().fold([0.0; 3], |t, c| [t[0] + c[0], t[1] + c[1], t[2] + c[2]]);
            total.map(|t| t / part.len().max(1) as f32)
        };
        let (dark, bright) = (mean(&good[..=sixth]), mean(&good[good.len() - 1 - sixth..]));
        let least = (0..3).map(|i| bright[i] - dark[i]).fold(f32::INFINITY, f32::min);
        // Noise alone makes the brighter part look brighter in every channel.
        let glare = (least - 4.0 * noise).max(0.0);
        let range = clean * 0.8 - 6.0 * noise..=clean * 1.2 + 6.0 * noise;
        good.retain(|c| range.contains(&sum(*c)));
        Patch { rgb: mean(&good), kept: good.len() as f32 / all, clipped, noise, glare }
    }
}

/// The light from one sticker, taken from the exposure that suits it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Region {
    /// In the units of the short exposure, not yet corrected for uneven light.
    pub rgb: [f32; 3],
    /// How far off that may be.
    pub noise: f32,
    /// The sum of the three channels in the exposure used, 0 to 3.
    pub level: f32,
    pub kept: f32,
    /// Glare that may still be in `rgb`, in every channel alike.
    pub glare: f32,
}

pub(crate) struct Regions {
    pub stickers: Vec<Region>,
    /// The part of each sticker that was measured. `None` for hidden ones and centers.
    pub windows: Vec<Option<Window>>,
    /// The lower camera, then the top one.
    pub cameras: [Projection; 2],
    /// How much longer the long exposure really is.
    pub ratio: f32,
}

impl Regions {
    /// With the tips holding the cube, and its faces standing as they do.
    pub fn measure(frames: &ReadingFrames, calibration: &Calibration) -> Self {
        // A face that is far off covers others, so the cube can't be read then in any case.
        let pose = faces::loose_pose(frames, calibration);
        Self::measure_with(frames, calibration, &pose, |_, _| 0.0)
    }

    /// With each face's tip standing this much further out.
    pub fn measure_with(
        frames: &ReadingFrames,
        calibration: &Calibration,
        pose: &Pose,
        lift: impl Fn(Face, &Projection) -> f32,
    ) -> Self {
        let cameras = cameras(frames, calibration);
        let mut seen: Vec<Option<Window>> = Vec::with_capacity(54);
        for face in Face::ALL {
            let camera = &cameras[usize::from(seen_from_top(face))];
            let covers = Covers::new(face, camera, calibration.tips, lift(face, camera));
            seen.extend(covers.windows(face, pose));
        }
        for hidden in &calibration.hidden {
            if let Some(window) = seen.get_mut(*hidden) {
                *window = None;
            }
        }
        let both: Vec<[Patch; 2]> = seen
            .iter()
            .enumerate()
            .map(|(s, window)| match window {
                Some(window) => both_exposures(frames, &cameras, Face::ALL[s / 9], window),
                None => [Patch::NONE; 2],
            })
            .collect();
        let ratio = measured_ratio(&both).unwrap_or(calibration.exposure_ratio.max(1.0));
        let stickers = both.into_iter().map(|patches| Region::better(patches, ratio)).collect();
        Regions { stickers, windows: seen, cameras, ratio }
    }

    /// Measures the middle of a face's center cap.
    pub fn cap(&self, frames: &ReadingFrames, face: Face) -> Region {
        let window = square([0.0; 2], CAP_REACH);
        Region::better(both_exposures(frames, &self.cameras, face, &window), self.ratio)
    }
}

/// The lower camera, then the top one.
pub(crate) fn cameras(frames: &ReadingFrames, calibration: &Calibration) -> [Projection; 2] {
    [(false, &frames.lower), (true, &frames.top)]
        .map(|(top, shots)| Projection::new(calibration, top, &shots.long))
}

/// Measures a window of a face in both exposures of its camera.
fn both_exposures(
    frames: &ReadingFrames,
    cameras: &[Projection; 2],
    face: Face,
    window: &Window,
) -> [Patch; 2] {
    let top = seen_from_top(face);
    let shots: &Shots = if top { &frames.top } else { &frames.lower };
    let axes = Axes::of(face);
    [&shots.short, &shots.long].map(|p| Patch::new(p, &cameras[usize::from(top)], &axes, window))
}

impl Region {
    fn better([short, long]: [Patch; 2], ratio: f32) -> Self {
        let (patch, k) = if long.clipped < MOST_CLIPPED { (long, 1.0 / ratio) } else { (short, 1.0) };
        Region {
            rgb: patch.rgb.map(|c| c * k),
            noise: patch.noise * k,
            level: sum(patch.rgb),
            kept: patch.kept,
            glare: patch.glare * k,
        }
    }
}

/// Compares the two exposures wherever both are well exposed.
fn measured_ratio(both: &[[Patch; 2]]) -> Option<f32> {
    let mut ratios: Vec<f32> = both
        .iter()
        .filter(|[short, long]| long.clipped < 0.05 && sum(short.rgb) > 0.06 && short.kept > 0.3)
        .map(|[short, long]| sum(long.rgb) / sum(short.rgb))
        .collect();
    if ratios.len() < 5 {
        return None;
    }
    let at = ratios.len() / 2;
    Some(*ratios.select_nth_unstable_by(at, f32::total_cmp).1).filter(|r| *r >= 1.0)
}
