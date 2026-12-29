//! Pixels as they come from the camera, for reading and for the live picture.

use std::borrow::Cow;
use std::sync::LazyLock;

use crate::wire::{HEIGHT, WIDTH};

/// A picture of [`WIDTH`] × [`HEIGHT`] in the camera's own memory.
#[derive(Clone, Copy)]
pub struct Pixels<'a> {
    pub bytes: &'a [u8],
    /// Bytes from one row to the next.
    pub stride: usize,
    /// Bytes from one pixel to the next: red, green, blue, and one that means nothing if there are four.
    pub step: usize,
}

const HALF_WIDTH: usize = WIDTH / 2;
const HALF_HEIGHT: usize = HEIGHT / 2;
const QUALITY: u8 = 82;

impl<'a> Pixels<'a> {
    pub fn is_whole(&self) -> bool {
        self.step >= 3 && self.stride >= WIDTH * self.step && self.bytes.len() >= self.stride * HEIGHT
    }

    fn row(&self, y: usize) -> &'a [u8] {
        &self.bytes[y * self.stride..][..WIDTH * self.step]
    }

    /// Without any gaps. Not copied if there are none.
    pub fn packed(&self) -> Cow<'a, [u8]> {
        if self.step == 3 && self.stride == WIDTH * 3 {
            return Cow::Borrowed(&self.bytes[..self.stride * HEIGHT]);
        }
        let mut out = Vec::with_capacity(WIDTH * HEIGHT * 3);
        for y in 0..HEIGHT {
            out.extend(self.row(y).chunks_exact(self.step).flat_map(|p| [p[0], p[1], p[2]]));
        }
        Cow::Owned(out)
    }

    /// How much fine detail there is in the middle. Sharper is higher.
    pub fn sharpness(&self) -> f32 {
        let (mut sum, mut count) = (0u64, 0u64);
        for y in (HEIGHT / 4..HEIGHT * 3 / 4).step_by(4) {
            let row = &self.row(y)[WIDTH / 4 * self.step..WIDTH * 3 / 4 * self.step];
            let mut before = i64::from(row[1]);
            for green in row.chunks_exact(self.step).map(|p| i64::from(p[1])) {
                sum += (green - before).pow(2) as u64;
                before = green;
                count += 1;
            }
        }
        sum as f32 / count as f32
    }
}

/// Linear light for each level of sRGB, 0 to 1.
static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let s = i as f32 / 255.0;
        if s <= 0.040_45 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    })
});

fn encode(light: f32) -> u8 {
    let c = light.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round() as u8
}

/// Chooses the exposure that is the better one to look at, and brightens a dark picture. The sensor's settings
/// belong to reading, so this never touches them.
#[derive(Debug)]
pub struct Meter {
    long: bool,
    brighter: f32,
}

/// As bright as the brightest parts should be, and the most that a dark picture is brightened.
const BRIGHT: f32 = 0.7;
const MOST: f32 = 6.0;

impl Meter {
    pub fn new() -> Self {
        Meter { long: true, brighter: 1.0 }
    }

    pub fn wants_long(&self) -> bool {
        self.long
    }

    /// `level` is the light of the brightest parts, `ratio` how much longer the long exposure is.
    fn note(&mut self, level: f32, ratio: f32) {
        if self.long && level > 0.95 {
            self.long = false;
        } else if !self.long && level * ratio < BRIGHT {
            self.long = true;
        }
        let wanted = (BRIGHT / level.max(1e-3)).clamp(1.0, MOST);
        self.brighter += (wanted - self.brighter) * 0.3;
    }

    /// The live picture as JPEG, half as wide and high.
    pub fn develop(&mut self, pixels: &Pixels, ratio: f32) -> Option<Vec<u8>> {
        let scale: [u8; 256] = std::array::from_fn(|i| encode(LINEAR[i] * self.brighter));
        let mut levels = [0u32; 256];
        let mut half = Vec::with_capacity(HALF_WIDTH * HALF_HEIGHT * 3);
        for y in 0..HALF_HEIGHT {
            let (upper, lower) = (pixels.row(2 * y), pixels.row(2 * y + 1));
            for (a, b) in upper.chunks_exact(2 * pixels.step).zip(lower.chunks_exact(2 * pixels.step)) {
                let mean = |i: usize| {
                    let sum = [a[i], a[pixels.step + i], b[i], b[pixels.step + i]].map(u16::from);
                    (sum.iter().sum::<u16>() / 4) as u8
                };
                let pixel = [mean(0), mean(1), mean(2)];
                levels[usize::from(pixel[0].max(pixel[1]).max(pixel[2]))] += 1;
                half.extend(pixel.map(|c| scale[usize::from(c)]));
            }
        }
        // One in 50 may be brighter, such as a reflection.
        let mut left = (HALF_WIDTH * HALF_HEIGHT / 50) as u32;
        let bright = (0..256).rev().find(|i| {
            let here = levels[*i];
            let found = here > left;
            left = left.saturating_sub(here);
            found
        });
        self.note(LINEAR[bright.unwrap_or(0)], ratio);
        let mut jpeg = Vec::with_capacity(64 * 1024);
        jpeg_encoder::Encoder::new(&mut jpeg, QUALITY)
            .encode(&half, HALF_WIDTH as u16, HALF_HEIGHT as u16, jpeg_encoder::ColorType::Rgb)
            .ok()?;
        Some(jpeg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(level: u8, step: usize, stride: usize) -> Vec<u8> {
        let mut bytes = vec![0; stride * HEIGHT];
        for row in bytes.chunks_mut(stride) {
            row[..WIDTH * step].chunks_mut(step).for_each(|p| p[..3].fill(level));
        }
        bytes
    }

    #[test]
    fn gaps_are_left_out() {
        let bytes = flat(90, 4, WIDTH * 4 + 64);
        let pixels = Pixels { bytes: &bytes, stride: WIDTH * 4 + 64, step: 4 };
        assert!(pixels.is_whole());
        let packed = pixels.packed();
        assert!(packed.len() == WIDTH * HEIGHT * 3 && packed.iter().all(|b| *b == 90));

        let bytes = flat(90, 3, WIDTH * 3);
        let pixels = Pixels { bytes: &bytes, stride: WIDTH * 3, step: 3 };
        assert!(matches!(pixels.packed(), Cow::Borrowed(_)));
        assert!(!Pixels { bytes: &bytes[1..], ..pixels }.is_whole());
    }

    #[test]
    fn the_live_picture_is_well_exposed() {
        let look = |meter: &mut Meter, level: u8| {
            let bytes = flat(level, 3, WIDTH * 3);
            let jpeg = meter.develop(&Pixels { bytes: &bytes, stride: WIDTH * 3, step: 3 }, 8.0);
            assert!(jpeg.is_some_and(|j| j.starts_with(&[0xff, 0xd8])));
        };
        let mut meter = Meter::new();
        look(&mut meter, 255);
        assert!(!meter.wants_long(), "too bright");
        look(&mut meter, 200);
        assert!(!meter.wants_long(), "the long one would be too bright");
        look(&mut meter, 60);
        assert!(meter.wants_long(), "too dark");
        (0..20).for_each(|_| look(&mut meter, 80));
        assert!(meter.brighter > 2.0, "{}", meter.brighter);
    }

    #[test]
    fn detail_counts_as_sharp() {
        let flat = flat(90, 3, WIDTH * 3);
        let mut lines = flat.clone();
        lines.chunks_mut(12).for_each(|p| p[..6].fill(200));
        let sharp = |bytes: &[u8]| Pixels { bytes, stride: WIDTH * 3, step: 3 }.sharpness();
        assert!(sharp(&flat) == 0.0 && sharp(&lines) > 100.0);
    }
}
