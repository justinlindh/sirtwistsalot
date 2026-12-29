//! Generation 2. The first four bits of a packet say what it is about, and none has a checksum.

use twist_cube::Cube;

use super::bits::{Bits, put, put_fraction};
use super::{Ask, Said, held, is_back, turn, unheld};
use crate::pieces::Pieces;

const LENGTH: usize = 20;

pub fn read(packet: &[u8]) -> Option<Vec<Said>> {
    let bits = Bits(packet);
    let said = match bits.get(0, 4)? {
        0x1 => {
            let [w, x, y, z] = [4, 20, 36, 52].map(|at| bits.fraction(at));
            Said::Held(held([w?, x?, y?, z?])?)
        }
        0x2 => {
            let mut turns = [(turn(0, false)?, 0); 7];
            for (i, slot) in turns.iter_mut().enumerate() {
                let face = bits.get(12 + 5 * i, 4)? as usize;
                let back = bits.get(16 + 5 * i, 1)? == 1;
                *slot = (turn(face, back)?, bits.get(47 + 16 * i, 16)? as u16);
            }
            Said::Recent { counter: bits.small(4, 8)?, turns }
        }
        0x4 => Said::State { counter: bits.get(4, 8)? as u16, cube: state(&bits, 12, 33, 47, 91)? },
        0x9 => Said::Battery(bits.small(8, 8).filter(|b| *b <= 100)?),
        0xD => Said::Goodbye,
        // About the hardware.
        0x5 => return Some(vec![]),
        _ => return None,
    };
    Some(vec![said])
}

/// The last corner and the last edge are left out, since they follow from the others.
pub fn state(bits: &Bits, corners: usize, twists: usize, edges: usize, flips: usize) -> Option<Cube> {
    let mut p = Pieces { corners: [0; 8], twists: [0; 8], edges: [0; 12], flips: [0; 12] };
    for i in 0..7 {
        p.corners[i] = bits.small(corners + 3 * i, 3)?;
        p.twists[i] = bits.small(twists + 2 * i, 2)?;
    }
    for i in 0..11 {
        p.edges[i] = bits.small(edges + 4 * i, 4)?;
        p.flips[i] = bits.small(flips + i, 1)?;
    }
    p.corners[7] = 28u8.checked_sub(p.corners.iter().sum())?;
    p.edges[11] = 66u8.checked_sub(p.edges.iter().sum())?;
    p.twists[7] = (3 - p.twists.iter().sum::<u8>() % 3) % 3;
    p.flips[11] = p.flips.iter().sum::<u8>() % 2;
    p.possible().then(|| p.cube())
}

pub fn put_state(packet: &mut [u8], cube: &Cube, corners: usize, twists: usize, edges: usize, flips: usize) {
    let Some(p) = Pieces::of(cube) else { return };
    for i in 0..7 {
        put(packet, corners + 3 * i, 3, p.corners[i].into());
        put(packet, twists + 2 * i, 2, p.twists[i].into());
    }
    for i in 0..11 {
        put(packet, edges + 4 * i, 4, p.edges[i].into());
        put(packet, flips + i, 1, p.flips[i].into());
    }
}

pub fn ask(ask: Ask) -> Vec<u8> {
    let mut packet = vec![0; LENGTH];
    packet[0] = match ask {
        // These cubes repeat their last turns by themselves, and the state covers the rest.
        Ask::State | Ask::Earlier { .. } => 0x04,
        Ask::Battery => 0x09,
    };
    packet
}

pub fn asked(packet: &[u8]) -> Option<Ask> {
    match packet.first()? {
        0x04 => Some(Ask::State),
        0x09 => Some(Ask::Battery),
        _ => None,
    }
}

pub fn say(said: &Said) -> Vec<u8> {
    let mut packet = vec![0; LENGTH];
    match said {
        Said::Held(way) => {
            put(&mut packet, 0, 4, 0x1);
            for (at, value) in [4, 20, 36, 52].into_iter().zip(unheld(*way)) {
                put_fraction(&mut packet, at, value);
            }
        }
        Said::Recent { counter, turns } => {
            put(&mut packet, 0, 4, 0x2);
            put(&mut packet, 4, 8, (*counter).into());
            for (i, (turn, since)) in turns.iter().enumerate() {
                put(&mut packet, 12 + 5 * i, 4, turn.face.index() as u32);
                put(&mut packet, 16 + 5 * i, 1, is_back(*turn).into());
                put(&mut packet, 47 + 16 * i, 16, (*since).into());
            }
        }
        Said::State { counter, cube } => {
            put(&mut packet, 0, 4, 0x4);
            put(&mut packet, 4, 8, (*counter).into());
            put_state(&mut packet, cube, 12, 33, 47, 91);
        }
        Said::Battery(percent) => {
            put(&mut packet, 0, 4, 0x9);
            put(&mut packet, 8, 8, (*percent).into());
        }
        Said::Goodbye => put(&mut packet, 0, 4, 0xD),
        // This generation has no packet for these.
        Said::Turned { .. } | Said::Earlier { .. } => {}
    }
    packet
}
