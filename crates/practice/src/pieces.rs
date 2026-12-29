//! Puts single pieces where a case wants them, and fills up the rest at random.

use rand::Rng;
use rand::seq::SliceRandom;
use twist_cube::check::{Piece, Pieces, odd};
use twist_cube::{CORNERS, EDGES, Face};

use Face::{B, D, F, L, R, U};

/// The sides around the top, clockwise as seen from above.
const AROUND: [Face; 4] = [B, R, F, L];

/// The places in the top, clockwise from the corner at the back on the left. Even ones are corners.
const RING: [(&str, [Face; 3]); 8] = [
    ("BL", [U, B, L]),
    ("B", [U, B, B]),
    ("BR", [U, R, B]),
    ("R", [U, R, R]),
    ("FR", [U, F, R]),
    ("F", [U, F, F]),
    ("FL", [U, L, F]),
    ("L", [U, L, L]),
];

/// The same side after the whole cube went round the top by this many quarter turns.
pub fn round(side: Face, quarters: usize) -> Face {
    AROUND.iter().position(|f| *f == side).map_or(side, |i| AROUND[(i + quarters) % 4])
}

fn side(sticker: usize) -> Face {
    Face::ALL[sticker / 9]
}

/// The place between these sides.
fn place<const S: usize, const N: usize>(places: &[[usize; S]; N], sides: &[Face]) -> usize {
    let fits = |p: &[usize; S]| p.iter().all(|s| sides.contains(&side(*s)));
    places.iter().position(fits).expect("the sides meet in a corner or an edge")
}

/// A piece at a place whose own first sticker, by its place in [`CORNERS`] or [`EDGES`], shows on `first`.
fn showing<const S: usize>(home: usize, at: &[usize; S], first: Face) -> Piece {
    Piece { home, turned: at.iter().position(|s| side(*s) == first).expect("the side is one of the place's") }
}

pub fn solved() -> Pieces {
    let at_home = |home| Piece { home, turned: 0 };
    Pieces { corners: std::array::from_fn(at_home), edges: std::array::from_fn(at_home) }
}

/// The last layer: where the piece at each place of the ring belongs, and which side shows its top color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Top {
    pub homes: [usize; 8],
    pub shows: [Face; 8],
}

impl Top {
    pub const SOLVED: Top = Top { homes: [0, 1, 2, 3, 4, 5, 6, 7], shows: [U; 8] };

    /// From an entry of [`crate::names::PLL`].
    pub fn pll(cycles: &[&[&str]]) -> Top {
        let mut top = Top::SOLVED;
        for cycle in cycles {
            let place = |name: &&str| RING.iter().position(|(n, _)| n == name).expect("a place of the ring");
            let places: Vec<usize> = cycle.iter().map(place).collect();
            for (i, at) in places.iter().enumerate() {
                top.homes[*at] = places[(i + 1) % places.len()];
            }
        }
        top
    }

    /// From an entry of [`crate::names::OLL`].
    pub fn oll(shows: &str) -> Top {
        let mut sides = shows.chars().filter_map(Face::from_letter);
        Top { shows: [(); 8].map(|()| sides.next().expect("eight sides")), ..Top::SOLVED }
    }

    /// With the top turned `before` quarters first, then this, then the top turned `after` quarters.
    pub fn turned(&self, before: usize, after: usize) -> Top {
        let mut out = *self;
        for i in 0..8 {
            let to = (i + 2 * after) % 8;
            out.homes[to] = (self.homes[i] + 2 * before) % 8;
            out.shows[to] = round(self.shows[i], after);
        }
        out
    }

    /// `None` if the first two layers aren't done.
    pub fn of(pieces: &Pieces) -> Option<Top> {
        let (mut top, mut below) = (Top::SOLVED, *pieces);
        let home = solved();
        for (i, (_, sides)) in RING.iter().enumerate() {
            let (piece, first) = if i % 2 == 0 {
                let at = place(&CORNERS, sides);
                let piece = std::mem::replace(&mut below.corners[at], home.corners[at]);
                (CORNERS[piece.home].map(side).to_vec(), side(CORNERS[at][piece.turned]))
            } else {
                let at = place(&EDGES, sides);
                let piece = std::mem::replace(&mut below.edges[at], home.edges[at]);
                (EDGES[piece.home].map(side).to_vec(), side(EDGES[at][piece.turned]))
            };
            let belongs = |(_, sides): &(&str, [Face; 3])| {
                piece.iter().all(|f| sides.contains(f)) && sides.iter().all(|f| piece.contains(f))
            };
            top.homes[i] = RING.iter().position(belongs)?;
            top.shows[i] = first;
        }
        (below == home).then_some(top)
    }

    pub fn pieces(&self) -> Pieces {
        let mut pieces = solved();
        for (i, (_, sides)) in RING.iter().enumerate() {
            let home = &RING[self.homes[i]].1;
            if i % 2 == 0 {
                let at = place(&CORNERS, sides);
                pieces.corners[at] = showing(place(&CORNERS, home), &CORNERS[at], self.shows[i]);
            } else {
                let at = place(&EDGES, sides);
                pieces.edges[at] = showing(place(&EDGES, home), &EDGES[at], self.shows[i]);
            }
        }
        pieces
    }
}

/// Where the corner and the edge of the slot in front on the right are, as in [`crate::names::F2L`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pair {
    /// The sides that show the corner's bottom, right and front color.
    pub corner: [Face; 3],
    /// The sides that show the edge's front and right color.
    pub edge: [Face; 2],
}

impl Pair {
    pub const HOME: Pair = Pair { corner: [D, R, F], edge: [F, R] };

    pub fn read(corner: &str, edge: &str) -> Pair {
        let mut sides = corner.chars().chain(edge.chars()).filter_map(Face::from_letter);
        let mut next = || sides.next().expect("three sides and two");
        Pair { corner: [next(), next(), next()], edge: [next(), next()] }
    }

    /// With the top turned by this many quarters. What isn't in the top stays.
    pub fn top_turned(&self, quarters: usize) -> Pair {
        let by = |sides: &[Face]| if sides.contains(&U) { quarters } else { 0 };
        let (corner, edge) = (by(&self.corner), by(&self.edge));
        Pair { corner: self.corner.map(|f| round(f, corner)), edge: self.edge.map(|f| round(f, edge)) }
    }

    fn around(&self, quarters: usize) -> Pair {
        Pair { corner: self.corner.map(|f| round(f, quarters)), edge: self.edge.map(|f| round(f, quarters)) }
    }

    /// The pair that belongs `slot` quarters further round than the one in front on the right, as if it were
    /// that one.
    pub fn of(pieces: &Pieces, slot: usize) -> Pair {
        let home = Pair::HOME.around(slot);
        let corner = home.corner.map(|color| shown(&pieces.corners, &CORNERS, &home.corner, color));
        let edge = home.edge.map(|color| shown(&pieces.edges, &EDGES, &home.edge, color));
        Pair { corner, edge }.around(4 - slot)
    }

    /// A cube with the cross and the other three pairs done, and this pair belonging to that slot. The rest
    /// is random, and every such cube is equally likely.
    pub fn cube(&self, slot: usize, rng: &mut impl Rng) -> Pieces {
        let (home, now) = (Pair::HOME.around(slot), self.around(slot));
        let (corner_home, edge_home) = (place(&CORNERS, &home.corner), place(&EDGES, &home.edge));
        let (corner, edge) = (place(&CORNERS, &now.corner), place(&EDGES, &now.edge));
        let mut pieces = solved();
        let mut corners = top_places(&CORNERS, Some(corner_home));
        let mut edges = top_places(&EDGES, Some(edge_home));
        corners.retain(|at| *at != corner);
        edges.retain(|at| *at != edge);
        pieces.corners[corner] = showing(corner_home, &CORNERS[corner], now.corner[0]);
        let first = usize::from(home.edge[0] != side(EDGES[edge_home][0]));
        pieces.edges[edge] = showing(edge_home, &EDGES[edge], now.edge[first]);
        fill(&mut pieces, &corners, &edges, rng);
        pieces
    }
}

/// The side that shows this color of the piece that belongs between the sides `home`.
fn shown<const S: usize, const N: usize>(
    pieces: &[Piece; N],
    places: &[[usize; S]; N],
    home: &[Face],
    color: Face,
) -> Face {
    let home = place(places, home);
    let at = pieces.iter().position(|p| p.home == home).expect("every piece is somewhere");
    let own = places[home].iter().position(|s| side(*s) == color).expect("the piece has this color");
    side(places[at][(own + pieces[at].turned) % S])
}

/// The four places of the top, and more.
fn top_places<const S: usize, const N: usize>(places: &[[usize; S]; N], more: Option<usize>) -> Vec<usize> {
    (0..N).filter(|at| more == Some(*at) || places[*at].iter().any(|s| side(*s) == U)).collect()
}

/// Everything in the top at random, and all of it equally likely.
pub fn any_top(rng: &mut impl Rng) -> Top {
    let mut pieces = solved();
    fill(&mut pieces, &top_places(&CORNERS, None), &top_places(&EDGES, None), rng);
    Top::of(&pieces).expect("only the top was touched")
}

/// Everything at random but the cross and the pairs that belong to other slots.
pub fn without_pairs(slots: &[usize], rng: &mut impl Rng) -> Pieces {
    let mut pieces = solved();
    let (mut corners, mut edges) = (top_places(&CORNERS, None), top_places(&EDGES, None));
    for slot in slots {
        let home = Pair::HOME.around(*slot);
        corners.push(place(&CORNERS, &home.corner));
        edges.push(place(&EDGES, &home.edge));
    }
    fill(&mut pieces, &corners, &edges, rng);
    pieces
}

/// Puts the pieces that aren't anywhere yet into these places, so that the cube is possible. Each such cube
/// is equally likely.
fn fill(pieces: &mut Pieces, corners: &[usize], edges: &[usize], rng: &mut impl Rng) {
    scatter(&mut pieces.corners, corners, 3, rng);
    scatter(&mut pieces.edges, edges, 2, rng);
    if odd(&pieces.corners) != odd(&pieces.edges) {
        // Swapping two fixed places turns each impossible cube into a different possible one.
        let (a, b) = (edges[0], edges[1]);
        let home = pieces.edges[a].home;
        pieces.edges[a].home = std::mem::replace(&mut pieces.edges[b].home, home);
    }
}

fn scatter<const N: usize>(pieces: &mut [Piece; N], places: &[usize], ways: usize, rng: &mut impl Rng) {
    let taken: Vec<usize> = (0..N).filter(|at| !places.contains(at)).map(|at| pieces[at].home).collect();
    let mut homes: Vec<usize> = (0..N).filter(|home| !taken.contains(home)).collect();
    homes.shuffle(rng);
    let mut total: usize = (0..N).filter(|at| !places.contains(at)).map(|at| pieces[at].turned).sum();
    for (i, (at, home)) in places.iter().zip(homes).enumerate() {
        // The last one makes up the total.
        let turned =
            if i + 1 < places.len() { rng.random_range(0..ways) } else { (ways - total % ways) % ways };
        total += turned;
        pieces[*at] = Piece { home, turned };
    }
}

/// The one slot whose pair isn't done, if everything else below the top is.
pub fn open_slot(pieces: &Pieces) -> Option<usize> {
    let home = solved();
    let cross = |at: &usize| EDGES[*at].iter().any(|s| side(*s) == D);
    if (0..12).filter(cross).any(|at| pieces.edges[at] != home.edges[at]) {
        return None;
    }
    let mut open = (0..4).filter(|slot| Pair::of(pieces, *slot) != Pair::HOME);
    open.next().filter(|_| open.next().is_none())
}
