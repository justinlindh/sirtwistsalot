//! How long turns take, and when each motor step happens.
#![no_std]

use serde::{Deserialize, Serialize};
use twist_types::{Amount, Tips};

mod movement;
mod pacing;

pub use movement::{Drive, MIN_PERIOD_NS, Movement, PULSE_HIGH_NS, Pulse, Track};
pub use pacing::{Beat, Spread, spread};

/// Full steps in a quarter turn.
pub const QUARTER_STEPS: u32 = 50;

/// Degrees per full step.
pub const STEP_DEGREES: f32 = 90.0 / QUARTER_STEPS as f32;

/// Angles are counted in units, the finest microstep the drivers have: 32 per full step.
pub const UNITS_PER_STEP: i32 = 32;

/// Units in a quarter turn.
pub const QUARTER_UNITS: i32 = QUARTER_STEPS as i32 * UNITS_PER_STEP;

/// Units in one electrical cycle of four full steps. A driver can't tell one cycle from the next.
pub const CYCLE_UNITS: i32 = 4 * UNITS_PER_STEP;

/// Hard limits, whatever the Pi asks for.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    /// Degrees per second.
    pub speed: f32,
    /// Degrees per second squared.
    pub accel: f32,
    pub pairs: bool,
}

impl Limits {
    pub const fn for_tips(tips: Tips) -> Self {
        match tips {
            Tips::Claw => Limits { speed: 9000.0, accel: 300_000.0, pairs: true },
            Tips::Corner => Limits { speed: 360.0, accel: 8000.0, pairs: false },
        }
    }

    /// The nearest rate within these limits. Also replaces numbers that make no sense.
    pub fn hold(&self, speed: f32, accel: f32) -> Rate {
        // Written so that NaN ends up at the slowest rate.
        let within = |x: f32, low: f32, high: f32| if x >= low { x.min(high) } else { low };
        Rate {
            speed: within(speed, Rate::SLOWEST.speed, self.speed),
            accel: within(accel, Rate::SLOWEST.accel, self.accel),
        }
    }
}

/// A speed and an acceleration that the firmware allows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate {
    speed: f32,
    accel: f32,
}

impl Rate {
    /// Slow enough for any tips. For finding square.
    pub const SLOWEST: Rate = Rate { speed: 45.0, accel: 200.0 };

    /// Degrees per second.
    pub const fn speed(&self) -> f32 {
        self.speed
    }

    /// Degrees per second squared.
    pub const fn accel(&self) -> f32 {
        self.accel
    }
}

/// Seconds to turn by `amount` from standstill to standstill, without the wait afterwards.
pub fn turn_seconds(speed: f32, accel: f32, amount: Amount) -> f32 {
    travel_seconds(speed, accel, 90.0 * f32::from(amount.quarters().unsigned_abs()))
}

/// The same with an overshoot and a return, as the Pico does it.
pub fn full_turn_seconds(speed: f32, accel: f32, amount: Amount, overshoot_deg: f32, return_deg: f32) -> f32 {
    let degrees = 90.0 * f32::from(amount.quarters().unsigned_abs());
    let back = return_deg.max(overshoot_deg);
    let part = |degrees| travel_seconds(speed, accel, degrees);
    part(degrees + overshoot_deg) + part(back) + part(back - overshoot_deg)
}

fn travel_seconds(speed: f32, accel: f32, degrees: f32) -> f32 {
    if speed * speed / accel <= degrees {
        degrees / speed + speed / accel
    } else {
        2.0 * libm::sqrtf(degrees / accel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_profiles_take_as_long_as_the_spec_says() {
        for (speed, accel, seconds) in [
            (180.0, 1000.0, 0.68),
            (720.0, 8000.0, 0.22),
            (2400.0, 60_000.0, 0.08),
            (4500.0, 220_000.0, 0.04),
        ] {
            let t = turn_seconds(speed, accel, Amount::Cw);
            assert!((t - seconds).abs() < 0.006, "{speed}: {t}");
        }
    }

    #[test]
    fn nonsense_rates_become_slow_ones() {
        let limits = Limits::for_tips(Tips::Claw);
        for bad in [f32::NAN, f32::NEG_INFINITY, -1.0, 0.0] {
            assert_eq!(limits.hold(bad, bad), Rate::SLOWEST);
        }
        assert_eq!(limits.hold(f32::INFINITY, 1e9), Rate { speed: limits.speed, accel: limits.accel });
    }
}
