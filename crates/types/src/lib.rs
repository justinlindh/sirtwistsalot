//! Vocabulary shared by the Pi, the Pico and the mock machine.
#![cfg_attr(not(feature = "ts"), no_std)]

use serde::{Deserialize, Serialize};

/// A face of the cube, and the motor that turns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Face {
    U,
    R,
    F,
    D,
    L,
    B,
}

impl Face {
    /// Order used by facelet strings.
    pub const ALL: [Face; 6] = [Face::U, Face::R, Face::F, Face::D, Face::L, Face::B];

    /// Order of the STEP and DIR pins on the Pico, and of every per-motor array.
    pub const MOTORS: [Face; 6] = [Face::R, Face::B, Face::L, Face::F, Face::U, Face::D];

    pub const fn opposite(self) -> Face {
        match self {
            Face::U => Face::D,
            Face::R => Face::L,
            Face::F => Face::B,
            Face::D => Face::U,
            Face::L => Face::R,
            Face::B => Face::F,
        }
    }

    /// Position in [`Face::ALL`].
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Position in [`Face::MOTORS`].
    pub const fn motor(self) -> usize {
        match self {
            Face::R => 0,
            Face::B => 1,
            Face::L => 2,
            Face::F => 3,
            Face::U => 4,
            Face::D => 5,
        }
    }

    pub const fn letter(self) -> char {
        match self {
            Face::U => 'U',
            Face::R => 'R',
            Face::F => 'F',
            Face::D => 'D',
            Face::L => 'L',
            Face::B => 'B',
        }
    }

    pub const fn from_letter(c: char) -> Option<Face> {
        Some(match c {
            'U' => Face::U,
            'R' => Face::R,
            'F' => Face::F,
            'D' => Face::D,
            'L' => Face::L,
            'B' => Face::B,
            _ => return None,
        })
    }
}

/// How far a face turns, seen from outside the cube.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Amount {
    Cw,
    Half,
    Ccw,
}

impl Amount {
    /// Signed quarter turns, clockwise positive.
    pub const fn quarters(self) -> i8 {
        match self {
            Amount::Cw => 1,
            Amount::Half => 2,
            Amount::Ccw => -1,
        }
    }

    pub const fn inverse(self) -> Amount {
        match self {
            Amount::Cw => Amount::Ccw,
            Amount::Half => Amount::Half,
            Amount::Ccw => Amount::Cw,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Turn {
    pub face: Face,
    pub amount: Amount,
}

impl Turn {
    pub const fn new(face: Face, amount: Amount) -> Self {
        Turn { face, amount }
    }

    pub const fn inverse(self) -> Self {
        Turn::new(self.face, self.amount.inverse())
    }
}

impl core::fmt::Display for Turn {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let suffix = match self.amount {
            Amount::Cw => "",
            Amount::Half => "2",
            Amount::Ccw => "'",
        };
        write!(f, "{}{}", self.face.letter(), suffix)
    }
}

/// What the motors do at one time: one face, or two opposite faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    first: Turn,
    second: Option<Turn>,
}

impl Step {
    pub const fn single(turn: Turn) -> Self {
        Step { first: turn, second: None }
    }

    /// `None` unless the faces are opposite, since any other pair would collide.
    pub fn pair(a: Turn, b: Turn) -> Option<Self> {
        (a.face.opposite() == b.face).then_some(Step { first: a, second: Some(b) })
    }

    pub fn turns(&self) -> impl Iterator<Item = Turn> + use<> {
        core::iter::once(self.first).chain(self.second)
    }

    /// False for a pair that arrived over the wire and isn't opposite.
    pub fn is_valid(&self) -> bool {
        self.second.is_none_or(|s| s.face == self.first.face.opposite())
    }

    pub const fn is_pair(&self) -> bool {
        self.second.is_some()
    }
}

/// The drive tips fitted to the motors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Tips {
    /// For a cube with robot caps. No play.
    #[default]
    Claw,
    /// For ordinary cubes. Slow, one face at a time.
    Corner,
}

/// What the Pico senses. Voltages are at the motors, in millivolts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Inputs {
    /// Lid, lever and heat switch all closed. They share one wire.
    pub loop_closed: bool,
    pub motor_mv: u32,
    /// Low on the FAULT line. Also true whenever the loop is open.
    pub fault: bool,
    pub start_pressed: bool,
}

/// How the Start button was used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Press {
    /// Released early. Asks for a solve.
    Tap,
    /// Still down, and long enough that letting go will scramble.
    HoldReached,
    /// Released after the hold time. Asks for a scramble.
    Hold,
    /// Down for too long. Ignored until released.
    Stuck,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum StopReason {
    /// Lid, lever or heat switch opened.
    LoopOpened,
    /// Only the motor voltage fell, as with a blown fuse.
    PowerLost,
    DriverFault,
    /// Asked for by the web page or the program.
    Requested,
    /// The Pi went silent during a run.
    LinkLost,
    /// Start was pressed while the ring was white.
    StartPressed,
}

/// The Pico's safety state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum SafetyState {
    /// Lid, lever or heat switch open.
    Open,
    /// Loop closed, but the motors have no power yet.
    NoPower,
    /// Everything in place. Waiting for Start.
    Ready,
    /// Start was pressed. Web runs are allowed for a while.
    Armed,
    /// A run or a calibration move is in progress.
    Moving,
    /// Stopped. `needs_lid` asks for the lid to be opened and closed first.
    Stopped { reason: StopReason, needs_lid: bool },
    /// The motors have power with the loop open. Only unplugging clears it.
    SwitchStuck,
}

/// What the ring on the Start button shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Ring {
    #[default]
    Dark,
    Blue,
    BlueBlink,
    Purple,
    WhiteBlink,
    White,
    Green,
    Red,
}

/// What the Pi is doing, so that the Pico can color the ring.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Activity {
    #[default]
    Idle,
    /// A web action needs a press of Start.
    WaitingForStart,
    /// A web action will move the cube shortly.
    AboutToMove,
    Reading,
    Solved,
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_opposite_faces_pair() {
        for a in Face::ALL {
            for b in Face::ALL {
                let step = Step::pair(Turn::new(a, Amount::Cw), Turn::new(b, Amount::Half));
                assert_eq!(step.is_some(), a.opposite() == b);
            }
        }
    }

    #[test]
    fn motor_order_round_trips() {
        for (i, f) in Face::MOTORS.into_iter().enumerate() {
            assert_eq!(f.motor(), i);
        }
    }
}
