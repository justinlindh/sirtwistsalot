//! What is in a cube's packets, once they are decrypted.
//!
//! Each kind of cube can be read and written, both ways, so that the mock speaks what a real cube does.

mod bits;
mod gen2;
mod gen4;

use twist_cube::Cube;
use twist_types::{Amount, Face, Turn};

/// A family of cubes that speak alike. The numbers are the usual ones for GAN's cubes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Generation {
    /// Such as the i3.
    Two,
    /// Such as the i Carry 4.
    Four,
}

/// How a family is reached: the ids of its service, of what is written to it and of what it reports with.
pub struct Services {
    pub service: u128,
    pub commands: u128,
    pub reports: u128,
}

impl Generation {
    pub const ALL: [Generation; 2] = [Generation::Two, Generation::Four];

    pub const fn services(self) -> Services {
        match self {
            Generation::Two => Services {
                service: 0x6e400001_b5a3_f393_e0a9_e50e24dc4179,
                commands: 0x28be4a4a_cd67_11e9_a32f_2a2ae2dbcce4,
                reports: 0x28be4cb6_cd67_11e9_a32f_2a2ae2dbcce4,
            },
            Generation::Four => Services {
                service: 0x00000010_0000_fff7_fff6_fff5fff4fff0,
                commands: 0x0000fff5_0000_1000_8000_00805f9b34fb,
                reports: 0x0000fff6_0000_1000_8000_00805f9b34fb,
            },
        }
    }

    /// `None` if this can't be a packet of such a cube, for example because the key was wrong. Things that a
    /// cube may say but nobody here needs come out as an empty list.
    pub fn read(self, packet: &[u8]) -> Option<Vec<Said>> {
        match self {
            Generation::Two => gen2::read(packet),
            Generation::Four => gen4::read(packet),
        }
    }

    pub fn ask(self, ask: Ask) -> Vec<u8> {
        match self {
            Generation::Two => gen2::ask(ask),
            Generation::Four => gen4::ask(ask),
        }
    }

    /// The cube's side of [`Generation::read`].
    pub fn say(self, said: &Said) -> Vec<u8> {
        match self {
            Generation::Two => gen2::say(said),
            Generation::Four => gen4::say(said),
        }
    }

    /// The cube's side of [`Generation::ask`].
    pub fn asked(self, packet: &[u8]) -> Option<Ask> {
        match self {
            Generation::Two => gen2::asked(packet),
            Generation::Four => gen4::asked(packet),
        }
    }
}

/// What a cube says. Turns are always quarter turns, and `counter` goes up by one with each.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// The last turns, newest first, each with the milliseconds since the one before it. `counter` belongs to
    /// the newest.
    Recent { counter: u8, turns: [(Turn, u16); 7] },
    /// One turn, with the cube's clock in milliseconds.
    Turned { counter: u8, turn: Turn, clock: u32 },
    /// Turns that were asked for again, newest first. `counter` belongs to the newest.
    Earlier { counter: u8, turns: Vec<Turn> },
    /// How the cube believes to be. Some models always say 0 for the counter.
    State { counter: u16, cube: Cube },
    /// How it's held, as the rotation x, y, z, w that takes the cube there. Its red side points along x, white
    /// along y and green along z.
    Held([f32; 4]),
    /// In percent.
    Battery(u8),
    /// It's about to go to sleep.
    Goodbye,
}

/// What a cube can be asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    State,
    Battery,
    /// `count` turns up to this one. Not every family can do that.
    Earlier {
        counter: u8,
        count: u8,
    },
}

fn turn(face: usize, back: bool) -> Option<Turn> {
    let amount = if back { Amount::Ccw } else { Amount::Cw };
    Face::ALL.get(face).map(|face| Turn::new(*face, amount))
}

fn is_back(turn: Turn) -> bool {
    turn.amount == Amount::Ccw
}

/// The cube's axes point to red, blue and white. `None` if this can't be a rotation.
fn held([w, x, y, z]: [f32; 4]) -> Option<[f32; 4]> {
    let length = (w * w + x * x + y * y + z * z).sqrt();
    (0.8..1.2).contains(&length).then(|| [x, z, -y, w].map(|v| v / length))
}

/// The other way round.
fn unheld([x, y, z, w]: [f32; 4]) -> [f32; 4] {
    [w, x, -z, y]
}

#[cfg(test)]
mod tests {
    use rand::{Rng, RngCore, SeedableRng, rngs::StdRng};

    use super::*;

    fn random_turn(rng: &mut StdRng) -> Turn {
        turn(rng.random_range(0..6), rng.random()).unwrap()
    }

    fn close(a: &Said, b: &Said) -> bool {
        match (a, b) {
            (Said::Held(a), Said::Held(b)) => a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3),
            _ => a == b,
        }
    }

    #[test]
    fn everything_a_cube_says_can_be_read() {
        let seed = rand::rng().random();
        println!("seed {seed}");
        let mut rng = StdRng::seed_from_u64(seed);
        for _ in 0..300 {
            let cube = Cube::solved().turned((0..30).map(|_| random_turn(&mut rng)));
            let mut way: [f32; 4] = std::array::from_fn(|_| rng.random_range(-1.0..1.0));
            way[3] += 2.0;
            let length = way.iter().map(|v| v * v).sum::<f32>().sqrt();
            let common = [
                Said::State { counter: rng.random_range(0..256), cube },
                Said::Held(way.map(|v| v / length)),
                Said::Battery(rng.random_range(0..=100)),
                Said::Goodbye,
            ];
            let recent = Said::Recent {
                counter: rng.random(),
                turns: std::array::from_fn(|_| (random_turn(&mut rng), rng.random())),
            };
            let turned =
                Said::Turned { counter: rng.random(), turn: random_turn(&mut rng), clock: rng.random() };
            let count = 2 * rng.random_range(1..=6);
            let earlier = Said::Earlier {
                counter: rng.random(),
                turns: (0..count).map(|_| random_turn(&mut rng)).collect(),
            };
            for (generation, own) in
                [(Generation::Two, vec![recent]), (Generation::Four, vec![turned, earlier])]
            {
                for said in own.iter().chain(&common) {
                    let packet = generation.say(said);
                    assert_eq!(packet.len(), 20);
                    let read = generation.read(&packet).unwrap();
                    assert!(
                        read.len() == 1 && close(&read[0], said),
                        "{generation:?} {said:?} became {read:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn everything_asked_for_can_be_read() {
        for generation in Generation::ALL {
            for ask in [Ask::State, Ask::Battery] {
                assert_eq!(generation.asked(&generation.ask(ask)), Some(ask));
            }
        }
        let earlier = Ask::Earlier { counter: 201, count: 4 };
        assert_eq!(Generation::Four.asked(&Generation::Four.ask(earlier)), Some(earlier));
    }

    #[test]
    fn noise_never_causes_a_panic() {
        let seed = rand::rng().random();
        println!("seed {seed}");
        let mut rng = StdRng::seed_from_u64(seed);
        for n in 0..50_000 {
            let mut packet = vec![0; n % 30];
            rng.fill_bytes(&mut packet);
            for generation in Generation::ALL {
                let _ = generation.read(&packet);
                let _ = generation.asked(&packet);
            }
        }
    }
}
