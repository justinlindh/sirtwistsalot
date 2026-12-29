//! The Start button: debounce, and telling a tap from a hold.

use twist_types::Press;

/// The contact must stay put this long to count. Moments are measured from when it last changed.
pub const DEBOUNCE_US: u64 = 15_000;

pub struct Button {
    raw: bool,
    raw_since: u64,
    /// Without the bounces. `None` until the contact has stood still once.
    down: Option<bool>,
    /// Seen released since presses began to count.
    released: bool,
    press: Option<Held>,
}

#[derive(Clone, Copy)]
struct Held {
    since: u64,
    long: bool,
}

pub struct Times {
    pub hold_us: u64,
    pub stuck_us: u64,
}

impl Button {
    pub fn new(now: u64, raw: bool) -> Self {
        Button { raw, raw_since: now, down: None, released: false, press: None }
    }

    pub fn is_down(&self) -> bool {
        self.down == Some(true)
    }

    /// Seen up, bounces aside. The next change is a new press.
    pub fn is_up(&self) -> bool {
        self.down == Some(false)
    }

    /// Down long enough that letting go now means a hold.
    pub fn is_held(&self) -> bool {
        self.press.is_some_and(|p| p.long)
    }

    /// Drops a press in progress. The button must be seen released before the next one counts.
    pub fn ignore(&mut self) {
        self.released = false;
        self.press = None;
    }

    /// `counts` is false while presses mean nothing. `tell` hears about presses, in order.
    pub fn update(&mut self, now: u64, raw: bool, counts: bool, times: &Times, mut tell: impl FnMut(Press)) {
        if raw != self.raw {
            self.raw = raw;
            self.raw_since = now;
        }
        if !counts {
            self.ignore();
        }
        let changed = self.down != Some(raw) && now - self.raw_since >= DEBOUNCE_US;
        if changed {
            self.down = Some(raw);
            if raw && self.released {
                self.press = Some(Held { since: self.raw_since, long: false });
            }
        }
        if let Some(mut press) = self.press {
            // While the contact is open it may be a bounce or the release, so wait to find out.
            let until = if raw { now } else { self.raw_since };
            let time = until - press.since;
            if !press.long && time >= times.hold_us && (raw || changed) {
                press.long = true;
                self.press = Some(press);
                tell(Press::HoldReached);
            }
            if time >= times.stuck_us && (raw || changed) {
                self.ignore();
                tell(Press::Stuck);
            } else if changed && !raw {
                self.press = None;
                tell(if press.long { Press::Hold } else { Press::Tap });
            }
        }
        if counts && !raw && self.down == Some(false) {
            self.released = true;
        }
    }
}
