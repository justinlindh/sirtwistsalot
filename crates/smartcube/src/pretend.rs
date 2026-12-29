//! The cube's side of a connection, for the mock and for tests. It speaks the real packets.

use std::collections::VecDeque;

use twist_cube::Cube;
use twist_types::{Amount, Face, Turn};

use crate::packet::{Ask, Generation, Said};
use crate::{Address, Cipher};

/// Turns that a cube remembers.
const MEMORY: usize = 64;

pub struct Pretend {
    generation: Generation,
    cipher: Cipher,
    /// What it takes itself for, which may be wrong.
    pub believed: Cube,
    /// In percent.
    pub battery: u8,
    counter: u8,
    /// Newest first, with the cube's clock.
    memory: VecDeque<(Turn, u64)>,
}

/// The cube ends the connection.
#[derive(Debug, PartialEq, Eq)]
pub struct HangUp;

impl Pretend {
    pub fn new(generation: Generation, address: Address, believed: Cube) -> Self {
        Pretend {
            generation,
            cipher: Cipher::new(address),
            believed,
            battery: 80,
            counter: 0,
            memory: VecDeque::new(),
        }
    }

    /// Starts counting somewhere else than at 0.
    pub fn counting_from(mut self, counter: u8) -> Self {
        self.counter = counter;
        self
    }

    fn say(&self, said: &Said) -> Vec<u8> {
        self.cipher.encrypt(&self.generation.say(said)).unwrap_or_default()
    }

    /// Makes a quarter turn and tells of it. `clock` is the cube's own, in milliseconds.
    pub fn turn(&mut self, turn: Turn, clock: u64) -> Vec<u8> {
        self.believed.turn(turn);
        self.counter = self.counter.wrapping_add(1);
        self.memory.push_front((turn, clock));
        self.memory.truncate(MEMORY);
        let counter = self.counter;
        match self.generation {
            Generation::Two => {
                let turns = std::array::from_fn(|i| {
                    let Some((turn, at)) = self.memory.get(i) else {
                        return (Turn::new(Face::U, Amount::Cw), 0);
                    };
                    let since = self.memory.get(i + 1).map_or(0, |(_, before)| at - before);
                    // Too long for its counter.
                    (*turn, u16::try_from(since).unwrap_or(0))
                });
                self.say(&Said::Recent { counter, turns })
            }
            Generation::Four => self.say(&Said::Turned { counter, turn, clock: clock as u32 }),
        }
    }

    pub fn held(&self, way: [f32; 4]) -> Vec<u8> {
        self.say(&Said::Held(way))
    }

    pub fn goodbye(&self) -> Vec<u8> {
        self.say(&Said::Goodbye)
    }

    /// Answers a command as it came from the air.
    pub fn answer(&self, command: &[u8]) -> Result<Option<Vec<u8>>, HangUp> {
        let plain = self.cipher.decrypt(command);
        let Some(ask) = plain.and_then(|p| self.generation.asked(&p)) else { return Ok(None) };
        let said = match ask {
            Ask::State => {
                // The counter of the i Carry 4 stands still here.
                let counter = if self.generation == Generation::Two { self.counter.into() } else { 0 };
                Said::State { counter, cube: self.believed }
            }
            Ask::Battery => Said::Battery(self.battery),
            Ask::Earlier { counter, count } => {
                let newest = usize::from(self.counter.wrapping_sub(counter));
                if newest >= self.memory.len() {
                    return Err(HangUp);
                }
                // What it doesn't remember is a zero, which reads as a turn of the lower side.
                let turn = |i| self.memory.get(i).map_or(Turn::new(Face::D, Amount::Cw), |(turn, _)| *turn);
                let turns = (newest..newest + usize::from(count.min(14))).map(turn).collect();
                Said::Earlier { counter, turns }
            }
        };
        Ok(Some(self.say(&said)))
    }
}
