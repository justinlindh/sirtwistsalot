//! The one exception to rule S1: right after the power came on, each motor may move a little way and back
//! without anybody having asked, so that the cameras can see if its tip follows.
//!
//! The Pi says which motor and which way. Everything else is fixed here.

use twist_types::Face;

/// How far a motor goes, in units: 2.25°.
///
/// - Less than half an electrical cycle, 3.6°, with more than half a full step to spare. So a motor that is
///   cut off on the way finds back to the same square by itself, and square stays known.
/// - Less than half the slack of either kind of tip, so a face that is square stays where it is.
/// - Less than the 2.5° at which a finger of a corner tip touches the layers beside it.
/// - Three times what the cameras can be wrong by, so they can tell whether a tip has followed.
pub const NUDGE_UNITS: i32 = 40;
/// Gentle enough for either kind of tip.
pub const NUDGE_SPEED: f32 = 180.0;
pub const NUDGE_ACCEL: f32 = 1000.0;
/// Lets the tip come to rest before the picture.
pub const NUDGE_SETTLE_MS: u16 = 40;
/// A motor goes back by itself after this long.
pub const NUDGE_HOLD_US: u64 = 1_000_000;

/// How often each motor may be nudged after a power-up: once, and once more the other way if in doubt.
const EACH: u8 = 2;
/// How long after the power came on.
const WINDOW_US: u64 = 5 * 60 * 1_000_000;

/// What is left of the permission.
pub struct Allowance {
    until: u64,
    left: [u8; 6],
}

impl Allowance {
    pub fn new(now: u64) -> Self {
        Allowance { until: now + WINDOW_US, left: [EACH; 6] }
    }

    pub fn is_open(&self, now: u64) -> bool {
        now < self.until
    }

    pub fn is_touched(&self) -> bool {
        self.left != [EACH; 6]
    }

    /// False if this motor had its share.
    pub fn take(&mut self, face: Face) -> bool {
        let left = &mut self.left[face.motor()];
        let any = *left > 0;
        *left = left.saturating_sub(1);
        any
    }
}

/// How far a nudge has got.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Out,
    /// Stands off square until this moment at the latest.
    Away {
        until: u64,
    },
    Back,
}

#[derive(Clone, Copy)]
pub struct Nudge {
    pub face: Face,
    pub clockwise: bool,
    pub stage: Stage,
    /// Who comes after this one is back.
    pub next: Option<(Face, bool)>,
}

impl Nudge {
    pub fn new(face: Face, clockwise: bool) -> Self {
        Nudge { face, clockwise, stage: Stage::Out, next: None }
    }

    /// The part of the way that comes now, clockwise positive.
    pub fn units(&self) -> i32 {
        let out = if self.clockwise { NUDGE_UNITS } else { -NUDGE_UNITS };
        match self.stage {
            Stage::Out => out,
            Stage::Away { .. } => 0,
            Stage::Back => -out,
        }
    }
}
