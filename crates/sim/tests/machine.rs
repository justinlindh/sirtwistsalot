//! The mock's panel and scenarios, with the simplest possible program on the Pi.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::{Instant, sleep};
use twist_api::{MockAction, MockFault};
use twist_cube::{Amount, Cube, Step, Turn};
use twist_machine::hardware::MotionLink;
use twist_protocol::{Config, FromPico, PROTOCOL_VERSION, ResetReason, Speed, ToPico};
use twist_sim::machine::MockMachine;
use twist_sim::pico::MockPico;
use twist_sim::world::SharedWorld;
use twist_types::{Activity, Face, Press, Ring, SafetyState, StopReason, Tips};

type Log = Arc<Mutex<Vec<FromPico>>>;

struct Mock {
    world: SharedWorld,
    pico: Arc<MockPico>,
    machine: Arc<MockMachine>,
    log: Log,
}

fn mock() -> Mock {
    let world = SharedWorld::default();
    let pico = MockPico::start(world.clone());
    let machine = MockMachine::start(world.clone(), pico.clone());
    let log = Log::default();
    tokio::spawn(program(pico.clone(), log.clone()));
    Mock { world, pico, machine, log }
}

/// Answers a press of Start with a few turns, and calls the result solved after a tap.
async fn program(pico: Arc<MockPico>, log: Log) {
    let mut events = pico.events();
    let beat = pico.clone();
    tokio::spawn(async move {
        loop {
            let _ = beat.send(ToPico::Heartbeat).await;
            sleep(Duration::from_millis(100)).await;
        }
    });
    let greet = || async {
        let _ = pico.send(ToPico::Hello { protocol: PROTOCOL_VERSION }).await;
        let config = Config {
            tips: Tips::Claw,
            microsteps: 8,
            reversed: [false; 6],
            arm_ms: 300_000,
            hold_ms: 1000,
            stuck_ms: 5000,
        };
        let _ = pico.send(ToPico::Configure(config)).await;
    };
    greet().await;
    let mut goal = Activity::Idle;
    while let Ok(event) = events.recv().await {
        match &event {
            FromPico::HelloAck { .. } if pico.send(ToPico::Lights { ms: 0 }).await.is_err() => greet().await,
            FromPico::StartButton(press @ (Press::Tap | Press::Hold)) => {
                goal = if *press == Press::Tap { Activity::Solved } else { Activity::Idle };
                let speed = Speed { speed: 720.0, accel: 8000.0, settle_ms: 60, backoff_deg: 0.0 };
                let steps =
                    [Face::R, Face::U, Face::F, Face::D].map(|f| Step::single(Turn::new(f, Amount::Cw)));
                let _ = pico.send(ToPico::Activity(Activity::Reading)).await;
                let _ =
                    pico.send(ToPico::LoadRun { run: 1, speed, steps: steps.into_iter().collect() }).await;
                let _ = pico.send(ToPico::StartRun { run: 1 }).await;
            }
            FromPico::RunFinished { .. } => drop(pico.send(ToPico::Activity(goal)).await),
            _ => {}
        }
        if !matches!(event, FromPico::Status(_)) {
            log.lock().unwrap().push(event);
        }
    }
}

impl Mock {
    async fn play(&self, id: &str) {
        self.machine.act(MockAction::Scenario { id: id.to_owned() }).unwrap();
        assert_eq!(self.machine.state().borrow().scenario.as_deref(), Some(id));
        let start = Instant::now();
        while self.machine.state().borrow().scenario.is_some() {
            assert!(start.elapsed() < Duration::from_secs(100), "{id} never ended");
            sleep(Duration::from_millis(10)).await;
        }
        sleep(Duration::from_millis(1500)).await;
    }

    fn finished(&self) -> usize {
        self.log.lock().unwrap().iter().filter(|e| matches!(e, FromPico::RunFinished { .. })).count()
    }

    fn stop_reason(&self) -> Option<StopReason> {
        self.log.lock().unwrap().iter().rev().find_map(|e| match e {
            FromPico::RunStopped { reason, .. } => Some(*reason),
            _ => None,
        })
    }

    fn safety(&self) -> SafetyState {
        self.pico.status().unwrap().safety
    }

    fn square_known(&self) -> bool {
        self.pico.status().unwrap().square_known
    }
}

#[tokio::test(start_paused = true)]
async fn demo_starts_a_solve_within_seconds() {
    let mock = mock();
    let start = Instant::now();
    mock.machine.act(MockAction::Demo).unwrap();
    while mock.finished() == 0 {
        assert!(start.elapsed() < Duration::from_secs(10));
        sleep(Duration::from_millis(10)).await;
    }
    sleep(Duration::from_millis(50)).await;
    assert_eq!(mock.pico.status().unwrap().ring, Ring::Green);
    assert!(mock.machine.state().borrow().cube.is_some());
}

#[tokio::test(start_paused = true)]
async fn demo_works_after_everything_went_wrong() {
    let mock = mock();
    for id in ["power_cut", "switch_stuck", "link_frozen", "first_power_up", "lid_opened"] {
        mock.play(id).await;
        let before = mock.finished();
        mock.play("demo").await;
        sleep(Duration::from_secs(5)).await;
        assert_eq!(mock.finished(), before + 1, "after {id}");
    }
}

#[tokio::test(start_paused = true)]
async fn every_scenario_ends_as_it_says() {
    let stopped = |reason, needs_lid| SafetyState::Stopped { reason, needs_lid };
    for (id, finished, reason, safety, known) in [
        ("first_power_up", 0, None, SafetyState::Open, false),
        ("solve_again", 3, None, SafetyState::Armed, true),
        ("lid_opened", 0, Some(StopReason::LoopOpened), SafetyState::Ready, false),
        ("red_button", 0, Some(StopReason::PowerLost), SafetyState::Ready, false),
        ("switch_stuck", 0, None, SafetyState::Open, true),
        ("driver_fault", 0, Some(StopReason::DriverFault), SafetyState::Ready, false),
        ("link_frozen", 0, None, stopped(StopReason::LinkLost, false), true),
        ("power_cut", 0, None, SafetyState::Ready, false),
    ] {
        let mock = mock();
        mock.play(id).await;
        assert_eq!(mock.finished(), finished, "{id}");
        assert_eq!(mock.stop_reason(), reason, "{id}");
        assert_eq!((mock.safety(), mock.square_known()), (safety, known), "{id}");
    }
    assert_eq!(MockMachine::scenarios().len(), 9);
}

#[tokio::test(start_paused = true)]
async fn scenarios_work_at_any_speed() {
    for factor in [0.25, 10.0] {
        let mock = mock();
        mock.machine.act(MockAction::Speed { factor }).unwrap();
        mock.play("solve_again").await;
        assert_eq!(mock.finished(), 3, "{factor}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_hand_on_the_panel_ends_a_scenario() {
    let mock = mock();
    mock.machine.act(MockAction::Demo).unwrap();
    sleep(Duration::from_millis(500)).await;
    mock.machine.act(MockAction::Lever { closed: true }).unwrap();
    assert_eq!(mock.machine.state().borrow().scenario, None);
    sleep(Duration::from_secs(10)).await;
    assert_eq!(mock.finished(), 0);
}

#[tokio::test(start_paused = true)]
async fn every_control_changes_the_world() {
    let Mock { machine, world, pico, log, .. } = mock();
    let act = |a| machine.act(a).unwrap();
    act(MockAction::PutCube { scrambled: false, wrong_way: true });
    let loaded = world.snapshot();
    assert_eq!((loaded.cube, loaded.loaded_wrong), (Some(Cube::solved()), true));
    act(MockAction::PutCube { scrambled: true, wrong_way: false });
    assert!(world.lock().cube.is_some_and(|c| !c.is_solved()));
    assert!(!world.lock().loaded_wrong);
    act(MockAction::TakeCube);
    assert_eq!(world.lock().cube, None);

    act(MockAction::Lid { closed: true });
    let refused = machine.act(MockAction::PutCube { scrambled: false, wrong_way: false }).unwrap_err();
    assert_eq!(refused.code, "lid_closed");
    act(MockAction::Lever { closed: true });
    act(MockAction::Heat { tripped: true });
    assert!(!world.lock().loop_closed());
    act(MockAction::Heat { tripped: false });
    assert!(world.lock().loop_closed());

    act(MockAction::Fault { fault: MockFault::DimLights, on: true });
    act(MockAction::Fault { fault: MockFault::DimLights, on: true });
    act(MockAction::StopButton { pressed: true });
    let state = machine.state().borrow().clone();
    assert_eq!(state.faults, [MockFault::DimLights]);
    assert!(state.stop_pressed && state.lid_closed);
    act(MockAction::Fault { fault: MockFault::DimLights, on: false });
    assert!(world.lock().faults.is_empty());

    act(MockAction::Start { pressed: true });
    assert!(world.lock().start_pressed);
    act(MockAction::Start { pressed: false });

    act(MockAction::Power { on: false });
    sleep(Duration::from_secs(1)).await;
    assert_eq!(pico.status(), None);
    assert!(!*pico.is_up().borrow());
    act(MockAction::Power { on: true });
    sleep(Duration::from_secs(1)).await;
    assert!(*pico.is_up().borrow());
    let log = log.lock().unwrap();
    let restarted = |e: &FromPico| matches!(e, FromPico::HelloAck { reset: ResetReason::PowerUp, .. });
    assert!(log.iter().any(restarted), "the Pico tells of its restart");

    assert_eq!(machine.act(MockAction::Speed { factor: f32::NAN }).unwrap_err().code, "bad_speed");
    assert_eq!(machine.act(MockAction::Scenario { id: "x".into() }).unwrap_err().code, "no_such_scenario");
}

#[tokio::test(start_paused = true)]
async fn the_page_hears_of_turns_as_they_happen() {
    let mock = mock();
    let mut state = mock.machine.state();
    mock.machine.act(MockAction::Demo).unwrap();
    let mut cubes = Vec::new();
    while mock.finished() == 0 {
        state.changed().await.unwrap();
        let cube = state.borrow_and_update().cube.clone();
        if cubes.last() != Some(&cube) {
            cubes.push(cube);
        }
    }
    // Empty or loaded, then one more after each of the four turns.
    assert!(cubes.len() >= 5, "{}", cubes.len());
}
