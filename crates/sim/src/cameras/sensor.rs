//! Turns linear light into the picture a real sensor would give: exposure, noise, clipping and 8 bits.

use std::sync::LazyLock;

/// A small fast random number generator. Pictures only need noise that looks random.
pub struct Noise(u64);

impl Noise {
    pub fn new(seed: u64) -> Self {
        let mut n = Noise(seed ^ 0x9E37_79B9_7F4A_7C15);
        n.next();
        n
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Between 0 and 1.
    pub fn share(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Normally distributed, with a spread of 1.
    fn normal(&mut self) -> f32 {
        let r = (-2.0 * self.share().max(1e-6).ln()).sqrt();
        r * (std::f32::consts::TAU * self.share()).cos()
    }
}

const TABLE: usize = 1 << 16;

/// Ready-made normal noise. Each row starts at a random place in it.
static NORMAL: LazyLock<Vec<f32>> = LazyLock::new(|| {
    let mut n = Noise::new(1);
    (0..TABLE).map(|_| n.normal()).collect()
});

const STEPS: usize = 4096;

/// 8-bit sRGB for each of `STEPS` levels of linear light.
static ENCODE: LazyLock<Vec<u8>> = LazyLock::new(|| {
    (0..=STEPS)
        .map(|i| {
            let c = i as f32 / STEPS as f32;
            let s = if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
            (s * 255.0).round() as u8
        })
        .collect()
});

/// How bright a white sticker at the front is after one second at gain 1, where 1 is the brightest
/// the sensor can show.
pub const SENSITIVITY: f32 = 155.0;
/// Noise of a pixel in the dark, and the part that grows with light, both at gain 1.
const DARK_NOISE: f32 = 0.0035;
const LIGHT_NOISE: f32 = 0.000_25;
/// Slow color blotches that averaging over a sticker doesn't remove, and their size in pixels.
const BLOTCH_NOISE: f32 = 0.0022;
const BLOTCH_SIZE: usize = 48;

/// One exposure of a picture, developed a few rows at a time.
pub struct Exposure {
    /// From linear light to the sensor's scale.
    factor: f32,
    gain: f32,
    seed: u64,
    blotches: Vec<[f32; 3]>,
    across: usize,
}

impl Exposure {
    pub fn new(micros: f32, gain: f32, seed: u64, width: usize, height: usize) -> Self {
        let mut noise = Noise::new(seed);
        let across = width / BLOTCH_SIZE + 2;
        let down = height / BLOTCH_SIZE + 2;
        let size = BLOTCH_NOISE * gain;
        let blotches = (0..across * down).map(|_| [(); 3].map(|()| noise.normal() * size)).collect();
        Exposure { factor: micros * 1e-6 * gain * SENSITIVITY, gain, seed, blotches, across }
    }

    /// Writes one row as 8-bit sRGB.
    pub fn develop(&self, y: usize, light: &[[f32; 3]], out: &mut [u8]) {
        let normal: &[f32] = &NORMAL;
        let encode: &[u8] = &ENCODE;
        let mut at =
            Noise::new(self.seed ^ (y as u64 + 1).wrapping_mul(0x2545_F491_4F6C_DD1D)).next() as usize;
        let (dark, grow) = ((DARK_NOISE * self.gain).powi(2), LIGHT_NOISE * self.gain);
        let step = 1.0 / BLOTCH_SIZE as f32;
        let (row, down) = (y / BLOTCH_SIZE, (y % BLOTCH_SIZE) as f32 * step);
        let blotch = |col: usize, i: usize| {
            let a = self.blotches[row * self.across + col][i];
            let b = self.blotches[(row + 1) * self.across + col][i];
            a + (b - a) * down
        };
        for (block, (light, out)) in
            light.chunks(BLOTCH_SIZE).zip(out.chunks_mut(BLOTCH_SIZE * 3)).enumerate()
        {
            let left: [f32; 3] = std::array::from_fn(|i| blotch(block, i));
            let slope: [f32; 3] = std::array::from_fn(|i| (blotch(block + 1, i) - left[i]) * step);
            for (x, (light, out)) in light.iter().zip(out.as_chunks_mut::<3>().0).enumerate() {
                for i in 0..3 {
                    let signal = light[i] * self.factor;
                    let spread = (dark + grow * signal.min(1.0)).sqrt();
                    at = at.wrapping_add(1);
                    let value = signal + spread * normal[at % TABLE] + left[i] + slope[i] * x as f32;
                    out[i] = encode[(value.clamp(0.0, 1.0) * STEPS as f32) as usize];
                }
            }
        }
    }
}

/// Softens a row the way a lens does.
pub fn soften_row(row: &mut [[f32; 3]]) {
    let mut before = row[0];
    for x in 0..row.len() {
        let here = row[x];
        let after = row[(x + 1).min(row.len() - 1)];
        row[x] = std::array::from_fn(|i| soften(before[i], here[i], after[i]));
        before = here;
    }
}

pub fn soften(before: f32, here: f32, after: f32) -> f32 {
    here * 0.56 + (before + after) * 0.22
}
