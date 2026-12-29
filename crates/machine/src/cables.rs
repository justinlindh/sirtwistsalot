//! Finds out from the loading photos, or from the tips that move in the self-test, that the two cameras' cables are swapped, and puts it right without a word.
//!
//! Cables can only be swapped while the power is off, so once the photos have shown them to be right, that's it.

use twist_protocol::LogLevel;
use twist_vision::Cables;

use crate::brains::Seen;
use crate::orientation::Orientation;
use crate::owner::Owner;

/// So many pictures must say so, and none the opposite. A hand in front of a camera hides things too.
const SURE: u32 = 3;

#[derive(Default)]
pub(crate) struct Watcher {
    settled: bool,
    /// Pictures that show swapped cables.
    against: u32,
}

impl Watcher {
    pub fn is_settled(&self) -> bool {
        self.settled
    }

    /// Whether to act on it now. `ends_seen` is whether both end tips can be told in this light and in this color.
    /// Otherwise one that can't be seen doesn't have to be missing.
    fn note(&mut self, cables: Cables, ends_seen: bool) -> bool {
        match cables {
            Cables::Unknown | Cables::BothEnds => {}
            Cables::Right => self.settled = true,
            Cables::Swapped | Cables::SwappedSince => self.against += 1,
        }
        let sure = !self.settled
            && self.against >= SURE
            && match cables {
                Cables::Swapped | Cables::BothEnds => ends_seen,
                Cables::SwappedSince => true,
                Cables::Unknown | Cables::Right => false,
            };
        self.settled |= sure;
        sure
    }
}

impl Owner {
    /// Goes by a loading photo. True if the cameras have just been exchanged, so that the photo itself means
    /// something else.
    pub fn note_cables(&mut self, cables: Cables) -> bool {
        self.note_ends(cables == Cables::BothEnds);
        if cables == Cables::Right && !std::mem::replace(&mut self.calibration.cables_right, true) {
            self.save_calibration();
        }
        let sure = self.cables.note(cables, self.calibration.ends_seen);
        if sure {
            self.exchange_cameras(cables == Cables::SwappedSince);
        }
        sure
    }

    /// `since` is whether the calibration only fits the cameras once they are exchanged.
    pub fn exchange_cameras(&mut self, since: bool) {
        self.cables.settled = true;
        self.cameras.swap();
        self.note(
            LogLevel::Info,
            "The cables of the two cameras are swapped. They change places from now on.",
        );
        // If each camera was the one it was taken for when it was calibrated, that fits again now. Otherwise what
        // was found out about each goes with it.
        let since = std::mem::replace(&mut self.calibration.cables_right, true) || since;
        if !since {
            self.calibration.vision = self.calibration.vision.exchanged();
            self.calibration.focus.reverse();
            self.apply_cameras();
        }
        self.save_calibration();
        let loaded = self.loaded;
        self.start_watching();
        self.forget_cube();
        self.show_way(None);
        if let Seen::Cube(way) = loaded {
            self.seen_loaded(way.exchanged());
        }
    }

    /// Notes that a picture has shown both end tips at once.
    pub fn note_ends(&mut self, seen: bool) {
        if seen && !std::mem::replace(&mut self.calibration.ends_seen, true) {
            self.save_calibration();
        }
    }
}

impl Orientation {
    /// How a cube really lies that seemed to lie this way to swapped cameras.
    fn exchanged(self) -> Self {
        let [up, front] = [twist_types::Face::U, twist_types::Face::F]
            .map(|side| self.color_at(twist_vision::partner(side)));
        Orientation::new(up, front).unwrap_or(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(news: &[Cables], ends_seen: bool) -> bool {
        let mut watcher = Watcher::default();
        news.iter().any(|cables| watcher.note(*cables, ends_seen))
    }

    #[test]
    fn only_a_clear_case_counts() {
        use Cables::*;
        assert!(after(&[Swapped, Unknown, Swapped, Swapped], true));
        assert!(after(&[SwappedSince; 3], false));
        // Perhaps the lower tip can't be seen in this light.
        assert!(!after(&[Swapped; 20], false));
        assert!(!after(&[Swapped, Swapped, BothEnds], true));
        assert!(!after(&[Swapped, Right, Swapped, Swapped, Swapped], true));
    }

    #[test]
    fn a_cube_lies_as_the_other_cameras_say() {
        use twist_types::Face;
        for (up, front) in Orientation::all() {
            let way = Orientation::new(up, front).unwrap();
            let real = way.exchanged();
            for side in Face::ALL {
                assert_eq!(real.color_at(side), way.color_at(twist_vision::partner(side)));
            }
            assert!(real.exchanged() == way);
        }
    }
}
