//! Measures the light that comes from one region of a picture.

use std::sync::LazyLock;

use twist_cube::Face;

use crate::map::{Map, beside_tip, seen_from_top};
use crate::{Calibration, Picture, ReadingFrames, Shots};

/// Linear light for each 8-bit sRGB value.
static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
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
/// Samples along each side of a region.
const GRID: usize = 16;
/// Reach of a region from its middle, as a share of a face.
const REACH: f32 = 0.088;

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
}

impl Patch {
    /// Measures the places that `wanted` accepts within reach of the middle.
    pub fn new(
        picture: &Picture,
        map: &Map,
        middle: [f32; 2],
        reach: f32,
        keep_clipped: bool,
        wanted: impl Fn([f32; 2]) -> bool,
    ) -> Self {
        let mut good: Vec<[f32; 3]> = Vec::with_capacity(GRID * GRID);
        let (mut all, mut clipped) = (0, 0);
        // Differences between neighbors show the noise, whatever the light does across the region.
        let mut steps = [0.0f32; 3];
        let mut pairs = 0;
        for row in 0..GRID {
            let mut last: Option<[f32; 3]> = None;
            for col in 0..GRID {
                let shift = |n: usize| (n as f32 / (GRID - 1) as f32 * 2.0 - 1.0) * reach;
                let place = [middle[0] + shift(col), middle[1] + shift(row)];
                if !wanted(place) {
                    continue;
                }
                all += 1;
                let Some(p) = picture.pixel(map.at(place[0], place[1])) else { continue };
                let cut = p.iter().any(|v| *v >= CLIPPED);
                clipped += usize::from(cut);
                if cut && !keep_clipped {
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
            return Patch { rgb: [0.0; 3], kept: 0.0, clipped, noise };
        }
        // Glare only ever adds light, so the darker part of a sticker shows its color best.
        let mut levels: Vec<f32> = good.iter().map(|c| sum(*c)).collect();
        let at = levels.len() / 6;
        let clean = *levels.select_nth_unstable_by(at, f32::total_cmp).1;
        let range = clean * 0.8 - 6.0 * noise..=clean * 1.2 + 6.0 * noise;
        good.retain(|c| range.contains(&sum(*c)));
        let count = good.len().max(1) as f32;
        let total = good.iter().fold([0.0; 3], |t, c| [t[0] + c[0], t[1] + c[1], t[2] + c[2]]);
        Patch { rgb: total.map(|t| t / count), kept: good.len() as f32 / all, clipped, noise }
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
}

pub(crate) struct Regions {
    pub stickers: Vec<Region>,
    /// How much longer the long exposure really is.
    pub ratio: f32,
}

/// Where the middle of a sticker is on its face.
fn middle(index: usize) -> [f32; 2] {
    [((index % 3) as f32 + 0.5) / 3.0, ((index / 3) as f32 + 0.5) / 3.0]
}

impl Regions {
    pub fn measure(frames: &ReadingFrames, calibration: &Calibration) -> Self {
        let both: Vec<[Patch; 2]> = (0..54)
            .map(|s| {
                let face = Face::ALL[s / 9];
                let shots: &Shots = if seen_from_top(face) { &frames.top } else { &frames.lower };
                let map = Map::new(&calibration.faces[s / 9]);
                [&shots.short, &shots.long]
                    .map(|p| Patch::new(p, &map, middle(s % 9), REACH, false, |at| beside_tip(face, at)))
            })
            .collect();
        let ratio = measured_ratio(&both).unwrap_or(calibration.exposure_ratio.max(1.0));
        let stickers = both
            .into_iter()
            .map(|[short, long]| {
                let (patch, k) = if long.clipped < MOST_CLIPPED { (long, 1.0 / ratio) } else { (short, 1.0) };
                Region {
                    rgb: patch.rgb.map(|c| c * k),
                    noise: patch.noise * k,
                    level: sum(patch.rgb),
                    kept: patch.kept,
                }
            })
            .collect();
        Regions { stickers, ratio }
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
