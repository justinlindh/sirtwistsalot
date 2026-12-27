//! Distances between colors.

use crate::sample::sum;

/// Weight of brightness next to hue and saturation. Light varies too much to trust it far.
const BRIGHTNESS_WEIGHT: f32 = 0.05;
/// Softens the dark channels, where noise and reflections matter most.
const SOFTEN: f32 = 0.02;

/// A color as three numbers for hue and saturation, and one for brightness.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    tone: [f32; 3],
    brightness: f32,
}

impl Look {
    pub fn new(rgb: [f32; 3]) -> Self {
        let total = sum(rgb).max(1e-6);
        Look { tone: rgb.map(|c| (c.max(0.0) / total + SOFTEN).cbrt()), brightness: total.ln() }
    }

    /// Distance by hue and saturation alone.
    pub fn tone_distance(&self, other: &Look) -> f32 {
        self.tone.iter().zip(other.tone).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt()
    }

    pub fn distance(&self, other: &Look) -> f32 {
        let brighter = (self.brightness - other.brightness).clamp(-2.0, 2.0) * BRIGHTNESS_WEIGHT;
        self.tone_distance(other).hypot(brighter)
    }

    /// How many times as bright this is.
    pub fn brighter_than(&self, other: &Look) -> f32 {
        (self.brightness - other.brightness).exp()
    }
}
