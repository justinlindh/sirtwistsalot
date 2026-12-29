//! Messages between the Pi and the touchscreen. They travel in the frames of `twist_protocol::frame`.
//!
//! The screen chooses and shows things. It never starts a motor: every choice waits for a press of the
//! Start button. The Pi treats all that it sends as unchecked input, and works the same without it.
#![no_std]

use heapless::{String, Vec};
use serde::{Deserialize, Serialize};
use twist_types::{Face, Ring, Tips};

/// Raised on any change to these messages. On a mismatch only [`ToScreen::Hello`], [`FromScreen::Hello`] and
/// the update messages count, so their form must never change.
pub const PROTOCOL_VERSION: u16 = 1;

/// The Pi repeats the view this often, even if nothing changed.
pub const VIEW_EVERY_MS: u32 = 1000;
/// Either side takes the other for gone after this long without a message.
pub const SILENCE_MS: u32 = 3500;
/// Bytes of a new program in one message.
pub const CHUNK: usize = 256;

pub type Name = String<32>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)] // There is no heap on the screen's side to box a view on.
pub enum ToScreen {
    /// First, and as the answer to the screen's own.
    Hello {
        protocol: u16,
        version: Name,
    },
    /// A new program for the screen follows, for this chip revision. It keeps the old one until the new one
    /// has started and talked to the Pi.
    UpdateBegin {
        bytes: u32,
        crc: u32,
    },
    UpdateChunk {
        offset: u32,
        bytes: Vec<u8, CHUNK>,
    },
    UpdateEnd,
    View(View),
    /// One entry of a list to choose from. Sent for the whole list after the greeting and on every change.
    Entry {
        list: List,
        revision: u16,
        index: u8,
        count: u8,
        name: Name,
    },
    /// Where a browser finds the machine, for the QR code.
    Address {
        url: String<96>,
    },
    /// To the message with this sequence number.
    Answer {
        to: u16,
        refused: Option<Refused>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FromScreen {
    /// At every start, and until the Pi answers. `chip` is the revision times 100, such as 301.
    Hello {
        protocol: u16,
        version: Name,
        chip: u16,
    },
    /// The next byte that it expects, or that the update failed.
    Update {
        next: Result<u32, ()>,
    },
    Heartbeat,
    /// Waits for a press of Start, armed or not.
    Choose(Choice),
    /// Drops the choice that is waiting.
    Cancel,
    /// A convenience like the web page's. It cuts no power by itself, as the lid does.
    Stop,
    SetTips(Tips),
    SetSpeed(Pick),
}

/// An entry of a list, and which version of the list it was picked from. The Pi refuses an old one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub revision: u16,
    pub index: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum List {
    Patterns,
    Speeds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    Solve,
    Scramble,
    Pattern(Pick),
}

/// Why nothing came of it, and what to do about that.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Refused {
    pub message: String<96>,
    pub fix: String<96>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// No run can start. `title` and `detail` say why, and what to do.
    Blocked,
    Ready,
    /// A choice from the screen or the web page waits for Start.
    Waiting,
    Reading,
    Planning,
    Turning,
    Checking,
    /// The last run reached its goal.
    Done,
    /// The last run did not.
    Failed,
}

/// Everything that changes on the screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub mode: Mode,
    /// So that the screen shows the same color as the button.
    pub ring: Ring,
    pub title: String<48>,
    pub detail: String<96>,
    /// Colors by their place in the machine, in the usual order of the 54. `None` while unknown.
    pub cube: Option<Vec<Face, 54>>,
    pub steps_done: u8,
    pub steps: u8,
    /// Of the run going on, or else of the last one. The screen counts on by itself while `counting`.
    pub time_ms: Option<u32>,
    pub counting: bool,
    /// Until the waiting choice lapses.
    pub waiting_ms: u32,
    pub tips: Tips,
    /// Entry of [`List::Speeds`]. `None` if the present speed isn't in it.
    pub speed: Option<u8>,
    pub solves: u32,
    pub best_ms: Option<u32>,
    pub average_of_5_ms: Option<u32>,
    /// Shown as a small mark, so that nobody takes the mock for the machine.
    pub mock: bool,
}

#[cfg(test)]
mod tests {
    use twist_protocol::frame::{Decoder, MAX_FRAME, encode};

    use super::*;

    fn full<const N: usize>() -> String<N> {
        core::iter::repeat_n('x', N).collect()
    }

    fn round_trip(message: ToScreen) {
        let frame = encode(7, &message).unwrap();
        assert!(frame.len() <= MAX_FRAME);
        let mut decoder = Decoder::new();
        let got = frame.iter().find_map(|b| decoder.push::<ToScreen>(*b)).unwrap().unwrap();
        assert_eq!((got.seq, got.message), (7, message));
    }

    #[test]
    fn the_largest_messages_fit_in_a_frame() {
        round_trip(ToScreen::View(View {
            mode: Mode::Checking,
            ring: Ring::WhiteBlink,
            title: full(),
            detail: full(),
            cube: Some(core::iter::repeat_n(Face::B, 54).collect()),
            steps_done: u8::MAX,
            steps: u8::MAX,
            time_ms: Some(u32::MAX),
            counting: true,
            waiting_ms: u32::MAX,
            tips: Tips::Corner,
            speed: Some(u8::MAX),
            solves: u32::MAX,
            best_ms: Some(u32::MAX),
            average_of_5_ms: Some(u32::MAX),
            mock: true,
        }));
        round_trip(ToScreen::Answer {
            to: u16::MAX,
            refused: Some(Refused { message: full(), fix: full() }),
        });
        round_trip(ToScreen::UpdateChunk {
            offset: u32::MAX,
            bytes: core::iter::repeat_n(0, CHUNK).collect(),
        });
    }
}
