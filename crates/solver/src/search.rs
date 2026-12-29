//! Kociemba's two-phase search, looking for the quickest solution instead of the shortest.
//!
//! Phase 1 uses all turns to bring every edge and corner into a state that U, D and half turns of the
//! other faces can solve. Phase 2 solves it with those. Trying longer first phases leads to quicker
//! totals.
//!
//! The method is Herbert Kociemba's, described at <https://kociemba.org/cube.htm>. This is a new
//! implementation, and contains no code from other solvers.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

use twist_cube::Turn;

use crate::state::*;
use crate::tables::{MIDDLE_HOME, Tables};

/// The longest second phase tried. Longer ones are rarely worth the time to find them.
const PHASE2_LONGEST: u8 = 10;
/// More turns than any solution has.
const LONGEST: usize = 40;
/// Solutions up to this length are looked for before any others.
const SHORT: usize = 5;
/// How many states to visit between looks at the clock.
pub const CLOCK_INTERVAL: u32 = 256;

/// How long steps take, in nanoseconds, including the wait after each.
#[derive(Clone, Copy, Debug)]
pub struct Costs {
    pub quarter: u64,
    pub half: u64,
    /// Whether two opposite faces turn in one step.
    pub pairs: bool,
}

impl Costs {
    fn of(&self, turn: usize) -> u64 {
        if turn % 3 == 1 { self.half } else { self.quarter }
    }

    /// What `turn` adds after `last`.
    pub fn added(&self, last: Option<usize>, turn: usize) -> u64 {
        match last {
            Some(last) if self.pairs && last / 3 % 3 == turn / 3 % 3 => {
                self.of(turn).saturating_sub(self.of(last))
            }
            _ => self.of(turn),
        }
    }

    /// The least that this many more turns can add.
    pub fn least(&self, turns: usize) -> u64 {
        let steps = if self.pairs { turns / 2 } else { turns };
        steps as u64 * self.quarter.min(self.half)
    }
}

struct Shared<'a> {
    tables: &'a Tables,
    costs: Costs,
    start: Instant,
    budget: Duration,
    stop: AtomicBool,
    best_cost: AtomicU64,
    best: Mutex<Vec<Turn>>,
}

/// Finds turns that solve `state`. There always are some if the state is possible.
pub fn solve(tables: &Tables, state: &State, costs: Costs, start: Instant, budget: Duration) -> Vec<Turn> {
    let shared = Shared {
        tables,
        costs,
        start,
        budget,
        stop: AtomicBool::new(false),
        best_cost: AtomicU64::new(u64::MAX),
        best: Mutex::new(Vec::new()),
    };
    // Phase 1 treats the three axes differently, so the same cube held three ways, forward and backward,
    // gives six different searches. Symmetrical cubes give fewer.
    let mut searches: Vec<Search> = Vec::new();
    for hold in Symmetry::about_corner() {
        let held = hold.apply(state);
        for (state, backward) in [(held, false), (held.inverse(), true)] {
            if searches.iter().all(|s| s.state != state) {
                searches.push(Search::new(&shared, state, hold.clone(), backward));
            }
        }
    }
    thread::scope(|scope| {
        let mut searches = searches.into_iter();
        let first = searches.next();
        for mut search in searches {
            // One search is enough if the system won't give more threads.
            let _ = thread::Builder::new().spawn_scoped(scope, move || search.run());
        }
        first.into_iter().for_each(|mut search| search.run());
    });
    shared.best.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Search<'a> {
    shared: &'a Shared<'a>,
    state: State,
    hold: Symmetry,
    /// Whether `state` is the inverse of the cube, whose solution is the solution backward.
    backward: bool,
    turns: [usize; LONGEST],
    /// Corner order, U edge places and D edge places after each phase 1 turn, up to `known`.
    after: [[u16; 3]; LONGEST],
    known: usize,
    /// The most turns a solution may have for now.
    longest: usize,
    ticks: u32,
}

impl<'a> Search<'a> {
    fn new(shared: &'a Shared<'a>, state: State, hold: Symmetry, backward: bool) -> Self {
        let mut after = [[0; 3]; LONGEST];
        after[0] = [rank_eight(state.corner_order()), state.four(0), state.four(4)].map(|n| n as u16);
        Search { shared, state, hold, backward, turns: [0; LONGEST], after, known: 0, longest: 0, ticks: 0 }
    }

    fn run(&mut self) {
        let (flip, twist, middle) = (self.state.flip(), self.state.twist(), self.state.four(8));
        let distance = self.shared.tables.phase1_distance(flip, twist, middle);
        // Without the short tries, a cube that needs only R' could get R and a long detour first.
        for longest in (1..=SHORT).chain([LONGEST]) {
            self.longest = longest;
            for togo in distance..=longest.min(LONGEST - PHASE2_LONGEST as usize) as u8 {
                if self.stopped() || self.shared.costs.least(togo as usize) >= self.best_cost() {
                    break;
                }
                self.phase1(0, togo, distance, [flip, twist, middle], 0);
            }
        }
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

    fn last(&self, depth: usize) -> Option<usize> {
        depth.checked_sub(1).map(|i| self.turns[i])
    }

    /// Tries every phase 1 of exactly `togo` more turns.
    fn phase1(&mut self, depth: usize, togo: u8, distance: u8, state: [usize; 3], cost: u64) {
        if togo == 0 {
            self.start_phase2(depth, state[2] - MIDDLE_HOME, cost);
            return;
        }
        if self.tick() {
            return;
        }
        let tables = self.shared.tables;
        let [flip, twist, middle] = state;
        let last = self.last(depth);
        for turn in 0..18 {
            // A phase 1 that ends with a phase 2 turn is a shorter phase 1 with a longer phase 2.
            if follows_badly(last, turn) || (togo == 1 && in_phase2(turn)) {
                continue;
            }
            let flip = tables.flip_turn[flip * 18 + turn] as usize;
            let twist = tables.twist_turn[twist * 18 + turn] as usize;
            let middle = tables.four_turn[middle * 18 + turn] as usize;
            // Each turn changes the distance by one at most, so its remainder is enough.
            let distance = distance + (tables.phase1_mod3(flip, twist, middle) + 4 - distance % 3) % 3 - 1;
            if distance >= togo {
                continue;
            }
            let cost = cost + self.shared.costs.added(last, turn);
            if cost.saturating_add(self.shared.costs.least(togo as usize - 1)) >= self.best_cost() {
                continue;
            }
            self.turns[depth] = turn;
            self.known = self.known.min(depth);
            self.phase1(depth + 1, togo - 1, distance, [flip, twist, middle], cost);
        }
    }

    fn start_phase2(&mut self, depth: usize, middle: usize, cost: u64) {
        let tables = self.shared.tables;
        while self.known < depth {
            let turn = self.turns[self.known];
            let [corners, up, down] = self.after[self.known].map(|n| n as usize * 18 + turn);
            self.known += 1;
            self.after[self.known] =
                [tables.corner_turn[corners], tables.four_turn[up], tables.four_turn[down]];
        }
        let [corners, up, down] = self.after[depth].map(usize::from);
        let least = tables.corner_middle[corners * 24 + middle];
        if !self.worth_it(cost, least) {
            return;
        }
        let edges = tables.merge[up * 24 + down % 24] as usize;
        let least = least.max(tables.phase2_distance(corners, edges));
        for togo in least..=PHASE2_LONGEST {
            if depth + togo as usize > self.longest || !self.worth_it(cost, togo) || self.stopped() {
                break;
            }
            self.phase2(depth, togo, [corners, edges, middle], cost);
        }
    }

    /// Whether a phase 2 of this length could still beat the best solution.
    fn worth_it(&self, cost: u64, togo: u8) -> bool {
        togo <= PHASE2_LONGEST
            && cost.saturating_add(self.shared.costs.least(togo as usize)) < self.best_cost()
    }

    /// Tries every phase 2 of exactly `togo` more turns.
    fn phase2(&mut self, depth: usize, togo: u8, state: [usize; 3], cost: u64) {
        let [corners, edges, middle] = state;
        if togo == 0 {
            if state == [0; 3] {
                self.found(depth, cost);
            }
            return;
        }
        if self.tick() {
            return;
        }
        let tables = self.shared.tables;
        let last = self.last(depth);
        for turn in 0..18 {
            if !in_phase2(turn) || follows_badly(last, turn) {
                continue;
            }
            let cost = cost + self.shared.costs.added(last, turn);
            if cost.saturating_add(self.shared.costs.least(togo as usize - 1)) >= self.best_cost() {
                continue;
            }
            let corners = tables.corner_turn[corners * 18 + turn] as usize;
            let middle = tables.four_turn[(MIDDLE_HOME + middle) * 18 + turn] as usize - MIDDLE_HOME;
            if tables.corner_middle[corners * 24 + middle] >= togo {
                continue;
            }
            let edges = tables.edge_turn[edges * 18 + turn] as usize;
            if tables.phase2_distance(corners, edges) >= togo {
                continue;
            }
            self.turns[depth] = turn;
            self.phase2(depth + 1, togo - 1, [corners, edges, middle], cost);
        }
    }

    fn found(&self, count: usize, cost: u64) {
        let mut best = self.shared.best.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if cost >= self.best_cost() {
            return;
        }
        self.shared.best_cost.store(cost, Relaxed);
        *best = self.turns[..count].iter().map(|t| self.hold.undo_turn(TURNS[*t])).collect();
        if self.backward {
            best.reverse();
            best.iter_mut().for_each(|t| *t = t.inverse());
        }
    }
}

/// Whether `turn` after `last` is the same as something shorter, or as the same two turns swapped.
pub fn follows_badly(last: Option<usize>, turn: usize) -> bool {
    last.is_some_and(|last| last / 3 == turn / 3 || last / 3 == turn / 3 + 3)
}
