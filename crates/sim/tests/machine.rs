//! The mock's panel and scenarios, with the simplest possible program on the Pi.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout};
use twist_api::{MockAction, MockFault, MockMatAction};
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
    /// The software's setting.
    tips: watch::Sender<Tips>,
}

fn mock() -> Mock {
    let world = SharedWorld::default();
    let pico = MockPico::start(world.clone());
    let machine = MockMachine::start(world.clone(), pico.clone());
    let log = Log::default();
    let (tips, setting) = watch::channel(Tips::Claw);
    tokio::spawn(program(pico.clone(), log.clone(), setting));
    Mock { world, pico, machine, log, tips }
}

const TURNS: [Turn; 4] = [
    Turn::new(Face::R, Amount::Cw),
    Turn::new(Face::U, Amount::Cw),
    Turn::new(Face::F, Amount::Cw),
    Turn::new(Face::D, Amount::Cw),
];

/// Answers a press of Start with a few turns, and calls the result solved after a tap.
async fn program(pico: Arc<MockPico>, log: Log, mut tips: watch::Receiver<Tips>) {
    let mut events = pico.events();
    let beat = pico.clone();
    tokio::spawn(async move {
        loop {
            let _ = beat.send(ToPico::Heartbeat).await;
            sleep(Duration::from_millis(100)).await;
        }
    });
    let greet = async |tips: Tips| {
        let _ = pico.send(ToPico::Hello { protocol: PROTOCOL_VERSION }).await;
        let config = Config { tips, microsteps: 8, reversed: [false; 6], hold_ms: 1000, stuck_ms: 5000 };
        let _ = pico.send(ToPico::Configure(config)).await;
    };
    greet(Tips::Claw).await;
    let mut goal = Activity::Idle;
    loop {
        let event = tokio::select! {
            Ok(event) = events.recv() => event,
            Ok(()) = tips.changed() => {
                let new = *tips.borrow_and_update();
                greet(new).await;
                continue;
            }
        };
        match &event {
            FromPico::HelloAck { .. } if pico.send(ToPico::Lights { ms: 0 }).await.is_err() => {
                let set = *tips.borrow();
                greet(set).await;
            }
            FromPico::StartButton(press @ (Press::Tap | Press::Hold)) => {
                goal = if *press == Press::Tap { Activity::Solved } else { Activity::Idle };
                let (overshoot_deg, return_deg) =
                    if *tips.borrow() == Tips::Corner { (8.0, 11.5) } else { (3.5, 3.5) };
                let speed = Speed { speed: 720.0, accel: 8000.0, settle_ms: 60, overshoot_deg, return_deg };
                let steps = TURNS.map(Step::single);
                let _ = pico.send(ToPico::Activity(Activity::Reading)).await;
                let _ = pico
                    .send(ToPico::LoadRun {
                        run: 1,
                        speed,
                        steps: steps.into_iter().collect(),
                        starts_ms: Default::default(),
                    })
                    .await;
                let _ = pico.send(ToPico::StartRun { run: 1, late_ms: 0 }).await;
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
        ("solve_again", 3, None, SafetyState::Ready, true),
        ("lid_opened", 0, Some(StopReason::LoopOpened), SafetyState::Ready, false),
        ("start_stops", 0, Some(StopReason::StartPressed), SafetyState::Ready, false),
        ("motor_fuse", 0, Some(StopReason::PowerLost), SafetyState::Ready, false),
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
    assert_eq!(MockMachine::scenarios().len(), 11);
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
    let put = |scrambled, up, front| MockAction::PutCube { scrambled, up, front };
    act(put(false, Some(Face::R), Some(Face::D)));
    let loaded = world.snapshot();
    assert_eq!((loaded.cube, loaded.up, loaded.front), (Some(Cube::solved()), Face::R, Face::D));
    act(put(true, None, None));
    assert!(world.lock().cube.is_some_and(|c| !c.is_solved()));
    act(MockAction::TakeCube);
    assert_eq!(world.lock().cube, None);

    act(MockAction::Lid { closed: true });
    let refused = machine.act(put(false, None, None)).unwrap_err();
    assert_eq!(refused.code, "lid_closed");
    act(MockAction::Lever { closed: true });
    act(MockAction::Heat { tripped: true });
    assert!(!world.lock().loop_closed());
    act(MockAction::Heat { tripped: false });
    assert!(world.lock().loop_closed());

    act(MockAction::Fault { fault: MockFault::DimLights, on: true });
    act(MockAction::Fault { fault: MockFault::DimLights, on: true });
    let state = machine.state().borrow().clone();
    assert_eq!(state.faults, [MockFault::DimLights]);
    assert!(state.lid_closed);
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

#[tokio::test(start_paused = true)]
async fn a_cube_goes_in_any_way_round() {
    let mock = mock();
    let put = |up, front| mock.machine.act(MockAction::PutCube { scrambled: true, up, front });
    let mut seen = HashSet::new();
    for _ in 0..1000 {
        put(None, None).unwrap();
        let world = mock.world.snapshot();
        assert!(world.up != world.front && world.up != world.front.opposite());
        seen.insert((world.up, world.front));
    }
    assert_eq!(seen.len(), 24);
    for _ in 0..50 {
        put(Some(Face::B), None).unwrap();
        assert_eq!(mock.world.snapshot().up, Face::B);
    }
    assert_eq!(mock.machine.state().borrow().up, Face::B);
    for front in [Face::U, Face::D] {
        assert_eq!(put(Some(Face::U), Some(front)).unwrap_err().code, "bad_orientation");
    }
}

#[tokio::test(start_paused = true)]
async fn tips_are_swapped_only_in_an_open_and_empty_machine() {
    let Mock { machine, world, .. } = mock();
    let act = |a| machine.act(a).unwrap();
    let fit = |tips| machine.act(MockAction::FitTips { tips });
    let fitted = || (world.snapshot().tips, world.snapshot().play);
    act(MockAction::PutCube { scrambled: false, up: None, front: None });
    assert_eq!(fit(Tips::Corner).unwrap_err().code, "cube_inside");
    act(MockAction::TakeCube);
    act(MockAction::Lever { closed: true });
    assert_eq!(fit(Tips::Corner).unwrap_err().code, "lever_closed");
    act(MockAction::Lid { closed: true });
    assert_eq!(fit(Tips::Corner).unwrap_err().code, "lid_closed");
    assert_eq!(fitted(), (Tips::Claw, 7.0));
    act(MockAction::Lid { closed: false });
    act(MockAction::Lever { closed: false });
    fit(Tips::Corner).unwrap();
    assert_eq!(fitted(), (Tips::Corner, 11.0));
    assert_eq!(machine.state().borrow().tips, Tips::Corner);
    fit(Tips::Claw).unwrap();
    assert_eq!(fitted(), (Tips::Claw, 7.0));
}

#[tokio::test(start_paused = true)]
async fn corner_tips_solve_an_ordinary_cube_once_the_software_knows() {
    let mock = mock();
    mock.machine.act(MockAction::Scenario { id: "corner_tips".into() }).unwrap();
    sleep(Duration::from_secs(5)).await;
    let waiting = mock.world.snapshot();
    assert_eq!(
        (waiting.tips, waiting.cube),
        (Tips::Corner, None),
        "it waits until the software has seen them"
    );
    mock.tips.send(Tips::Corner).unwrap();
    sleep(Duration::from_secs(1)).await;
    let before = mock.world.snapshot().cube.expect("a cube goes in");
    while mock.machine.state().borrow().scenario.is_some() {
        sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(mock.finished(), 1);
    assert_eq!(mock.pico.status().unwrap().ring, Ring::Green);
    let world = mock.world.snapshot();
    assert_eq!((world.cube, world.jams), (Some(before.turned(TURNS)), 0));

    // A demo leaves on the motors what somebody put there.
    mock.play("demo").await;
    sleep(Duration::from_secs(5)).await;
    assert_eq!((mock.finished(), mock.world.snapshot().jams), (2, 0));
    assert_eq!(mock.world.snapshot().tips, Tips::Corner);
}

#[tokio::test(start_paused = true)]
async fn turning_by_hand_reads_turns_as_people_write_them() {
    let Mock { machine, world, .. } = mock();
    let turn = |text: &str| machine.act(MockAction::TurnByHand { text: text.into() });
    assert_eq!(turn("R").unwrap_err().code, "no_cube");
    machine.act(MockAction::PutCube { scrambled: false, up: None, front: None }).unwrap();
    turn("R U F D").unwrap();
    assert_eq!(world.snapshot().cube, Some(Cube::solved().turned(TURNS)));
    assert_eq!(turn("R Q").unwrap_err().code, "bad_turns");
}

#[tokio::test(start_paused = true)]
async fn the_mat_leaves_the_machine_alone() {
    let mock = mock();
    let mat = |action| mock.machine.act(MockAction::Mat { action }).unwrap();
    let mut state = mock.machine.state();
    mock.machine.act(MockAction::Demo).unwrap();
    mat(MockMatAction::Plug { plugged: true });
    mat(MockMatAction::Touch { hands: [true; 2] });
    assert!(state.borrow_and_update().scenario.is_some());
    // The page hears of the green light by itself, and nothing while the display counts.
    timeout(Duration::from_secs(1), state.wait_for(|s| s.mat.ready)).await.unwrap().unwrap();
    mat(MockMatAction::Touch { hands: [false; 2] });
    sleep(Duration::from_secs(2)).await;
    assert!(mock.machine.state().borrow().mat.running);
}
