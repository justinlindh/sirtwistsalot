//! What the rest of the program hears about smart cubes. Whatever wants to follow one needs only these events,
//! whichever brand it is.
//!
//! All cubes here are the usual way, with white up and green in front, and already corrected.

use twist_cube::Cube;
use twist_types::{Amount, Face, Turn};

use crate::Address;
use crate::belief::Difference;
use crate::keeper::Why;
use crate::session::{Report, Turned};

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Which cube, since several may be connected.
    pub cube: Address,
    /// When this program heard of it, in Unix milliseconds.
    pub at: i64,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Its state follows at once.
    Connected {
        name: String,
    },
    /// A quarter turn. A half turn is two of them.
    Turned(Turned),
    /// The cube is like this now, without a turn that explains it: just connected, turns lost for good, or
    /// corrected.
    Is(Cube),
    /// Comes after the turn or the correction that solved it.
    Solved,
    /// How it's held, if it has a gyroscope: the rotation x, y, z, w that takes the cube there. Its red side
    /// points along x, white along y and green along z. Which way is ahead is anybody's guess.
    Held([f32; 4]),
    /// In percent.
    Battery(u8),
    /// The machine has it and turns it by itself, until the lid or the lever opens.
    InMachine(bool),
    Gone(Why),
}

/// Differences that are remembered for a cube.
const REMEMBERED: usize = 4;
/// Fewer turns than this are no solve, only somebody playing with a side.
const SOLVE: u32 = 12;
/// Steps that must agree before a cube counts as the one in the machine.
const AGREE: usize = 3;
const COMPARED: usize = 8;

/// Follows one connected cube, and corrects what it believes.
pub struct Follower {
    address: Address,
    name: String,
    /// The one in use first, then those from before.
    differences: Vec<Difference>,
    believed: Option<Cube>,
    battery: Option<u8>,
    held: Option<[f32; 4]>,
    /// Turns since it was last solved.
    turns: u32,
    /// Since the machine's present run began: what the machine has done, and what this cube has.
    machine: Vec<Turn>,
    ours: Vec<Turn>,
    in_machine: bool,
    /// See [`Follower::take_turned`].
    just_turned: bool,
}

impl Follower {
    /// `differences` is what [`Follower::differences`] gave the last time.
    pub fn new(address: Address, name: String, differences: Vec<Difference>) -> Self {
        Follower {
            address,
            name,
            differences,
            believed: None,
            battery: None,
            held: None,
            turns: 0,
            machine: Vec::new(),
            ours: Vec::new(),
            in_machine: false,
            just_turned: false,
        }
    }

    pub fn address(&self) -> Address {
        self.address
    }

    /// Whether it was turned since this was last asked.
    pub fn take_turned(&mut self) -> bool {
        std::mem::take(&mut self.just_turned)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn battery(&self) -> Option<u8> {
        self.battery
    }

    /// See [`What::Held`]. `None` without a gyroscope.
    pub fn held(&self) -> Option<[f32; 4]> {
        self.held
    }

    pub fn in_machine(&self) -> bool {
        self.in_machine
    }

    pub fn differences(&self) -> &[Difference] {
        &self.differences
    }

    fn difference(&self) -> Difference {
        self.differences.first().copied().unwrap_or_default()
    }

    /// As it really is, as far as anybody knows.
    pub fn cube(&self) -> Option<Cube> {
        self.believed.map(|b| self.difference().correct(&b))
    }

    pub fn hear(&mut self, report: &Report, at: i64) -> Vec<Event> {
        let mut out = Vec::new();
        match report {
            Report::Turned(turned) => {
                self.believed = Some(turned.cube);
                self.turns += 1;
                self.just_turned = true;
                self.ours.push(turned.turn);
                let cube = self.difference().correct(&turned.cube);
                out.push(What::Turned(Turned { cube, ..*turned }));
                out.extend(self.solved(&cube));
            }
            Report::Is(believed) => {
                self.believed = Some(*believed);
                self.ours.clear();
                out.push(What::Is(self.difference().correct(believed)));
            }
            Report::Held(way) => {
                self.held = Some(*way);
                out.push(What::Held(*way));
            }
            Report::Battery(percent) => {
                self.battery = Some(*percent);
                out.push(What::Battery(*percent));
            }
            Report::Goodbye | Report::Unreadable => {}
        }
        self.events(out, at)
    }

    fn events(&self, what: Vec<What>, at: i64) -> Vec<Event> {
        what.into_iter().map(|what| Event { cube: self.address, at, what }).collect()
    }

    fn solved(&mut self, cube: &Cube) -> Option<What> {
        cube.is_solved().then(|| {
            self.turns = 0;
            What::Solved
        })
    }

    fn correct(&mut self, difference: Difference, at: i64) -> Vec<Event> {
        if difference == self.difference() {
            return vec![];
        }
        if self.differences.is_empty() {
            // It was right so far, which is as good to remember as any other.
            self.differences.push(Difference::default());
        }
        self.differences.retain(|d| *d != difference);
        self.differences.insert(0, difference);
        self.differences.truncate(REMEMBERED);
        let Some(cube) = self.cube() else { return vec![] };
        let mut out = vec![What::Is(cube)];
        out.extend(self.solved(&cube));
        self.events(out, at)
    }

    /// Nobody has turned it for a moment. If it was just solved by what was once known about it, that is true
    /// again: a cube can't get there by chance.
    pub fn rests(&mut self, at: i64) -> Vec<Event> {
        let Some(believed) = self.believed.filter(|_| self.turns >= SOLVE && !self.in_machine) else {
            return vec![];
        };
        let mut before = self.differences.iter().copied().chain([Difference::default()]);
        match before.find(|d| d.correct(&believed).is_solved()) {
            Some(difference) => self.correct(difference, at),
            None => vec![],
        }
    }

    /// Somebody says that it's solved.
    pub fn is_solved(&mut self, at: i64) -> Vec<Event> {
        self.is(&Cube::solved(), at)
    }

    fn is(&mut self, real: &Cube, at: i64) -> Vec<Event> {
        let difference = self.believed.and_then(|b| Difference::between(&b, real));
        difference.map_or(vec![], |d| self.correct(d, at))
    }

    // ---- In the machine ----

    /// A run begins. Turns by hand from before have nothing to do with it.
    pub fn machine_begins(&mut self) {
        self.machine.clear();
        self.ours.clear();
    }

    /// The machine has finished these turns, given by the colors that they turned. Leave out runs that copy a
    /// cube in the hand, since that cube would seem to be the one inside.
    pub fn machine_turned(&mut self, turns: &[Turn], at: i64) -> Vec<Event> {
        self.machine.extend(turns);
        let (ours, machine) = (steps(&self.ours), steps(&self.machine));
        // Either may be one step ahead in telling.
        let but_one = |s: &[Pair]| s[..s.len().saturating_sub(1)].to_vec();
        let agree =
            agree(&ours, &machine) || agree(&but_one(&ours), &machine) || agree(&ours, &but_one(&machine));
        if agree { self.now_in_machine(true, at) } else { vec![] }
    }

    /// The machine has looked, and this is what is in it. Corrects this cube if it's the one that the machine
    /// has turned.
    pub fn machine_saw(&mut self, real: &Cube, at: i64) -> Vec<Event> {
        if !agree(&steps(&self.ours), &steps(&self.machine)) {
            return vec![];
        }
        let mut out = self.now_in_machine(true, at);
        out.extend(self.is(real, at));
        out
    }

    /// The lid or the lever is open, so hands can reach it again.
    pub fn machine_opened(&mut self, at: i64) -> Vec<Event> {
        self.machine_begins();
        self.now_in_machine(false, at)
    }

    fn now_in_machine(&mut self, inside: bool, at: i64) -> Vec<Event> {
        if std::mem::replace(&mut self.in_machine, inside) == inside {
            return vec![];
        }
        self.events(vec![What::InMachine(inside)], at)
    }
}

/// How far two opposite sides turned between turns of others: which two, and the quarter turns of each.
type Pair = (usize, [i8; 2]);

/// The same turns written in one way only, since a half turn may go either way, and opposite sides may finish in
/// either order.
fn steps(turns: &[Turn]) -> Vec<Pair> {
    let mut out: Vec<Pair> = Vec::new();
    for turn in turns {
        let (axis, side) = (turn.face.index() % 3, turn.face.index() / 3);
        if out.last().is_none_or(|(last, _)| *last != axis) {
            out.push((axis, [0; 2]));
        }
        if let Some((_, sides)) = out.last_mut() {
            sides[side] = (sides[side] + turn.amount.quarters()).rem_euclid(4);
            if *sides == [0; 2] {
                out.pop();
            }
        }
    }
    out
}

fn agree(ours: &[Pair], machine: &[Pair]) -> bool {
    let count = ours.len().min(machine.len()).min(COMPARED);
    count >= AGREE && ours[ours.len() - count..] == machine[machine.len() - count..]
}

/// The quarter turns of one turn.
pub fn quarters(turn: Turn) -> impl Iterator<Item = Turn> {
    let (count, amount) = match turn.amount {
        Amount::Half => (2, Amount::Cw),
        one => (1, one),
    };
    std::iter::repeat_n(Turn::new(turn.face, amount), count)
}

/// The side that points up, for a cube that is held this way.
pub fn up([x, y, z, w]: [f32; 4]) -> Face {
    // How far up the red, white and green sides point.
    let heights = [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)];
    let sides = [(Face::R, Face::L), (Face::U, Face::D), (Face::F, Face::B)];
    let most = heights.into_iter().zip(sides).max_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
    let (height, (plus, minus)) = most.unwrap_or((1.0, sides[1]));
    if height >= 0.0 { plus } else { minus }
}

#[cfg(test)]
mod tests {
    use rand::{Rng, SeedableRng, rngs::StdRng};

    use super::*;

    const HOME: Address = Address([1, 2, 3, 4, 5, 6]);

    struct Bench {
        follower: Follower,
        believed: Cube,
        clock: u64,
    }

    impl Bench {
        fn new(believed: Cube) -> Self {
            let mut follower = Follower::new(HOME, "GANi3".into(), vec![]);
            follower.hear(&Report::Is(believed), 0);
            Bench { follower, believed, clock: 0 }
        }

        fn turn(&mut self, turn: Turn) -> Vec<What> {
            let mut out = vec![];
            for turn in quarters(turn) {
                self.clock += 100;
                self.believed.turn(turn);
                let turned = Turned { turn, clock: self.clock, guessed: false, cube: self.believed };
                out.extend(what(self.follower.hear(&Report::Turned(turned), 0)));
            }
            out
        }

        fn turn_all(&mut self, turns: &[Turn]) -> Vec<What> {
            turns.iter().flat_map(|t| self.turn(*t)).collect()
        }
    }

    fn what(events: Vec<Event>) -> Vec<What> {
        events.into_iter().map(|e| e.what).collect()
    }

    fn random_turns(count: usize) -> Vec<Turn> {
        let seed = rand::rng().random();
        println!("seed {seed}");
        let mut rng = StdRng::seed_from_u64(seed);
        let mut last = 6;
        let mut turns = Vec::new();
        while turns.len() < count {
            let face = rng.random_range(0..6);
            if last == 6 || face % 3 != last % 3 {
                let amount = [Amount::Cw, Amount::Half, Amount::Ccw][rng.random_range(0..3)];
                turns.push(Turn::new(Face::ALL[face], amount));
                last = face;
            }
        }
        turns
    }

    fn back(turns: &[Turn]) -> Vec<Turn> {
        turns.iter().rev().map(|t| t.inverse()).collect()
    }

    #[test]
    fn solving_it_is_an_event_after_the_last_turn() {
        let mut bench = Bench::new(Cube::solved());
        let there = random_turns(20);
        assert!(!bench.turn_all(&there).contains(&What::Solved));
        let events = bench.turn_all(&back(&there));
        assert_eq!(events.iter().filter(|w| **w == What::Solved).count(), 1);
        assert_eq!(events.last(), Some(&What::Solved));
    }

    #[test]
    fn the_cameras_correct_the_cube_that_the_machine_has_turned() {
        // It believes to be solved, but isn't.
        let real = Cube::solved().turned(random_turns(25));
        let mut bench = Bench::new(Cube::solved());
        let run = random_turns(18);
        bench.follower.machine_begins();
        for turn in &run {
            bench.turn(*turn);
            bench.follower.machine_turned(&[*turn], 0);
        }
        assert!(bench.follower.in_machine());
        let real = real.turned(run);
        assert_eq!(what(bench.follower.machine_saw(&real, 0)), [What::Is(real)]);
        assert_eq!(bench.follower.cube(), Some(real));
        // It stays right afterwards, and in the next connection.
        let more = random_turns(10);
        bench.turn_all(&more);
        assert_eq!(bench.follower.cube(), Some(real.turned(more)));
        let mut later = Follower::new(HOME, String::new(), bench.follower.differences().to_vec());
        later.hear(&Report::Is(bench.believed), 0);
        assert_eq!(later.cube(), bench.follower.cube());
    }

    #[test]
    fn a_cube_in_the_hand_is_not_the_one_in_the_machine() {
        let mut bench = Bench::new(Cube::solved());
        let run = random_turns(18);
        bench.follower.machine_begins();
        for (theirs, ours) in run.iter().zip(random_turns(18)) {
            bench.turn(ours);
            bench.follower.machine_turned(&[*theirs], 0);
        }
        let seen = Cube::solved().turned(run);
        assert_eq!(bench.follower.machine_saw(&seen, 0), []);
        assert!(!bench.follower.in_machine());
        assert_eq!(bench.follower.cube(), Some(bench.believed));
    }

    #[test]
    fn a_run_too_short_to_tell_corrects_nothing() {
        let mut bench = Bench::new(Cube::solved());
        let run = random_turns(2);
        bench.follower.machine_begins();
        bench.turn_all(&run);
        bench.follower.machine_turned(&run, 0);
        assert_eq!(bench.follower.machine_saw(&Cube::solved(), 0), []);
    }

    #[test]
    fn half_turns_may_go_either_way_and_opposite_sides_in_either_order() {
        let t = |face, amount| Turn::new(face, amount);
        use Amount::{Ccw, Cw, Half};
        use Face::{B, F, L, R, U};
        let machine = [t(R, Half), t(L, Cw), t(U, Ccw), t(F, Cw), t(B, Half)];
        let ours = [t(L, Cw), t(R, Ccw), t(R, Ccw), t(U, Ccw), t(B, Ccw), t(F, Cw), t(B, Ccw)];
        assert_eq!(steps(&ours), steps(&machine));
        assert_ne!(steps(&ours[..4]), steps(&machine));
        assert_eq!(steps(&[t(U, Cw), t(R, Cw), t(R, Ccw), t(U, Ccw)]), []);
    }

    #[test]
    fn opening_the_lid_gives_the_cube_back_to_the_hands() {
        let mut bench = Bench::new(Cube::solved());
        let run = random_turns(6);
        bench.follower.machine_begins();
        bench.turn_all(&run);
        assert_eq!(what(bench.follower.machine_turned(&run, 0)), [What::InMachine(true)]);
        assert_eq!(what(bench.follower.machine_opened(0)), [What::InMachine(false)]);
        assert_eq!(bench.follower.machine_opened(0), []);
    }

    #[test]
    fn a_solve_by_what_was_once_known_corrects_the_cube() {
        // The cube was wrong once, and then was set right by another program.
        let wrong = Cube::solved().turned(random_turns(20));
        let mut bench = Bench::new(wrong);
        assert_eq!(what(bench.follower.is_solved(0)), [What::Is(Cube::solved()), What::Solved]);
        bench.believed = Cube::solved();
        bench.follower.hear(&Report::Is(bench.believed), 0);
        assert!(!bench.follower.cube().unwrap().is_solved());

        let there = random_turns(15);
        bench.turn_all(&there);
        assert_eq!(bench.follower.rests(0), []);
        bench.turn_all(&back(&there));
        assert_eq!(what(bench.follower.rests(0)), [What::Is(Cube::solved()), What::Solved]);
        assert_eq!(bench.follower.rests(0), []);
    }

    #[test]
    fn playing_with_one_side_corrects_nothing() {
        // Right by one turn of the upper side, which passes what the cube itself takes for solved.
        let turn = Turn::new(Face::U, Amount::Cw);
        let mut bench = Bench::new(Cube::solved());
        bench.follower.is(&Cube::solved().turned([turn]), 0);
        for _ in 0..4 {
            bench.turn(turn);
            assert_eq!(bench.follower.rests(0), []);
        }
    }

    #[test]
    fn the_upper_side_follows_from_the_rotation() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(up([0.0, 0.0, 0.0, 1.0]), Face::U);
        assert_eq!(up([1.0, 0.0, 0.0, 0.0]), Face::D);
        // A quarter turn about the right side brings the front up, and back the other way.
        assert_eq!(up([-half, 0.0, 0.0, half]), Face::F);
        assert_eq!(up([half, 0.0, 0.0, half]), Face::B);
        assert_eq!(up([0.0, 0.0, half, half]), Face::R);
    }
}
