//! Somebody swaps the tips, and the machine finds out by itself. Everything goes through the pictures, with the
//! real vision code.

use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use tokio::time::{Instant, sleep};
use twist_api::{Action, Event, MockAction, Outcome, RunSummary, SafetyState};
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
