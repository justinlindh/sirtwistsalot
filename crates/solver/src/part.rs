//! Finds the quickest turns to a cube that is solved up to some stage, whatever the rest looks like.
//!
//! Many cubes fit, and which one it gets is up to the search. For the cross and up to three pairs it looks
//! at the pieces that matter alone, and goes on until nothing quicker can exist or the time is up. With all
//! four pairs that takes too long, so it goes in two phases there, like [`crate::search`]: first to where U,
//! D and half turns are enough for the first two layers, then on with only those.
//!
//! Everything here has the cross at the bottom.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

use twist_cube::Turn;

use crate::search::{CLOCK_INTERVAL, Costs, follows_badly};
use crate::state::*;
use crate::tables::Tables;

/// How far a cube is solved, one step after the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    Cross,
    OnePair,
    TwoPairs,
    ThreePairs,
    FirstTwoLayers,
    /// Only the places of the last layer are left.
    Oriented,
    /// Apart from a turn of the last layer.
    Solved,
}

const CROSSES: usize = 11880 * 16;
/// Places of four edges in any order, each flipped or not.
const FLIPPED_FOURS: usize = CHOICES * 16;
/// Places of the four lower corners in any order, each turned any way.
const TURNED_FOURS: usize = 70 * 81;
/// Places of four pieces among eight, in order.
const EIGHT_FOURS: usize = 1680;
const LONGEST: usize = 24;
const PHASE2_LONGEST: u8 = 12;
/// The four edges of the cross, and the four between the layers, start here in [`State`].
const CROSS: usize = 4;
const MIDDLE: usize = 8;
const UNKNOWN: u8 = u8::MAX;

/// Where the first sticker of each piece of the first two layers is.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Spots {
    /// The cross, then the middle.
    edges: [u8; 8],
    corners: [u8; 4],
}

impl Spots {
    fn of(state: &State) -> Spots {
        let find = |slots: &[u8; 24], sticker: usize| {
            slots.iter().position(|s| *s as usize == sticker).unwrap_or(0) as u8
        };
        Spots {
            edges: std::array::from_fn(|i| find(&state.edges, 2 * (CROSS + i))),
            corners: std::array::from_fn(|i| find(&state.corners, 3 * (4 + i))),
        }
    }

    fn cross(&self) -> [u8; 4] {
        std::array::from_fn(|i| self.edges[i])
    }

    fn middle(&self) -> [u8; 4] {
        std::array::from_fn(|i| self.edges[4 + i])
    }
}

/// Small numbers for sets of four places, by the set as bits.
fn sets_of_four(places: u32) -> Vec<u16> {
    let mut count = 0;
    let number = |set: u32| {
        if set.count_ones() != 4 {
            return u16::MAX;
        }
        count += 1;
        count - 1
    };
    (0..1u32 << places).map(number).collect()
}

/// Which places belong to each number of [`sets_of_four`], the lowest first.
fn places_of(sets: &[u16]) -> Vec<[u8; 4]> {
    let chosen = (0..sets.len()).filter(|set| sets[*set] != u16::MAX);
    chosen
        .map(|set| {
            let mut places = (0..16u8).filter(|place| set >> place & 1 == 1);
            std::array::from_fn(|_| places.next().unwrap_or(0))
        })
        .collect()
}

/// A number for four pieces in any order: their places, and how each is turned within its own.
fn number(sets: &[u16], ways: u8, mut spots: [u8; 4]) -> usize {
    spots.sort_unstable();
    let set = spots.iter().fold(0, |set, spot| set | 1usize << (spot / ways));
    let turned = spots.iter().fold(0, |sum, spot| sum * ways as usize + (spot % ways) as usize);
    sets[set] as usize * (ways as usize).pow(4) + turned
}

fn spots_of(places: &[[u8; 4]], ways: u8, number: usize) -> [u8; 4] {
    let all = (ways as usize).pow(4);
    let mut turned = number % all;
    let mut spots = places[number / all];
    for spot in spots.iter_mut().rev() {
        *spot = *spot * ways + (turned % ways as usize) as u8;
        turned /= ways as usize;
    }
    spots
}

/// Turns to the nearest goal, for everything that can be reached.
fn distances(
    size: usize,
    goals: impl IntoIterator<Item = usize>,
    turns: impl Iterator<Item = usize> + Clone,
    next: impl Fn(usize, usize) -> usize,
) -> Vec<u8> {
    let mut out = vec![UNKNOWN; size];
    let mut edge: Vec<u32> = goals.into_iter().map(|goal| goal as u32).collect();
    edge.iter().for_each(|goal| out[*goal as usize] = 0);
    for depth in 1.. {
        let mut further = Vec::new();
        for at in edge {
            for turn in turns.clone() {
                let to = next(at as usize, turn);
                if out[to] == UNKNOWN {
                    out[to] = depth;
                    further.push(to as u32);
                }
            }
        }
        if further.is_empty() {
            break;
        }
        edge = further;
    }
    out
}

/// One way to turn the whole cube about its upright axis.
struct Around {
    corners: [u8; 24],
    /// Where the first sticker of a middle edge gets, by where it was.
    edges: [u8; 24],
    /// The number of a cross seen that way.
    cross: Vec<u32>,
}

/// Tables with a row for each number have one entry per turn, in the order of [`TURNS`].
pub struct PartTables {
    corner_to: [[u8; 24]; 18],
    edge_to: [[u8; 24]; 18],
    /// Which of the middle edges belongs above each lower corner.
    partner: [usize; 4],
    /// For each pair, the way that brings its slot to where the first one is.
    around: [Around; 4],

    cross_turn: Vec<u32>,
    cross_only: Vec<u8>,
    /// The cross with the corner, or with the edge, of the first pair.
    cross_corner: Vec<u8>,
    cross_edge: Vec<u8>,

    edge_sets: Vec<u16>,
    corner_sets: Vec<u16>,
    flipped_turn: Vec<u16>,
    turned_turn: Vec<u16>,
    /// For two sets of places without one in common, a number for the second that is below 70.
    apart: Vec<u8>,
    /// Phase 1 for the edges alone, and for the corners with the places of the middle edges.
    edges1: Vec<u8>,
    corners1: Vec<u8>,

    /// Numbers for four of eight places in order, by three bits for each.
    eight: Vec<u16>,
    corner_cross2: Vec<u8>,
    corner_middle2: Vec<u8>,
    cross_middle2: Vec<u8>,
}

fn eight_key(places: [u8; 4]) -> usize {
    places.iter().fold(0, |key, place| key * 8 + *place as usize)
}

impl PartTables {
    pub fn build() -> PartTables {
        let moved = |slots: [u8; 24]| {
            let mut to = [0; 24];
            slots.iter().enumerate().for_each(|(slot, from)| to[*from as usize] = slot as u8);
            to
        };
        let turned: [State; 18] = std::array::from_fn(|t| State::SOLVED.turn(t));
        let corner_to = turned.map(|s| moved(s.corners));
        let edge_to = turned.map(|s| moved(s.edges));

        // The cross, in order.
        let mut places = vec![[0u8; 4]; FOURS];
        for n in 0..12usize.pow(4) {
            let at = [n / 1728, n / 144 % 12, n / 12 % 12, n % 12].map(|p| p as u8);
            if (0..4).all(|i| !at[..i].contains(&at[i])) {
                places[rank_four(at)] = at;
            }
        }
        let cross_spots = |n: usize| -> [u8; 4] {
            std::array::from_fn(|i| 2 * places[n / 16][i] + (n >> (3 - i) & 1) as u8)
        };
        let cross_turn: Vec<u32> = (0..CROSSES)
            .flat_map(|n| {
                let spots = cross_spots(n);
                edge_to.map(|to| cross_number(spots.map(|s| to[s as usize])) as u32)
            })
            .collect();

        let rounds = Symmetry::all_round();
        let partner = partners();
        let around: [Around; 4] = std::array::from_fn(|pair| {
            let brings = |r: &&Symmetry| r.names().0[3 * (4 + pair)] == 12;
            let (corners, edges) = rounds.iter().find(brings).expect("the slots go round").names();
            let cross = (0..CROSSES).map(|n| {
                let mut seen = [0; 4];
                for (i, spot) in cross_spots(n).into_iter().enumerate() {
                    seen[edges[2 * (CROSS + i)] as usize / 2 - CROSS] = edges[spot as usize];
                }
                cross_number(seen) as u32
            });
            // Going round may make the first sticker of a middle edge its second.
            let over = edges[2 * (MIDDLE + partner[pair])] % 2;
            Around { corners: *corners, edges: edges.map(|slot| slot ^ over), cross: cross.collect() }
        });
        let cross_home = cross_number([8, 10, 12, 14]);
        let all = 0..18;
        let cross_only =
            distances(CROSSES, [cross_home], all.clone(), |n, t| cross_turn[n * 18 + t] as usize);
        let with = |home: usize, to: &[[u8; 24]; 18]| {
            distances(CROSSES * 24, [cross_home * 24 + home], all.clone(), |n, t| {
                cross_turn[n / 24 * 18 + t] as usize * 24 + to[t][n % 24] as usize
            })
        };
        let cross_corner = with(12, &corner_to);
        let cross_edge = with(2 * (MIDDLE + partner[0]), &edge_to);

        // Phase 1.
        let (edge_sets, corner_sets) = (sets_of_four(12), sets_of_four(8));
        let (edge_places, corner_places) = (places_of(&edge_sets), places_of(&corner_sets));
        let turn_four = |count: usize, sets: &[u16], places: &[[u8; 4]], ways: u8, to: &[[u8; 24]; 18]| {
            let row = |n| {
                let spots = spots_of(places, ways, n);
                to.map(|to| number(sets, ways, spots.map(|s| to[s as usize])) as u16)
            };
            (0..count).flat_map(row).collect::<Vec<u16>>()
        };
        let flipped_turn = turn_four(FLIPPED_FOURS, &edge_sets, &edge_places, 2, &edge_to);
        let turned_turn = turn_four(TURNED_FOURS, &corner_sets, &corner_places, 3, &corner_to);
        let mut apart = vec![0; CHOICES * CHOICES];
        let mut apart_back = vec![0; CHOICES * 70];
        for (a, first) in edge_places.iter().enumerate() {
            for (b, second) in edge_places.iter().enumerate() {
                if first.iter().any(|p| second.contains(p)) {
                    continue;
                }
                let left = |p: &u8| p - first.iter().filter(|f| *f < p).count() as u8;
                let among = corner_sets[second.iter().fold(0, |set, p| set | 1usize << left(p))];
                apart[a * CHOICES + b] = among as u8;
                apart_back[a * 70 + among as usize] = b;
            }
        }
        let middle_home = number(&edge_sets, 2, [16, 18, 20, 22]);
        let edges1 = {
            let goals = (0..70).map(|among| (middle_home * 70 + among) * 16);
            distances(FLIPPED_FOURS * 70 * 16, goals, all.clone(), |n, t| {
                let (middle, among, flips) = (n / 1120, n / 16 % 70, n % 16);
                let cross = apart_back[middle / 16 * 70 + among] * 16 + flips;
                let middle = flipped_turn[middle * 18 + t] as usize;
                let cross = flipped_turn[cross * 18 + t] as usize;
                (middle * 70 + apart[middle / 16 * CHOICES + cross / 16] as usize) * 16 + cross % 16
            })
        };
        let corners1 = {
            let goals = (0..70).map(|set| middle_home / 16 * TURNED_FOURS + set * 81);
            distances(CHOICES * TURNED_FOURS, goals, all, |n, t| {
                let middle = flipped_turn[n / TURNED_FOURS * 16 * 18 + t] as usize / 16;
                middle * TURNED_FOURS + turned_turn[n % TURNED_FOURS * 18 + t] as usize
            })
        };

        // Phase 2.
        let mut eight = vec![u16::MAX; 4096];
        let mut orders: Vec<[u8; 4]> = Vec::new();
        for (key, number) in eight.iter_mut().enumerate() {
            let at = [key / 512, key / 64 % 8, key / 8 % 8, key % 8].map(|p| p as u8);
            if (0..4).all(|i| !at[..i].contains(&at[i])) {
                *number = orders.len() as u16;
                orders.push(at);
            }
        }
        let turns2 = (0..18).filter(|t| in_phase2(*t));
        let table = |to: &[[u8; 24]; 18], ways: u8| {
            let row = |at: &[u8; 4]| {
                std::array::from_fn::<_, 18, _>(|t| {
                    let after = at.map(|p| to[t][(p * ways) as usize] / ways);
                    // Other turns may bring an edge between the layers, which has no number here.
                    if in_phase2(t) { eight[eight_key(after)] } else { 0 }
                })
            };
            orders.iter().flat_map(row).collect::<Vec<u16>>()
        };
        let (corner_turn, cross_turn2) = (table(&corner_to, 3), table(&edge_to, 2));
        let mut middle_turn = [[0; 18]; 24];
        for places in &places {
            if places.iter().all(|p| *p >= 8) {
                let n = rank_four(*places) % 24;
                for t in turns2.clone() {
                    middle_turn[n][t] = rank_four(places.map(|p| edge_to[t][2 * p as usize] / 2)) % 24;
                }
            }
        }
        let home = eight[eight_key([4, 5, 6, 7])] as usize;
        let corner_cross2 =
            distances(EIGHT_FOURS * EIGHT_FOURS, [home * EIGHT_FOURS + home], turns2.clone(), |n, t| {
                corner_turn[n / EIGHT_FOURS * 18 + t] as usize * EIGHT_FOURS
                    + cross_turn2[n % EIGHT_FOURS * 18 + t] as usize
            });
        let with_middle = |turn: &[u16]| {
            distances(EIGHT_FOURS * 24, [home * 24], turns2.clone(), |n, t| {
                turn[n / 24 * 18 + t] as usize * 24 + middle_turn[n % 24][t]
            })
        };
        let (corner_middle2, cross_middle2) = (with_middle(&corner_turn), with_middle(&cross_turn2));

        PartTables {
            corner_to,
            edge_to,
            partner,
            around,
            cross_turn,
            cross_only,
            cross_corner,
            cross_edge,
            edge_sets,
            corner_sets,
            flipped_turn,
            turned_turn,
            apart,
            edges1,
            corners1,
            eight,
            corner_cross2,
            corner_middle2,
            cross_middle2,
        }
    }

    /// Turns that phase 1 needs at least.
    fn least1(&self, [middle, cross, corners]: [usize; 3]) -> u8 {
        let among = self.apart[middle / 16 * CHOICES + cross / 16] as usize;
        let edges = self.edges1[(middle * 70 + among) * 16 + cross % 16];
        edges.max(self.corners1[middle / 16 * TURNED_FOURS + corners])
    }

    /// Turns that phase 2 needs at least.
    fn least2(&self, spots: &Spots) -> u8 {
        let [corners, cross] = [spots.corners.map(|s| s / 3), spots.cross().map(|s| s / 2)]
            .map(|places| self.eight[eight_key(places)] as usize);
        let middle = rank_four(spots.middle().map(|s| s / 2)) % 24;
        self.corner_cross2[corners * EIGHT_FOURS + cross]
            .max(self.corner_middle2[corners * 24 + middle])
            .max(self.cross_middle2[cross * 24 + middle])
    }

    fn turned(&self, spots: &Spots, turn: usize) -> Spots {
        Spots {
            edges: spots.edges.map(|s| self.edge_to[turn][s as usize]),
            corners: spots.corners.map(|s| self.corner_to[turn][s as usize]),
        }
    }
}

fn cross_number(spots: [u8; 4]) -> usize {
    let flips = spots.iter().fold(0, |sum, s| sum * 2 + (s % 2) as usize);
    rank_four(spots.map(|s| s / 2)) * 16 + flips
}

/// For each lower corner, which of the middle edges lies above it: the one that a turn of either side beside
/// both takes along.
fn partners() -> [usize; 4] {
    let moves = |t: usize| State::SOLVED.turn(t);
    std::array::from_fn(|corner| {
        let beside = |edge: &usize| {
            let both = (3..18).step_by(3).filter(|t| !matches!(t / 3, 0 | 3)).filter(|t| {
                let after = moves(*t);
                let slot = 3 * (4 + corner);
                after.corners[slot] as usize / 3 != 4 + corner
                    && after.edges[2 * (MIDDLE + edge)] as usize / 2 != MIDDLE + edge
            });
            both.count() == 2
        };
        (0..4).find(beside).expect("every lower corner has an edge above it")
    })
}

/// How far this cube is solved, if at least the cross is done.
pub fn stage(state: &State) -> Option<Stage> {
    let home = |slots: &[u8; 24], at: usize| slots[at] as usize == at;
    if !(CROSS..MIDDLE).all(|e| home(&state.edges, 2 * e)) {
        return None;
    }
    let partner = partners();
    let done = (0..4)
        .filter(|i| home(&state.corners, 3 * (4 + i)) && home(&state.edges, 2 * (MIDDLE + partner[*i])))
        .count();
    Some(match done {
        0 => Stage::Cross,
        1 => Stage::OnePair,
        2 => Stage::TwoPairs,
        3 => Stage::ThreePairs,
        _ if state.twist() != 0 || state.flip() != 0 => Stage::FirstTwoLayers,
        _ if (0..3).all(|t| state.turn(t) != State::SOLVED) && *state != State::SOLVED => Stage::Oriented,
        _ => Stage::Solved,
    })
}

struct Shared<'a> {
    tables: &'a Tables,
    parts: &'a PartTables,
    state: State,
    goal: Stage,
    costs: Costs,
    start: Instant,
    budget: Duration,
    stop: AtomicBool,
    best_cost: AtomicU64,
    best: Mutex<Vec<usize>>,
}

/// Finds turns to a cube that is solved up to `goal` and no further. `state` must not be there yet.
pub fn solve(
    tables: &Tables,
    parts: &PartTables,
    state: &State,
    goal: Stage,
    costs: Costs,
    start: Instant,
    budget: Duration,
) -> Vec<Turn> {
    let search = |state: &State, goal, budget, known: Vec<usize>| {
        let best_cost = if known.is_empty() { u64::MAX } else { cost_of(&known, costs) };
        let shared = Shared {
            tables,
            parts,
            state: *state,
            goal,
            costs,
            start,
            budget,
            stop: AtomicBool::new(false),
            best_cost: AtomicU64::new(best_cost),
            best: Mutex::new(known),
        };
        search(shared)
    };
    let mut known = Vec::new();
    if goal == Stage::ThreePairs {
        // The best way to three pairs can take long to find, so the search begins with a good one, in case the
        // time runs out. One goes over two pairs, and one is the way to all four without its end.
        let mut now = *state;
        if stage(state) != Some(Stage::TwoPairs) {
            known = search(state, Stage::TwoPairs, budget / 4, Vec::new());
            now = known.iter().fold(now, |state, turn| state.turn(*turn));
        }
        known.extend(search(&now, goal, Duration::ZERO, Vec::new()));
        let mut all = search(state, Stage::FirstTwoLayers, budget / 8, Vec::new());
        let mut now = *state;
        let there = all.iter().position(|turn| {
            now = now.turn(*turn);
            stage(&now) == Some(goal)
        });
        if let Some(there) = there {
            all.truncate(there + 1);
            if cost_of(&all, costs) < cost_of(&known, costs) {
                known = all;
            }
        }
    }
    search(state, goal, budget, known).into_iter().map(|turn| TURNS[turn]).collect()
}

fn cost_of(turns: &[usize], costs: Costs) -> u64 {
    let last = |i: usize| i.checked_sub(1).map(|i| turns[i]);
    turns.iter().enumerate().map(|(i, turn)| costs.added(last(i), *turn)).sum()
}

fn search(shared: Shared) -> Vec<usize> {
    // Each thread takes some of the first turns.
    let threads = thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 6);
    let shares: Vec<u32> =
        (0..threads).map(|n| (n..18).step_by(threads).fold(0, |set, turn| set | 1 << turn)).collect();
    let left = AtomicU64::new(0);
    thread::scope(|scope| {
        for share in &shares[1..] {
            let shared = &shared;
            if thread::Builder::new().spawn_scoped(scope, move || Search::new(shared, *share).run()).is_err()
            {
                left.fetch_or(u64::from(*share), Relaxed);
            }
        }
        Search::new(&shared, shares[0] | left.load(Relaxed) as u32).run();
    });
    shared.best.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The cross and the pairs, for the search that looks at those alone.
#[derive(Clone, Copy)]
struct Pairs {
    cross: u32,
    /// The corner and the edge of each pair.
    spots: [[u8; 2]; 4],
}

struct Search<'a> {
    shared: &'a Shared<'a>,
    /// The first turns that are this thread's.
    share: u32,
    turns: [usize; LONGEST],
    /// The pieces after each turn, up to `known`.
    after: [Spots; LONGEST + 1],
    known: usize,
    longest: usize,
    ticks: u32,
}

impl<'a> Search<'a> {
    fn new(shared: &'a Shared<'a>, share: u32) -> Self {
        let after = [Spots::of(&shared.state); LONGEST + 1];
        Search { shared, share, turns: [0; LONGEST], after, known: 0, longest: LONGEST, ticks: 0 }
    }

    fn run(&mut self) {
        match self.shared.goal {
            Stage::Cross | Stage::OnePair | Stage::TwoPairs | Stage::ThreePairs => self.run_pairs(),
            _ => self.run_phases(),
        }
    }

    fn start_pairs(&self) -> Pairs {
        let (spots, parts) = (self.after[0], self.shared.parts);
        Pairs {
            cross: cross_number(spots.cross()) as u32,
            spots: std::array::from_fn(|i| [spots.corners[i], spots.middle()[parts.partner[i]]]),
        }
    }

    fn run_pairs(&mut self) {
        let pairs = self.start_pairs();
        for togo in self.least_pairs(&pairs)..=LONGEST as u8 {
            if self.stopped() || self.shared.costs.least(togo as usize) >= self.best_cost() {
                break;
            }
            self.pairs(0, togo, &pairs, 0);
        }
    }

    /// Turns that are needed at least until enough pairs are done, whichever those are.
    fn least_pairs(&self, now: &Pairs) -> u8 {
        let parts = self.shared.parts;
        let wanted = self.shared.goal as usize;
        if wanted == 0 {
            return parts.cross_only[now.cross as usize];
        }
        let mut each: [u8; 4] = std::array::from_fn(|i| {
            let around = &parts.around[i];
            let cross = around.cross[now.cross as usize] as usize * 24;
            let [corner, edge] = now.spots[i];
            let corner = parts.cross_corner[cross + around.corners[corner as usize] as usize];
            corner.max(parts.cross_edge[cross + around.edges[edge as usize] as usize])
        });
        each.sort_unstable();
        each[wanted - 1]
    }

    /// Tries everything with exactly `togo` more turns.
    fn pairs(&mut self, depth: usize, togo: u8, now: &Pairs, cost: u64) {
        if togo == 0 {
            self.found(depth, cost);
            return;
        }
        if self.tick() {
            return;
        }
        let parts = self.shared.parts;
        let last = self.last(depth);
        for turn in 0..18 {
            if follows_badly(last, turn) || !self.is_mine(depth, turn) {
                continue;
            }
            let cost = cost + self.shared.costs.added(last, turn);
            if cost.saturating_add(self.shared.costs.least(togo as usize - 1)) >= self.best_cost() {
                continue;
            }
            let (corner_to, edge_to) = (&parts.corner_to[turn], &parts.edge_to[turn]);
            let next = Pairs {
                cross: parts.cross_turn[now.cross as usize * 18 + turn],
                spots: now.spots.map(|[c, e]| [corner_to[c as usize], edge_to[e as usize]]),
            };
            if self.least_pairs(&next) < togo {
                self.turns[depth] = turn;
                self.pairs(depth + 1, togo - 1, &next, cost);
            }
        }
    }

    fn run_phases(&mut self) {
        const SHORT: usize = 6;
        let (state, parts) = (&self.shared.state, self.shared.parts);
        let spots = self.after[0];
        let first = match self.shared.goal {
            Stage::FirstTwoLayers => [
                number(&parts.edge_sets, 2, spots.middle()),
                number(&parts.edge_sets, 2, spots.cross()),
                number(&parts.corner_sets, 3, spots.corners),
            ],
            _ => [state.flip(), state.twist(), state.four(8)],
        };
        let least = match self.shared.goal {
            Stage::FirstTwoLayers => parts.least1(first),
            _ => self.shared.tables.phase1_distance(first[0], first[1], first[2]),
        };
        // Without the short tries, a cube that needs only R' could get R and a long detour first.
        for longest in [SHORT, LONGEST] {
            self.longest = longest;
            for togo in least..=longest as u8 {
                if self.stopped() || self.shared.costs.least(togo as usize) >= self.best_cost() {
                    break;
                }
                self.phase1(0, togo, least, first, 0);
            }
        }
    }

    /// Tries every phase 1 of exactly `togo` more turns. `least` is how many it needs at least.
    fn phase1(&mut self, depth: usize, togo: u8, least: u8, now: [usize; 3], cost: u64) {
        if togo == 0 {
            self.start_phase2(depth, cost);
            return;
        }
        if self.tick() {
            return;
        }
        let (tables, parts) = (self.shared.tables, self.shared.parts);
        let last = self.last(depth);
        for turn in 0..18 {
            // A phase 1 that ends with a phase 2 turn is a shorter phase 1 with a longer phase 2.
            if follows_badly(last, turn) || (togo == 1 && in_phase2(turn)) || !self.is_mine(depth, turn) {
                continue;
            }
            let cost = cost + self.shared.costs.added(last, turn);
            if cost.saturating_add(self.shared.costs.least(togo as usize - 1)) >= self.best_cost() {
                continue;
            }
            let [a, b, c] = now.map(|n| n * 18 + turn);
            let (next, least) = if self.shared.goal == Stage::FirstTwoLayers {
                let next =
                    [parts.flipped_turn[a], parts.flipped_turn[b], parts.turned_turn[c]].map(usize::from);
                (next, parts.least1(next))
            } else {
                let next = [tables.flip_turn[a], tables.twist_turn[b], tables.four_turn[c]].map(usize::from);
                // Each turn changes the distance by one at most, so its remainder is enough.
                (next, least + (tables.phase1_mod3(next[0], next[1], next[2]) + 4 - least % 3) % 3 - 1)
            };
            if least < togo {
                self.turns[depth] = turn;
                self.known = self.known.min(depth);
                self.phase1(depth + 1, togo - 1, least, next, cost);
            }
        }
    }

    fn start_phase2(&mut self, depth: usize, cost: u64) {
        while self.known < depth {
            self.after[self.known + 1] =
                self.shared.parts.turned(&self.after[self.known], self.turns[self.known]);
            self.known += 1;
        }
        let spots = self.after[depth];
        for togo in self.shared.parts.least2(&spots)..=PHASE2_LONGEST {
            if depth + togo as usize > self.longest
                || cost.saturating_add(self.shared.costs.least(togo as usize)) >= self.best_cost()
                || self.stopped()
            {
                break;
            }
            self.phase2(depth, togo, &spots, cost);
        }
    }

    /// Tries every phase 2 of exactly `togo` more turns.
    fn phase2(&mut self, depth: usize, togo: u8, now: &Spots, cost: u64) {
        if togo == 0 {
            self.found(depth, cost);
            return;
        }
        if self.tick() {
            return;
        }
        let last = self.last(depth);
        for turn in (0..18).filter(|t| in_phase2(*t)) {
            if follows_badly(last, turn) || !self.is_mine(depth, turn) {
                continue;
            }
            let cost = cost + self.shared.costs.added(last, turn);
            if cost.saturating_add(self.shared.costs.least(togo as usize - 1)) >= self.best_cost() {
                continue;
            }
            let next = self.shared.parts.turned(now, turn);
            if self.shared.parts.least2(&next) < togo {
                self.turns[depth] = turn;
                self.known = self.known.min(depth);
                self.phase2(depth + 1, togo - 1, &next, cost);
            }
        }
    }

    fn is_mine(&self, depth: usize, turn: usize) -> bool {
        depth > 0 || self.share >> turn & 1 == 1
    }

    fn last(&self, depth: usize) -> Option<usize> {
        depth.checked_sub(1).map(|i| self.turns[i])
    }

    fn best_cost(&self) -> u64 {
        self.shared.best_cost.load(Relaxed)
    }

    fn stopped(&self) -> bool {
        self.shared.stop.load(Relaxed)
    }

    /// Whether to stop, with a look at the clock now and then.
    fn tick(&mut self) -> bool {
        self.ticks += 1;
        if self.ticks.is_multiple_of(CLOCK_INTERVAL)
            && self.best_cost() != u64::MAX
            && self.shared.start.elapsed() >= self.shared.budget
        {
            self.shared.stop.store(true, Relaxed);
        }
        self.stopped()
    }

    /// The first two layers are as they should be. What matters now is that no more than that is done.
    fn found(&self, count: usize, cost: u64) {
        let turns = &self.turns[..count];
        let end = turns.iter().fold(self.shared.state, |state, turn| state.turn(*turn));
        if stage(&end) != Some(self.shared.goal) {
            return;
        }
        let mut best = self.shared.best.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if cost < self.best_cost() {
            self.shared.best_cost.store(cost, Relaxed);
            *best = turns.to_vec();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    use super::*;

    const EVEN: Costs = Costs { quarter: 1, half: 1, pairs: false };

    fn random() -> StdRng {
        let seed = rand::rng().random();
        println!("seed {seed}");
        StdRng::seed_from_u64(seed)
    }

    fn any_cube(rng: &mut StdRng) -> State {
        State::from_pieces(&twist_cube::Cube::random(rng).pieces().unwrap())
    }

    /// No way is shorter than what the tables say, whichever pairs are meant.
    #[test]
    fn tables_never_promise_too_little() {
        let parts = PartTables::build();
        let mut rng = random();
        for _ in 0..3000 {
            // Going away from solved, each more turn can add one at most.
            let mut state = State::SOLVED;
            for depth in 1..=9 {
                state = state.turn(rng.random_range(0..18));
                let spots = Spots::of(&state);
                let cross = cross_number(spots.cross());
                assert!(parts.cross_only[cross] <= depth);
                for pair in 0..4 {
                    let around = &parts.around[pair];
                    let cross = around.cross[cross] as usize * 24;
                    let corner = around.corners[spots.corners[pair] as usize] as usize;
                    let edge = around.edges[spots.middle()[parts.partner[pair]] as usize] as usize;
                    assert!(parts.cross_corner[cross + corner] <= depth);
                    assert!(parts.cross_edge[cross + edge] <= depth);
                }
                let first = [
                    number(&parts.edge_sets, 2, spots.middle()),
                    number(&parts.edge_sets, 2, spots.cross()),
                    number(&parts.corner_sets, 3, spots.corners),
                ];
                assert!(parts.least1(first) <= depth);
            }
        }
    }

    /// Looks for the fewest turns to all four pairs without phases, which takes far too long for a run. Run it
    /// with `cargo test -p twist-solver --lib -- --ignored --nocapture`.
    #[test]
    #[ignore = "takes minutes"]
    fn phases_come_close_to_the_fewest_turns() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        let (tables, parts) = (Tables::load(&folder).unwrap(), PartTables::build());
        let count = std::env::var("PART_CUBES").map_or(10, |v| v.parse().unwrap());
        let goal = Stage::FirstTwoLayers;
        let (mut quick, mut fewest) = (0, 0);
        let mut rng = random();
        for _ in 0..count {
            let state = any_cube(&mut rng);
            let found =
                solve(&tables, &parts, &state, goal, EVEN, Instant::now(), Duration::from_millis(80)).len();
            quick += found;
            // Shorter ones are looked for in order, so the first is the shortest.
            fewest += (1..found).find(|togo| exists(&tables, &parts, &state, *togo as u8)).unwrap_or(found);
        }
        println!("in 80 ms: {:.2}, fewest: {:.2}", quick as f64 / count as f64, fewest as f64 / count as f64);
    }

    /// Whether exactly this many turns lead to all four pairs.
    fn exists(tables: &Tables, parts: &PartTables, state: &State, togo: u8) -> bool {
        let shared = Shared {
            tables,
            parts,
            state: *state,
            goal: Stage::FirstTwoLayers,
            costs: EVEN,
            start: Instant::now(),
            budget: Duration::ZERO,
            stop: AtomicBool::new(false),
            best_cost: AtomicU64::new(u64::MAX),
            best: Mutex::new(Vec::new()),
        };
        thread::scope(|scope| {
            for n in 0..6 {
                let shared = &shared;
                scope.spawn(move || {
                    let share = (n..18).step_by(6).fold(0, |set, turn| set | 1 << turn);
                    let mut search = Search::new(shared, share);
                    let start = search.start_pairs();
                    if search.least_pairs(&start) <= togo {
                        search.pairs(0, togo, &start, 0);
                    }
                });
            }
        });
        !shared.best.into_inner().unwrap().is_empty()
    }
}
