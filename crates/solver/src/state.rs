//! The cube as movable stickers, and the numbers that the search uses to describe it.

use std::sync::LazyLock;

use twist_cube::check::Pieces;
use twist_cube::{Amount, CORNERS, Cube, EDGES, Face, Place, Turn, place};

pub const TWISTS: usize = 2187;
pub const FLIPS: usize = 2048;
/// Ways to choose the places of four edges out of twelve.
pub const CHOICES: usize = 495;
/// Ways to place four particular edges, order included.
pub const FOURS: usize = CHOICES * 24;
/// Orders of eight pieces.
pub const ORDERS: usize = 40320;

/// All 18 turns, three for each face of [`Face::ALL`].
pub const TURNS: [Turn; 18] = {
    let mut turns = [Turn::new(Face::U, Amount::Cw); 18];
    let mut i = 0;
    while i < 18 {
        turns[i] = Turn::new(Face::ALL[i / 3], [Amount::Cw, Amount::Half, Amount::Ccw][i % 3]);
        i += 1;
    }
    turns
};

/// Whether a turn is one of the ten that phase 2 uses.
pub const fn in_phase2(turn: usize) -> bool {
    matches!(turn / 3, 0 | 3) || turn % 3 == 1
}

/// For each slot on the edges and corners, the sticker that is there, named by the slot where it belongs.
///
/// Corner slots are `3 * corner + k`, in the order of [`CORNERS`]. Edge slots are `2 * edge + k`, with the
/// four edges of the U face first, then those of the D face, then the four between.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub corners: [u8; 24],
    pub edges: [u8; 24],
}

/// For each of the solver's edges, its index in [`EDGES`].
static EDGE_ORDER: LazyLock<[usize; 12]> = LazyLock::new(|| {
    let mut order: [usize; 12] = std::array::from_fn(|i| i);
    order.sort_by_key(|e| match place(EDGES[*e][0]).cubie[1] {
        1 => 0,
        -1 => 1,
        _ => 2,
    });
    order
});

static TURN_STATES: LazyLock<[State; 18]> = LazyLock::new(|| {
    TURNS.map(|turn| {
        let pieces = Cube::solved().turned([turn]).pieces().expect("a turned cube is possible");
        State::from_pieces(&pieces)
    })
});

impl State {
    pub const SOLVED: State = {
        let mut slots = [0; 24];
        let mut i = 0;
        while i < 24 {
            slots[i] = i as u8;
            i += 1;
        }
        State { corners: slots, edges: slots }
    };

    pub fn from_pieces(pieces: &Pieces) -> State {
        let mut state = State::SOLVED;
        for (slot, sticker) in state.corners.iter_mut().enumerate() {
            let piece = pieces.corners[slot / 3];
            *sticker = (3 * piece.home + (slot % 3 + 3 - piece.turned) % 3) as u8;
        }
        let order = &*EDGE_ORDER;
        for (slot, sticker) in state.edges.iter_mut().enumerate() {
            let piece = pieces.edges[order[slot / 2]];
            let home = order.iter().position(|e| *e == piece.home).unwrap_or(0);
            *sticker = (2 * home + (slot + piece.turned) % 2) as u8;
        }
        state
    }

    pub fn turn(&self, turn: usize) -> State {
        self.after(&TURN_STATES[turn])
    }

    /// This state with the turns that make `next` from a solved cube added.
    pub fn after(&self, next: &State) -> State {
        State {
            corners: next.corners.map(|s| self.corners[s as usize]),
            edges: next.edges.map(|s| self.edges[s as usize]),
        }
    }

    pub fn inverse(&self) -> State {
        let mut out = State::SOLVED;
        for slot in 0..24 {
            out.corners[self.corners[slot] as usize] = slot as u8;
            out.edges[self.edges[slot] as usize] = slot as u8;
        }
        out
    }

    /// How the corners are twisted. Zero when every U and D sticker is on the U or D face.
    pub fn twist(&self) -> usize {
        self.corners
            .as_chunks::<3>()
            .0
            .iter()
            .take(7)
            .fold(0, |sum, corner| sum * 3 + corner.iter().position(|s| s % 3 == 0).unwrap_or(0))
    }

    pub fn with_twist(mut twist: usize) -> State {
        let mut state = State::SOLVED;
        let mut total = 0;
        for corner in (0..7).rev() {
            state.twist_corner(corner, twist % 3);
            total += twist % 3;
            twist /= 3;
        }
        state.twist_corner(7, (21 - total) % 3);
        state
    }

    fn twist_corner(&mut self, corner: usize, by: usize) {
        for k in 0..3 {
            self.corners[3 * corner + (k + by) % 3] = (3 * corner + k) as u8;
        }
    }

    /// Which edges are flipped. Zero when quarter turns of F and B aren't needed for them.
    pub fn flip(&self) -> usize {
        (0..11).fold(0, |sum, edge| sum * 2 + usize::from(self.edges[2 * edge] % 2))
    }

    /// Where the four edges starting at `first` are, in what order.
    pub fn four(&self, first: u8) -> usize {
        let mut at = [0; 4];
        for (slot, sticker) in self.edges.iter().step_by(2).enumerate() {
            if let Some(place) = at.get_mut((sticker / 2).wrapping_sub(first) as usize) {
                *place = slot as u8;
            }
        }
        rank_four(at)
    }

    /// The edges of the U and D face in any order, unflipped, and the others at the given places.
    pub fn with_flip_and_middle(flip: usize, places: [u8; 4]) -> State {
        let mut state = State::SOLVED;
        let (mut middle, mut other) = (8, 0);
        for edge in 0..12 {
            let next = if places.contains(&(edge as u8)) { &mut middle } else { &mut other };
            let flipped = match edge {
                11 => flip.count_ones() as usize % 2,
                _ => flip >> (10 - edge) & 1,
            };
            state.edges[2 * edge + flipped] = 2 * *next;
            state.edges[2 * edge + 1 - flipped] = 2 * *next + 1;
            *next += 1;
        }
        state
    }

    pub fn corner_order(&self) -> [u8; 8] {
        std::array::from_fn(|i| self.corners[3 * i] / 3)
    }

    /// Valid only while the U and D edges are on the U and D faces.
    pub fn edge_order(&self) -> [u8; 8] {
        std::array::from_fn(|i| self.edges[2 * i] / 2)
    }

    /// Unturned corners in the given order.
    pub fn with_corner_order(order: [u8; 8]) -> State {
        let corners = std::array::from_fn(|slot| 3 * order[slot / 3] + (slot % 3) as u8);
        State { corners, ..State::SOLVED }
    }

    /// Unflipped U and D edges in the given order.
    pub fn with_edge_order(order: [u8; 8]) -> State {
        let mut state = State::SOLVED;
        for slot in 0..16 {
            state.edges[slot] = 2 * order[slot / 2] + (slot % 2) as u8;
        }
        state
    }
}

/// Numbers the places of four pieces. The number divided by 24 depends only on which places are
/// used, and is lower for lower places.
pub fn rank_four(at: [u8; 4]) -> usize {
    const CHOOSE: [[u16; 5]; 12] = {
        let mut table = [[0; 5]; 12];
        let mut n = 0;
        while n < 12 {
            table[n][0] = 1;
            let mut k = 1;
            while k < 5 && n > 0 {
                table[n][k] = table[n - 1][k - 1] + table[n - 1][k];
                k += 1;
            }
            n += 1;
        }
        table
    };
    let mut choice = 0;
    let mut order = 0;
    for (i, place) in at.into_iter().enumerate() {
        let below = at.iter().filter(|other| **other < place).count();
        choice += CHOOSE[place as usize][below + 1] as usize;
        let below_later = at[i + 1..].iter().filter(|other| **other < place).count();
        order = order * (4 - i) + below_later;
    }
    choice * 24 + order
}

/// Numbers the orders of eight pieces. The solved order is zero.
pub fn rank_eight(order: [u8; 8]) -> usize {
    order.iter().enumerate().fold(0, |sum, (i, piece)| {
        sum * (8 - i) + order[i + 1..].iter().filter(|later| *later < piece).count()
    })
}

pub fn unrank_eight(mut rank: usize) -> [u8; 8] {
    let mut digits = [0; 8];
    for i in (0..8).rev() {
        digits[i] = rank % (8 - i);
        rank /= 8 - i;
    }
    let mut left = Vec::from_iter(0..8);
    digits.map(|d| left.remove(d))
}

/// A way to hold or mirror the cube.
#[derive(Clone)]
pub struct Symmetry {
    corners: [u8; 24],
    edges: [u8; 24],
    faces: [usize; 6],
}

impl Symmetry {
    /// Direction `i` of the result is direction `axes[i].0` of the cube, reversed if `axes[i].1` is -1.
    fn new(axes: [(usize, i8); 3]) -> Self {
        let turn = |v: [i8; 3]| axes.map(|(axis, sign)| v[axis] * sign);
        let moved = |sticker: usize| {
            let from = place(sticker);
            let to = Place { cubie: turn(from.cubie), normal: turn(from.normal) };
            (0..54).find(|s| place(*s) == to).expect("a symmetry keeps the cube's shape")
        };
        let corners: [usize; 24] = std::array::from_fn(|s| CORNERS[s / 3][s % 3]);
        let edges: [usize; 24] = std::array::from_fn(|s| EDGES[EDGE_ORDER[s / 2]][s % 2]);
        let slots = |all: [usize; 24]| {
            all.map(|sticker| all.iter().position(|s| *s == moved(sticker)).unwrap_or(0) as u8)
        };
        Symmetry {
            corners: slots(corners),
            edges: slots(edges),
            faces: std::array::from_fn(|f| moved(9 * f + 4) / 9),
        }
    }

    /// The 16 that keep the U and D faces on the U-D axis. The first one changes nothing.
    pub fn all_upright() -> [Symmetry; 16] {
        std::array::from_fn(|i| {
            let sign = |bit: usize| if i >> bit & 1 == 0 { 1 } else { -1 };
            let (x, z) = if i & 8 == 0 { (0, 2) } else { (2, 0) };
            Symmetry::new([(x, sign(0)), (1, sign(1)), (z, sign(2))])
        })
    }

    /// The three that turn the cube about its corner between U, R and F.
    pub fn about_corner() -> [Symmetry; 3] {
        [0, 1, 2].map(|n| Symmetry::new([0, 1, 2].map(|i| ((i + n) % 3, 1))))
    }

    /// Quarter turns of the whole cube about its upright axis.
    pub fn all_round() -> [Symmetry; 4] {
        [
            [(0, 1), (1, 1), (2, 1)],
            [(2, 1), (1, 1), (0, -1)],
            [(0, -1), (1, 1), (2, -1)],
            [(2, -1), (1, 1), (0, 1)],
        ]
        .map(Symmetry::new)
    }

    /// The new name of each corner and each edge slot.
    pub fn names(&self) -> (&[u8; 24], &[u8; 24]) {
        (&self.corners, &self.edges)
    }

    /// The one that brings `face` to the bottom.
    pub fn with_down(face: Face) -> Symmetry {
        let normal = place(9 * face.index() + 4).normal;
        let axis = normal.iter().position(|v| *v != 0).unwrap_or(1);
        // Going round the axes in the same order keeps left and right apart, whichever two are turned over.
        let axes = [(axis + 2) % 3, axis, (axis + 1) % 3];
        Symmetry::new([(axes[0], -normal[axis]), (axes[1], -normal[axis]), (axes[2], 1)])
    }

    /// The same state, seen after the cube is held this way.
    pub fn apply(&self, state: &State) -> State {
        State { corners: self.apply_corners(&state.corners), edges: self.apply_edges(&state.edges) }
    }

    pub fn apply_corners(&self, corners: &[u8; 24]) -> [u8; 24] {
        relabel(&self.corners, corners)
    }

    pub fn apply_edges(&self, edges: &[u8; 24]) -> [u8; 24] {
        relabel(&self.edges, edges)
    }

    /// The turn on the original cube that looks like `turn` when held this way. Not for mirrors.
    pub fn undo_turn(&self, turn: Turn) -> Turn {
        let face = self.faces.iter().position(|f| *f == turn.face.index()).unwrap_or(0);
        Turn::new(Face::ALL[face], turn.amount)
    }
}

fn relabel(names: &[u8; 24], slots: &[u8; 24]) -> [u8; 24] {
    let mut out = [0; 24];
    for (slot, sticker) in slots.iter().enumerate() {
        out[names[slot] as usize] = names[*sticker as usize];
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn mixed(count: usize) -> impl Iterator<Item = State> {
        let next = |state: &State, i: usize| state.turn((i * i * 7 + i * 5 + 3) % 18);
        (0..count).scan(State::SOLVED, move |state, i| {
            *state = next(state, i);
            Some(*state)
        })
    }

    #[test]
    fn follows_the_cube() {
        let mut cube = Cube::solved();
        let mut state = State::SOLVED;
        for i in 0..500 {
            let turn = (i * 11 + i / 7) % 18;
            cube.turn(TURNS[turn]);
            state = state.turn(turn);
            assert!(state == State::from_pieces(&cube.pieces().unwrap()));
            assert!(state.inverse().after(&state) == State::SOLVED);
        }
    }

    #[test]
    fn numbers_stand_for_one_state_each() {
        for n in 0..TWISTS {
            assert_eq!(State::with_twist(n).twist(), n);
        }
        for n in 0..FLIPS {
            let state = State::with_flip_and_middle(n, [0, 3, 9, 6]);
            assert_eq!((state.flip(), state.four(8) / 24), (n, rank_four([0, 3, 6, 9]) / 24));
        }
        for n in (0..ORDERS).step_by(7) {
            let order = unrank_eight(n);
            assert_eq!(rank_eight(order), n);
            assert_eq!(State::with_corner_order(order).corner_order(), order);
            assert_eq!(State::with_edge_order(order).edge_order(), order);
        }
        let places =
            (0..12u32.pow(4)).map(|n| [n / 1728, n / 144 % 12, n / 12 % 12, n % 12].map(|p| p as u8));
        let ranks: HashSet<usize> = places
            .filter(|at| at.iter().collect::<HashSet<_>>().len() == 4)
            .map(rank_four)
            .inspect(|rank| assert!(*rank < FOURS))
            .collect();
        assert_eq!(ranks.len(), FOURS);
    }

    #[test]
    fn phase2_turns_keep_phase1_finished() {
        for (turn, written) in TURNS.iter().enumerate() {
            let state = State::SOLVED.turn(turn);
            let finished = state.twist() == 0 && state.flip() == 0 && state.four(8) / 24 == CHOICES - 1;
            assert_eq!(finished, in_phase2(turn), "{written}");
        }
    }

    #[test]
    fn turning_and_holding_can_be_exchanged() {
        for hold in Symmetry::about_corner() {
            for state in mixed(50) {
                for (turn, seen) in TURNS.iter().enumerate() {
                    let held = hold.apply(&state).turn(turn);
                    let original = TURNS.iter().position(|t| *t == hold.undo_turn(*seen)).unwrap();
                    assert!(held == hold.apply(&state.turn(original)));
                }
            }
        }
    }

    #[test]
    fn any_face_can_be_brought_down() {
        for face in Face::ALL {
            let hold = Symmetry::with_down(face);
            for (turn, seen) in TURNS.iter().enumerate() {
                let original = hold.undo_turn(*seen);
                assert_eq!(seen.face == Face::D, original.face == face);
                let state = State::SOLVED.turn(TURNS.iter().position(|t| *t == original).unwrap());
                assert!(hold.apply(&state) == State::SOLVED.turn(turn));
            }
        }
    }

    #[test]
    fn upright_symmetries_are_sixteen_different_ones() {
        let state = mixed(20).last().unwrap();
        let all = Symmetry::all_upright();
        assert!(all[0].apply(&state) == state);
        let seen: HashSet<_> = all.iter().map(|s| s.apply(&state)).map(|s| (s.corners, s.edges)).collect();
        assert_eq!(seen.len(), 16);
    }
}
