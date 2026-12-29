//! Notices two cameras whose cables are swapped.
//!
//! The machine looks the same from both cameras, turned by half a turn around an edge of the cube. So swapped
//! cameras show a cube that looks fine but lies another way. Only the lid tells them apart: it carries the upper
//! motor with its tip, so while it's open the top camera can't see that tip. The lower one always sees its own.

use std::sync::Arc;

use twist_cube::{Face, Place, place};
use twist_types::Tips;

use crate::{Calibration, Picture, ReadingFrames, Shots, kinds};

/// What a picture says about the cables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cables {
    Unknown,
    Right,
    /// Both end tips are there and can be told, so a missing one is really missing.
    BothEnds,
    /// Swapped, and the calibration belongs to the cameras as they are plugged in now.
    Swapped,
    /// Swapped since the calibration, which fits as soon as they are taken for each other.
    SwappedSince,
}

/// The place where a swapped camera shows what is really at `face`, and the other way round.
pub fn partner(face: Face) -> Face {
    match face {
        Face::U => Face::D,
        Face::D => Face::U,
        Face::L => Face::F,
        Face::F => Face::L,
        Face::B => Face::R,
        Face::R => Face::B,
    }
}

fn partner_sticker(sticker: usize) -> usize {
    let turn = |[x, y, z]: [i8; 3]| [-z, -y, -x];
    let from = place(sticker);
    let to = Place { cubie: turn(from.cubie), normal: turn(from.normal) };
    (0..54).find(|s| place(*s) == to).unwrap_or(sticker)
}

impl Picture {
    /// Upside down, and not mirrored.
    pub fn half_turn(&self) -> Self {
        let rgb: Arc<[u8]> = self.rgb.as_chunks::<3>().0.iter().rev().flatten().copied().collect();
        Picture { rgb, ..*self }
    }
}

impl ReadingFrames {
    /// The same pictures with each camera taken for the other. Those hang the other way up.
    pub fn exchanged(&self) -> Self {
        let turned = |shots: &Shots| Shots { short: shots.short.half_turn(), long: shots.long.half_turn() };
        ReadingFrames { top: turned(&self.lower), lower: turned(&self.top) }
    }
}

impl Calibration {
    /// The calibration that belongs to [`ReadingFrames::exchanged`].
    pub fn exchanged(&self) -> Self {
        const CORNERS: [usize; 4] = [0, 2, 8, 6];
        let mut new = self.clone();
        for face in Face::ALL {
            for (corner, sticker) in CORNERS.into_iter().enumerate() {
                let to = partner_sticker(face.index() * 9 + sticker);
                let to_corner = CORNERS.iter().position(|c| *c == to % 9).unwrap_or(corner);
                new.faces[to / 9][to_corner] = self.faces[face.index()][corner].map(|c| 1.0 - c);
            }
        }
        for (sticker, light) in self.brightness.iter().enumerate() {
            if let Some(place) = new.brightness.get_mut(partner_sticker(sticker)) {
                *place = *light;
            }
        }
        new.hidden = self.hidden.iter().map(|s| partner_sticker(*s)).collect();
        new.hidden.sort_unstable();
        new
    }
}

/// `seen` is what [`kinds`] says about these pictures. `open` is whether the lid may be open.
pub fn cables(
    seen: &[Option<Tips>; 6],
    frames: &ReadingFrames,
    calibration: &Calibration,
    open: bool,
) -> Cables {
    let ends = |seen: &[Option<Tips>; 6]| [Face::U, Face::D].map(|f| seen[f.motor()].is_some());
    match ends(seen) {
        [true, true] => return Cables::BothEnds,
        [false, true] if open => return Cables::Right,
        [true, false] if open => return Cables::Swapped,
        _ => {}
    }
    if seen.iter().flatten().count() > 1 {
        return Cables::Unknown;
    }
    let other = kinds(&frames.exchanged(), calibration);
    match ends(&other) {
        // So many can't fit by accident where none did before.
        [true, true] if other.iter().flatten().count() >= 5 => Cables::SwappedSince,
        [false, true] if open => Cables::SwappedSince,
        _ => Cables::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exchanging_twice_changes_nothing() {
        for face in Face::ALL {
            assert_eq!(partner(partner(face)), face);
            assert_eq!(partner_sticker(face.index() * 9 + 4), partner(face).index() * 9 + 4);
        }
        let mut stickers: Vec<usize> = (0..54).map(partner_sticker).collect();
        assert!((0..54).all(|s| partner_sticker(stickers[s]) == s));
        stickers.sort_unstable();
        assert!(stickers.into_iter().eq(0..54));
        let picture = Picture { width: 2, height: 1, rgb: vec![1, 2, 3, 4, 5, 6].into() };
        assert_eq!(*picture.half_turn().rgb, [4, 5, 6, 1, 2, 3]);
    }

    /// The design puts both cameras in the same place, seen from the other side.
    #[test]
    fn the_design_fits_itself_exchanged() {
        let calibration = crate::map::tests::exact(crate::map::tests::design());
        let other = calibration.exchanged();
        for (a, b) in calibration.faces.iter().flatten().zip(other.faces.iter().flatten()) {
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3, "{a:?} {b:?}");
        }
    }
}
