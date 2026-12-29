//! A mat that isn't there: two pads, a reset button and a display, and the frames that it would send.

use std::time::Duration;

use crate::frame::{Frame, LONGEST_MS, Sign};

/// How long both hands must rest on it until it's ready.
pub const HOLD: Duration = Duration::from_millis(550);
/// From the beginning of one frame to the next.
pub const EVERY: Duration = Duration::from_millis(112);
/// How long one byte takes on the wire.
pub const BYTE: Duration = Duration::from_micros(8_333);

/// What a mat tells of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Every letter: hands, ready, running and stopped.
    Full,
    /// "Running" while it counts, and "reset" at all other times.
    StartStop,
    /// Always "stopped".
    TimeOnly,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Full, Kind::StartStop, Kind::TimeOnly];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clock {
    Zero { held_since: Option<Duration> },
    Running { since: Duration },
    Stopped { ms: u32 },
}

/// Moments are measured from any fixed point, and never go back.
#[derive(Clone, Debug)]
pub struct Pretend {
    pub kind: Kind,
    pub thousandths: bool,
    /// Left and right.
    hands: [bool; 2],
    clock: Clock,
}

impl Pretend {
    pub fn new(kind: Kind, thousandths: bool) -> Self {
        Pretend { kind, thousandths, hands: [false; 2], clock: Clock::Zero { held_since: None } }
    }

    pub fn hands(&self) -> [bool; 2] {
        self.hands
    }

    /// Puts the hands on the pads, or takes them away.
    pub fn touch(&mut self, at: Duration, hands: [bool; 2]) {
        let both = hands == [true; 2];
        match self.clock {
            Clock::Zero { .. } if self.is_ready(at) && !both => self.clock = Clock::Running { since: at },
            Clock::Zero { held_since } => {
                self.clock = Clock::Zero { held_since: both.then_some(held_since.unwrap_or(at)) }
            }
            Clock::Running { .. } if both => self.clock = Clock::Stopped { ms: self.ms(at) },
            Clock::Running { .. } | Clock::Stopped { .. } => {}
        }
        self.hands = hands;
    }

    pub fn reset(&mut self, at: Duration) {
        self.clock = Clock::Zero { held_since: (self.hands == [true; 2]).then_some(at) };
    }

    /// The green light.
    pub fn is_ready(&self, at: Duration) -> bool {
        matches!(self.clock, Clock::Zero { held_since: Some(since) } if at.saturating_sub(since) >= HOLD)
    }

    pub fn is_running(&self) -> bool {
        matches!(self.clock, Clock::Running { .. })
    }

    /// What the display shows, to its last digit.
    pub fn ms(&self, at: Duration) -> u32 {
        let ms = match self.clock {
            Clock::Zero { .. } => 0,
            Clock::Running { since } => {
                u32::try_from(at.saturating_sub(since).as_millis()).unwrap_or(u32::MAX).min(LONGEST_MS)
            }
            Clock::Stopped { ms } => ms,
        };
        if self.thousandths { ms } else { ms / 10 * 10 }
    }

    /// What it sends at this moment.
    pub fn frame(&self, at: Duration) -> Frame {
        let sign = match (self.kind, self.clock, self.hands) {
            (Kind::TimeOnly, ..) => Sign::Stopped,
            (_, Clock::Running { .. }, [false, false]) | (Kind::StartStop, Clock::Running { .. }, _) => {
                Sign::Running
            }
            (Kind::StartStop, ..) => Sign::Reset,
            (Kind::Full, ..) if self.is_ready(at) => Sign::Ready,
            (Kind::Full, _, [true, true]) => Sign::BothHands,
            (Kind::Full, _, [true, false]) => Sign::LeftHand,
            (Kind::Full, _, [false, true]) => Sign::RightHand,
            (Kind::Full, Clock::Stopped { .. }, _) => Sign::Stopped,
            (Kind::Full, ..) => Sign::Reset,
        };
        Frame { sign, ms: self.ms(at), thousandths: self.thousandths }
    }
}
