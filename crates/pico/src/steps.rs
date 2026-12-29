//! STEP pulses, as words for the PIO.
//!
//! Each motor has a PIO state machine of its own, which takes one word per pulse out of the motor's part of
//! memory, through DMA. A word says which way DIR points, and how long to wait before STEP rises. All times are
//! whole ticks of 20 ns, counted from the start, so nothing adds up over a movement.
//!
//! The pulses are worked out while the first ones play. The word after the last one that's ready is always a
//! [`GUARD`], which waits for longer than anything here lasts. So a motor that catches up with the main loop stands
//! still, and never plays what an earlier movement left behind.

use twist_motion::{Movement, Track};

pub const TICK_NS: u64 = 20;
/// STEP stays high for so many ticks, which is `twist_motion::PULSE_HIGH_NS`.
pub const HIGH_TICKS: u64 = 100;
/// From one rise of STEP to the next with a wait of zero.
pub const SHORTEST_TICKS: u64 = HIGH_TICKS + BEFORE_RISE_TICKS;
/// From taking a word to the rise of STEP, with a wait of zero.
pub const BEFORE_RISE_TICKS: u64 = 4;

/// Waits for 43 s.
pub const GUARD: u32 = u32::MAX - 1;

/// Room for each motor. The longest movement is a half turn with the largest overshoot or return, at 1/32 step.
pub const ROOM: usize = 4096;

/// Pulses per motor that are worked out at once.
const CHUNK: usize = 32;
/// A motor that comes this close to the last word has caught up. The PIO takes up to 9 words ahead of time, and
/// the rest are at least 4 µs each, while storing a chunk takes less than that.
const TOO_CLOSE: u32 = 12;

pub trait Steppers {
    /// Stores words for a motor, from place `at` on, the last one first.
    fn store(&mut self, motor: usize, at: usize, words: &[u32]);
    /// Starts all motors together. Each plays so many words, once they are there.
    fn start(&mut self, words: [u32; 6]);
    /// Halts all motors at once, wherever they are.
    fn halt(&mut self);
    /// How many of its words this motor has taken out of memory.
    fn taken(&mut self, motor: usize) -> u32;
    /// How often STEP has risen since the start. Only while the motors are halted.
    fn risen(&mut self, motor: usize) -> u32;
}

/// How many pulses came, from where a halted state machine stands.
///
/// `taken` are the words that went out of memory, `waiting` those of them that the state machine hasn't begun, and
/// `before_rise` tells if it has begun one whose pulse didn't come yet.
pub const fn risen(taken: u32, waiting: u32, before_rise: bool) -> u32 {
    taken.saturating_sub(waiting).saturating_sub(before_rise as u32)
}

struct Reel {
    track: Track,
    /// All words of the movement.
    total: u32,
    ready: u32,
    /// When STEP rose last, in ticks. The very first word begins as if a pulse had just ended.
    last_rise: Option<u64>,
}

impl Reel {
    fn next_word(&mut self) -> Option<u32> {
        let pulse = self.track.next()?;
        let rise = pulse.at_ns / TICK_NS;
        let earliest = self.last_rise.map_or(BEFORE_RISE_TICKS, |last| last + SHORTEST_TICKS);
        self.last_rise = Some(rise);
        let wait = rise.saturating_sub(earliest).min((GUARD >> 1) as u64 - 1) as u32;
        Some(wait << 1 | u32::from(pulse.dir_high))
    }

    /// Works out the next chunk and stores it. False if the motor has caught up meanwhile.
    fn extend(&mut self, motor: usize, steppers: &mut impl Steppers, playing: bool) -> bool {
        if self.ready >= self.total {
            return true;
        }
        let mut words = [GUARD; CHUNK + 1];
        let mut count = 0;
        while count < CHUNK
            && let Some(word) = self.next_word()
        {
            words[count] = word;
            count += 1;
        }
        // Looked at last, since working out the words takes longest.
        if playing && steppers.taken(motor) + TOO_CLOSE > self.ready {
            return false;
        }
        steppers.store(motor, self.ready as usize, &words[..=count]);
        self.ready += count as u32;
        true
    }
}

/// Plays one movement at a time.
#[derive(Default)]
pub struct Player {
    reels: [Option<Reel>; 6],
}

impl Player {
    /// Gets a movement ready, up to where [`start`](Self::start) only has to let go. An alignment is over so soon
    /// that all of it has to be there.
    pub fn prepare(&mut self, steppers: &mut impl Steppers, movement: Movement) {
        let head_start = if movement.rate().is_none() { ROOM } else { CHUNK } as u32;
        for (motor, (reel, track)) in self.reels.iter_mut().zip(movement.tracks()).enumerate() {
            let total = track.pulses().min(ROOM as u32 - 1);
            *reel = (total > 0).then(|| Reel { track: track.clone(), total, ready: 0, last_rise: None });
            if let Some(reel) = reel {
                while reel.ready < reel.total.min(head_start) {
                    reel.extend(motor, steppers, false);
                }
            }
        }
    }

    pub fn start(&mut self, steppers: &mut impl Steppers) {
        steppers.start(core::array::from_fn(|m| self.reels[m].as_ref().map_or(0, |r| r.total)));
    }

    /// Call this often while a movement plays. False if a motor has caught up, and the movement is spoilt.
    #[must_use]
    pub fn keep_ahead(&mut self, steppers: &mut impl Steppers) -> bool {
        let mut reels = self.reels.iter_mut().enumerate();
        reels.all(|(m, r)| r.as_mut().is_none_or(|r| r.extend(m, steppers, true)))
    }

    /// Halts all motors, and tells how many pulses each has had.
    pub fn stop(&mut self, steppers: &mut impl Steppers) -> [u32; 6] {
        steppers.halt();
        core::array::from_fn(|m| self.reels[m].take().map_or(0, |_| steppers.risen(m)))
    }
}
