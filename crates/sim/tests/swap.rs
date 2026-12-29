//! Somebody swaps the tips, and the machine finds out by itself. Everything goes through the pictures, with the
//! real vision code.

use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use tokio::time::{Instant, sleep};
use twist_api::{Action, Event, Face, Filament, MockAction, MockFault, Outcome, RunSummary, SafetyState};
use twist_machine::brains::{Planner, RealPlanner, RealReader};
use twist_machine::calibration::{PROVEN, STEPS};
use twist_machine::fakes::MemoryStore;
use twist_machine::{Machine, Parts};
use twist_sim::cameras::{self, MockCameras};
use twist_sim::machine::MockMachine;
use twist_sim::pico::MockPico;
use twist_sim::world::SharedWorld;
use twist_types::Tips;

static PLANNER: LazyLock<Arc<dyn Planner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

struct Bench {
    world: SharedWorld,
    hands: Arc<MockMachine>,
    machine: Machine,
    store: MemoryStore,
}

impl Bench {
    /// Like the mock as it starts for the first time.
    fn new(seed: u64) -> Self {
        println!("seed {seed}");
        let world = SharedWorld::default();
        let store = MemoryStore::calibrated();
        {
            let mut memory = store.memory();
            let data = memory.calibration.as_mut().unwrap();
            data.vision = cameras::calibration(Tips::Claw);
            let sets = [Tips::Claw, Tips::Corner];
            STEPS.into_iter().for_each(|step| {
                sets.map(|tips| data.finish(step, tips, 0, String::new())).into_iter().collect()
            });
            for tips in sets {
                (data.set_mut(tips).good_runs, data.set_mut(tips).slack) = (PROVEN, None);
            }
        }
        let link = MockPico::start(world.clone());
        let machine = Machine::start(Parts {
            link: link.clone(),
            cameras: Arc::new(MockCameras::with_seed(world.clone(), seed)),
            planner: PLANNER.clone(),
            reader: Arc::new(RealReader),
            store: Arc::new(store.clone()),
            clock: Arc::new(|| 0),
        })
        .unwrap();
        Bench { hands: MockMachine::start(world.clone(), link), world, machine, store }
    }

    fn act(&self, action: MockAction) {
        self.hands.act(action).unwrap();
    }

    /// As in the mock's panel: opens everything, takes the cube out, swaps the tips and closes up again.
    async fn swap(&self, tips: Option<Tips>) {
        self.act(MockAction::Lid { closed: false });
        self.act(MockAction::Lever { closed: false });
        sleep(Duration::from_millis(500)).await;
        self.act(MockAction::TakeCube);
        if let Some(tips) = tips {
            self.act(MockAction::FitTips { tips });
        }
        sleep(Duration::from_millis(500)).await;
        self.act(MockAction::PutCube { scrambled: true, up: None, front: None });
        sleep(Duration::from_millis(1500)).await;
        self.act(MockAction::Lever { closed: true });
        self.act(MockAction::Lid { closed: true });
        sleep(Duration::from_millis(1500)).await;
    }

    /// Runs, and says how long it took until a face turned.
    async fn run(&self, action: Action) -> (RunSummary, Duration) {
        let mut events = self.machine.subscribe().1;
        let began = Instant::now();
        self.machine.act(action).await.unwrap();
        let mut first = None;
        loop {
            tokio::select! {
                event = events.recv() => {
                    if let Ok(Event::RunEnded(run)) = event {
                        for line in self.store.memory().runs.last().iter().flat_map(|r| &r.log) {
                            println!("    {}", line.text);
                        }
                        while self.machine.snapshot().machine.safety == SafetyState::Moving {
                            sleep(Duration::from_millis(50)).await;
                        }
                        return (run, first.unwrap_or_default());
                    }
                }
                () = sleep(Duration::from_millis(5)) => {
                    let turning = self.world.lock().turning;
                    if turning.iter().any(|t| t.abs() > 20.0) {
                        first.get_or_insert(began.elapsed());
                    }
                }
            }
        }
    }
}

/// Swaps the tips back and forth, and runs twice after each. Returns the longest wait before the first turn.
async fn swap_and_run(bench: &Bench, swaps: usize) -> Duration {
    let mut longest = Duration::ZERO;
    bench.swap(None).await;
    for tips in [Tips::Corner, Tips::Claw].into_iter().cycle().take(swaps) {
        bench.swap(Some(tips)).await;
        for action in [Action::Scramble { cube: None }, Action::Solve] {
            let solve = matches!(action, Action::Solve);
            let (run, first) = bench.run(action).await;
            println!(
                "{tips:?}: {:?}, {:?} until the first turn, at {}, jams {}",
                run.outcome,
                first,
                run.profile,
                bench.world.lock().jams
            );
            assert!(run.outcome == Outcome::Done && run.problem.is_none(), "{:?}", run.problem);
            assert_eq!(bench.world.lock().cube.unwrap().is_solved(), solve);
            longest = longest.max(first);
        }
    }
    assert_eq!(bench.world.lock().jams, 0);
    longest
}

#[tokio::test(start_paused = true)]
async fn swapped_tips_just_work_both_ways_round_and_start_soon() {
    let longest = swap_and_run(&Bench::new(3), 4).await;
    assert!(longest < Duration::from_secs(5), "{longest:?}");
}

/// `SEED` chooses the first of `SEEDS` machines.
#[tokio::test(start_paused = true)]
#[ignore = "takes minutes"]
async fn many_swaps_just_work() {
    let from_env =
        |name: &str, usual: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(usual);
    let seed = from_env("SEED", 1);
    let mut waits = Vec::new();
    for seed in seed..seed + from_env("SEEDS", 10) {
        let bench = Bench::new(seed);
        // Not every tip has a ring that carries it along.
        bench.world.lock().ring_carries = seed % 2 == 0;
        waits.push(swap_and_run(&bench, 4).await);
    }
    waits.sort_unstable();
    println!("longest waits before the first turn: {waits:?}");
}

/// Somebody takes a long time, and even goes away for a while. The lights are off by then, but not in the room.
#[tokio::test(start_paused = true)]
async fn a_swap_with_a_long_break_needs_no_second_opening() {
    let bench = Bench::new(9);
    bench.swap(None).await;
    bench.world.lock().room_light = 0.03;
    bench.act(MockAction::Lid { closed: false });
    bench.act(MockAction::Lever { closed: false });
    sleep(Duration::from_secs(1)).await;
    bench.act(MockAction::TakeCube);
    sleep(Duration::from_secs(122)).await;
    assert!(!bench.world.lock().lights_on);
    bench.act(MockAction::FitTips { tips: Tips::Corner });
    sleep(Duration::from_secs(2)).await;
    assert!(bench.world.lock().lights_on, "the swap was seen by the light of the room");
    bench.act(MockAction::PutCube { scrambled: true, up: None, front: None });
    sleep(Duration::from_secs(2)).await;
    bench.act(MockAction::Lever { closed: true });
    bench.act(MockAction::Lid { closed: true });
    sleep(Duration::from_secs(1)).await;
    let (run, _) = bench.run(Action::Solve).await;
    assert!(run.outcome == Outcome::Done && run.problem.is_none(), "{:?}", run.problem);
}

/// The colors that work, first with one kind and then with the other.
#[tokio::test(start_paused = true)]
async fn tips_in_other_colors_just_work() {
    let bench = Bench::new(5);
    for (filament, tips) in [
        (Filament::AvocadoGreen, Tips::Corner),
        (Filament::White, Tips::Claw),
        (Filament::Violet, Tips::Corner),
        (Filament::BabyBlue, Tips::Claw),
    ] {
        bench.world.lock().filament = filament;
        bench.swap(Some(tips)).await;
        let (run, first) = bench.run(Action::Solve).await;
        println!("{filament:?} {tips:?}: {:?}, {first:?} until the first turn", run.outcome);
        assert!(run.outcome == Outcome::Done && run.problem.is_none(), "{:?}", run.problem);
        assert!(bench.world.lock().cube.unwrap().is_solved());
        assert!(first < Duration::from_secs(5));
    }
    assert_eq!(bench.world.lock().jams, 0);
}

/// Their angle can't be measured, so nothing moves, and the machine says why. Translucent ones aren't in here,
/// since what shows through them differs from cube to cube.
#[tokio::test(start_paused = true)]
async fn black_tips_are_named_and_nothing_moves() {
    for filament in [Filament::Black, Filament::BlackAbs] {
        let bench = Bench::new(11);
        bench.world.lock().filament = filament;
        bench.swap(Some(Tips::Claw)).await;
        let (run, _) = bench.run(Action::Solve).await;
        let said = run.problem.map(|p| p.code);
        println!("{filament:?}: {:?} {said:?}, {} jams", run.outcome, bench.world.lock().jams);
        assert!(run.outcome == Outcome::Failed && said.as_deref() == Some("tips_unreadable"), "{said:?}");
        assert_eq!(bench.world.lock().jams, 0);
    }
}

#[tokio::test(start_paused = true)]
async fn one_odd_tip_is_seen_and_named() {
    let bench = Bench::new(7);
    for tips in [Tips::Claw, Tips::Corner] {
        bench.act(MockAction::Fault { fault: MockFault::OddTip { face: Face::L }, on: true });
        bench.swap(Some(tips)).await;
        let said = bench.machine.snapshot().machine.blocked.unwrap();
        println!("{} {}", said.message, said.fix.unwrap());
        assert!(said.code == "odd_tip" && said.message.contains("left"));
        assert_eq!(bench.machine.act(Action::Solve).await.unwrap_err().code, "odd_tip");
        bench.act(MockAction::Fault { fault: MockFault::OddTip { face: Face::L }, on: false });
        bench.swap(None).await;
        assert_eq!(bench.run(Action::Solve).await.0.outcome, Outcome::Done);
    }
}

/// Whole runs with tips of each color, with both kinds. Says how each ended and what the log had to say.
#[tokio::test(start_paused = true)]
#[ignore = "takes minutes"]
async fn runs_with_each_filament() {
    use Filament::{AsDrawn, AvocadoGreen, BabyBlue, Black, BlackAbs, ClearBlue, Violet, White};
    for filament in [AsDrawn, White, AvocadoGreen, Violet, BabyBlue, Black, BlackAbs, ClearBlue] {
        for tips in [Tips::Claw, Tips::Corner] {
            let bench = Bench::new(11);
            bench.act(MockAction::TipFilament { filament });
            bench.swap(Some(tips)).await;
            let mut ends = Vec::new();
            for n in 0..6 {
                let action = if n % 2 == 0 { Action::Scramble { cube: None } } else { Action::Solve };
                if let Some(p) = bench.machine.snapshot().machine.blocked {
                    ends.push(p.code);
                    break;
                }
                let (run, first) = bench.run(action).await;
                let code = run.problem.map_or("done".into(), |p| p.code);
                ends.push(format!(
                    "{code} {:.1}+{:.0}",
                    first.as_secs_f32(),
                    run.times.total_ms.unwrap_or(0) as f32 / 1000.0
                ));
            }
            println!("F {filament:?} {tips:?}: {ends:?}, jams {}", bench.world.lock().jams);
        }
    }
}
