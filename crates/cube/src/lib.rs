//! The cube as 54 stickers, and how turns move them.

use std::fmt;
use std::sync::LazyLock;

pub use twist_types::{Amount, Face, Step, Turn};

pub mod check;
pub mod notation;
pub mod patterns;

/// Stickers in the usual order: faces U R F D L B, each row by row as seen from outside.
///
/// Each sticker is named by the face whose center has its color.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cube(pub [Face; 54]);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ParseCubeError {
    #[error("a cube has 54 stickers, but this has {0}")]
    Length(usize),
    #[error("'{letter}' at sticker {position} isn't one of U R F D L B")]
    Letter { position: usize, letter: char },
}

impl Cube {
    pub fn solved() -> Self {
        Cube(std::array::from_fn(|i| Face::ALL[i / 9]))
    }

    pub fn is_solved(&self) -> bool {
        *self == Cube::solved()
    }

    pub fn sticker(&self, face: Face, index: usize) -> Face {
        self.0[face.index() * 9 + index]
    }

    pub fn turn(&mut self, turn: Turn) {
        let map = &TURN_MAPS[turn.face.index()];
        for _ in 0..turn.amount.quarters().rem_euclid(4) {
            let old = self.0;
            for (to, from) in map.iter().enumerate() {
                self.0[to] = old[*from];
            }
        }
    }

    pub fn turned(mut self, turns: impl IntoIterator<Item = Turn>) -> Self {
        for t in turns {
            self.turn(t);
        }
        self
    }

    pub fn step(&mut self, step: Step) {
        for t in step.turns() {
            self.turn(t);
        }
    }
}

impl fmt::Display for Cube {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|s| write!(f, "{}", s.letter()))
    }
}

impl fmt::Debug for Cube {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Cube({self})")
    }
}

impl std::str::FromStr for Cube {
    type Err = ParseCubeError;

    /// Checks only the letters. A cube that parses may still be impossible.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut out = [Face::U; 54];
        let count = s.chars().count();
        if count != 54 {
            return Err(ParseCubeError::Length(count));
        }
        for (i, c) in s.chars().enumerate() {
            out[i] = Face::from_letter(c).ok_or(ParseCubeError::Letter { position: i + 1, letter: c })?;
        }
        Ok(Cube(out))
    }
}

/// Where a sticker sits: its small cube, each axis -1, 0 or 1, and the way it faces.
///
/// X points to R, Y to U and Z to F.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub cubie: [i8; 3],
    pub normal: [i8; 3],
}

/// The place of each of the 54 stickers.
pub fn place(sticker: usize) -> Place {
    let (row, col) = ((sticker % 9 / 3) as i8 - 1, (sticker % 3) as i8 - 1);
    // Across and down each face as seen from outside.
    let (normal, right, down) = match Face::ALL[sticker / 9] {
        Face::U => ([0, 1, 0], [1, 0, 0], [0, 0, 1]),
        Face::R => ([1, 0, 0], [0, 0, -1], [0, -1, 0]),
        Face::F => ([0, 0, 1], [1, 0, 0], [0, -1, 0]),
        Face::D => ([0, -1, 0], [1, 0, 0], [0, 0, -1]),
        Face::L => ([-1, 0, 0], [0, 0, 1], [0, -1, 0]),
        Face::B => ([0, 0, -1], [-1, 0, 0], [0, -1, 0]),
    };
    let cubie = std::array::from_fn(|i| normal[i] + right[i] * col + down[i] * row);
    Place { cubie, normal }
}

/// The stickers of each corner piece, the U or D one first, then clockwise as seen from outside.
pub static CORNERS: LazyLock<[[usize; 3]; 8]> = LazyLock::new(|| pieces::<3, 8>());

/// The stickers of each edge piece, the U or D one first, or else the F or B one.
pub static EDGES: LazyLock<[[usize; 2]; 12]> = LazyLock::new(|| pieces::<2, 12>());

fn pieces<const STICKERS: usize, const COUNT: usize>() -> [[usize; STICKERS]; COUNT] {
    let mut found: Vec<[i8; 3]> = Vec::new();
    for s in 0..54 {
        let c = place(s).cubie;
        if c.iter().filter(|v| **v != 0).count() == STICKERS && !found.contains(&c) {
            found.push(c);
        }
    }
    std::array::from_fn(|i| {
        let mut stickers: Vec<usize> = (0..54).filter(|s| place(*s).cubie == found[i]).collect();
        // U and D first, then F and B, then R and L.
        stickers.sort_by_key(|s| [1, 0, 2][place(*s).normal.iter().position(|v| *v != 0).unwrap_or(0)]);
        if STICKERS == 3 {
            let [a, b, c] = [0, 1, 2].map(|n| place(stickers[n]).normal.map(i32::from));
            let turn = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]);
            // A positive triple product runs counterclockwise from outside.
            if turn > 0 {
                stickers.swap(1, 2);
            }
        }
        std::array::from_fn(|n| stickers[n])
    })
}

/// For each face, the sticker that lands on each position after a clockwise quarter turn.
static TURN_MAPS: LazyLock<[[usize; 54]; 6]> = LazyLock::new(|| {
    let places: [Place; 54] = std::array::from_fn(place);
    Face::ALL.map(|face| {
        let axis = place(face.index() * 9 + 4).normal;
        let dot = |v: [i8; 3]| v[0] * axis[0] + v[1] * axis[1] + v[2] * axis[2];
        // Clockwise from outside is a negative quarter turn about the outward axis.
        let rotate = |v: [i8; 3]| {
            let along = dot(v);
            let cross = [
                v[1] * axis[2] - v[2] * axis[1],
                v[2] * axis[0] - v[0] * axis[2],
                v[0] * axis[1] - v[1] * axis[0],
            ];
            std::array::from_fn(|i| cross[i] + axis[i] * along)
        };
        let mut map: [usize; 54] = std::array::from_fn(|i| i);
        for (from, p) in places.iter().enumerate().filter(|(_, p)| dot(p.cubie) == 1) {
            let target = Place { cubie: rotate(p.cubie), normal: rotate(p.normal) };
            let to = places.iter().position(|q| *q == target).expect("a turn keeps the cube's shape");
            map[to] = from;
        }
        map
    })
});

#[cfg(test)]
mod tests {
    use super::*;

    fn turns(s: &str) -> Vec<Turn> {
        s.split_whitespace()
            .map(|t| {
                let face = Face::from_letter(t.chars().next().unwrap()).unwrap();
                let amount = match &t[1..] {
                    "" => Amount::Cw,
                    "2" => Amount::Half,
                    _ => Amount::Ccw,
                };
                Turn::new(face, amount)
            })
            .collect()
    }

    #[test]
    fn four_quarter_turns_cancel() {
        for f in Face::ALL {
            let mut c = Cube::solved();
            for n in 1..=4 {
                c.turn(Turn::new(f, Amount::Cw));
                assert_eq!(c.is_solved(), n == 4);
            }
        }
    }

    #[test]
    fn known_orders() {
        for (seq, order) in [("R U R' U'", 6), ("R U", 105), ("R U2 D' B D'", 1260)] {
            let mut c = Cube::solved();
            let mut n = 0;
            loop {
                c = c.turned(turns(seq));
                n += 1;
                if c.is_solved() {
                    break;
                }
            }
            assert_eq!(n, order, "{seq}");
        }
    }

    #[test]
    fn up_turn_moves_front_row_to_left() {
        let c = Cube::solved().turned(turns("U"));
        assert_eq!(c.sticker(Face::L, 0), Face::F);
        assert_eq!(c.sticker(Face::F, 2), Face::R);
    }

    #[test]
    fn pieces_are_complete_and_clockwise() {
        let mut seen: Vec<usize> = CORNERS.iter().flatten().chain(EDGES.iter().flatten()).copied().collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..54).filter(|s| s % 9 != 4).collect::<Vec<_>>());
        // The corner between U, R and F, in that order clockwise.
        assert!(CORNERS.contains(&[8, 9, 20]));
        assert!(EDGES.contains(&[5, 10]));
    }

    #[test]
    fn text_round_trips() {
        let c = Cube::solved().turned(turns("R U2 F' L D"));
        assert_eq!(c.to_string().parse::<Cube>().unwrap(), c);
    }
}
