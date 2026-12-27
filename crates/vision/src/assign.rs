//! Finds the best cube for a set of costs, with every edge and corner used exactly once.

use twist_cube::check::Impossible;
use twist_cube::{CORNERS, Cube, EDGES, Face};

/// What it costs to call each sticker each color, in the order U R F D L B.
pub type Costs = [[f32; 6]; 54];

pub struct Assignment {
    pub cube: Cube,
    /// How much more the best cube costs in which this sticker has another color.
    /// Infinite for centers.
    pub margins: [f32; 54],
    pub check: Result<(), Impossible>,
}

/// The exact best assignment. Edges and corners don't affect each other, so each kind is solved alone.
pub fn assign(costs: &Costs) -> Assignment {
    let mut cube = Cube::solved();
    let mut margins = [f32::INFINITY; 54];
    let edges = place(&EDGES, costs, &mut cube, &mut margins);
    let corners = place(&CORNERS, costs, &mut cube, &mut margins);
    let check = if corners.turns % 3 != 0 {
        Err(Impossible::TwistedCorner)
    } else if edges.turns % 2 != 0 {
        Err(Impossible::FlippedEdge)
    } else if corners.odd != edges.odd {
        Err(Impossible::SwappedPieces)
    } else {
        Ok(())
    };
    Assignment { cube, margins, check }
}

struct Placed {
    /// Total twist or flip.
    turns: usize,
    /// Whether an odd number of swaps leads here from the solved cube.
    odd: bool,
}

/// Places `COUNT` pieces of `N` stickers.
///
/// It goes through the positions one by one and keeps, for every set of pieces used so far, the
/// cheapest way to get there. The same from the other end gives the cost of the best whole cube that
/// contains any one placement, and so each sticker's margin.
fn place<const N: usize, const COUNT: usize>(
    home: &[[usize; N]; COUNT],
    costs: &Costs,
    cube: &mut Cube,
    margins: &mut [f32; 54],
) -> Placed {
    let color = |piece: usize, turn: usize, n: usize| Face::ALL[home[piece][(n + turn) % N] / 9];
    let cost = |at: usize, piece: usize, turn: usize| -> f32 {
        (0..N).map(|n| costs[home[at][n]][color(piece, turn, n).index()]).sum()
    };
    let turned: Vec<[[f32; N]; COUNT]> = (0..COUNT)
        .map(|at| std::array::from_fn(|piece| std::array::from_fn(|turn| cost(at, piece, turn))))
        .collect();
    let least = |at: usize, piece: usize| turned[at][piece].into_iter().fold(f32::INFINITY, f32::min);

    let sets = 1usize << COUNT;
    let mut before = vec![f32::INFINITY; sets];
    before[0] = 0.0;
    for used in 0..sets - 1 {
        let at = used.count_ones() as usize;
        for piece in (0..COUNT).filter(|p| used >> p & 1 == 0) {
            let total = before[used] + least(at, piece);
            before[used | 1 << piece] = before[used | 1 << piece].min(total);
        }
    }
    let mut after = vec![f32::INFINITY; sets];
    after[sets - 1] = 0.0;
    // The best whole assignment with this piece at this position, apart from the piece itself.
    let mut rest = [[f32::INFINITY; COUNT]; COUNT];
    for used in (0..sets - 1).rev() {
        let at = used.count_ones() as usize;
        for piece in (0..COUNT).filter(|p| used >> p & 1 == 0) {
            let left = after[used | 1 << piece];
            after[used] = after[used].min(left + least(at, piece));
            rest[at][piece] = rest[at][piece].min(before[used] + left);
        }
    }

    // Walk along the cheapest way from the first position to the last.
    let mut used = 0;
    let mut placed = Placed { turns: 0, odd: false };
    let mut order = [0; COUNT];
    for at in 0..COUNT {
        let total = |piece: usize| least(at, piece) + after[used | 1 << piece];
        let piece = (0..COUNT)
            .filter(|p| used >> p & 1 == 0)
            .min_by(|a, b| total(*a).total_cmp(&total(*b)))
            .expect("there are as many pieces as positions");
        let turn = (0..N)
            .min_by(|a, b| turned[at][piece][*a].total_cmp(&turned[at][piece][*b]))
            .expect("a piece has stickers");
        used |= 1 << piece;
        order[at] = piece;
        placed.turns += turn;
        for n in 0..N {
            cube.0[home[at][n]] = color(piece, turn, n);
        }
    }
    placed.odd =
        (0..COUNT).flat_map(|a| (0..a).map(move |b| (a, b))).filter(|(a, b)| order[*a] < order[*b]).count()
            % 2
            == 1;

    let best = before[sets - 1];
    for (at, stickers) in home.iter().enumerate() {
        for (n, sticker) in stickers.iter().enumerate() {
            let chosen = cube.0[*sticker];
            let other = (0..COUNT)
                .flat_map(|piece| (0..N).map(move |turn| (piece, turn)))
                .filter(|(piece, turn)| color(*piece, *turn, n) != chosen)
                .map(|(piece, turn)| rest[at][piece] + turned[at][piece][turn])
                .fold(f32::INFINITY, f32::min);
            margins[*sticker] = (other - best).max(0.0);
        }
    }
    placed
}

#[cfg(test)]
mod tests {
    use twist_cube::{Amount, Turn};

    use super::*;

    /// A small random number generator, so that the tests repeat.
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn share(&mut self) -> f32 {
            (self.next() >> 44) as f32 / (1u64 << 20) as f32
        }

        fn cube(&mut self) -> Cube {
            let turns: Vec<Turn> = (0..60)
                .map(|_| {
                    let r = self.next();
                    let amount = [Amount::Cw, Amount::Half, Amount::Ccw][(r >> 8) as usize % 3];
                    Turn::new(Face::ALL[(r >> 16) as usize % 6], amount)
                })
                .collect();
            Cube::solved().turned(turns)
        }
    }

    const HIDDEN: [usize; 6] = [8, 11, 18, 33, 44, 51];

    /// 0 for the color shown and 10 for any other, except behind the tips.
    fn clear(shown: &Cube) -> Costs {
        std::array::from_fn(|s| {
            std::array::from_fn(|c| if HIDDEN.contains(&s) || shown.0[s].index() == c { 0.0 } else { 10.0 })
        })
    }

    #[test]
    fn clear_colors_give_the_cube_and_its_hidden_stickers() {
        let mut random = Random(1);
        for _ in 0..100 {
            let cube = random.cube();
            let found = assign(&clear(&cube));
            assert_eq!(found.cube, cube);
            assert_eq!(found.check, Ok(()));
            assert!(found.margins.iter().all(|m| *m >= 10.0));
        }
    }

    #[test]
    fn one_wrong_sticker_is_corrected_or_doubted() {
        let mut random = Random(2);
        let (mut corrected, mut doubted) = (0, 0);
        for _ in 0..3 {
            let cube = random.cube();
            for s in (0..54).filter(|s| s % 9 != 4 && !HIDDEN.contains(s)) {
                for color in Face::ALL.into_iter().filter(|c| *c != cube.0[s]) {
                    let mut shown = cube;
                    shown.0[s] = color;
                    let found = assign(&clear(&shown));
                    if found.margins.iter().all(|m| *m > 1.0) {
                        assert_eq!(found.cube, cube, "sticker {s} as {color:?}");
                        corrected += 1;
                    } else {
                        doubted += 1;
                    }
                }
            }
        }
        assert!(corrected > 0 && doubted > 0);
    }

    #[test]
    fn impossible_cubes_are_noticed() {
        let swap = |pairs: &[(usize, usize)]| {
            let mut cube = Cube::solved();
            pairs.iter().for_each(|(a, b)| cube.0.swap(*a, *b));
            // Everything in view, so that nothing is worked out.
            let costs = std::array::from_fn(|s| {
                std::array::from_fn(|c| if cube.0[s].index() == c { 0.0 } else { 10.0 })
            });
            let found = assign(&costs);
            assert_eq!(found.cube, cube);
            found.check
        };
        let edge = EDGES[0];
        assert_eq!(swap(&[(edge[0], edge[1])]), Err(Impossible::FlippedEdge));
        let corner = CORNERS[0];
        assert_eq!(swap(&[(corner[0], corner[1]), (corner[1], corner[2])]), Err(Impossible::TwistedCorner));
        let other = EDGES[1];
        assert_eq!(swap(&[(edge[0], other[0]), (edge[1], other[1])]), Err(Impossible::SwappedPieces));
    }

    /// Compares with every one of the 40 320 ways to place the corners.
    #[test]
    fn the_assignment_is_the_best_there_is() {
        fn search(at: usize, used: usize, costs: &Costs) -> f32 {
            if at == 8 {
                return 0.0;
            }
            (0..8)
                .filter(|p| used >> p & 1 == 0)
                .map(|piece| {
                    let turned = |turn: usize| -> f32 {
                        (0..3).map(|n| costs[CORNERS[at][n]][CORNERS[piece][(n + turn) % 3] / 9]).sum()
                    };
                    turned(0).min(turned(1)).min(turned(2)) + search(at + 1, used | 1 << piece, costs)
                })
                .fold(f32::INFINITY, f32::min)
        }
        let mut random = Random(3);
        for _ in 0..5 {
            let costs: Costs = [(); 54].map(|()| [(); 6].map(|()| random.share()));
            let found = assign(&costs);
            let total: f32 = CORNERS.iter().flatten().map(|s| costs[*s][found.cube.0[*s].index()]).sum();
            let best = search(0, 0, &costs);
            assert!((total - best).abs() < 1e-4, "{total} {best}");
        }
    }
}
