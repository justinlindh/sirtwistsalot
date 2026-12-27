//! The solver from outside. The tables are kept in Cargo's folder for test files, so only the first run
//! has to create them.

use std::path::Path;
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, Instant};

use rand::{Rng, SeedableRng, rngs::StdRng};
use twist_cube::check::Impossible;
use twist_cube::{Amount, Cube, Face, Turn, notation, patterns};
use twist_solver::{Options, Plan, SolveError, Solver};

static SOLVER: LazyLock<Solver> =
    LazyLock::new(|| Solver::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap());

const FULL: Options = Options {
    budget: Duration::from_millis(80),
    pair_opposite: false,
    speed: 4500.0,
    accel: 220_000.0,
    settle: Duration::from_millis(8),
};

const QUICK: Options = Options { budget: Duration::from_millis(10), ..FULL };

/// Plans, and checks everything that must hold for any plan.
fn plan(start: &Cube, goal: &Cube, options: &Options) -> Plan {
    let plan = SOLVER.plan(start, goal, options).unwrap();
    let mut cube = *start;
    plan.steps.iter().for_each(|s| cube.step(*s));
    assert_eq!(cube, *goal, "from {start}");

    let axis = |turn: Turn| turn.face.index() % 3;
    for pair in plan.steps.windows(2) {
        let [before, after] = [pair[0], pair[1]];
        let same_axis = before.turns().any(|b| after.turns().any(|a| axis(a) == axis(b)));
        let same_face = before.turns().any(|b| after.turns().any(|a| a.face == b.face));
        assert!(!same_face && !(same_axis && options.pair_opposite), "{:?}", plan.steps);
    }
    for step in &plan.steps {
        assert!(step.is_valid() && (options.pair_opposite || !step.is_pair()));
    }
    let seconds = |amount| twist_motion::turn_seconds(options.speed, options.accel, amount);
    let time: f32 = plan
        .steps
        .iter()
        .map(|s| s.turns().map(|t| seconds(t.amount)).fold(0.0, f32::max) + options.settle.as_secs_f32())
        .sum();
    assert!((time - plan.time.as_secs_f32()).abs() < 1e-3, "{time} {:?}", plan.time);
    plan
}

fn turned(text: &str) -> Cube {
    Cube::solved().turned(notation::parse(text).unwrap().turns)
}

#[test]
fn equal_cubes_need_no_turns() {
    let cube = Cube::random(&mut StdRng::seed_from_u64(1));
    let plan = plan(&cube, &cube, &FULL);
    assert!(plan.steps.is_empty());
    assert_eq!(plan.time, Duration::ZERO);
}

#[test]
fn close_cubes_get_the_obvious_answer() {
    let start = Cube::random(&mut StdRng::seed_from_u64(2));
    for face in Face::ALL {
        for amount in [Amount::Cw, Amount::Half, Amount::Ccw] {
            let turn = Turn::new(face, amount);
            for options in [QUICK, Options { pair_opposite: true, ..QUICK }] {
                let steps = plan(&start, &start.turned([turn]), &options).steps;
                assert_eq!(steps.iter().flat_map(|s| s.turns()).collect::<Vec<_>>(), [turn]);
            }
        }
    }
    // The first solution found is already the obvious one.
    let mut rng = StdRng::seed_from_u64(6);
    for _ in 0..200 {
        let turns = [(); 3].map(|_| Turn::new(Face::ALL[rng.random_range(0..6)], Amount::Ccw));
        let goal = start.turned(turns);
        let steps = plan(&start, &goal, &Options { budget: Duration::ZERO, ..FULL }).steps;
        assert!(steps.len() <= 3, "{turns:?} {steps:?}");
    }
    let goal = start.turned(notation::parse("U D2").unwrap().turns);
    assert_eq!(plan(&start, &goal, &QUICK).steps.len(), 2);
    assert_eq!(plan(&start, &goal, &Options { pair_opposite: true, ..QUICK }).steps.len(), 1);
}

#[test]
fn random_pairs_reach_their_goal() {
    let mut rng = StdRng::seed_from_u64(3);
    for i in 0..60 {
        let options = Options { pair_opposite: i % 2 == 0, ..QUICK };
        plan(&Cube::random(&mut rng), &Cube::random(&mut rng), &options);
    }
}

#[test]
fn symmetrical_cubes_reach_their_goal() {
    for pattern in patterns::all() {
        plan(&pattern.cube, &Cube::solved(), &QUICK);
        plan(&Cube::solved(), &pattern.cube, &Options { pair_opposite: true, ..QUICK });
    }
}

/// Half turns cost more, so the quickest way to a pattern made only of them may avoid some.
#[test]
fn ranks_by_time() {
    let slow_halves = plan(&turned("R2 F2 U"), &Cube::solved(), &QUICK);
    assert!(slow_halves.time <= plan_time("U' F2 R2"));
    let checkerboard = turned("U2 D2 R2 L2 F2 B2");
    let paired = plan(&checkerboard, &Cube::solved(), &Options { pair_opposite: true, ..FULL });
    assert!(paired.steps.len() <= 3, "{:?}", paired.steps);
}

fn plan_time(text: &str) -> Duration {
    twist_solver::plan_turns(notation::parse(text).unwrap().turns, &QUICK).time
}

#[test]
fn impossible_cubes_are_refused() {
    let good = Cube::solved();
    let mut flipped = good;
    flipped.0.swap(5, 10);
    let mut one_color = good;
    one_color.0 = [Face::R; 54];
    for (bad, reason) in [(flipped, Impossible::FlippedEdge), (one_color, Impossible::ColorCount)] {
        assert!(matches!(SOLVER.plan(&bad, &good, &FULL), Err(SolveError::Start(r)) if r == reason));
        assert!(matches!(SOLVER.plan(&good, &bad, &FULL), Err(SolveError::Goal(r)) if r == reason));
        assert!(SOLVER.plan(&bad, &bad, &FULL).is_err());
    }
    let mut rng = StdRng::seed_from_u64(4);
    for _ in 0..1000 {
        let noise = Cube(std::array::from_fn(|_| Face::ALL[rng.random_range(0..6)]));
        assert!(SOLVER.plan(&noise, &good, &FULL).is_err());
    }
}

#[test]
fn senseless_options_still_give_an_answer() {
    let start = Cube::random(&mut StdRng::seed_from_u64(5));
    for speed in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::MIN_POSITIVE] {
        for accel in [0.0, -1.0, f32::NAN, f32::INFINITY, 1000.0] {
            for settle in [Duration::ZERO, Duration::MAX] {
                let options = Options { budget: Duration::ZERO, speed, accel, settle, ..FULL };
                let plan = SOLVER.plan(&start, &Cube::solved(), &options).unwrap();
                assert!(!plan.steps.is_empty());
            }
        }
    }
}

#[test]
fn many_plans_at_once() {
    thread::scope(|scope| {
        for seed in 0..4 {
            scope.spawn(move || {
                let mut rng = StdRng::seed_from_u64(100 + seed);
                for _ in 0..8 {
                    plan(&Cube::random(&mut rng), &Cube::random(&mut rng), &QUICK);
                }
            });
        }
    });
}

#[test]
fn a_folder_that_cannot_be_used_is_an_error() {
    assert!(Solver::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).is_err());
}

/// Run with `cargo test --release -p twist-solver --test plan -- --ignored --nocapture`.
///
/// `STRESS_PAIRS`, `STRESS_SEED`, `STRESS_BUDGET_MS` and `STRESS_PAIRED` change what it does.
#[test]
#[ignore = "takes minutes, and only means something in release mode"]
fn stress() {
    let setting = |name, default| std::env::var(name).map_or(default, |v| v.parse().unwrap());
    let pairs = setting("STRESS_PAIRS", 10_000);
    let options = Options {
        budget: Duration::from_millis(setting("STRESS_BUDGET_MS", 80)),
        pair_opposite: setting("STRESS_PAIRED", 0) == 1,
        ..FULL
    };
    let mut rng = StdRng::seed_from_u64(setting("STRESS_SEED", 1));
    LazyLock::force(&SOLVER);
    let (mut waits, mut turns, mut times) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..pairs {
        let (start, goal) = (Cube::random(&mut rng), Cube::random(&mut rng));
        let began = Instant::now();
        let found = SOLVER.plan(&start, &goal, &options).unwrap();
        waits.push(began.elapsed().as_secs_f64() * 1e3);
        let mut cube = start;
        found.steps.iter().for_each(|s| cube.step(*s));
        assert_eq!(cube, goal, "from {start}");
        turns.push(found.steps.iter().map(|s| s.turns().count()).sum::<usize>() as f64);
        times.push(found.time.as_secs_f64() * 1e3);
    }
    println!("{pairs} pairs, {options:?}");
    for (name, mut values) in [("planning ms", waits), ("turns", turns), ("turning ms", times)] {
        values.sort_by(f64::total_cmp);
        let at = |share: f64| values[((values.len() - 1) as f64 * share) as usize];
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        let [median, p95, max] = [0.5, 0.95, 1.0].map(at);
        println!("{name:>12}: median {median:.3}, p95 {p95:.3}, max {max:.3}, mean {mean:.3}");
    }
}
