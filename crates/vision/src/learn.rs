//! Learns the colors and the light from a solved cube.

use twist_cube::Face;

use crate::color::Look;
use crate::reading::too_dark;
use crate::sample::{Regions, sum};
use crate::{Calibration, ReadingFrames, Unreadable};

/// Ordinary cube colors, in the order U R F D L B.
///
/// On a solved cube each color is seen in one light only, so a picture can't tell a dark color from a
/// dim light. These decide how bright each color counts as, and guard against learning from a cube that
/// was put in the wrong way round.
const ORDINARY: [[f32; 3]; 6] = [
    [0.80, 0.80, 0.80],
    [0.45, 0.03, 0.03],
    [0.03, 0.32, 0.09],
    [0.80, 0.60, 0.04],
    [0.78, 0.15, 0.03],
    [0.02, 0.08, 0.36],
];

/// Stickers on one face of a solved cube differ by less than this.
const SAME: f32 = 0.07;
/// Different colors differ by more than this.
const DIFFERENT: f32 = 0.055;

pub fn learn_colors(frames: &ReadingFrames, calibration: &Calibration) -> Result<Calibration, Unreadable> {
    let regions = Regions::measure(frames, calibration);
    let hidden = |s: usize| regions.windows[s].is_none();
    if too_dark(frames, &regions, |s| !hidden(s)) {
        return Err(Unreadable::TooDark);
    }

    let mut tones = [[0.0f32; 3]; 6];
    let mut brightness = vec![1.0f32; 54];
    for face in Face::ALL {
        let first = face.index() * 9;
        let seen: Vec<usize> = (first..first + 9).filter(|s| !hidden(*s)).collect();
        if seen.len() < 5 {
            return Err(Unreadable::Unsure);
        }
        let tone = &mut tones[face.index()];
        // The middle one of each channel, so that glare on a few stickers doesn't matter.
        for (i, tone) in tone.iter_mut().enumerate() {
            let share = |s: &usize| {
                let rgb = regions.stickers[*s].rgb;
                rgb[i] / sum(rgb).max(1e-6)
            };
            let mut shares: Vec<f32> = seen.iter().map(share).collect();
            shares.sort_unstable_by(f32::total_cmp);
            *tone = shares[shares.len() / 2];
        }
        let total = sum(*tone).max(1e-6);
        tone.iter_mut().for_each(|t| *t /= total);
        let mean = Look::new(*tone);
        if seen.iter().any(|s| Look::new(regions.stickers[*s].rgb).tone_distance(&mean) > SAME) {
            return Err(Unreadable::Unsure);
        }
        let ordinary = sum(ORDINARY[face.index()]);
        let light: Vec<(usize, f32)> =
            seen.iter().map(|s| (s % 9, sum(regions.stickers[*s].rgb) / ordinary)).collect();
        for i in 0..9 {
            let known = light.iter().find(|(at, _)| *at == i).map(|(_, l)| *l);
            brightness[first + i] = known.unwrap_or_else(|| guess(&light, i));
        }
    }

    let looks = tones.map(Look::new);
    let apart = |a: usize, b: usize| looks[a].tone_distance(&looks[b]);
    let distinct = (0..6).all(|a| (0..a).all(|b| apart(a, b) > DIFFERENT));
    if !distinct || !in_place(&looks) {
        return Err(Unreadable::Unsure);
    }

    let average = brightness.iter().sum::<f32>() / 54.0;
    brightness.iter_mut().for_each(|b| *b /= average);
    Ok(Calibration {
        faces: calibration.faces,
        references: std::array::from_fn(|f| tones[f].map(|c| c * sum(ORDINARY[f]))),
        brightness,
        hidden: calibration.hidden.clone(),
        exposure_ratio: regions.ratio,
    })
}

/// The light at a place that can't be seen, from a slope through the ones that can.
fn guess(light: &[(usize, f32)], at: usize) -> f32 {
    let spot = |i: usize| [(i % 3) as f32 - 1.0, (i / 3) as f32 - 1.0];
    let count = light.len() as f32;
    let mean = light.iter().map(|(_, l)| l.max(1e-6).ln()).sum::<f32>() / count;
    // Slopes across and down barely affect each other here, so a few rounds settle them.
    let mut slope = [0.0f32; 2];
    let mut level = mean;
    for _ in 0..50 {
        for axis in 0..2 {
            let (mut top, mut bottom) = (0.0, 0.0);
            for (i, l) in light {
                let p = spot(*i);
                let left = l.max(1e-6).ln() - level - slope[1 - axis] * p[1 - axis];
                top += left * p[axis];
                bottom += p[axis] * p[axis];
            }
            slope[axis] = if bottom > 0.0 { top / bottom } else { 0.0 };
        }
        let leaning = light.iter().map(|(i, _)| slope[0] * spot(*i)[0] + slope[1] * spot(*i)[1]);
        level = mean - leaning.sum::<f32>() / count;
    }
    let p = spot(at);
    (level + slope[0] * p[0] + slope[1] * p[1]).exp()
}

/// Whether each face looks more like its own ordinary color than any other order would explain.
fn in_place(looks: &[Look; 6]) -> bool {
    let ordinary = ORDINARY.map(Look::new);
    let miss = |face: usize, color: usize| looks[face].tone_distance(&ordinary[color]).powi(2);
    // The best total for every set of colors used by the first faces.
    let mut best = [f32::INFINITY; 64];
    best[0] = 0.0;
    for used in 0..63usize {
        let face = used.count_ones() as usize;
        for color in (0..6).filter(|c| used >> c & 1 == 0) {
            let next = used | 1 << color;
            best[next] = best[next].min(best[used] + miss(face, color));
        }
    }
    let own: f32 = (0..6).map(|f| miss(f, f)).sum();
    own <= best[63] + 1e-6
}
