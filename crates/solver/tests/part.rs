//! Solving up to a stage, from outside.

use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use twist_cube::{Cube, Face, notation};
use twist_solver::{Options, Plan, Solver, Stage, stage};

static SOLVER: LazyLock<Solver> =
    LazyLock::new(|| Solver::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap());

const FAST: Options = Options {
    budget: Duration::from_millis(80),
    pair_opposite: false,
    speed: 2400.0,
    accel: 60_000.0,
    settle: Duration::from_millis(15),
};

const STAGES: [Stage; 6] = [
    Stage::Cross,
    Stage::OnePair,
    Stage::TwoPairs,
    Stage::ThreePairs,
    Stage::FirstTwoLayers,
    Stage::Oriented,
];

fn random() -> StdRng {
    let seed = rand::rng().random();
    println!("seed {seed}");
    StdRng::seed_from_u64(seed)
}

fn plan(start: &Cube, cross: Face, goal: Stage, options: &Options) -> Plan {
    let plan = SOLVER.plan_up_to(start, cross, goal, options).unwrap().unwrap();
    let mut cube = *start;
    plan.steps.iter().for_each(|step| cube.step(*step));
    assert_eq!(stage(&cube, cross), Some(goal), "from {start}, cross on {cross:?}");
    plan
}

fn turns(plan: &Plan) -> usize {
    plan.steps.iter().map(|step| step.turns().count()).sum()
}

fn after(text: &str) -> Cube {
    Cube::solved().turned(notation::parse(text).unwrap().turns)
}

#[test]
fn stages_are_told_apart() {
    // Each takes one more pair out, or spoils only the last layer.
    for (text, expected) in [
        ("", Some(Stage::Solved)),
        ("U'", Some(Stage::Solved)),
        ("R2 L2 D R2 L2 U2 R2 L2 D R2 L2", Some(Stage::Oriented)),
        ("F R U R' U' F'", Some(Stage::FirstTwoLayers)),
        ("R U R'", Some(Stage::ThreePairs)),
        ("R U R' U2 L' U L", Some(Stage::TwoPairs)),
        ("R U R' U2 L' U L U2 R' U R", Some(Stage::OnePair)),
        ("R U R' U2 L' U L U2 R' U R U2 L U L'", Some(Stage::Cross)),
        ("D", None),
        ("F", None),
    ] {
        assert_eq!(stage(&after(text), Face::D), expected, "{text}");
    }
    assert_eq!(stage(&after("D"), Face::U), Some(Stage::Solved));
    assert_eq!(stage(&after("U R U'"), Face::B), None);
}

#[test]
fn every_stage_is_reached_with_the_cross_on_any_side() {
    let mut rng = random();
    for cross in Face::ALL {
        for goal in STAGES {
            for pair_opposite in [false, true] {
                let options = Options { pair_opposite, budget: Duration::from_millis(10), ..FAST };
                plan(&Cube::random(&mut rng), cross, goal, &options);
            }
        }
    }
}

#[test]
fn what_is_there_stays_and_what_is_beyond_is_said() {
    let pairs = after("R U R' U2 L' U L");
    assert!(plan(&pairs, Face::D, Stage::TwoPairs, &FAST).steps.is_empty());
    for goal in [Stage::Cross, Stage::OnePair] {
        assert!(SOLVER.plan_up_to(&pairs, Face::D, goal, &FAST).unwrap().is_none());
    }
    // Three turns bring the next pair back.
    assert_eq!(turns(&plan(&pairs, Face::D, Stage::ThreePairs, &FAST)), 3);
    for goal in STAGES {
        assert!(SOLVER.plan_up_to(&Cube::solved(), Face::F, goal, &FAST).unwrap().is_none());
    }
}

/// One turn before the end there is a cube that is solved altogether, which would leave nothing to do.
#[test]
fn never_more_than_was_asked_for() {
    for start in ["R", "F2", "R U R' U' R", "D' L"] {
        for goal in STAGES {
            plan(&after(start), Face::D, goal, &FAST);
        }
    }
}

/// How it does against a full solve in the same time, and against the best there is. Run it with
/// `cargo test --release -p twist-solver --test part -- --ignored --nocapture`. `PART_CUBES`, `PART_BUDGET_MS` and
/// `PART_LONG_MS` change what it does.
#[test]
#[ignore = "takes a minute, and only means something in release mode"]
fn compared_with_a_full_solve() {
    let count = std::env::var("PART_CUBES").map_or(200, |v| v.parse().unwrap());
    let long = Duration::from_millis(std::env::var("PART_LONG_MS").map_or(0, |v| v.parse().unwrap()));
    let budget = Duration::from_millis(std::env::var("PART_BUDGET_MS").map_or(80, |v| v.parse().unwrap()));
    let options = Options { budget, ..FAST };
    let mut rng = random();
    let began = Instant::now();
    LazyLock::force(&SOLVER).plan_up_to(&after("R"), Face::D, Stage::Cross, &FAST).unwrap();
    println!("ready after {:?}", began.elapsed());
    let cubes: Vec<Cube> = (0..count).map(|_| Cube::random(&mut rng)).collect();
    let mean = |all: &[f64]| all.iter().sum::<f64>() / all.len() as f64;
    let full: Vec<Plan> = cubes.iter().map(|c| SOLVER.plan(c, &Cube::solved(), &options).unwrap()).collect();
    println!(
        "full solve: {:.2} turns, {:.0} ms",
        mean(&full.iter().map(|p| turns(p) as f64).collect::<Vec<_>>()),
        mean(&full.iter().map(|p| p.time.as_secs_f64() * 1e3).collect::<Vec<_>>())
    );
    for goal in STAGES {
        let (mut waits, mut all, mut times, mut more, mut best, mut best_times) =
            (vec![], vec![], vec![], 0, vec![], vec![]);
        for (cube, full) in cubes.iter().zip(&full) {
            let began = Instant::now();
            let found = plan(cube, Face::D, goal, &options);
            waits.push(began.elapsed().as_secs_f64() * 1e3);
            more += usize::from(turns(&found) > turns(full));
            all.push(turns(&found) as f64);
            times.push(found.time.as_secs_f64() * 1e3);
            if !long.is_zero() {
                let found = plan(cube, Face::D, goal, &Options { budget: long, ..FAST });
                best.push(turns(&found) as f64);
                best_times.push(found.time.as_secs_f64() * 1e3);
            }
        }
        waits.sort_by(f64::total_cmp);
        println!(
            "{goal:?}: {:.2} turns (at most {:.0}), {:.0} ms, waited {:.0} ms in the middle and {:.0} at most, {more} with \
             more turns than a full solve{}",
            mean(&all),
            all.iter().copied().fold(0.0, f64::max),
            mean(&times),
            waits[waits.len() / 2],
            waits[waits.len() - 1],
            if best.is_empty() {
                String::new()
            } else {
                format!("; with {long:?}: {:.2} turns, {:.0} ms", mean(&best), mean(&best_times))
            }
        );
    }
}
