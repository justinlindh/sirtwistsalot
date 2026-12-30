//! The machine's lights are far from white. The step that learns the colors finds the white balance by itself.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::{sleep, timeout};
use twist_api::{CalibrationInput, CalibrationStep, MockAction};
use twist_cube::Cube;
use twist_machine::brains::{RealPlanner, RealReader};
use twist_machine::calibration::STEPS;
use twist_machine::fakes::MemoryStore;
use twist_machine::{Machine, Parts};
use twist_sim::cameras::{self, MockCameras};
use twist_sim::machine::MockMachine;
use twist_sim::pico::MockPico;
use twist_sim::world::SharedWorld;
use twist_types::Tips;

async fn learn_under(light: [f32; 3]) -> [f32; 2] {
    let world = SharedWorld::default();
    world.lock().light = light;
    let store = MemoryStore::calibrated();
    {
        let mut memory = store.memory();
        let data = memory.calibration.as_mut().unwrap();
        data.vision = cameras::calibration(Tips::Claw);
        STEPS.into_iter().for_each(|step| data.finish(step, Tips::Claw, 0, String::new()));
    }
    let link = MockPico::start(world.clone());
    let machine = Machine::start(Parts {
        link: link.clone(),
        cameras: Arc::new(MockCameras::new(world.clone())),
        planner: Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()),
        reader: Arc::new(RealReader),
        store: Arc::new(store.clone()),
        clock: Arc::new(|| 0),
    })
    .unwrap();
    let hands = MockMachine::start(world.clone(), link);
    hands.act(MockAction::PutCube { scrambled: false, up: None, front: None }).unwrap();
    assert_eq!(world.lock().cube, Some(Cube::solved()));
    sleep(Duration::from_millis(1000)).await;
    hands.act(MockAction::Lever { closed: true }).unwrap();
    hands.act(MockAction::Lid { closed: true }).unwrap();
    sleep(Duration::from_millis(500)).await;

    let step = CalibrationStep::Colors;
    machine.calibrate(step).await.unwrap();
    sleep(Duration::from_millis(500)).await;
    machine.calibration_input(step, CalibrationInput::Choose { value: "ready".into() }).await.unwrap();
    // The step was stored without a result above, and gets one when it's through.
    let learned = || {
        let memory = store.memory();
        let data = memory.calibration.as_ref().unwrap();
        let done = data.done(step, Tips::Claw).is_some_and(|done| !done.result.is_empty());
        done.then_some(data.white_balance)
    };
    let waits = async {
        loop {
            if let Some(balance) = learned() {
                return balance;
            }
            sleep(Duration::from_millis(50)).await;
        }
    };
    let balance = timeout(Duration::from_secs(60), waits).await.expect("the colors were never learned");
    println!("{light:?} gives {balance:?}");
    balance
}

/// The machine is content once white looks white to within 5%, and noise and reflections add a little to that.
const CLOSE: f32 = 0.1;

#[tokio::test]
async fn a_light_that_isnt_white_is_balanced() {
    assert_eq!(learn_under([1.0; 3]).await, [1.0; 2], "white already");
    for light in [[1.4, 1.0, 0.6], [0.8, 1.0, 1.3]] {
        let [red, blue] = learn_under(light).await;
        assert!((red * light[0] - 1.0).abs() < CLOSE, "{red}");
        assert!((blue * light[2] - 1.0).abs() < CLOSE, "{blue}");
    }
}
