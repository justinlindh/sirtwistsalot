//! Learns the colors and the light from a solved cube.

use twist_cube::Face;

use crate::color::Look;
use crate::orientation;
use crate::reading::too_dark;
use crate::sample::{Region, Regions, sum};
use crate::{Calibration, ReadingFrames, Unreadable};

/// Ordinary cube colors, in the order U R F D L B.
///
/// They tell which way the cube lies. And on a solved cube each color is seen in one light only, so a
/// picture can't tell a dark color from a dim light. So these decide how bright each color counts as.
const ORDINARY: [[f32; 3]; 6] = [
    [0.80, 0.80, 0.80],
    [0.45, 0.03, 0.03],
    [0.03, 0.32, 0.09],
    [0.80, 0.60, 0.04],
    [0.78, 0.15, 0.03],
    [0.02, 0.08, 0.36],
];

/// Stickers on one face of a solved cube differ by less than this.
const SAME: f32 = 0.09;
/// A color is no further than this from the ordinary one.
const USUAL: f32 = 0.2;
/// Different colors differ by more than this.
const DIFFERENT: f32 = 0.055;

pub fn learn_colors(frames: &ReadingFrames, calibration: &Calibration) -> Result<Calibration, Unreadable> {
    let regions = Regions::measure(frames, calibration);
    let hidden = |s: usize| regions.windows[s].is_none();
    if too_dark(frames, &regions, |s| !hidden(s)) {
        return Err(Unreadable::TooDark);
    }

    let mut tones = [[0.0f32; 3]; 6];
    let mut clean = [[0.0f32; 3]; 54];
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
        for s in seen {
            let (rgb, off) = without_glare(&regions.stickers[s], &mean);
            if off > SAME {
                return Err(Unreadable::Unsure);
            }
            clean[s] = rgb;
        }
    }

    let looks = tones.map(Look::new);
    let apart = |a: usize, b: usize| looks[a].tone_distance(&looks[b]);
    if !(0..6).all(|a| (0..a).all(|b| apart(a, b) > DIFFERENT)) {
        return Err(Unreadable::Unsure);
    }
    let colors = lies(&looks).ok_or(Unreadable::Unsure)?;

    let mut brightness = vec![1.0f32; 54];
    let mut references = [[0.0; 3]; 6];
    for face in Face::ALL {
        let first = face.index() * 9;
        let color = colors[face.index()].index();
        let ordinary = sum(ORDINARY[color]);
        references[color] = tones[face.index()].map(|c| c * ordinary);
        let light: Vec<(usize, f32)> =
            (0..9).filter(|i| !hidden(first + i)).map(|i| (i, sum(clean[first + i]) / ordinary)).collect();
        for i in 0..9 {
            let known = light.iter().find(|(at, _)| *at == i).map(|(_, l)| *l);
            brightness[first + i] = known.unwrap_or_else(|| guess(&light, i));
        }
    }
    let average = brightness.iter().sum::<f32>() / 54.0;
    brightness.iter_mut().for_each(|b| *b /= average);
    Ok(Calibration {
        faces: calibration.faces,
        references,
        brightness,
        hidden: calibration.hidden.clone(),
        exposure_ratio: regions.ratio,
        tips: calibration.tips,
    })
}

/// The light of a sticker with as much glare taken off as brings it closest to its face's color, and how
/// far it is from that color then.
fn without_glare(region: &Region, face: &Look) -> ([f32; 3], f32) {
    let least = region.rgb.into_iter().fold(f32::INFINITY, f32::min);
    let most = region.glare.min(least).max(0.0);
    (0..=8)
        .map(|n| region.rgb.map(|c| c - most * n as f32 / 8.0))
        .map(|rgb| (rgb, Look::new(rgb).tone_distance(face)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((region.rgb, f32::INFINITY))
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

/// The color on each face of a solved cube, for the way of lying that fits the ordinary colors best.
fn lies(looks: &[Look; 6]) -> Option<[Face; 6]> {
    let ordinary = ORDINARY.map(Look::new);
    let miss = |colors: &[Face; 6]| -> [f32; 6] {
        std::array::from_fn(|f| looks[f].tone_distance(&ordinary[colors[f].index()]))
    };
    let total = |colors: &[Face; 6]| miss(colors).iter().map(|m| m * m).sum::<f32>();
    let best = orientation::all()
        .filter_map(|(up, front)| orientation::colors_by_side(up, front))
        .min_by(|a, b| total(a).total_cmp(&total(b)))?;
    miss(&best).iter().all(|m| *m < USUAL).then_some(best)
}
