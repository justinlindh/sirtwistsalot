//! Whether a camera sees anything at all, without knowing what it looks at.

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

fn glow_of(picture: &Picture) -> Glow {
    let (width, height) = (picture.width as usize, picture.height as usize);
    let mut parts = [(0u64, 0u64); ACROSS * DOWN];
    for (y, row) in picture.rgb.chunks_exact((3 * width).max(1)).enumerate() {
        for (x, pixel) in row.as_chunks::<3>().0.iter().enumerate() {
            let (sum, count) = &mut parts[y * DOWN / height * ACROSS + x * ACROSS / width];
            *sum += pixel.iter().map(|c| u64::from(*c)).sum::<u64>();
            *count += 3;
        }
    }
    let share = |(sum, count): (u64, u64)| sum as f32 / count as f32 / 255.0;
    let seen = || parts.into_iter().filter(|p| p.1 > 0);
    let (sum, count) = seen().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
    if count == 0 {
        return Glow::default();
    }
    let brightest = seen().map(share).fold(0.0, f32::max);
    let darkest = seen().map(share).fold(1.0, f32::min);
    Glow { level: share((sum, count)), contrast: brightest - darkest }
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
