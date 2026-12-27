//! Cubes that look nice.

use crate::{Cube, notation};

pub struct Pattern {
    pub id: &'static str,
    pub name: &'static str,
    pub cube: Cube,
}

const PATTERNS: [(&str, &str, &str); 12] = [
    ("checkerboard", "Checkerboard", "U2 D2 R2 L2 F2 B2"),
    ("six-spots", "Six spots", "U D' R L' F B' U D'"),
    ("four-spots", "Four spots", "F2 B2 U D' R2 L2 U D'"),
    ("cube-in-cube", "Cube in a cube", "F L F U' R U F2 L2 U' L' B D' B' L2 U"),
    ("cube-in-cube-in-cube", "Cube in a cube in a cube", "U' L' U' F' R2 B' R F U B2 U B' L U' F U R F'"),
    ("six-crosses", "Six crosses", "R2 L' D F2 R' D' R' L U' D R D B2 R' U D2"),
    ("superflip", "Superflip", "U R2 F B R B2 R U2 L B2 R U' D' R2 F R' L B2 U2 F2"),
    ("stripes", "Stripes", "F U F R L2 B D' R D2 L D' B R2 L F U F"),
    ("gift-box", "Gift box", "U B2 R2 B2 L2 F2 R2 D' F2 L2 B F' L F2 D U' R2 F' L' R'"),
    ("anaconda", "Anaconda", "L U B' U' R L' B R' F B' D R D' F'"),
    ("python", "Python", "F2 R' B' U R' L F' L F' B D' R B L2"),
    ("tetris", "Tetris", "L R F B U' D' L' R'"),
];

pub fn all() -> Vec<Pattern> {
    PATTERNS
        .into_iter()
        .map(|(id, name, turns)| {
            let turns = notation::parse(turns).expect("the list above is valid").turns;
            Pattern { id, name, cube: Cube::solved().turned(turns) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::{CORNERS, EDGES, Face};

    const SIDES: [Face; 4] = [Face::R, Face::F, Face::L, Face::B];

    fn cube(id: &str) -> Cube {
        all().into_iter().find(|p| p.id == id).unwrap().cube
    }

    /// Numbers the colors in order of first appearance, so that only the shape is left.
    fn shape<T: PartialEq + Copy>(stickers: [T; 9]) -> [usize; 9] {
        let mut colors = Vec::new();
        stickers.map(|color| {
            colors.iter().position(|c| *c == color).unwrap_or_else(|| {
                colors.push(color);
                colors.len() - 1
            })
        })
    }

    fn rotations(mut stickers: [usize; 9]) -> [[usize; 9]; 4] {
        [(); 4].map(|_| {
            stickers = std::array::from_fn(|i| stickers[(2 - i % 3) * 3 + i / 3]);
            stickers
        })
    }

    fn assert_shapes(id: &str, faces: &[Face], allowed: &[[usize; 9]]) {
        let cube = cube(id);
        for face in faces {
            let found = shape(std::array::from_fn(|i| cube.sticker(*face, i)));
            assert!(allowed.iter().any(|a| shape(*a) == found), "{id} {face:?} {found:?}");
        }
    }

    #[test]
    fn all_are_possible_unsolved_and_different() {
        let patterns = all();
        for p in &patterns {
            assert_eq!(p.cube.check(), Ok(()), "{}", p.id);
            assert!(!p.cube.is_solved(), "{}", p.id);
        }
        assert_eq!(patterns.iter().map(|p| p.cube).collect::<HashSet<_>>().len(), patterns.len());
        assert_eq!(patterns.iter().map(|p| p.id).collect::<HashSet<_>>().len(), patterns.len());
    }

    #[test]
    fn faces_look_as_named() {
        const CHECKS: [usize; 9] = [0, 1, 0, 1, 0, 1, 0, 1, 0];
        const SPOT: [usize; 9] = [0, 0, 0, 0, 1, 0, 0, 0, 0];
        const PLAIN: [usize; 9] = [0, 0, 0, 0, 0, 0, 0, 0, 0];
        const CROSS: [usize; 9] = [0, 1, 0, 1, 1, 1, 0, 1, 0];
        const STRIPES: [usize; 9] = [0, 1, 2, 0, 1, 2, 0, 1, 2];
        assert_shapes("checkerboard", &Face::ALL, &[CHECKS]);
        assert_shapes("six-spots", &Face::ALL, &[SPOT]);
        assert_shapes("four-spots", &SIDES, &[SPOT]);
        assert_shapes("four-spots", &[Face::U, Face::D], &[PLAIN]);
        assert_shapes("six-crosses", &Face::ALL, &[CROSS]);
        assert_shapes("stripes", &SIDES, &[STRIPES]);
        assert_shapes("stripes", &[Face::U, Face::D], &[PLAIN]);
        assert_shapes("gift-box", &SIDES, &[STRIPES]);
        assert_shapes("gift-box", &[Face::U, Face::D], &[CROSS]);
        // Two L pieces around the center, either way round.
        let pieces = [rotations([1, 1, 2, 1, 0, 2, 1, 2, 2]), rotations([1, 2, 2, 1, 0, 2, 1, 1, 2])];
        assert_shapes("tetris", &Face::ALL, pieces.as_flattened());
        // A two by two block in a corner, inside an L.
        assert_shapes("cube-in-cube", &Face::ALL, &rotations([1, 1, 1, 1, 0, 0, 1, 0, 0]));
        // One corner, inside an L, inside a larger L.
        assert_shapes("cube-in-cube-in-cube", &Face::ALL, &rotations([1, 1, 1, 1, 0, 0, 1, 0, 2]));
    }

    #[test]
    fn superflip_turns_every_edge_over_in_place() {
        let cube = cube("superflip");
        let solved = Cube::solved();
        assert!(CORNERS.iter().flatten().all(|s| cube.0[*s] == solved.0[*s]));
        assert!(EDGES.iter().all(|[a, b]| cube.0[*a] == solved.0[*b] && cube.0[*b] == solved.0[*a]));
    }

    /// A ribbon in each face's own color runs over all six faces and closes on itself.
    #[test]
    fn snakes_run_around_the_whole_cube() {
        for (id, straight_faces) in [("anaconda", 0), ("python", 2)] {
            let cube = cube(id);
            let snake = |s: usize| cube.0[s] == Face::ALL[s / 9];
            let mut straight = 0;
            for face in Face::ALL {
                let on: Vec<usize> = (0..9).filter(|i| snake(face.index() * 9 + i)).collect();
                assert!(on.len() == 3 && on.contains(&4) && on.iter().all(|i| i % 2 == 1 || *i == 4), "{id}");
                straight += usize::from(on[0] + on[2] == 8);
                let rest: HashSet<Face> =
                    (0..9).filter(|i| !on.contains(i)).map(|i| cube.sticker(face, i)).collect();
                assert_eq!(rest.len(), 1, "{id}");
            }
            assert_eq!(straight, straight_faces, "{id}");
            // Every end of the ribbon on one face continues on the next.
            let crossings: Vec<_> = EDGES.iter().filter(|[a, _]| snake(*a)).collect();
            assert!(EDGES.iter().all(|[a, b]| snake(*a) == snake(*b)), "{id}");
            let mut reached = vec![0];
            for _ in 0..6 {
                for [a, b] in &crossings {
                    for (from, to) in [(a / 9, b / 9), (b / 9, a / 9)] {
                        if reached.contains(&from) && !reached.contains(&to) {
                            reached.push(to);
                        }
                    }
                }
            }
            assert_eq!((crossings.len(), reached.len()), (6, 6), "{id}");
        }
    }
}
