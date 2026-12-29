//! Generation 4. A packet holds one message or more, each with its kind and length first, then zeros, and a
//! checksum at the end.

use crc::{CRC_16_IBM_3740, Crc};
use twist_types::{Face, Turn};

use super::bits::{Bits, put, put_fraction};
use super::gen2::{put_state, state};
use super::{Ask, Said, held, is_back, turn, unheld};

const LENGTH: usize = 20;
const SUM: Crc<u16> = Crc::<u16>::new(&CRC_16_IBM_3740);

/// How a live turn and an earlier one name the faces, in the order of [`Face::ALL`].
const LIVE: [u32; 6] = [2, 32, 8, 1, 16, 4];
const EARLIER: [u32; 6] = [1, 5, 3, 0, 4, 2];

/// A packet without a right sum is still read, since not every model is known to send one. What it says must
/// make sense all the same.
pub fn read(packet: &[u8]) -> Option<Vec<Said>> {
    let end = packet.len().checked_sub(2).filter(|end| *end >= 14)?;
    let (body, sum) = packet.split_at(end);
    let proven = sum == SUM.checksum(body).to_le_bytes();
    let mut said = Vec::new();
    let mut at = 0;
    while let Some([kind, length]) = body.get(at..at + 2).filter(|head| head[0] != 0) {
        let whole = at + 2 + usize::from(*length);
        // Without a sum, its two bytes may belong to the message.
        let part = packet.get(at..whole).filter(|_| whole <= if proven { end } else { packet.len() })?;
        said.extend(message(*kind, part)?);
        at = whole;
    }
    (at > 0).then_some(said)
}

/// The inner `None` is a message that nobody here needs.
fn message(kind: u8, part: &[u8]) -> Option<Option<Said>> {
    let bits = Bits(part);
    let little = |at: usize| Some(u16::from_le_bytes([*part.get(at)?, *part.get(at + 1)?]));
    let said = match kind {
        0x01 => {
            let clock = u32::from(little(2)?) | u32::from(little(4)?) << 16;
            let mask = bits.get(66, 6)?;
            let face = LIVE.iter().position(|m| *m == mask)?;
            Said::Turned { counter: little(6)? as u8, turn: turn(face, bits.get(64, 2)? == 1)?, clock }
        }
        0xD1 => {
            let count = 2 * part.len().saturating_sub(3);
            let turns = (0..count).map(|i| {
                let code = bits.get(24 + 4 * i, 3)?;
                let face = EARLIER.iter().position(|c| *c == code)?;
                turn(face, bits.get(27 + 4 * i, 1)? == 1)
            });
            Said::Earlier { counter: *part.get(2)?, turns: turns.collect::<Option<_>>()? }
        }
        0xED => Said::State { counter: little(2)?, cube: state(&bits, 32, 53, 69, 113)? },
        0xEC => {
            let [w, x, y, z] = [16, 32, 48, 64].map(|at| bits.fraction(at));
            Said::Held(held([w?, x?, y?, z?])?)
        }
        0xEF => Said::Battery(*part.get(2..)?.last().filter(|b| **b <= 100)?),
        0xEA => Said::Goodbye,
        // About the hardware, and whatever newer programs of the cubes add.
        _ => return Some(None),
    };
    Some(Some(said))
}

pub fn ask(ask: Ask) -> Vec<u8> {
    let mut packet = match ask {
        Ask::State => vec![0xDD, 0x04, 0x00, 0xED],
        Ask::Battery => vec![0xDD, 0x04, 0x00, 0xEF],
        Ask::Earlier { counter, count } => vec![0xD1, 0x04, counter, 0, count, 0],
    };
    packet.resize(LENGTH, 0);
    packet
}

pub fn asked(packet: &[u8]) -> Option<Ask> {
    match packet {
        [0xDD, 0x04, 0x00, 0xED, ..] => Some(Ask::State),
        [0xDD, 0x04, 0x00, 0xEF, ..] => Some(Ask::Battery),
        [0xD1, 0x04, counter, 0, count, 0, ..] => Some(Ask::Earlier { counter: *counter, count: *count }),
        _ => None,
    }
}

pub fn say(said: &Said) -> Vec<u8> {
    let mut packet = vec![0; LENGTH];
    let face = |names: [u32; 6], turn: Turn| names[Face::index(turn.face)];
    let mut head = |kind: u8, length: u8| (packet[0], packet[1]) = (kind, length);
    match said {
        Said::Turned { counter, turn, clock } => {
            head(0x01, 7);
            packet[2..6].copy_from_slice(&clock.to_le_bytes());
            packet[6] = *counter;
            put(&mut packet, 64, 2, is_back(*turn).into());
            put(&mut packet, 66, 6, face(LIVE, *turn));
        }
        Said::Earlier { counter, turns } => {
            head(0xD1, 1 + turns.len().div_ceil(2) as u8);
            packet[2] = *counter;
            for (i, turn) in turns.iter().enumerate() {
                put(&mut packet, 24 + 4 * i, 3, face(EARLIER, *turn));
                put(&mut packet, 27 + 4 * i, 1, is_back(*turn).into());
            }
        }
        Said::State { counter, cube } => {
            head(0xED, 14);
            packet[2..4].copy_from_slice(&counter.to_le_bytes());
            put_state(&mut packet, cube, 32, 53, 69, 113);
        }
        Said::Held(way) => {
            head(0xEC, 10);
            for (at, value) in [16, 32, 48, 64].into_iter().zip(unheld(*way)) {
                put_fraction(&mut packet, at, value);
            }
        }
        Said::Battery(percent) => {
            head(0xEF, 2);
            packet[3] = *percent;
        }
        Said::Goodbye => head(0xEA, 1),
        // This generation has no packet for it.
        Said::Recent { .. } => {}
    }
    let end = LENGTH - 2;
    let sum = SUM.checksum(&packet[..end]).to_le_bytes();
    packet[end..].copy_from_slice(&sum);
    packet
}
