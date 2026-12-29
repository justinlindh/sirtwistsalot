//! Messages between the Pi and the Pico. Framing lives in [`frame`].
#![no_std]

use heapless::{String, Vec};
use serde::{Deserialize, Serialize};
use twist_types::{Activity, Face, Inputs, Press, Ring, SafetyState, Step, StopReason, Tips};

pub mod frame;

/// Raised on any change to these messages. A mismatch refuses everything but flashing.
pub const PROTOCOL_VERSION: u16 = 7;

/// Longest run the Pico accepts.
pub const MAX_STEPS: usize = 64;

/// No step begins later than this after its run began.
pub const LATEST_START_MS: u32 = 15 * 60 * 1000;

/// Speed of a run. The Pico holds these to its own limits for the fitted tips.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Speed {
    /// Top speed in degrees per second.
    pub speed: f32,
    /// Degrees per second squared.
    pub accel: f32,
    pub settle_ms: u16,
    /// How far to turn past square, because the face lags behind the motor.
    pub overshoot_deg: f32,
    /// How far to come back after that, to free the tip. The motor always ends at its own square, so it goes
    /// on to there by itself. Less than the overshoot does the same as the overshoot.
    pub return_deg: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub tips: Tips,
    /// Microsteps per full step: 1, 2, 4, 8, 16 or 32.
    pub microsteps: u8,
    /// Motors wired the other way round, in [`Face::MOTORS`] order.
    pub reversed: [bool; 6],
    pub hold_ms: u16,
    pub stuck_ms: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)] // There is no heap to box a run on.
pub enum ToPico {
    Hello {
        protocol: u16,
    },
    Heartbeat,
    Configure(Config),
    LoadRun {
        run: u32,
        speed: Speed,
        steps: Vec<Step, MAX_STEPS>,
        /// When each step begins, from the moment the first one can. A step that isn't done by then holds up the
        /// next one. Empty if each follows the one before at once.
        starts_ms: Vec<u32, MAX_STEPS>,
    },
    /// Somebody chose something to do on the touchscreen or the web page. Counts like a press of Start.
    Go,
    /// Refused unless somebody pressed Start or chose something since the last stop.
    ///
    /// `late_ms` is how long ago it should have begun, such as when a person's clock started. The times of its
    /// steps count from then, so pauses get shorter until it has caught up.
    StartRun {
        run: u32,
        late_ms: u16,
    },
    /// Begins an open run, whose steps come later with `Steps`. Refused like `StartRun`.
    ///
    /// The Pico ends it like any finished run: after `EndRun`, after half a minute without a step, and no later
    /// than [`LATEST_START_MS`] after it began.
    Follow {
        run: u32,
        speed: Speed,
    },
    /// What the open run does from step number `from` on. It replaces every step that hasn't begun. The next one
    /// begins as soon as the one before is done.
    ///
    /// Refused with `NoSuchRun` unless this very run is going on, so it never begins anything by itself, and with
    /// `TooLate` if step `from` has begun already.
    Steps {
        run: u32,
        from: u16,
        steps: Vec<Step, MAX_STEPS>,
    },
    /// Leaves out the steps of the present run that haven't begun. It ends like any finished run as soon as the
    /// motors stand still, so this isn't a stop.
    EndRun {
        run: u32,
    },
    Stop,
    /// A slow move of one motor, for calibration. Positive is clockwise.
    Jog {
        face: Face,
        microsteps: i32,
    },
    /// Store the present phase of this motor as square.
    SetSquare {
        face: Face,
    },
    /// The cameras have seen every tip square, which ends a slip.
    ConfirmSquare,
    /// Turns itself off after `ms`. Zero is off.
    Lights {
        ms: u32,
    },
    Activity(Activity),
    /// Part of the self-test: moves one motor a little way off square and holds it there, so that the cameras
    /// can see if its tip follows. The one before goes back first. The Pico alone decides how far and how fast.
    /// Refused unless [`Status::may_nudge`].
    Nudge {
        face: Face,
        clockwise: bool,
    },
    /// Ends the self-test. A motor that is off square goes back, and then the motors go off.
    EndNudges,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResetReason {
    PowerUp,
    Watchdog,
    Requested,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub inputs: Inputs,
    pub safety: SafetyState,
    pub ring: Ring,
    pub motors_on: bool,
    pub lights_on: bool,
    /// False after a slip, until the cameras confirm square.
    pub square_known: bool,
    /// The power has just come on, and nothing has happened since, so the self-test may move the motors.
    pub may_nudge: bool,
}

/// Why a command was refused. Names follow the rules in the spec.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// Nobody has pressed Start or chosen anything since the last stop.
    NotAsked,
    NotReady,
    Busy,
    /// Only square-finding moves are allowed after a slip.
    SquareUnknown,
    NoSuchRun,
    /// A step that would turn two faces that aren't opposite, or two at once with corner tips.
    BadStep,
    BadConfig,
    ProtocolMismatch,
    /// Times for some steps but not for others, out of order, or later than [`LATEST_START_MS`].
    BadStarts,
    /// The step that something was meant for has begun.
    TooLate,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FromPico {
    HelloAck {
        protocol: u16,
        firmware: String<32>,
        reset: ResetReason,
        square_known: bool,
    },
    /// The command with this sequence number was accepted.
    Ack {
        seq: u16,
    },
    Refused {
        seq: u16,
        why: Refusal,
    },
    Status(Status),
    StartButton(Press),
    RunStarted {
        run: u32,
        at_us: u64,
    },
    /// An open run begins this step now. Only here it's certain which one it is, since `Steps` may have replaced
    /// it at the last moment.
    StepBegun {
        run: u32,
        step: u16,
        what: Step,
        at_us: u64,
    },
    StepDone {
        run: u32,
        step: u16,
        at_us: u64,
    },
    RunFinished {
        run: u32,
        at_us: u64,
    },
    RunStopped {
        run: u32,
        steps_done: u16,
        reason: StopReason,
    },
    JogDone {
        face: Face,
    },
    Log {
        level: LogLevel,
        text: String<96>,
    },
    /// This motor stands off square now, for a moment.
    Nudged {
        face: Face,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_survives_the_wire() {
        let stopped = SafetyState::Stopped { reason: StopReason::PowerLost, needs_lid: true };
        for safety in [SafetyState::Ready, stopped] {
            let sent = FromPico::Status(Status {
                inputs: Inputs { loop_closed: true, motor_mv: 24_000, fault: false, start_pressed: true },
                safety,
                ring: Ring::Red,
                motors_on: false,
                lights_on: true,
                square_known: true,
                may_nudge: true,
            });
            let mut buffer = [0u8; 64];
            let bytes = postcard::to_slice(&sent, &mut buffer).unwrap();
            assert_eq!(postcard::from_bytes::<FromPico>(bytes).unwrap(), sent);
        }
    }
}
