//! The cables of the two cameras are swapped, and the machine finds out by itself. Everything goes through the
//! pictures, with the real vision code.

use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use tokio::time::sleep;
use twist_api::{Action, Event, MockAction, Outcome};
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

/// Puts a cube in and solves it, like somebody who knows nothing of any cables. `calibrated_so` is whether the
/// guided steps were done with the cables as they are.
async fn solve_with_swapped_cables(calibrated_so: bool) {
    let seed = rand::random();
    println!("seed {seed}, calibrated so: {calibrated_so}");
    let world = SharedWorld::default();
    world.lock().cables_swapped = true;
    let store = MemoryStore::calibrated();
    let right = cameras::calibration(Tips::Claw);
    {
        let mut memory = store.memory();
        let data = memory.calibration.as_mut().unwrap();
        data.vision = if calibrated_so { right.exchanged() } else { right.clone() };
        data.focus = [5.0, 6.0];
        (data.cables_right, data.ends_seen) = (!calibrated_so, true);
        for step in STEPS {
            data.finish(step, Tips::Claw, 0, String::new());
        }
        (data.set_mut(Tips::Claw).good_runs, data.set_mut(Tips::Claw).slack) = (PROVEN, None);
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
    let hands = MockMachine::start(world.clone(), link);

    sleep(Duration::from_millis(1000)).await;
    hands.act(MockAction::PutCube { scrambled: true, up: None, front: None }).unwrap();
    sleep(Duration::from_millis(2500)).await;
    hands.act(MockAction::Lever { closed: true }).unwrap();
    hands.act(MockAction::Lid { closed: true }).unwrap();
    sleep(Duration::from_millis(1500)).await;

    let mut events = machine.subscribe().1;
    machine.act(Action::Solve).await.expect("nothing is in the way of a run");
    let run = loop {
        if let Event::RunEnded(run) = events.recv().await.unwrap() {
            break run;
        }
    };
    assert!(run.outcome == Outcome::Done && run.problem.is_none(), "{:?}", run.problem);
    assert!(world.lock().cube.as_ref().unwrap().is_solved());

    // It's remembered, and each camera keeps what was found out about it.
    let memory = store.memory();
    let data = memory.calibration.as_ref().unwrap();
    assert_eq!(data.focus, if calibrated_so { [6.0, 5.0] } else { [5.0, 6.0] });
    for (a, b) in data.vision.faces.iter().flatten().zip(right.faces.iter().flatten()) {
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-4);
    }
}

#[tokio::test]
async fn cables_that_were_always_swapped() {
    solve_with_swapped_cables(true).await;
}

#[tokio::test]
async fn cables_that_were_swapped_after_the_calibration() {
    solve_with_swapped_cables(false).await;
}
