//! Finds the white balance while the colors are learned, from what is white in the pictures anyway.
//!
//! Light strips differ, and in a picture that is far too red or blue, a dim color has little left to be measured
//! by. The learned colors themselves work with any balance.

use twist_vision::{Picture, ReadingFrames};

/// Off by less than this, nothing is gained.
const FINE: f32 = 0.05;
/// Off by less than this, the colors can be learned.
const FAIR: f32 = 0.1;
/// Beyond this, something else is wrong.
const MOST: f32 = 2.5;
/// Parts of the picture that are looked at, across and down.
const ACROSS: usize = 48;
const DOWN: usize = 27;

/// How far off a balance is under which white comes out like this. The gains must change by these factors.
fn needed([r, g, b]: [f32; 3]) -> [f32; 2] {
    [g / r.max(1e-6), g / b.max(1e-6)]
}

fn is_off(by: [f32; 2], more_than: f32) -> bool {
    by.iter().any(|f| (f - 1.0).abs() > more_than)
}

/// The gains that make this white really white. `None` if it's white enough.
pub(crate) fn better(balance: [f32; 2], white: [f32; 3]) -> Option<[f32; 2]> {
    changed(balance, needed(white), FINE)
}

/// A first guess from pictures of anything: the machine's own plates are white, and the brightest thing around.
pub(crate) fn guess(balance: [f32; 2], frames: &ReadingFrames) -> Option<[f32; 2]> {
    let mut parts: Vec<[f32; 3]> =
        [&frames.top.short, &frames.lower.short].into_iter().flat_map(parts_of).collect();
    // One in 20, by the least of the three. Colored things have little of one of them.
    parts.sort_by(|a, b| least(b).total_cmp(&least(a)));
    parts.truncate(parts.len().div_ceil(20));
    let sum = parts.iter().fold([0.0; 3], |sum, p| std::array::from_fn(|i| sum[i] + p[i]));
    if least(&sum) <= 0.0 {
        return None;
    }
    changed(balance, needed(sum), FAIR)
}

fn changed(balance: [f32; 2], by: [f32; 2], at_least: f32) -> Option<[f32; 2]> {
    let new = [0, 1].map(|i| balance[i] * by[i]);
    let sound = new.iter().all(|g| (1.0 / MOST..=MOST).contains(g));
    (is_off(by, at_least) && sound).then_some(new)
}

fn least(light: &[f32; 3]) -> f32 {
    light[0].min(light[1]).min(light[2])
}

/// The mean linear light of each part that isn't cut off.
fn parts_of(picture: &Picture) -> Vec<[f32; 3]> {
    let linear: [f32; 256] = std::array::from_fn(|i| {
        let s = i as f32 / 255.0;
        if s <= 0.040_45 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    });
    let (width, height) = (picture.width as usize, picture.height as usize);
    let mut parts = vec![([0.0f32; 3], 0u32, false); ACROSS * DOWN];
    for (y, row) in picture.rgb.chunks_exact((3 * width).max(1)).enumerate().take(height) {
        for (x, pixel) in row.as_chunks::<3>().0.iter().enumerate() {
            let (sum, count, cut) = &mut parts[y * DOWN / height * ACROSS + x * ACROSS / width];
            (0..3).for_each(|i| sum[i] += linear[usize::from(pixel[i])]);
            *count += 1;
            *cut |= pixel.iter().any(|c| *c > 249);
        }
    }
    let whole = parts.into_iter().filter(|(_, count, cut)| *count > 0 && !cut);
    whole.map(|(sum, count, _)| sum.map(|c| c / count as f32)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use twist_vision::Shots;

    #[test]
    fn white_comes_out_white() {
        let warm = [1.4, 1.0, 0.7];
        let new = better([1.0, 1.0], warm).unwrap();
        assert!((new[0] * warm[0] - 1.0).abs() < 1e-5 && (new[1] * warm[2] - 1.0).abs() < 1e-5);
        assert_eq!(better([1.0, 1.0], [0.80, 0.82, 0.82]), None);
        assert_eq!(better([1.0, 1.0], [0.1, 1.0, 1.0]), None, "that isn't white");
    }

    #[test]
    fn colored_things_dont_count() {
        // Mostly red, with a white plate that is a little too blue.
        let (width, height) = (480, 270);
        let rgb =
            (0..width * height).flat_map(|i| if i % width < 60 { [150, 170, 200] } else { [230, 20, 20] });
        let picture = Picture { width: width as u32, height: height as u32, rgb: rgb.collect() };
        let shots = Shots { short: picture.clone(), long: picture };
        let new = guess([1.0; 2], &ReadingFrames { top: shots.clone(), lower: shots }).unwrap();
        assert!(new[0] > 1.1 && new[1] < 0.8, "{new:?}");
    }
}
