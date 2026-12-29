//! Whether a camera sees anything at all, without knowing what it looks at.

use crate::sample::LINEAR;
use crate::{Picture, ReadingFrames};

const ACROSS: usize = 16;
const DOWN: usize = 9;

/// What a long exposure shows, as shares of the brightest that a picture can be.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glow {
    /// How bright it is on average.
    pub level: f32,
    /// How much brighter the brightest part is than the darkest. Parts are large, so noise doesn't count.
    pub contrast: f32,
}

/// The mean of `scale` over each part of a picture. Empty if there is no picture.
fn parts_of(picture: &Picture, scale: &[f32; 256]) -> Vec<f32> {
    let (width, height) = (picture.width as usize, picture.height as usize);
    let mut parts = [(0.0f32, 0u32); ACROSS * DOWN];
    for (y, row) in picture.rgb.chunks_exact((3 * width).max(1)).enumerate() {
        for (x, pixel) in row.as_chunks::<3>().0.iter().enumerate() {
            let (sum, count) = &mut parts[y * DOWN / height * ACROSS + x * ACROSS / width];
            *sum += pixel.iter().map(|c| scale[usize::from(*c)]).sum::<f32>();
            *count += 3;
        }
    }
    let seen = parts.into_iter().filter(|(_, count)| *count > 0);
    seen.map(|(sum, count)| sum / count as f32).collect()
}

fn glow_of(picture: &Picture) -> Glow {
    let parts = parts_of(picture, &std::array::from_fn(|level| level as f32 / 255.0));
    if parts.is_empty() {
        return Glow::default();
    }
    let brightest = parts.iter().copied().fold(0.0, f32::max);
    let darkest = parts.iter().copied().fold(1.0, f32::min);
    Glow { level: parts.iter().sum::<f32>() / parts.len() as f32, contrast: brightest - darkest }
}

/// A part of a picture whose light changes by more than this has something else in it. Noise in so large a part
/// is far less.
const MOVED: f32 = 0.012;

/// What the machine looks like in general, to notice when something in it moves.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene([Vec<f32>; 2]);

impl Scene {
    pub fn of(frames: &ReadingFrames) -> Self {
        Scene([&frames.top, &frames.lower].map(|shots| parts_of(&shots.long, &LINEAR)))
    }

    /// Both must have been taken in the same light.
    pub fn moved_since(&self, before: &Scene) -> bool {
        let (now, then) = (self.0.iter().flatten(), before.0.iter().flatten());
        now.zip(then).any(|(a, b)| (a - b).abs() > MOVED)
    }
}

/// For the top and the lower camera.
pub fn glow(frames: &ReadingFrames) -> [Glow; 2] {
    [&frames.top, &frames.lower].map(|shots| glow_of(&shots.long))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_picture_has_no_contrast() {
        let picture = |rgb: Vec<u8>| Picture { width: 32, height: 18, rgb: rgb.into() };
        let gray = glow_of(&picture(vec![51; 32 * 18 * 3]));
        assert!((gray.level - 0.2).abs() < 1e-6 && gray.contrast.abs() < 1e-6, "{gray:?}");
        let mut half = vec![0; 32 * 18 * 3];
        half[..32 * 9 * 3].fill(255);
        let half = glow_of(&picture(half));
        assert!((half.level - 0.5).abs() < 0.01 && half.contrast == 1.0, "{half:?}");
        assert_eq!(glow_of(&Picture { width: 0, height: 0, rgb: [].into() }), Glow::default());
    }
}
