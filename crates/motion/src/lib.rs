//! How long turns take, and when each motor step happens.
#![no_std]

use serde::{Deserialize, Serialize};
use twist_types::{Amount, Tips};

/// Full steps in a quarter turn.
pub const QUARTER_STEPS: u32 = 50;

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
}

/// Seconds to turn by `amount` from standstill to standstill, without the wait afterwards.
pub fn turn_seconds(speed: f32, accel: f32, amount: Amount) -> f32 {
    let degrees = 90.0 * f32::from(amount.quarters().unsigned_abs());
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
}
