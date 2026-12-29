//! The cube that the machine last knew for certain. If the power comes on with the lid closed and the same cube
//! still inside, nobody has to open anything to show it again.
//!
//! What is remembered is never trusted by itself. One look has to show the very same cube, lying the same way.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use twist_cube::{Cube, Face};

use crate::brains::Seen;
use crate::orientation::Orientation;
use crate::owner::Owner;

/// While the power goes, the lid may seem to open for a moment. Only a machine that is still on after this has
/// really been opened.
const REALLY_OPEN: Duration = Duration::from_secs(2);
/// How often to take new pictures when they aren't clear.
const LOOKS: u32 = 2;
/// How long a program that has just started waits for its cameras before it looks.
const CAMERAS_START: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownCube {
    /// Relative to the machine.
    pub cube: String,
    /// The colors on top and in front.
    pub up: Face,
    pub front: Face,
    /// All its caps look the same, so the setting has told how it lies.
    pub same_caps: bool,
}

/// What to look for in a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Expected {
    pub cube: Cube,
    pub way: Orientation,
    same_caps: bool,
}

pub(crate) struct Memory {
    /// Nothing has been opened since.
    known: Option<KnownCube>,
    /// When to delete what is stored.
    erase_at: Option<Instant>,
    /// Looks in vain.
    looks: u32,
    /// The cube that was just put in has had its look.
    pub read_once: bool,
    cameras_until: Instant,
}

impl Memory {
    pub fn new(known: Option<KnownCube>) -> Self {
        let cameras_until = Instant::now() + CAMERAS_START;
        Memory { known, erase_at: None, looks: 0, read_once: false, cameras_until }
    }

    /// Whether a cube may be recognized as soon as the cameras have started.
    pub fn may_be_recognized(&self) -> bool {
        self.known.is_some() && Instant::now() < self.cameras_until
    }

    pub fn is_empty(&self) -> bool {
        self.known.is_none()
    }
}

impl Owner {
    /// The cube that a picture with the lid closed might show, if nothing else is known.
    pub fn expected(&self) -> Option<Expected> {
        let known = self.memory.known.as_ref().filter(|_| self.loaded == Seen::Unclear)?;
        let way = Orientation::new(known.up, known.front)?;
        // The setting may have been changed since.
        let fits = !known.same_caps || way == self.tuning().usual_orientation;
        let cube = known.cube.parse().ok().filter(|_| fits)?;
        Some(Expected { cube, way, same_caps: known.same_caps })
    }

    /// Says what a picture showed of the expected cube. `None` if it wasn't clear. True if it's worth another
    /// look.
    pub fn compared(&mut self, expected: Expected, same: Option<bool>) -> bool {
        match same {
            Some(true) => {
                self.loaded = if expected.same_caps { Seen::SameCaps } else { Seen::Cube(expected.way) };
                self.show_way(Some(expected.way));
                self.set_cube(Some(expected.cube));
                tracing::info!("The cube inside is the one from before.");
            }
            Some(false) => tracing::info!("The cube inside isn't the one from before."),
            None => {
                self.memory.looks += 1;
                return self.memory.looks < LOOKS;
            }
        }
        false
    }

    /// Notes a cube that was just read. Without knowing how it lies, that means nothing.
    pub fn remember(&mut self, cube: Cube) {
        let same_caps = match self.loaded {
            Seen::Cube(_) => false,
            Seen::SameCaps => true,
            Seen::Empty | Seen::Unclear => return,
        };
        // Then somebody has to look inside first, even if the power goes and comes back.
        if self.jammed {
            return;
        }
        let twist_api::Orientation { up, front } = self.way().to_api();
        let known = KnownCube { cube: cube.to_string(), up, front, same_caps };
        self.memory.erase_at = None;
        if self.memory.known.as_ref() != Some(&known) {
            self.memory.known = Some(known.clone());
            self.writer.write(move |store| store.save_cube(Some(&known)));
        }
    }

    /// The machine was opened, so anything may be inside now.
    pub fn forget_soon(&mut self) {
        if self.memory.known.take().is_some() {
            self.memory.erase_at = Some(Instant::now() + REALLY_OPEN);
        }
        (self.memory.looks, self.memory.read_once) = (0, false);
    }

    /// The lid is closed, and it's known how the cube lies but not what it looks like. If the power goes now,
    /// nothing could be recognized later.
    pub fn is_unread(&self) -> bool {
        let known = matches!(self.loaded, Seen::Cube(_) | Seen::SameCaps);
        known && self.memory.is_empty() && !self.memory.read_once && !self.jammed && !self.is_wanted()
    }

    pub fn forget_cube(&mut self) {
        self.memory.known = None;
        self.memory.erase_at = None;
        self.writer.write(|store| store.save_cube(None));
    }

    /// Deletes what is stored once it's time, or at once if the machine was `closed` again.
    pub fn erase_if_due(&mut self, closed: bool) {
        if self.memory.erase_at.is_some_and(|at| closed || Instant::now() >= at) {
            self.forget_cube();
        }
    }
}
