//! Tells possible cubes from impossible ones.

use rand::seq::SliceRandom;

use crate::{CORNERS, Cube, EDGES, Face};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Impossible {
    #[error("there must be nine stickers of each color")]
    ColorCount,
    #[error("the centers are out of place")]
    Centers,
    #[error("an edge or corner has colors that no real piece has")]
    UnknownPiece,
    #[error("the same piece appears twice")]
    RepeatedPiece,
    #[error("one corner is twisted")]
    TwistedCorner,
    #[error("one edge is flipped")]
    FlippedEdge,
    #[error("two pieces are swapped")]
    SwappedPieces,
}

/// One piece: which one it is, and how it is turned within its place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Piece {
    /// Index into [`CORNERS`] or [`EDGES`] of the place where it belongs.
    pub home: usize,
    /// Which sticker of its present place holds the piece's own first sticker.
    pub turned: usize,
}

/// A cube as pieces instead of stickers, in the order of [`CORNERS`] and [`EDGES`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pieces {
    pub corners: [Piece; 8],
    pub edges: [Piece; 12],
}

impl Cube {
    pub fn check(&self) -> Result<(), Impossible> {
        self.pieces().map(|_| ())
    }

    /// The pieces of a possible cube.
    pub fn pieces(&self) -> Result<Pieces, Impossible> {
        if Face::ALL.iter().any(|f| self.0.iter().filter(|s| *s == f).count() != 9) {
            return Err(Impossible::ColorCount);
        }
        if Face::ALL.iter().any(|f| self.sticker(*f, 4) != *f) {
            return Err(Impossible::Centers);
        }
        let corners = self.identify(&CORNERS)?;
        let edges = self.identify(&EDGES)?;
        if repeats(&corners) || repeats(&edges) {
            return Err(Impossible::RepeatedPiece);
        }
        if corners.iter().map(|p| p.turned).sum::<usize>() % 3 != 0 {
            return Err(Impossible::TwistedCorner);
        }
        if edges.iter().map(|p| p.turned).sum::<usize>() % 2 != 0 {
            return Err(Impossible::FlippedEdge);
        }
        if odd(&corners) != odd(&edges) {
            return Err(Impossible::SwappedPieces);
        }
        Ok(Pieces { corners, edges })
    }

    fn identify<const S: usize, const N: usize>(
        &self,
        places: &[[usize; S]; N],
    ) -> Result<[Piece; N], Impossible> {
        let mut out = [Piece::default(); N];
        for (piece, place) in out.iter_mut().zip(places) {
            *piece = (0..N)
                .flat_map(|home| (0..S).map(move |turned| Piece { home, turned }))
                .find(|p| (0..S).all(|k| self.0[place[(k + p.turned) % S]] == color(places[p.home][k])))
                .ok_or(Impossible::UnknownPiece)?;
        }
        Ok(out)
    }

    /// Pieces that no real cube has give stickers that no real cube has.
    pub fn from_pieces(pieces: &Pieces) -> Self {
        let mut cube = Cube::solved();
        cube.place(&CORNERS, &pieces.corners);
        cube.place(&EDGES, &pieces.edges);
        cube
    }

    fn place<const S: usize, const N: usize>(&mut self, places: &[[usize; S]; N], pieces: &[Piece; N]) {
        for (piece, place) in pieces.iter().zip(places) {
            for k in 0..S {
                self.0[place[(k + piece.turned) % S]] = color(places[piece.home][k]);
            }
        }
    }

    /// Every possible cube is equally likely.
    pub fn random(rng: &mut impl rand::Rng) -> Self {
        let mut pieces = Pieces { corners: shuffled(rng, 3), edges: shuffled(rng, 2) };
        // Exactly half of all arrangements are possible. Swapping two fixed edges turns each impossible
        // one into a different possible one, which keeps the choice even.
        if odd(&pieces.corners) != odd(&pieces.edges) {
            let [a, b, ..] = &mut pieces.edges;
            std::mem::swap(&mut a.home, &mut b.home);
        }
        Cube::from_pieces(&pieces)
    }
}

/// The color a sticker has on a solved cube.
fn color(sticker: usize) -> Face {
    Face::ALL[sticker / 9]
}

fn repeats(pieces: &[Piece]) -> bool {
    (0..pieces.len()).any(|home| !pieces.iter().any(|p| p.home == home))
}

/// Whether it takes an odd number of swaps to bring every piece home.
pub fn odd(pieces: &[Piece]) -> bool {
    let inversions = pieces.iter().enumerate().flat_map(|(i, a)| pieces[..i].iter().map(move |b| (a, b)));
    inversions.filter(|(a, b)| b.home > a.home).count() % 2 == 1
}

/// Pieces in random order. All are turned at random except the last, which makes up the total.
fn shuffled<const N: usize>(rng: &mut impl rand::Rng, ways: usize) -> [Piece; N] {
    let mut homes: [usize; N] = std::array::from_fn(|i| i);
    homes.shuffle(rng);
    let mut total = 0;
    std::array::from_fn(|i| {
        let turned = if i + 1 < N { rng.random_range(0..ways) } else { (ways - total % ways) % ways };
        total += turned;
        Piece { home: homes[i], turned }
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use rand::{Rng, SeedableRng, rngs::StdRng};

    use super::*;
    use crate::{Amount, Turn};

    fn swap_places<const S: usize>(cube: &mut Cube, a: [usize; S], b: [usize; S]) {
        for (a, b) in a.into_iter().zip(b) {
            cube.0.swap(a, b);
        }
    }

    #[test]
    fn turned_cubes_are_possible() {
        let mut rng = StdRng::seed_from_u64(1);
        let mut cube = Cube::solved();
        assert_eq!(cube.check(), Ok(()));
        for _ in 0..2000 {
            let amount = [Amount::Cw, Amount::Half, Amount::Ccw][rng.random_range(0..3)];
            cube.turn(Turn::new(Face::ALL[rng.random_range(0..6)], amount));
            assert_eq!(cube.check(), Ok(()), "{cube}");
            assert_eq!(Cube::from_pieces(&cube.pieces().unwrap()), cube);
        }
    }

    #[test]
    fn each_kind_of_impossible_cube_is_named() {
        let mut rng = StdRng::seed_from_u64(2);
        for _ in 0..200 {
            let good = Cube::random(&mut rng);
            let (c, e) = (rng.random_range(0..8), rng.random_range(0..12));

            let mut cube = good;
            let sticker = rng.random_range(0..54);
            cube.0[sticker] = Face::ALL[(cube.0[sticker].index() + 1) % 6];
            assert_eq!(cube.check(), Err(Impossible::ColorCount));

            let mut cube = good;
            cube.0.swap(4, 13);
            assert_eq!(cube.check(), Err(Impossible::Centers));

            for turns in 1..3 {
                let mut cube = good;
                let [x, y, z] = CORNERS[c].map(|s| good.0[s]);
                let twisted = if turns == 1 { [z, x, y] } else { [y, z, x] };
                CORNERS[c].into_iter().zip(twisted).for_each(|(s, color)| cube.0[s] = color);
                assert_eq!(cube.check(), Err(Impossible::TwistedCorner));
            }

            let mut cube = good;
            cube.0.swap(EDGES[e][0], EDGES[e][1]);
            assert_eq!(cube.check(), Err(Impossible::FlippedEdge));

            let mut cube = good;
            swap_places(&mut cube, EDGES[e], EDGES[(e + 1) % 12]);
            assert_eq!(cube.check(), Err(Impossible::SwappedPieces));

            let mut cube = good;
            swap_places(&mut cube, CORNERS[c], CORNERS[(c + 3) % 8]);
            assert_eq!(cube.check(), Err(Impossible::SwappedPieces));

            // Two stickers exchanged on one corner make its mirror image, which no cube has.
            let mut cube = good;
            cube.0.swap(CORNERS[c][0], CORNERS[c][1]);
            assert_eq!(cube.check(), Err(Impossible::UnknownPiece));
        }
    }

    #[test]
    fn a_piece_that_appears_twice_is_noticed() {
        // UF and DB become UB and DF, while the real UB and DF stay where they are.
        let mut cube = Cube::solved();
        let edge = |a: Face, b: Face| *EDGES.iter().find(|e| color(e[0]) == a && color(e[1]) == b).unwrap();
        cube.0[edge(Face::U, Face::F)[1]] = Face::B;
        cube.0[edge(Face::D, Face::B)[1]] = Face::F;
        assert_eq!(cube.check(), Err(Impossible::RepeatedPiece));
    }

    #[test]
    fn random_cubes_are_possible_and_spread_evenly() {
        let mut rng = StdRng::seed_from_u64(3);
        const COUNT: usize = 24_000;
        let mut corners = [[0usize; 24]; 8];
        let mut edges = [[0usize; 24]; 12];
        let mut odd_ones = 0;
        let mut seen = HashSet::new();
        for _ in 0..COUNT {
            let cube = Cube::random(&mut rng);
            let pieces = cube.pieces().unwrap();
            assert!(seen.insert(cube));
            odd_ones += usize::from(odd(&pieces.corners));
            pieces.corners.iter().enumerate().for_each(|(i, p)| corners[i][p.home * 3 + p.turned] += 1);
            pieces.edges.iter().enumerate().for_each(|(i, p)| edges[i][p.home * 2 + p.turned] += 1);
        }
        // Each piece is in each of its 24 positions 1000 times on average, with a spread of about 31.
        for count in corners.iter().chain(&edges).flatten() {
            assert!((840..1160).contains(count), "{count}");
        }
        assert!((11_600..12_400).contains(&odd_ones), "{odd_ones}");
    }
}
