//! Where each motor's tip stands, and which electrical phase holds it square.
//!
//! A driver counts microsteps around an electrical cycle of four full steps, and falls back to its home
//! phase whenever the loop opens or its power goes. A quarter turn is 12.5 cycles, so the phase that holds
//! a tip square is half a cycle further after every odd number of quarter turns.
//!
//! Angles are in units of 1/32 full step, positive with DIR high. A phase counts from the home phase.

use twist_motion::{CYCLE_UNITS, QUARTER_UNITS, UNITS_PER_STEP};
use twist_protocol::frame::checksum;
use twist_types::Tips;

const HALF_CYCLE: i32 = CYCLE_UNITS / 2;
/// Halfway between the two phases that can hold a tip square.
const BETWEEN: i32 = HALF_CYCLE / 2;

/// What must survive a power cut. The firmware keeps the bytes in flash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    /// The phase at which each tip was stored as square, in `Face::MOTORS` order.
    pub phase: [u8; 6],
    /// Motors whose phase has been stored.
    pub stored: [bool; 6],
    /// Odd number of quarter turns since then.
    pub odd: [bool; 6],
    /// False from before a movement until its counts are saved. Found at power-up, it means a slip.
    pub square: bool,
    pub tips: Tips,
}

impl Saved {
    pub const BYTES: usize = 14;
    const LAYOUT: u8 = 1;

    pub fn to_bytes(&self) -> [u8; Self::BYTES] {
        let bits = |b: [bool; 6]| b.iter().enumerate().fold(0u8, |sum, (i, on)| sum | u8::from(*on) << i);
        let mut out = [0; Self::BYTES];
        out[0] = Self::LAYOUT;
        out[1..7].copy_from_slice(&self.phase);
        out[7] = bits(self.stored);
        out[8] = bits(self.odd);
        out[9] = u8::from(self.square) | u8::from(self.tips == Tips::Corner) << 1;
        let crc = checksum(&out[..10]);
        out[10..].copy_from_slice(&crc.to_le_bytes());
        out
    }

    /// `None` for blank or damaged flash.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; Self::BYTES] = bytes.try_into().ok()?;
        let (body, crc) = bytes.split_last_chunk::<4>()?;
        if body[0] != Self::LAYOUT || checksum(body) != u32::from_le_bytes(*crc) {
            return None;
        }
        let bits = |b: u8| core::array::from_fn(|i| b >> i & 1 == 1);
        Some(Saved {
            phase: core::array::from_fn(|i| body[1 + i]),
            stored: bits(body[7]),
            odd: bits(body[8]),
            square: body[9] & 1 == 1,
            tips: if body[9] & 2 == 0 { Tips::Claw } else { Tips::Corner },
        })
    }

    /// The odd counts mean nothing while square is unknown, so a change in them isn't worth a write.
    pub fn same(&self, other: &Saved) -> bool {
        let odd = if self.square { self.odd } else { other.odd };
        Saved { odd, ..*self } == *other
    }
}

#[derive(Clone, Copy, Default)]
struct Motor {
    phase: i32,
    stored: bool,
    odd: bool,
    /// How far the tip was moved from square, not counting whole quarter turns.
    off: i32,
    /// The phase the driver is at.
    driver: i32,
}

impl Motor {
    fn stands_at(&self) -> i32 {
        self.phase + if self.odd { HALF_CYCLE } else { 0 } + self.off
    }
}

pub struct Square {
    motors: [Motor; 6],
    tips: Tips,
    slipped: bool,
    /// The motors have held every tip at its counted phase, and nobody could have touched one since.
    held: bool,
    /// False from a restart, or from a moment that may have reset them, until the drivers must have fallen back to
    /// home.
    drivers_known: bool,
}

impl Square {
    /// If the power went in the middle of something, nobody knows which counts were odd by then. A motor that is
    /// sent to the wrong one of its two phases jumps by 3.6°, which is more than the slack of a claw and takes a
    /// finger of a corner tip into the next layer. From halfway between them it's never more than 1.8°.
    pub fn new(saved: Option<Saved>) -> Self {
        let mut motors = [Motor::default(); 6];
        if let Some(s) = saved {
            for (i, m) in motors.iter_mut().enumerate() {
                (m.phase, m.stored, m.odd) = (i32::from(s.phase[i]), s.stored[i], s.odd[i]);
                m.off = if s.square { 0 } else { BETWEEN };
            }
        }
        Square {
            motors,
            tips: saved.map_or(Tips::default(), |s| s.tips),
            slipped: !saved.is_some_and(|s| s.square),
            held: false,
            drivers_known: false,
        }
    }

    pub fn known(&self) -> bool {
        !self.slipped && self.motors.iter().all(|m| m.stored && m.off == 0)
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    pub fn drivers_known(&self) -> bool {
        self.drivers_known
    }

    pub fn slip(&mut self) {
        self.slipped = true;
        self.held = false;
    }

    /// Hands may be in the machine, so tips may have moved.
    pub fn let_go(&mut self) {
        self.held = false;
    }

    pub fn drivers_forgot(&mut self) {
        self.motors.iter_mut().for_each(|m| m.driver = 0);
        self.drivers_known = true;
    }

    /// They were reset, or nearly. That makes no difference to a driver that stands at home.
    pub fn drivers_may_have_forgotten(&mut self) {
        self.drivers_known &= self.motors.iter().all(|m| m.driver == 0);
    }

    /// Other tips sit on the shafts at other angles.
    pub fn fit(&mut self, tips: Tips) {
        if tips != self.tips {
            self.tips = tips;
            self.motors.iter_mut().for_each(|m| m.stored = false);
            self.slip();
        }
    }

    /// How far each driver is from the phase of its tip, the short way round.
    pub fn misalignment(&self, microsteps: u8) -> [i32; 6] {
        let grid = UNITS_PER_STEP / i32::from(microsteps);
        self.motors.map(|m| {
            // Go to a phase that the turns to come can start from.
            let target = (m.stands_at() + grid / 2).div_euclid(grid) * grid;
            (target - m.driver + HALF_CYCLE - 1).rem_euclid(CYCLE_UNITS) - HALF_CYCLE + 1
        })
    }

    /// The drivers were stepped to the phases of their tips, which stood still.
    pub fn aligned(&mut self, units: [i32; 6]) {
        for (m, n) in self.motors.iter_mut().zip(units) {
            m.driver = (m.driver + n).rem_euclid(CYCLE_UNITS);
        }
    }

    pub fn all_held(&mut self) {
        self.held = true;
    }

    /// The motors turned their tips.
    pub fn turned(&mut self, units: [i32; 6]) {
        self.aligned(units);
        for (m, n) in self.motors.iter_mut().zip(units) {
            m.off += n;
            if m.off % QUARTER_UNITS == 0 {
                m.odd ^= m.off / QUARTER_UNITS % 2 != 0;
                m.off = 0;
            }
        }
    }

    /// Stores the phase that holds this tip now as square.
    pub fn store(&mut self, motor: usize) {
        let m = &mut self.motors[motor];
        *m = Motor { phase: m.driver, stored: true, driver: m.driver, ..Motor::default() };
    }

    /// The cameras see every tip square, which ends a slip.
    ///
    /// Square lies half a cycle apart, and the cameras see finer than that. So where the tips were moved by
    /// hand or by guess, the nearest phase that can be square is the right one.
    pub fn confirm(&mut self) {
        for i in 0..self.motors.len() {
            let m = &mut self.motors[i];
            if m.stored {
                m.odd ^= (m.off + HALF_CYCLE / 2).div_euclid(HALF_CYCLE) % 2 != 0;
                m.off = 0;
            } else {
                self.store(i);
            }
        }
        self.slipped = false;
    }

    pub fn to_save(&self, moving: bool) -> Saved {
        Saved {
            phase: self.motors.map(|m| m.phase as u8),
            stored: self.motors.map(|m| m.stored),
            odd: self.motors.map(|m| m.odd),
            square: !moving && self.known(),
            tips: self.tips,
        }
    }
}
