//! What a person would say about the mat, worked out from its frames.
//!
//! The letters alone don't tell. Some mats say "reset" while they show a finished time, some say "stopped"
//! while they count, and some use all the letters. What the digits do is the same for all of them, so that
//! decides, and a letter only makes it quicker.

use std::time::Duration;

use crate::frame::{Frame, Sign};

/// A mat that sends no frame for this long is gone.
pub const GONE: Duration = Duration::from_secs(1);
/// How much further than our clock the mat's may get between two frames. A busy computer reads frames late.
const AHEAD_MS: u32 = 1000;
/// A time that comes this many times more is standing.
const STANDING: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The display is at zero.
    Reset,
    /// At least one hand is on the mat, before the start.
    Hands,
    /// Lifting the hands starts the clock.
    Ready,
    Running,
    /// A time stands on the display. It may be an old one.
    Stopped,
}

/// What the display shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub phase: Phase,
    pub ms: u32,
    pub thousandths: bool,
}

/// A finished time that was seen running, exactly as the mat shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    pub ms: u32,
    pub thousandths: bool,
    /// When its first frame came, which is a moment after the hands came down.
    pub at: Duration,
}

/// Follows one mat. Moments are measured from any fixed point.
#[derive(Clone, Debug, Default)]
pub struct Mat {
    now: Option<Now>,
    /// A frame that doesn't go with the ones before. The next one tells whether it was damaged on the way.
    odd: Option<(Duration, Frame)>,
}

#[derive(Clone, Copy, Debug)]
struct Now {
    at: Duration,
    frame: Frame,
    /// When the present time came first.
    since: Duration,
    /// How many times more the present time came.
    again: u32,
    /// How often it rose since it last stood still.
    rises: u32,
    /// The mat has said "running" meanwhile.
    said_running: bool,
    /// And then, with the present time, that it doesn't any more.
    said_stopped: bool,
    /// The hands have just left a mat that was ready. Its display may still be at zero.
    lifted: bool,
    counted: bool,
}

impl Now {
    fn new(at: Duration, frame: Frame) -> Self {
        let said_running = frame.sign == Sign::Running;
        Now {
            at,
            frame,
            since: at,
            again: 0,
            rises: 0,
            said_running,
            said_stopped: false,
            lifted: false,
            counted: false,
        }
    }

    /// `frame` goes with this one, by [`goes_on`].
    fn next(self, at: Duration, frame: Frame) -> Self {
        let mut next = if frame.ms == self.frame.ms {
            Now { again: self.again + 1, ..self }
        } else if self.stands() {
            // The clock starts.
            Now { rises: 1, ..Now::new(at, frame) }
        } else {
            Now { since: at, again: 0, rises: self.rises + 1, said_stopped: false, ..self }
        };
        (next.at, next.frame) = (at, frame);
        next.said_running |= frame.sign == Sign::Running;
        // A single hand doesn't stop it.
        next.said_stopped |=
            next.said_running && matches!(frame.sign, Sign::Stopped | Sign::Reset | Sign::BothHands);
        next.lifted = self.frame.sign == Sign::Ready
            && matches!(frame.sign, Sign::LeftHand | Sign::RightHand | Sign::Running);
        next
    }

    /// Seeing one step isn't enough, since that may be somebody leafing through old times.
    fn ran(&self) -> bool {
        self.rises >= if self.said_running { 1 } else { 2 }
    }

    fn stands(&self) -> bool {
        self.again >= if self.said_stopped { 1 } else { STANDING }
    }

    fn phase(&self) -> Phase {
        match self.frame.sign {
            Sign::Ready if self.frame.ms == 0 => Phase::Ready,
            _ if self.lifted && self.frame.ms == 0 => Phase::Ready,
            Sign::LeftHand | Sign::RightHand | Sign::BothHands if self.frame.ms == 0 => Phase::Hands,
            _ if self.frame.ms == 0 => Phase::Reset,
            _ if self.stands() || self.said_stopped => Phase::Stopped,
            _ if self.rises > 0 => Phase::Running,
            _ => Phase::Stopped,
        }
    }
}

/// Whether the same clock may have shown both, one after the other.
fn goes_on((before, old): (Duration, Frame), (at, new): (Duration, Frame)) -> bool {
    let passed = u32::try_from(at.saturating_sub(before).as_millis()).unwrap_or(u32::MAX);
    let highest = old.ms.saturating_add(passed).saturating_add(AHEAD_MS);
    old.thousandths == new.thousandths && (old.ms..=highest).contains(&new.ms)
}

impl Mat {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes a frame that came at the moment `at`. Gives each time once, if it was seen running, as soon as
    /// it's sure that it stands.
    pub fn hear(&mut self, at: Duration, frame: Frame) -> Option<Time> {
        self.pass(at);
        // A mat keeps to one of them. But without one of its zeros, a frame in thousandths looks like a whole
        // one in hundredths.
        if self.now.is_some_and(|now| now.frame.thousandths && !frame.thousandths) {
            return None;
        }
        let odd = self.odd.take();
        let now = match (self.now, odd) {
            (None, _) => Now::new(at, frame),
            (Some(now), _) if goes_on((now.at, now.frame), (at, frame)) => now.next(at, frame),
            // The mat has gone over to another time.
            (_, Some(odd)) if goes_on(odd, (at, frame)) => Now::new(odd.0, odd.1).next(at, frame),
            _ => {
                self.odd = Some((at, frame));
                return None;
            }
        };
        let now = self.now.insert(now);
        if now.counted || !now.ran() || !now.stands() || frame.ms == 0 {
            return None;
        }
        now.counted = true;
        Some(Time { ms: frame.ms, thousandths: frame.thousandths, at: now.since })
    }

    /// Notices whether the mat is gone by the moment `at`.
    pub fn pass(&mut self, at: Duration) {
        if self.now.is_some_and(|now| at.saturating_sub(now.at) >= GONE) {
            self.now = None;
        }
    }

    /// `None` while there is no mat.
    pub fn shown(&self) -> Option<Shown> {
        self.now.map(|now| Shown { phase: now.phase(), ms: now.frame.ms, thousandths: now.frame.thousandths })
    }
}
