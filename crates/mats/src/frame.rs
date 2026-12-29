//! The frames on the wire.
//!
//! ```text
//! I 0 1 2 3 4 J LF CR      0:12.34, in hundredths
//! I 0 1 2 3 4 5 O LF CR    0:12.345, in thousandths
//! ```
//!
//! A letter, the digits as text, a checksum of 64 plus all digits, and a line end. Both orders of the line
//! end are in use.

use std::time::Duration;

/// What the first letter of a frame says. Many mats send only one or two of them, and not always truly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Reset,
    LeftHand,
    RightHand,
    BothHands,
    Ready,
    Running,
    Stopped,
}

impl Sign {
    pub const ALL: [Sign; 7] = [
        Sign::Reset,
        Sign::LeftHand,
        Sign::RightHand,
        Sign::BothHands,
        Sign::Ready,
        Sign::Running,
        Sign::Stopped,
    ];

    pub fn letter(self) -> u8 {
        match self {
            Sign::Reset => b'I',
            Sign::LeftHand => b'L',
            Sign::RightHand => b'R',
            Sign::BothHands => b'C',
            Sign::Ready => b'A',
            Sign::Running => b' ',
            Sign::Stopped => b'S',
        }
    }

    fn of(letter: u8) -> Option<Sign> {
        Sign::ALL.into_iter().find(|s| s.letter() == letter)
    }
}

/// One look at the mat's display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub sign: Sign,
    pub ms: u32,
    /// Whether the mat counts thousandths. If not, `ms` ends in 0.
    pub thousandths: bool,
}

/// The longest time that fits: 9:59.999.
pub const LONGEST_MS: u32 = 599_999;
/// Bytes of the longest frame.
pub const LONGEST: usize = 10;
const CHECK: u8 = 64;
/// How long one byte takes on the wire.
pub const BYTE: Duration = Duration::from_micros(8_333);

/// How long a frame takes on the wire. What it shows is that old when it has arrived.
pub fn on_the_wire(thousandths: bool) -> Duration {
    BYTE * (if thousandths { LONGEST } else { LONGEST - 1 }) as u32
}

impl Frame {
    /// The frame as a mat sends it. Times beyond [`LONGEST_MS`] start over.
    pub fn bytes(&self) -> Vec<u8> {
        let ms = self.ms % (LONGEST_MS + 1);
        let mut digits = vec![ms / 60_000, ms / 10_000 % 6, ms / 1000 % 10, ms / 100 % 10, ms / 10 % 10];
        if self.thousandths {
            digits.push(ms % 10);
        }
        let digits: Vec<u8> = digits.into_iter().map(|d| d as u8).collect();
        let mut bytes = vec![self.sign.letter()];
        bytes.extend(digits.iter().map(|d| b'0' + d));
        bytes.push(CHECK + digits.iter().sum::<u8>());
        bytes.extend(b"\n\r");
        bytes
    }
}

/// What came of the bytes so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Frame(Frame),
    /// A byte that belongs to no frame.
    Stray(u8),
}

enum Fit {
    Whole(Frame),
    /// More bytes could make it a frame.
    Begun,
    Not,
}

fn fit(bytes: &[u8]) -> Fit {
    let Some(sign) = bytes.first().and_then(|b| Sign::of(*b)) else { return Fit::Not };
    let digits = bytes[1..].iter().take(6).take_while(|b| b.is_ascii_digit()).count();
    let (digits, rest) = bytes[1..].split_at(digits);
    // The tens of the seconds.
    if digits.get(1).is_some_and(|d| *d > b'5') {
        return Fit::Not;
    }
    let sum = CHECK + digits.iter().map(|d| d - b'0').sum::<u8>();
    match (digits.len(), rest) {
        (_, []) => Fit::Begun,
        (5 | 6, [check, end @ ..]) if *check == sum => match end {
            [] | [b'\n' | b'\r'] => Fit::Begun,
            b"\n\r" | b"\r\n" => {
                let number = |digits: &[u8]| digits.iter().fold(0, |n, d| n * 10 + u32::from(d - b'0'));
                let part = number(&digits[1..]) * if digits.len() == 5 { 10 } else { 1 };
                let ms = number(&digits[..1]) * 60_000 + part;
                Fit::Whole(Frame { sign, ms, thousandths: digits.len() == 6 })
            }
            _ => Fit::Not,
        },
        _ => Fit::Not,
    }
}

/// Finds the frames in a stream that may begin anywhere, lose bytes, and carry noise.
#[derive(Clone, Debug, Default)]
pub struct Decoder {
    held: Vec<u8>,
}

impl Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes one byte, and tells what is certain now, in the order in which it came.
    pub fn hear(&mut self, byte: u8, mut found: impl FnMut(Found)) {
        self.held.push(byte);
        // After a mistake, a frame may begin at any of the bytes held.
        while !self.held.is_empty() {
            match fit(&self.held) {
                Fit::Begun => return,
                Fit::Whole(frame) => {
                    self.held.clear();
                    found(Found::Frame(frame));
                }
                Fit::Not => found(Found::Stray(self.held.remove(0))),
            }
        }
    }

    /// Only the frames in `bytes`, for whoever doesn't care about the rest.
    pub fn frames(&mut self, bytes: &[u8]) -> Vec<Frame> {
        let mut frames = Vec::new();
        for byte in bytes {
            self.hear(*byte, |found| {
                if let Found::Frame(frame) = found {
                    frames.push(frame);
                }
            });
        }
        frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(bytes: &[u8]) -> Vec<Found> {
        let mut found = Vec::new();
        let mut decoder = Decoder::new();
        bytes.iter().for_each(|b| decoder.hear(*b, |f| found.push(f)));
        found
    }

    #[test]
    fn known_frames_are_read() {
        // 0:25.27 and 1:08.169, as others have written them down.
        let hundredths = Frame { sign: Sign::Stopped, ms: 25_270, thousandths: false };
        assert_eq!(all(b"S02527P\r\n"), [Found::Frame(hundredths)]);
        assert_eq!(all(b"S02527P\n\r"), [Found::Frame(hundredths)]);
        let thousandths = Frame { sign: Sign::Reset, ms: 68_169, thousandths: true };
        assert_eq!(all(b"I108169Y\n\r"), [Found::Frame(thousandths)]);
        assert_eq!(thousandths.bytes(), b"I108169Y\n\r");
    }

    #[test]
    fn every_time_and_letter_survives_the_wire() {
        for thousandths in [false, true] {
            let mut decoder = Decoder::new();
            for ms in (0..=LONGEST_MS).step_by(if thousandths { 7 } else { 10 }) {
                let frame = Frame { sign: Sign::ALL[ms as usize / 10 % 7], ms, thousandths };
                let mut found = Vec::new();
                frame.bytes().iter().for_each(|b| decoder.hear(*b, |f| found.push(f)));
                assert_eq!(found, [Found::Frame(frame)]);
            }
        }
    }

    #[test]
    fn one_wrong_byte_spoils_a_frame() {
        let good = Frame { sign: Sign::Running, ms: 83_456, thousandths: true }.bytes();
        for at in 1..good.len() {
            for wrong in 0..=255 {
                let mut bytes = good.clone();
                bytes[at] = wrong;
                if bytes != good {
                    assert!(!all(&bytes).iter().any(|f| matches!(f, Found::Frame(_))), "{bytes:?}");
                }
            }
        }
    }

    #[test]
    fn what_is_no_frame_is_told_byte_by_byte() {
        let frame = Frame { sign: Sign::Stopped, ms: 5_100, thousandths: false };
        let mut bytes = b"\0S1S0".to_vec();
        bytes.extend(frame.bytes());
        let strays = b"\0S1S0".map(Found::Stray);
        assert_eq!(all(&bytes), [&strays[..], &[Found::Frame(frame)]].concat());
    }
}
