//! Bytes on the wire: `postcard` with a sequence number and a CRC, in a COBS frame.
//!
//! ```text
//! 0 │ COBS( sequence, 2 bytes │ postcard message │ CRC-32, 4 bytes ) │ 0
//! ```
//!
//! COBS removes every zero from the contents, so a zero always marks the edge of a frame. Each frame
//! starts with one as well, so that noise on the line before it can't spoil it.
//!
//! The sender numbers its commands and keeps one unanswered command at a time. It repeats a command under
//! the same number until the answer comes, and the Pico answers a repeat without acting on it again.

use crc::{CRC_32_ISO_HDLC, Crc};
use heapless::Vec;
use serde::{Serialize, de::DeserializeOwned};

/// Largest message with its sequence number and CRC. The longest run fits.
const MAX_BODY: usize = 600;
/// COBS adds one byte per 254, and one more. Then come the two zeros.
pub const MAX_FRAME: usize = MAX_BODY + MAX_BODY / 254 + 4;

const SEQ: usize = 2;
const CRC: usize = 4;
const CHECK: Crc<u32> = Crc::<u32>::new(&CRC_32_ISO_HDLC);

#[derive(Clone, Debug, PartialEq)]
pub struct Frame<T> {
    pub seq: u16,
    pub message: T,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// More bytes than any frame has, so the zero between two frames was lost.
    TooLong,
    /// Damaged on the way.
    Damaged,
    /// Arrived whole, but isn't a message this version knows.
    Unknown,
}

/// CRC-32, as in every frame. Also protects what the Pico keeps in flash.
pub fn checksum(bytes: &[u8]) -> u32 {
    CHECK.checksum(bytes)
}

/// Fails only for a message that is larger than any in this crate.
pub fn encode<T: Serialize>(seq: u16, message: &T) -> Result<Vec<u8, MAX_FRAME>, FrameError> {
    let mut body = [0u8; MAX_BODY];
    body[..SEQ].copy_from_slice(&seq.to_le_bytes());
    let used =
        postcard::to_slice(message, &mut body[SEQ..MAX_BODY - CRC]).map_err(|_| FrameError::TooLong)?;
    let end = SEQ + used.len();
    let crc = checksum(&body[..end]).to_le_bytes();
    body[end..end + CRC].copy_from_slice(&crc);

    let mut out = Vec::new();
    // The buffer starts as zeros, which leaves one at the start.
    out.resize_default(MAX_FRAME).map_err(|_| FrameError::TooLong)?;
    let n = cobs::encode(&body[..end + CRC], &mut out[1..MAX_FRAME - 1]);
    out.truncate(n + 2);
    // After a last block of full length, the encoder leaves a needless code here.
    out[n + 1] = 0;
    Ok(out)
}

/// Finds frames in a stream of bytes. After damage it picks up again at the next frame.
#[derive(Debug, Default)]
pub struct Decoder {
    buffer: Vec<u8, MAX_FRAME>,
    too_long: bool,
}

impl Decoder {
    pub const fn new() -> Self {
        Decoder { buffer: Vec::new(), too_long: false }
    }

    /// Takes one byte, and returns something when it ends a frame.
    pub fn push<T: DeserializeOwned>(&mut self, byte: u8) -> Option<Result<Frame<T>, FrameError>> {
        if byte != 0 {
            self.too_long |= self.buffer.push(byte).is_err();
            return None;
        }
        let result = match (self.too_long, self.buffer.is_empty()) {
            (true, _) => Some(Err(FrameError::TooLong)),
            // Two zeros in a row, as between any two frames.
            (false, true) => None,
            (false, false) => Some(open(&mut self.buffer)),
        };
        self.buffer.clear();
        self.too_long = false;
        result
    }
}

fn open<T: DeserializeOwned>(bytes: &mut [u8]) -> Result<Frame<T>, FrameError> {
    let n = cobs::decode_in_place(bytes).map_err(|_| FrameError::Damaged)?;
    let (rest, crc) = bytes[..n].split_last_chunk::<CRC>().ok_or(FrameError::Damaged)?;
    if checksum(rest) != u32::from_le_bytes(*crc) {
        return Err(FrameError::Damaged);
    }
    let (seq, message) = rest.split_first_chunk::<SEQ>().ok_or(FrameError::Damaged)?;
    match postcard::take_from_bytes(message) {
        Ok((message, [])) => Ok(Frame { seq: u16::from_le_bytes(*seq), message }),
        _ => Err(FrameError::Unknown),
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::{vec, vec::Vec as StdVec};

    use rand::{Rng, SeedableRng, rngs::StdRng};
    use twist_types::{Amount, Face, Step, Turn};

    use super::*;
    use crate::{LATEST_START_MS, MAX_STEPS, Speed, ToPico};

    fn longest_run() -> ToPico {
        let step = Step::pair(Turn::new(Face::B, Amount::Ccw), Turn::new(Face::F, Amount::Ccw)).unwrap();
        ToPico::LoadRun {
            run: u32::MAX,
            speed: Speed {
                speed: 9000.0,
                accel: 3e5,
                settle_ms: u16::MAX,
                overshoot_deg: 9.9,
                return_deg: 9.9,
            },
            steps: core::iter::repeat_n(step, MAX_STEPS).collect(),
            starts_ms: core::iter::repeat_n(LATEST_START_MS, MAX_STEPS).collect(),
        }
    }

    fn some_command(rng: &mut StdRng) -> ToPico {
        match rng.random_range(0..5) {
            0 => ToPico::Heartbeat,
            1 => ToPico::Jog { face: Face::L, microsteps: rng.random() },
            2 => ToPico::Lights { ms: rng.random() },
            3 => ToPico::StartRun { run: 0, late_ms: 0 },
            _ => longest_run(),
        }
    }

    fn feed(decoder: &mut Decoder, bytes: &[u8]) -> StdVec<Result<Frame<ToPico>, FrameError>> {
        bytes.iter().filter_map(|b| decoder.push(*b)).collect()
    }

    #[test]
    fn frames_round_trip() {
        let mut rng = StdRng::seed_from_u64(1);
        let mut decoder = Decoder::new();
        for seq in 0..2000u16 {
            let message = some_command(&mut rng);
            let bytes = encode(seq, &message).unwrap();
            assert_eq!(bytes[1..bytes.len() - 1].iter().filter(|b| **b == 0).count(), 0);
            assert_eq!(feed(&mut decoder, &bytes), [Ok(Frame { seq, message })]);
        }
    }

    #[test]
    fn every_frame_ends_with_its_own_zero() {
        // COBS counts in blocks of 254 bytes, so the lengths around that are the special ones.
        for length in 0..=MAX_BODY - SEQ - CRC {
            for filler in [0, 1, 0xff] {
                let bytes = encode(0x0101, &Raw(length, filler)).unwrap();
                assert_eq!((bytes[0], bytes[bytes.len() - 1]), (0, 0), "{length} bytes of {filler}");
                let inside = bytes[1..bytes.len() - 1].iter().filter(|b| **b == 0).count();
                assert_eq!(inside, 0, "{length} bytes of {filler}");
                let mut contents = bytes[1..bytes.len() - 1].to_vec();
                let n = cobs::decode_in_place(&mut contents).unwrap();
                assert_eq!(contents[SEQ..n - CRC], vec![filler; length], "{length} bytes of {filler}");
            }
        }
    }

    /// So many equal bytes, with nothing around them.
    struct Raw(usize, u8);

    impl Serialize for Raw {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            use serde::ser::SerializeTuple;
            let mut tuple = s.serialize_tuple(self.0)?;
            (0..self.0).try_for_each(|_| tuple.serialize_element(&self.1))?;
            tuple.end()
        }
    }

    #[test]
    fn garbage_before_a_frame_does_not_spoil_it() {
        let mut rng = StdRng::seed_from_u64(2);
        let good = encode(7, &ToPico::Stop).unwrap();
        for _ in 0..2000 {
            let mut bytes: StdVec<u8> = (0..rng.random_range(0..900)).map(|_| rng.random()).collect();
            bytes.extend_from_slice(&good);
            let got = feed(&mut Decoder::new(), &bytes);
            assert_eq!(got.last(), Some(&Ok(Frame { seq: 7, message: ToPico::Stop })));
            assert_eq!(got.iter().filter(|r| r.is_ok()).count(), 1, "garbage passed for a message");
        }
    }

    #[test]
    fn a_damaged_frame_is_dropped_and_the_next_one_arrives() {
        let mut rng = StdRng::seed_from_u64(3);
        let next = encode(8, &ToPico::Stop).unwrap();
        for _ in 0..5000 {
            let sent = some_command(&mut rng);
            let mut bytes = encode(7, &sent).unwrap().to_vec();
            let at = rng.random_range(1..bytes.len() - 1);
            match rng.random_range(0..3) {
                0 => bytes[at] ^= rng.random_range(1..=255u8),
                1 => drop(bytes.remove(at)),
                _ => bytes.insert(at, rng.random()),
            }
            let damaged = bytes != encode(7, &sent).unwrap()[..];
            bytes.extend_from_slice(&next);
            let got = feed(&mut Decoder::new(), &bytes);
            assert_eq!(got.last(), Some(&Ok(Frame { seq: 8, message: ToPico::Stop })));
            if damaged {
                // An inserted zero only splits off an empty or a damaged frame, so the original may survive.
                for frame in got[..got.len() - 1].iter().flatten() {
                    assert_eq!(*frame, Frame { seq: 7, message: sent.clone() }, "damage went unnoticed");
                }
            }
        }
    }

    #[test]
    fn a_lost_edge_costs_no_later_frame() {
        let run = encode(1, &longest_run()).unwrap();
        let mut bytes = StdVec::new();
        // Two long frames with no zero between them are longer than any frame.
        bytes.extend_from_slice(&run[..run.len() - 1]);
        bytes.extend_from_slice(&run[1..]);
        bytes.extend_from_slice(&encode(2, &ToPico::Heartbeat).unwrap());
        let got = feed(&mut Decoder::new(), &bytes);
        assert_eq!(got, [Err(FrameError::TooLong), Ok(Frame { seq: 2, message: ToPico::Heartbeat })]);
    }

    #[test]
    fn a_whole_frame_with_an_unknown_message_says_so() {
        let bytes = encode(1, &200u32).unwrap();
        assert_eq!(feed(&mut Decoder::new(), &bytes), [Err(FrameError::Unknown)]);
    }
}
