//! Practice on the mock machine: the cube really comes out with the case. The machine sees it only through
//! pictures, with the real vision code.

use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use rand::rngs::StdRng;
use rand::seq::IndexedRandom;
use rand::{Rng, SeedableRng};
use tokio::time::sleep;
use twist_api::{
    Action, Event, Handover, MockAction, Outcome, PracticeSet, RunSummary, SafetyState, SolveStage,
};
use twist_cube::{Cube, Face};
use twist_machine::brains::{Planner, RealPlanner, RealReader};
use twist_machine::calibration::{PROVEN, STEPS};
use twist_machine::fakes::MemoryStore;
use twist_machine::orientation::Orientation;
use twist_machine::{Machine, Parts};
use twist_sim::cameras::{self, MockCameras};
use twist_sim::machine::MockMachine;
use twist_sim::pico::MockPico;
use twist_sim::world::SharedWorld;
use twist_solver::Stage;
use twist_types::Tips;

static PLANNER: LazyLock<Arc<dyn Planner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

struct Bench {
    world: SharedWorld,
    hands: Arc<MockMachine>,
    machine: Machine,
}

fn random() -> StdRng {
    let seed = rand::rng().random();
    println!("seed {seed}");
    StdRng::seed_from_u64(seed)
}

impl Bench {
    fn new(rng: &mut StdRng) -> Self {
        let world = SharedWorld::default();
        let store = MemoryStore::calibrated();
        {
            let mut memory = store.memory();
            let data = memory.calibration.as_mut().unwrap();
            data.vision = cameras::calibration(Tips::Claw);
            STEPS.into_iter().for_each(|step| data.finish(step, Tips::Claw, 0, String::new()));
            (data.set_mut(Tips::Claw).good_runs, data.set_mut(Tips::Claw).slack) = (PROVEN, None);
        }
        let link = MockPico::start(world.clone());
        let machine = Machine::start(Parts {
            link: link.clone(),
            cameras: Arc::new(MockCameras::with_seed(world.clone(), rng.random())),
            planner: PLANNER.clone(),
            reader: Arc::new(RealReader),
            store: Arc::new(store),
            clock: Arc::new(|| 0),
        })
        .unwrap();
        Bench { hands: MockMachine::start(world.clone(), link), world, machine }
    }

    /// A person takes out what is inside, and puts a cube in some way round.
    async fn put_in(&self, scrambled: bool) {
        let act = |action| self.hands.act(action).unwrap();
        act(MockAction::Lid { closed: false });
        act(MockAction::Lever { closed: false });
        act(MockAction::TakeCube);
        sleep(Duration::from_millis(500)).await;
        act(MockAction::PutCube { scrambled, up: None, front: None });
        sleep(Duration::from_millis(1500)).await;
        act(MockAction::Lever { closed: true });
        act(MockAction::Lid { closed: true });
        sleep(Duration::from_millis(1500)).await;
    }

    async fn run(&self, action: Action) -> RunSummary {
        let mut events = self.machine.subscribe().1;
        self.machine.act(action).await.unwrap();
        loop {
            if let Event::RunEnded(run) = events.recv().await.unwrap() {
                while self.machine.snapshot().machine.safety == SafetyState::Moving {
                    sleep(Duration::from_millis(50)).await;
                }
                assert_eq!((run.outcome, &run.problem.as_ref().map(|p| &p.message)), (Outcome::Done, &None));
                return run;
            }
        }
    }

    /// The true cube as a person sees it who holds it as they were told.
    fn in_hand(&self, handover: &Handover) -> Cube {
        let inside = self.world.lock().cube.unwrap();
        let way = Orientation::from_api(self.machine.snapshot().orientation.unwrap()).unwrap();
        let usual = way.unload(&inside);
        assert_eq!(usual.to_string(), handover.cube);
        Orientation::from_api(handover.hold).unwrap().load(&usual)
    }
}

fn practice(set: PracticeSet, id: &str, color: Option<Face>) -> Action {
    Action::Practice { set, cases: vec![id.into()], color, handover: None }
}

async fn cases_come_out_right(cases: &[(PracticeSet, &'static str)], rng: &mut StdRng) {
    let bench = Bench::new(rng);
    for (n, (set, id)) in cases.iter().enumerate() {
        // From any cube: solved, mixed, or whatever the last case has left.
        if n % 3 != 2 {
            bench.put_in(n % 3 == 0).await;
        }
        let color = [None, Some(Face::ALL[rng.random_range(0..6)]), Some(Face::U)][rng.random_range(0..3)];
        let run = bench.run(practice(*set, id, color)).await;
        let Action::Practice { handover: Some(handover), .. } = &run.action else { panic!("{run:?}") };
        assert_eq!(handover.case, twist_practice::title(*set, Some(id)));
        assert!(color.is_none_or(|cross| handover.hold.up == cross.opposite()));
        assert_eq!(twist_practice::which(*set, &bench.in_hand(handover)), Some(*id), "{}", handover.case);
    }
}

fn all_cases() -> Vec<(PracticeSet, &'static str)> {
    let sets = [PracticeSet::Pll, PracticeSet::Oll, PracticeSet::F2l].into_iter();
    sets.flat_map(|set| twist_practice::cases(set).into_iter().map(move |case| (set, case.id))).collect()
}

#[tokio::test(start_paused = true)]
async fn a_few_cases_come_out_right() {
    let mut rng = random();
    let some: Vec<_> = all_cases().choose_multiple(&mut rng, 6).copied().collect();
    cases_come_out_right(&some, &mut rng).await;
}

/// Takes a while. Run it with `cargo test -p twist-sim --test practice -- --ignored`.
#[tokio::test(start_paused = true)]
#[ignore = "slow"]
async fn all_119_cases_come_out_right() {
    let all = all_cases();
    assert_eq!(all.len(), 119);
    cases_come_out_right(&all, &mut random()).await;
}

/// The first two layers and the last one, as a person finds them who holds the cube as they were told.
#[tokio::test(start_paused = true)]
async fn solves_up_to_each_stage_and_no_further() {
    let mut rng = random();
    let bench = Bench::new(&mut rng);
    for (n, (stage, expected)) in [
        (SolveStage::Cross, Stage::Cross),
        (SolveStage::OnePair, Stage::OnePair),
        (SolveStage::TwoPairs, Stage::TwoPairs),
        (SolveStage::ThreePairs, Stage::ThreePairs),
        (SolveStage::F2l, Stage::FirstTwoLayers),
        (SolveStage::Oll, Stage::Oriented),
    ]
    .into_iter()
    .enumerate()
    {
        let color = Some(Face::ALL[n]);
        let mut first = None;
        // From a solved cube there is no way on, so it gets another one that fits.
        for scrambled in [true, false] {
            bench.put_in(scrambled).await;
            let run = bench.run(Action::SolveUpTo { stage, color, handover: None }).await;
            let Action::SolveUpTo { handover: Some(left), .. } = &run.action else { panic!("{run:?}") };
            assert_eq!(left.hold.up, Face::ALL[n].opposite());
            assert_eq!(twist_solver::stage(&bench.in_hand(left), Face::D), Some(expected));
            assert!(run.turns > 0);
            first.get_or_insert(run.turns);
        }
        println!("{expected:?}: {first:?} turns");
        // It's there already.
        let again = bench.run(Action::SolveUpTo { stage, color, handover: None }).await;
        assert_eq!(again.turns, 0);
    }
}

#[tokio::test(start_paused = true)]
async fn last_layers_and_crosses_come_out_right() {
    let mut rng = random();
    let bench = Bench::new(&mut rng);
    for set in [PracticeSet::LastLayer, PracticeSet::Cross] {
        bench.put_in(true).await;
        let run = bench.run(Action::Practice { set, cases: vec![], color: None, handover: None }).await;
        let Action::Practice { handover: Some(handover), .. } = &run.action else { panic!("{run:?}") };
        let cube = bench.in_hand(handover);
        if set == PracticeSet::LastLayer {
            let of = |set| twist_practice::which(set, &cube);
            assert!(of(PracticeSet::Oll).or(of(PracticeSet::Pll)).is_some());
        }
    }
}
