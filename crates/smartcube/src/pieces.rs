//! A cube as numbered pieces, which is how smart cubes describe themselves.

use twist_cube::Cube;
use twist_types::Face;

/// The stickers of each corner, U or D first and then clockwise, in the order that cubes count them.
const CORNERS: [[usize; 3]; 8] = [
    [8, 9, 20],
    [6, 18, 38],
    [0, 36, 47],
    [2, 45, 11],
    [29, 26, 15],
    [27, 44, 24],
    [33, 53, 42],
    [35, 17, 51],
];

const EDGES: [[usize; 2]; 12] = [
    [5, 10],
    [7, 19],
    [3, 37],
    [1, 46],
    [32, 16],
    [28, 25],
    [30, 43],
    [34, 52],
    [23, 12],
    [21, 41],
    [50, 39],
    [48, 14],
];

/// For each place, which piece is there and how it is twisted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pieces {
    pub corners: [u8; 8],
    pub twists: [u8; 8],
    pub edges: [u8; 12],
    pub flips: [u8; 12],
}

fn all_different<const N: usize>(numbers: [u8; N]) -> bool {
    let seen = numbers.iter().filter(|n| usize::from(**n) < N).fold(0u32, |seen, n| seen | 1 << n);
    seen == (1 << N) - 1
}

/// Whether an odd number of swaps leads here.
fn odd<const N: usize>(numbers: [u8; N]) -> bool {
    let swaps =
        (0..N).flat_map(|i| (i + 1..N).map(move |j| (i, j))).filter(|(i, j)| numbers[*i] > numbers[*j]);
    swaps.count() % 2 == 1
}

impl Pieces {
    /// Whether turns can lead here.
    pub fn possible(&self) -> bool {
        all_different(self.corners)
            && all_different(self.edges)
            && self.twists.iter().all(|t| *t < 3)
            && self.flips.iter().all(|f| *f < 2)
            && self.twists.iter().sum::<u8>() % 3 == 0
            && self.flips.iter().sum::<u8>() % 2 == 0
            && odd(self.corners) == odd(self.edges)
    }

    /// Where the sticker in each of the 54 places belongs. Only for a possible cube.
    fn homes(&self) -> [u8; 54] {
        let mut homes: [u8; 54] = std::array::from_fn(|i| i as u8);
        for (place, stickers) in CORNERS.iter().enumerate() {
            let home = CORNERS[usize::from(self.corners[place])];
            for i in 0..3 {
                homes[stickers[(i + usize::from(self.twists[place])) % 3]] = home[i] as u8;
            }
        }
        for (place, stickers) in EDGES.iter().enumerate() {
            let home = EDGES[usize::from(self.edges[place])];
            for i in 0..2 {
                homes[stickers[(i + usize::from(self.flips[place])) % 2]] = home[i] as u8;
            }
        }
        homes
    }

    pub fn cube(&self) -> Cube {
        colors(&self.homes())
    }

    /// `None` if the cube isn't possible.
    pub fn of(cube: &Cube) -> Option<Self> {
        let mut out = Pieces { corners: [0; 8], twists: [0; 8], edges: [0; 12], flips: [0; 12] };
        let color = |sticker: usize| Face::ALL[sticker / 9];
        for (place, stickers) in CORNERS.iter().enumerate() {
            (out.corners[place], out.twists[place]) = (0..24)
                .map(|n| (n / 3, n % 3))
                .find(|(piece, twist)| {
                    (0..3).all(|i| cube.0[stickers[(i + twist) % 3]] == color(CORNERS[*piece][i]))
                })
                .map(|(piece, twist)| (piece as u8, twist as u8))?;
        }
        for (place, stickers) in EDGES.iter().enumerate() {
            (out.edges[place], out.flips[place]) = (0..24)
                .map(|n| (n / 2, n % 2))
                .find(|(piece, flip)| {
                    (0..2).all(|i| cube.0[stickers[(i + flip) % 2]] == color(EDGES[*piece][i]))
                })
                .map(|(piece, flip)| (piece as u8, flip as u8))?;
        }
        out.possible().then_some(out)
    }
}

/// Where the sticker in each place belongs. `None` if the cube isn't possible.
pub fn homes(cube: &Cube) -> Option<[u8; 54]> {
    Pieces::of(cube).map(|p| p.homes())
}

/// The cube whose stickers belong at these places.
pub fn colors(homes: &[u8; 54]) -> Cube {
    Cube(homes.map(|home| Face::ALL[usize::from(home) / 9]))
}

#[cfg(test)]
mod tests {
    use rand::{Rng, SeedableRng, rngs::StdRng};
    use twist_types::{Amount, Turn};

    use super::*;

    #[test]
    fn known_example() {
        // F R, from the notes of gan-web-bluetooth.
        let pieces = Pieces {
            corners: [0, 5, 2, 1, 7, 4, 6, 3],
            twists: [1, 2, 0, 2, 1, 1, 0, 2],
            edges: [1, 9, 2, 3, 11, 8, 6, 7, 4, 5, 10, 0],
            flips: [1, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0],
        };
        let cube = Cube::solved().turned([Turn::new(Face::F, Amount::Cw), Turn::new(Face::R, Amount::Cw)]);
        assert_eq!(pieces.cube(), cube);
        assert_eq!(Pieces::of(&cube), Some(pieces));
    }

    #[test]
    fn random_cubes_round_trip() {
        let seed = rand::rng().random();
        println!("seed {seed}");
        let mut rng = StdRng::seed_from_u64(seed);
        let mut cube = Cube::solved();
        for _ in 0..500 {
            cube.turn(Turn::new(Face::ALL[rng.random_range(0..6)], Amount::Cw));
            let pieces = Pieces::of(&cube).unwrap();
            assert!(pieces.possible());
            assert_eq!(pieces.cube(), cube);
        }
    }

    #[test]
    fn impossible_cubes_are_noticed() {
        let mut cube = Cube::solved();
        cube.0.swap(5, 10);
        assert_eq!(Pieces::of(&cube), None);
        let good = Pieces::of(&Cube::solved()).unwrap();
        assert!(!Pieces { twists: [1, 0, 0, 0, 0, 0, 0, 0], ..good }.possible());
        assert!(!Pieces { corners: [1, 0, 2, 3, 4, 5, 6, 7], ..good }.possible());
        assert!(!Pieces { edges: [0; 12], ..good }.possible());
    }
}
