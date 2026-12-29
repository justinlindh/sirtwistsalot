//! Finds out how the cube was put in, from the center caps on its four sides.
//!
//! The rest of the cube serves as a fingerprint. No two ways of putting a cube in show the same stickers in
//! the same places, so photos belong together exactly when their stickers agree.

use twist_cube::Face;

use crate::color::Look;
use crate::design::LEVER_TRAVEL;
use crate::faces;
use crate::kind::stands_back;
use crate::learn::{shade_of, stay_apart};
use crate::map::{Axes, Projection, behind_corners, seen_from_top};
use crate::orientation;
use crate::reading::{overall_gain, through_glare};
use crate::sample::{CAP_REACH, Regions};
use crate::window::square;
use crate::{Calibration, Loading, ReadingFrames};

const SIDES: [Face; 4] = [Face::F, Face::R, Face::B, Face::L];
/// Below this the pictures are too dark to say anything.
const DARK: f32 = 0.02;
/// A sticker or cap is this close to its color, and the next color at least this much further.
const FITS: f32 = 0.13;
const CLEAR_BY: f32 = 0.03;
/// The same for stickers that are only wanted to find out in which shades this cube comes.
const LOOSELY: f32 = 0.2;
/// Brightness next to what a color should have. Darker or brighter things aren't stickers.
const SHADES: std::ops::Range<f32> = 0.2..3.0;
/// Caps whose light differs by less than this look the same.
const ALIKE: f32 = 0.16;
/// The empty machine is mostly white, black and orange. Of the 48 stickers around the centers, 32 have
/// other colors.
const CUBE_FROM: usize = 13;
const EMPTY_TO: usize = 5;
/// Two photos can be compared if they share this many stickers. They show the same if most agree, and
/// something else if few do.
const COMPARABLE: usize = 16;
const SAME: f32 = 0.85;
const OTHER: f32 = 0.6;

type Stickers = [Option<Face>; 54];

#[derive(Clone, Copy, Debug)]
struct Cap {
    /// `None` where no color clearly fits.
    color: Option<Face>,
    /// Its light, evened out over the places.
    tint: [f32; 3],
}

/// What one photo shows.
enum Photo {
    Empty,
    /// Too dark, or too much is covered.
    Unclear,
    /// The caps are `None` where a tip is in the way.
    Cube {
        stickers: Stickers,
        caps: [Option<Cap>; 4],
        /// Caps behind the corners of a face that was left between two positions.
        blocked: [bool; 4],
    },
}

/// Works out from photos how the cube lies in the machine.
///
/// Give it every photo from the moment the lid opens. It adds up what they show for as long as the cube
/// stays put. As soon as the cube is gone or lies another way, everything older is forgotten.
///
/// A face left between two positions can stick out in front of a cap or two. Then the others must do, and
/// all of them must agree.
///
/// Photos with the lever or the lid closed help too: they can't show the caps, but they show that the cube
/// hasn't moved.
#[derive(Clone, Debug, Default)]
pub struct LoadingWatch {
    empty: bool,
    cube: Option<Lying>,
    /// A photo that didn't agree. If the next one agrees with it, the cube was moved.
    other: Option<Lying>,
    /// Whether the last photo showed the cube still in place.
    confirmed: bool,
    /// The cube was gone, or lay another way, since the first photo that showed one.
    moved: bool,
}

/// A cube that hasn't moved.
#[derive(Clone, Debug)]
struct Lying {
    stickers: Stickers,
    caps: [Option<Face>; 4],
    /// All four caps were in view and looked the same.
    alike: bool,
    /// Caps that no photo can show, as long as nobody straightens the face in front of them.
    blocked: [bool; 4],
}

impl LoadingWatch {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn add(&mut self, frames: &ReadingFrames, calibration: &Calibration) {
        self.add_photo(photo(frames, calibration));
    }

    fn add_photo(&mut self, photo: Photo) {
        self.confirmed = false;
        let seen = match photo {
            Photo::Empty => {
                *self = LoadingWatch { empty: true, moved: true, ..Self::default() };
                return;
            }
            Photo::Unclear => {
                self.empty = false;
                return;
            }
            Photo::Cube { stickers, caps, blocked } => Lying::new(stickers, caps, blocked),
        };
        self.empty = false;
        let Some(cube) = &mut self.cube else {
            self.cube = Some(seen);
            self.confirmed = true;
            return;
        };
        match cube.agreement(&seen) {
            Some(share) if share >= SAME => {
                cube.merge(&seen);
                self.other = None;
                self.confirmed = true;
            }
            Some(share) if share < OTHER => {
                (self.cube, self.other, self.confirmed, self.moved) = (Some(seen), None, true, true);
            }
            Some(_) => {
                // Perhaps a hand, or perhaps someone turned a face.
                let again = self.other.as_ref().and_then(|o| o.agreement(&seen)).is_some_and(|s| s >= SAME);
                if again {
                    (self.cube, self.other, self.confirmed) = (Some(seen), None, true);
                } else {
                    self.other = Some(seen);
                }
            }
            None => {}
        }
    }

    /// Whether the cube lies as it did in the first photo that showed one, as far as the last photo can tell.
    ///
    /// Any other way of putting it in moves all of its corners and edges. A corner then agrees in two stickers at
    /// most and an edge in one, which is less than `OTHER`. So somebody who only turns a layer doesn't count.
    pub fn stayed(&self) -> bool {
        self.confirmed && !self.moved
    }

    /// Whether layers between two positions hide so many caps that no photo can show how the cube lies.
    pub fn is_crooked(&self) -> bool {
        self.cube.as_ref().is_some_and(|c| (0..4).all(|i| c.blocked[i] || c.blocked[(i + 1) % 4]))
    }

    /// `Unclear` until all four caps have been seen, and whenever the last photo couldn't confirm that the
    /// cube is still where it was.
    pub fn result(&self) -> Loading {
        if self.empty {
            return Loading::Empty;
        }
        match &self.cube {
            Some(cube) if self.confirmed => cube.lies(),
            _ => Loading::Unclear,
        }
    }
}

impl Lying {
    fn new(stickers: Stickers, caps: [Option<Cap>; 4], blocked: [bool; 4]) -> Self {
        let far = |a: &Cap, b: &Cap| (0..3).map(|i| (a.tint[i] - b.tint[i]).powi(2)).sum::<f32>().sqrt();
        let in_view: Vec<Cap> = caps.iter().flatten().copied().collect();
        let alike = in_view.len() == 4 && in_view.iter().all(|a| in_view.iter().all(|b| far(a, b) < ALIKE));
        Lying { stickers, caps: caps.map(|c| c.and_then(|c| c.color)), alike, blocked }
    }

    /// The share of stickers that are the same in both. `None` if they share too few.
    fn agreement(&self, other: &Lying) -> Option<f32> {
        let both = || self.stickers.iter().zip(&other.stickers).filter(|(a, b)| a.is_some() && b.is_some());
        let shared = both().count();
        (shared >= COMPARABLE).then(|| both().filter(|(a, b)| a == b).count() as f32 / shared as f32)
    }

    fn merge(&mut self, newer: &Lying) {
        for (old, new) in self.stickers.iter_mut().zip(newer.stickers) {
            *old = new.or(*old);
        }
        for (old, new) in self.caps.iter_mut().zip(newer.caps) {
            *old = match (*old, new) {
                // One of them is wrong, so wait for another look.
                (Some(a), Some(b)) if a != b => None,
                (a, b) => b.or(a),
            };
        }
        self.alike |= newer.alike;
        self.blocked = newer.blocked;
    }

    fn lies(&self) -> Loading {
        let every = self.caps.iter().zip(self.blocked).all(|(cap, blocked)| cap.is_some() || blocked);
        let known: Vec<Face> = self.caps.iter().flatten().copied().collect();
        if self.alike || (every && known.len() > 1 && known.iter().all(|c| *c == known[0])) {
            return Loading::SameCaps;
        }
        // Two caps beside each other settle it, but every cap that can be seen must agree.
        if !every || (0..4).all(|i| self.caps[i].is_none() || self.caps[(i + 1) % 4].is_none()) {
            return Loading::Unclear;
        }
        let fits = |(up, front): &(Face, Face)| {
            orientation::colors_by_side(*up, *front).is_some_and(|colors| {
                let expected = SIDES.map(|side| colors[side.index()]);
                self.caps.iter().zip(expected).all(|(cap, color)| cap.is_none_or(|c| c == color))
            })
        };
        orientation::all().find(fits).map_or(Loading::Unclear, |(up, front)| Loading::Seen { up, front })
    }
}

fn photo(frames: &ReadingFrames, calibration: &Calibration) -> Photo {
    if frames.top.long.bright_end().max(frames.lower.long.bright_end()) < DARK {
        return Photo::Unclear;
    }
    let back = |face: Face, camera: &Projection| {
        let shots = if seen_from_top(face) { &frames.top } else { &frames.lower };
        SIDES.contains(&face) && stands_back(shots, camera, face, calibration)
    };
    let regions = Regions::measure_with(frames, calibration, &[0.0; 6], |face, camera| {
        if back(face, camera) { LEVER_TRAVEL } else { 0.0 }
    });
    let references = calibration.references.map(Look::new);
    let place = |s: usize| calibration.brightness.get(s).copied().unwrap_or(1.0).max(0.01);
    let corrected: Vec<[f32; 3]> =
        regions.stickers.iter().enumerate().map(|(s, r)| r.rgb.map(|c| c / place(s))).collect();
    let gain = overall_gain(&corrected, &references, |s| regions.windows[s].is_some());
    let name = |rgb: [f32; 3], glare: f32, light: f32, references: &[Look; 6], fits: f32| -> Option<Face> {
        let distances = through_glare(rgb.map(|c| c / (light * gain)), glare / (light * gain), references);
        let best =
            Face::ALL.into_iter().min_by(|a, b| distances[a.index()].total_cmp(&distances[b.index()]))?;
        let next = Face::ALL.into_iter().filter(|f| *f != best).map(|f| distances[f.index()]);
        let near = distances[best.index()];
        let shade = Look::new(rgb.map(|c| c / (light * gain))).brighter_than(&references[best.index()]);
        (near < fits && next.fold(f32::INFINITY, f32::min) > near + CLEAR_BY && SHADES.contains(&shade))
            .then_some(best)
    };
    let name_all = |references: &[Look; 6], fits: f32| -> Stickers {
        std::array::from_fn(|s| {
            regions.windows[s].as_ref()?;
            name(regions.stickers[s].rgb, regions.stickers[s].glare, place(s), references, fits)
        })
    };

    let stickers = name_all(&references, FITS);
    let colorful = stickers.iter().flatten().filter(|c| !matches!(c, Face::U | Face::L)).count();
    if colorful <= EMPTY_TO {
        return Photo::Empty;
    }
    if colorful < CUBE_FROM {
        return Photo::Unclear;
    }
    // The stickers are taken as if every face were square, which does for comparing photos. But the corners
    // of a face that is far off can hide a cap.
    let pose = faces::pose(frames, calibration).map(|face| face.unwrap_or(0.0));
    let blocked = SIDES.map(|face| {
        let eye = regions.cameras[usize::from(seen_from_top(face))].position;
        let corner = |[u, v]: [f32; 2]| behind_corners(Axes::of(face).place(u, v, 0.0), eye, &pose);
        square([0.0; 2], CAP_REACH).into_iter().any(corner)
    });
    let in_view = |face: &Face| !blocked[SIDES.iter().position(|f| f == face).unwrap_or(0)];
    // A cube in unusual shades shows by its stickers what its caps look like.
    let own = own_colors(&regions, &name_all(&references, LOOSELY), calibration)
        .and_then(|own| own_colors(&regions, &name_all(&own, LOOSELY), calibration));
    let caps = SIDES.map(|face| {
        (in_view(&face) && back(face, &regions.cameras[usize::from(seen_from_top(face))])).then(|| {
            let cap = regions.cap(frames, face);
            let light = place(face.index() * 9 + 4);
            Cap {
                color: name(cap.rgb, cap.glare, light, &references, FITS)
                    .or_else(|| name(cap.rgb, cap.glare, light, own.as_ref()?, FITS)),
                tint: cap.rgb.map(|c| (c / (light * gain)).max(0.0).cbrt()),
            }
        })
    });
    Photo::Cube { stickers, caps, blocked }
}

/// The colors as this cube shows them, from the stickers that could be named. The others stay as they were
/// learned. `None` if two of them would be too alike.
fn own_colors(regions: &Regions, stickers: &Stickers, calibration: &Calibration) -> Option<[Look; 6]> {
    let references: [[f32; 3]; 6] = std::array::from_fn(|c| {
        let usual = calibration.references[c];
        let own =
            stickers.iter().zip(&regions.stickers).filter(|(name, _)| name.is_some_and(|f| f.index() == c));
        shade_of(own.map(|(_, region)| region), usual).unwrap_or(usual)
    });
    stay_apart(&references).then(|| references.map(Look::new))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cube of made-up stickers that differ with the seed, and the caps of an orientation.
    fn cube(seed: usize, up: Face, front: Face, seen: [bool; 4]) -> Photo {
        let stickers = std::array::from_fn(|s| Some(Face::ALL[(s * 7 + seed * (s % 5 + 1)) % 6]));
        let [_, r, f, _, l, b] = orientation::colors_by_side(up, front).unwrap();
        let mut caps = [f, r, b, l].map(|c| {
            Some(Cap {
                color: Some(c),
                tint: std::array::from_fn(|i| if c.index() % 3 == i { 1.0 } else { c.index() as f32 / 6.0 }),
            })
        });
        caps.iter_mut().zip(seen).for_each(|(c, seen)| *c = c.filter(|_| seen));
        Photo::Cube { stickers, caps, blocked: [false; 4] }
    }

    const ALL: [bool; 4] = [true; 4];
    const NONE: [bool; 4] = [false; 4];

    fn watch(photos: impl IntoIterator<Item = Photo>) -> LoadingWatch {
        let mut watch = LoadingWatch::new();
        photos.into_iter().for_each(|p| watch.add_photo(p));
        watch
    }

    #[test]
    fn photos_that_each_miss_a_side_add_up() {
        let (up, front) = (Face::L, Face::D);
        let mut w = watch([cube(1, up, front, [false, true, true, true])]);
        assert_eq!(w.result(), Loading::Unclear);
        w.add_photo(cube(1, up, front, [true, true, false, false]));
        assert_eq!(w.result(), Loading::Seen { up, front });
        // The lever closes over the caps.
        w.add_photo(cube(1, up, front, NONE));
        assert_eq!(w.result(), Loading::Seen { up, front });
    }

    #[test]
    fn a_cube_put_back_another_way_replaces_the_old_one() {
        let old = || cube(1, Face::U, Face::F, ALL);
        let new = |seen| cube(2, Face::U, Face::R, seen);
        // Seen empty in between, a hand in between, or nothing in between.
        for between in [Some(Photo::Empty), Some(Photo::Unclear), None] {
            let mut w = watch([old()]);
            between.into_iter().for_each(|p| w.add_photo(p));
            w.add_photo(new([true, false, false, false]));
            assert_eq!(w.result(), Loading::Unclear, "old sides must not fill in for new ones");
            w.add_photo(new(ALL));
            assert_eq!(w.result(), Loading::Seen { up: Face::U, front: Face::R });
        }
    }

    #[test]
    fn a_covered_cube_counts_only_once_it_is_seen_again() {
        let mut w = watch([cube(1, Face::U, Face::F, ALL), Photo::Unclear]);
        assert_eq!(w.result(), Loading::Unclear);
        w.add_photo(cube(1, Face::U, Face::F, NONE));
        assert_eq!(w.result(), Loading::Seen { up: Face::U, front: Face::F });
        w.add_photo(Photo::Empty);
        assert_eq!(w.result(), Loading::Empty);
        w.add_photo(cube(1, Face::U, Face::F, NONE));
        assert_eq!(w.result(), Loading::Unclear);
        w.clear();
        assert_eq!(w.result(), Loading::Unclear);
    }

    #[test]
    fn a_cube_that_stayed_is_told_from_one_that_was_taken_out() {
        let there = || cube(1, Face::U, Face::F, NONE);
        assert!(!watch([]).stayed());
        assert!(watch([there(), there()]).stayed());
        // A hand in between, and a layer that somebody turned.
        let turned = || {
            let Photo::Cube { mut stickers, caps, blocked } = there() else { unreachable!() };
            stickers[..15].fill(Some(Face::B));
            Photo::Cube { stickers, caps, blocked }
        };
        let mut w = watch([there(), Photo::Unclear]);
        assert!(!w.stayed(), "nobody can say right now");
        w.add_photo(turned());
        w.add_photo(turned());
        assert!(w.stayed());
        // Out and back in the same way, or another way.
        assert!(!watch([there(), Photo::Empty, there()]).stayed());
        assert!(!watch([there(), cube(2, Face::U, Face::R, NONE), there()]).stayed());
    }

    #[test]
    fn layers_hide_how_a_cube_lies_only_if_no_two_caps_beside_each_other_are_left() {
        let hidden = |blocked| {
            let Photo::Cube { stickers, caps, .. } = cube(1, Face::U, Face::F, NONE) else { unreachable!() };
            watch([Photo::Cube { stickers, caps, blocked }]).is_crooked()
        };
        assert!(hidden([true; 4]) && hidden([true, false, true, false]) && hidden([true, true, true, false]));
        assert!(
            !hidden([false; 4])
                && !hidden([true, true, false, false])
                && !hidden([true, false, false, false])
        );
    }
}
