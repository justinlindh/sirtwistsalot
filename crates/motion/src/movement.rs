//! When each STEP pulse of a movement happens.

use crate::{QUARTER_STEPS, Rate, STEP_DEGREES, UNITS_PER_STEP};

/// Shortest time that STEP may stay high, and the shortest that it may stay low.
pub const PULSE_HIGH_NS: u64 = 1_900;

/// Shortest time from one pulse to the next on the same motor.
pub const MIN_PERIOD_NS: u64 = 2 * PULSE_HIGH_NS;

/// Pulse spacing while aligning. The longest alignment is half a cycle, 64 pulses, in under 0.3 ms.
const ALIGN_PERIOD_NS: u64 = 4_200;

/// Lets DIR settle before the first pulse of an alignment.
const ALIGN_START_NS: u64 = 2_000;

/// Something for the motors to do from standstill to standstill, wait included.
///
/// All times count from its start. Each motor has its own [`Track`] of pulses, so each can be played by
/// its own PIO state machine or timer.
#[derive(Clone, Debug)]
pub struct Movement {
    microsteps: u8,
    tracks: [Track; 6],
    ns: u64,
    rate: Option<Rate>,
}

/// One motor's part in a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Position in `Face::MOTORS`.
    pub motor: usize,
    /// Microsteps to go. Positive drives with DIR high.
    pub microsteps: i32,
    /// Microsteps to overshoot and come back, for tips with play.
    pub backoff: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pulse {
    /// When STEP rises. Hold it for [`PULSE_HIGH_NS`].
    pub at_ns: u64,
    /// The level of DIR. It may change as soon as the pulse before has ended.
    pub dir_high: bool,
}

impl Movement {
    /// Moves every motor by a part of an electrical cycle, in units, as fast as the drivers can follow.
    ///
    /// Runs right after the motors go on. The tips have no time to move with a phase that's wrong.
    pub fn align(units: [i32; 6], settle_us: u32) -> Self {
        let tracks = units.map(|n| Track::new([Leg::even(n), Leg::NONE]));
        let ns = longest(&tracks) + u64::from(settle_us) * 1000;
        Movement { microsteps: UNITS_PER_STEP as u8, tracks, ns, rate: None }
    }

    /// Turns one motor, or two at once. Each follows its own ramp, so the shorter turn ends first.
    pub fn turn(microsteps: u8, drives: &[Drive], rate: Rate, settle_ms: u16) -> Self {
        let mut tracks = [const { Track::new([Leg::NONE; 2]) }; 6];
        for d in drives {
            let back = d.backoff as i32 * d.microsteps.signum();
            let ramp = |n| Leg::ramp(n, microsteps, rate);
            tracks[d.motor] = Track::new([ramp(d.microsteps + back), ramp(-back)]);
        }
        let ns = longest(&tracks) + u64::from(settle_ms) * 1_000_000;
        Movement { microsteps, ns, tracks, rate: Some(rate) }
    }

    /// Microsteps per full step, for the mode pins.
    pub const fn microsteps(&self) -> u8 {
        self.microsteps
    }

    /// How fast the tips turn. `None` for an alignment, which leaves them where they are.
    pub const fn rate(&self) -> Option<Rate> {
        self.rate
    }

    /// From the start until everything stands still and has settled.
    pub const fn lasts_ns(&self) -> u64 {
        self.ns
    }

    /// The pulses of each motor, in `Face::MOTORS` order.
    pub const fn tracks(&self) -> &[Track; 6] {
        &self.tracks
    }

    /// How far each motor has moved after this many of its pulses, in units. Positive is with DIR high.
    pub fn units_after(&self, pulses: [u32; 6]) -> [i32; 6] {
        let unit = UNITS_PER_STEP / i32::from(self.microsteps);
        core::array::from_fn(|i| self.tracks[i].net_after(pulses[i]) * unit)
    }

    /// How far each motor moves in all, in units.
    pub fn units(&self) -> [i32; 6] {
        self.units_after([u32::MAX; 6])
    }
}

fn longest(tracks: &[Track; 6]) -> u64 {
    tracks.iter().map(|t| t.legs[0].ns + t.legs[1].ns).max().unwrap_or(0)
}

/// Microsteps in a quarter turn.
pub(crate) const fn quarter(microsteps: u8) -> i32 {
    QUARTER_STEPS as i32 * microsteps as i32
}

impl Drive {
    /// A turn by whole quarters, which is always an exact number of microsteps.
    pub const fn quarters(motor: usize, quarters: i32, microsteps: u8, backoff_deg: f32) -> Self {
        let backoff = (backoff_deg / STEP_DEGREES * microsteps as f32 + 0.5) as u32;
        Drive { motor, microsteps: quarters * quarter(microsteps), backoff }
    }
}

/// The pulses of one motor, in order. An iterator that computes each when it's needed.
#[derive(Clone, Debug)]
pub struct Track {
    legs: [Leg; 2],
    leg: usize,
    /// Pulses given out in this leg.
    done: u32,
    /// When this leg began.
    began_ns: u64,
    earliest_ns: u64,
}

impl Track {
    const fn new(legs: [Leg; 2]) -> Self {
        Track { legs, leg: 0, done: 0, began_ns: 0, earliest_ns: 0 }
    }

    /// All pulses, both ways.
    pub const fn pulses(&self) -> u32 {
        self.legs[0].pulses + self.legs[1].pulses
    }

    fn net_after(&self, pulses: u32) -> i32 {
        let first = pulses.min(self.legs[0].pulses);
        let second = (pulses - first).min(self.legs[1].pulses);
        self.legs[0].signed(first) + self.legs[1].signed(second)
    }
}

impl Iterator for Track {
    type Item = Pulse;

    fn next(&mut self) -> Option<Pulse> {
        while self.done == self.legs.get(self.leg)?.pulses {
            self.began_ns += self.legs[self.leg].ns;
            self.leg += 1;
            self.done = 0;
        }
        let leg = &self.legs[self.leg];
        // Rounding must never bring two pulses closer than the driver allows.
        let at_ns = (self.began_ns + leg.pulse_ns(self.done)).max(self.earliest_ns);
        self.done += 1;
        self.earliest_ns = at_ns + MIN_PERIOD_NS;
        Some(Pulse { at_ns, dir_high: leg.dir_high })
    }
}

/// One way, from standstill to standstill.
#[derive(Clone, Copy, Debug)]
struct Leg {
    pulses: u32,
    dir_high: bool,
    ns: u64,
    shape: Shape,
}

#[derive(Clone, Copy, Debug)]
enum Shape {
    Even,
    /// Speeds up, runs level if there is room, and slows down. In microsteps and seconds.
    Ramp {
        speed: f32,
        accel: f32,
        ramp: f32,
        ramp_s: f32,
        total_s: f32,
    },
}

impl Leg {
    const NONE: Leg = Leg { pulses: 0, dir_high: false, ns: 0, shape: Shape::Even };

    fn even(microsteps: i32) -> Self {
        let pulses = microsteps.unsigned_abs();
        let ns = if pulses == 0 { 0 } else { ALIGN_START_NS + u64::from(pulses) * ALIGN_PERIOD_NS };
        Leg { pulses, dir_high: microsteps > 0, ns, shape: Shape::Even }
    }

    fn ramp(microsteps: i32, mode: u8, rate: Rate) -> Self {
        let pulses = microsteps.unsigned_abs();
        if pulses == 0 {
            return Leg::NONE;
        }
        let per_degree = f32::from(mode) / STEP_DEGREES;
        let (speed, accel, far) = (rate.speed() * per_degree, rate.accel() * per_degree, pulses as f32);
        // Without room to reach full speed, slow down from the middle on.
        let ramp = (speed * speed / (2.0 * accel)).min(far / 2.0);
        let ramp_s = libm::sqrtf(2.0 * ramp / accel);
        let total_s = 2.0 * ramp_s + (far - 2.0 * ramp) / speed;
        let shape = Shape::Ramp { speed, accel, ramp, ramp_s, total_s };
        Leg { pulses, dir_high: microsteps > 0, ns: ns(total_s), shape }
    }

    fn signed(&self, pulses: u32) -> i32 {
        if self.dir_high { pulses as i32 } else { -(pulses as i32) }
    }

    /// When pulse `n` comes, counted from the start of the leg.
    fn pulse_ns(&self, n: u32) -> u64 {
        match self.shape {
            Shape::Even => ALIGN_START_NS + u64::from(n) * ALIGN_PERIOD_NS,
            Shape::Ramp { speed, accel, ramp, ramp_s, total_s } => {
                // Each pulse comes when the ideal motion is halfway through its microstep, so speeding up
                // and slowing down mirror each other.
                let here = n as f32 + 0.5;
                let left = self.pulses as f32 - here;
                ns(if here < ramp {
                    libm::sqrtf(2.0 * here / accel)
                } else if left < ramp {
                    total_s - libm::sqrtf(2.0 * left / accel)
                } else {
                    ramp_s + (here - ramp) / speed
                })
            }
        }
    }
}

fn ns(seconds: f32) -> u64 {
    (seconds * 1e9) as u64
}

#[cfg(test)]
mod tests {
    use twist_types::{Amount, Tips};

    use super::*;
    use crate::{Limits, QUARTER_UNITS, turn_seconds};

    const MODES: [u8; 6] = [1, 2, 4, 8, 16, 32];

    fn rates() -> impl Iterator<Item = Rate> {
        let limits = Limits::for_tips(Tips::Claw);
        [
            (45.0, 200.0),
            (45.0, 3e5),
            (180.0, 1000.0),
            (720.0, 8000.0),
            (2400.0, 6e4),
            (4500.0, 2.2e5),
            (9000.0, 3e5),
            (9000.0, 200.0),
        ]
        .into_iter()
        .map(move |(s, a)| limits.hold(s, a))
    }

    /// Counts pulses, and checks the time between them.
    fn play(track: &Track) -> (i32, u64) {
        let (mut net, mut last) = (0, None);
        for p in track.clone() {
            if let Some(last) = last {
                assert!(p.at_ns >= last + MIN_PERIOD_NS, "{last} then {}", p.at_ns);
            }
            last = Some(p.at_ns);
            net += if p.dir_high { 1 } else { -1 };
        }
        (net, last.unwrap_or(0))
    }

    #[test]
    fn every_turn_is_an_exact_number_of_steps_in_the_time_promised() {
        for rate in rates() {
            for mode in MODES {
                for amount in [Amount::Cw, Amount::Half, Amount::Ccw] {
                    let quarters = i32::from(amount.quarters());
                    let m = Movement::turn(mode, &[Drive::quarters(2, quarters, mode, 0.0)], rate, 0);
                    let (net, last) = play(&m.tracks()[2]);
                    assert_eq!(net, quarters * 50 * i32::from(mode));
                    assert_eq!(m.units()[2], quarters * QUARTER_UNITS);
                    assert!(last < m.lasts_ns());
                    let promised = turn_seconds(rate.speed(), rate.accel(), amount);
                    let took = m.lasts_ns() as f32 / 1e9;
                    assert!((took / promised - 1.0).abs() < 1e-4, "{rate:?} {mode}: {took} not {promised}");
                }
            }
        }
    }

    #[test]
    fn speed_and_acceleration_stay_within_the_rate() {
        for rate in rates() {
            let mode = 8;
            let m = Movement::turn(mode, &[Drive::quarters(0, 2, mode, 0.0)], rate, 0);
            let per_microstep = STEP_DEGREES / f32::from(mode);
            let (mut before, mut fastest) = (None::<Pulse>, 0.0f32);
            for (n, p) in m.tracks()[0].clone().enumerate() {
                let t = p.at_ns as f32 / 1e9;
                let gone = (n as f32 + 0.5) * per_microstep;
                assert!(gone <= rate.accel() * t * t / 2.0 * 1.001, "{rate:?}: too far too early");
                if let Some(b) = before {
                    fastest = fastest.max(per_microstep / ((p.at_ns - b.at_ns) as f32 / 1e9));
                }
                before = Some(p);
            }
            assert!(fastest <= rate.speed() * 1.01, "{rate:?}: reached {fastest}");
        }
    }

    #[test]
    fn slowing_down_mirrors_speeding_up() {
        for rate in rates() {
            let m = Movement::turn(8, &[Drive::quarters(0, 1, 8, 0.0)], rate, 0);
            let track = &m.tracks()[0];
            let mut last = track.clone();
            let end = last.by_ref().last().unwrap().at_ns;
            let start = track.clone().next().unwrap().at_ns;
            assert!((m.lasts_ns() - end).abs_diff(start) < m.lasts_ns() / 100_000 + 10);
        }
    }

    #[test]
    fn backing_off_ends_in_the_same_place() {
        for rate in rates() {
            for mode in MODES {
                for quarters in [-1, 1, 2] {
                    let d = Drive::quarters(5, quarters, mode, 3.6);
                    assert_eq!(d.backoff, 2 * u32::from(mode));
                    let m = Movement::turn(mode, &[d], rate, 0);
                    let track = &m.tracks()[5];
                    assert_eq!(play(track).0, quarters * 50 * i32::from(mode));
                    assert_eq!(
                        track.pulses(),
                        quarters.unsigned_abs() * 50 * u32::from(mode) + 2 * d.backoff
                    );
                    let way = track.clone().next().unwrap().dir_high;
                    assert_eq!((way, track.clone().last().unwrap().dir_high), (quarters > 0, quarters < 0));
                }
            }
        }
    }

    #[test]
    fn a_pair_waits_for_the_longer_turn() {
        let rate = Limits::for_tips(Tips::Claw).hold(720.0, 8000.0);
        let (one, two) = (Drive::quarters(0, -1, 8, 0.0), Drive::quarters(2, 2, 8, 0.0));
        let both = Movement::turn(8, &[one, two], rate, 60);
        assert_eq!(both.units(), [-1600, 0, 3200, 0, 0, 0]);
        assert_eq!(both.lasts_ns(), Movement::turn(8, &[two], rate, 60).lasts_ns());
        assert!(both.lasts_ns() > Movement::turn(8, &[one], rate, 60).lasts_ns());
        assert_eq!(play(&both.tracks()[1]).0, 0);
    }

    #[test]
    fn a_cut_turn_knows_how_far_it_got() {
        let rate = Limits::for_tips(Tips::Claw).hold(720.0, 8000.0);
        let m = Movement::turn(8, &[Drive::quarters(1, -1, 8, 1.8)], rate, 0);
        for n in [0, 1, 399, 408, 409, 416, 1000] {
            let net: i32 =
                m.tracks()[1].clone().take(n as usize).map(|p| if p.dir_high { 4 } else { -4 }).sum();
            assert_eq!(m.units_after([n; 6])[1], net, "after {n}");
        }
    }

    #[test]
    fn the_longest_alignment_fits_in_300_us() {
        let m = Movement::align([64, -64, 1, -1, 0, 33], 0);
        assert_eq!(m.units(), [64, -64, 1, -1, 0, 33]);
        for t in m.tracks() {
            let (_, last) = play(t);
            assert!(last + PULSE_HIGH_NS <= 300_000);
        }
    }
}
