//! What happens by itself after a power-up, on the whole mock machine: the real controller, and pictures alone.

use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use tokio::sync::broadcast::Receiver;
use tokio::time::{Instant, sleep};
use twist_api::{
    Action, CameraId, Event, MachineStatus, MockAction, MockFault, Outcome, Problem, Ring, RunSummary,
    SafetyState, Stage,
};
use twist_cube::{Amount, Cube, Face, Turn};
use twist_machine::brains::{Planner, RealPlanner, RealReader};
use twist_machine::calibration::Slack;
use twist_machine::fakes::MemoryStore;
use twist_machine::orientation::Orientation;
use twist_machine::{Machine, Parts};
use twist_sim::cameras::{self, MockCameras};
use twist_sim::machine::MockMachine;
use twist_sim::pico::MockPico;
use twist_sim::world::{SharedWorld, World};
use twist_types::Tips;

static PLANNER: LazyLock<Arc<dyn Planner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

struct Bench {
    world: SharedWorld,
    pico: Arc<MockPico>,
    machine: Machine,
    store: MemoryStore,
}

async fn ms(time: u64) {
    sleep(Duration::from_millis(time)).await;
}

fn close(world: &mut World, closed: bool) {
    (world.lid_closed, world.lever_closed) = (closed, closed);
}

impl Bench {
    /// The power comes on with everything closed, and then the program starts.
    async fn switched_on(tips: Tips, prepare: impl FnOnce(&mut World)) -> Self {
        let world = SharedWorld::default();
        {
            let mut w = world.lock();
            w.fit(tips);
            w.cube = Some(Cube::solved());
            close(&mut w, true);
            prepare(&mut w);
        }
        let store = match tips {
            Tips::Claw => MemoryStore::calibrated(),
            Tips::Corner => MemoryStore::with_corner_tips(),
        };
        {
            let mut memory = store.memory();
            let data = memory.calibration.as_mut().unwrap();
            data.vision = cameras::calibration(tips);
            data.set_mut(tips).slack = None;
        }
        let pico = MockPico::start(world.clone());
        let machine = Bench::program(&world, &pico, &store);
        Bench { world, pico, machine, store }
    }

    fn program(world: &SharedWorld, pico: &Arc<MockPico>, store: &MemoryStore) -> Machine {
        Machine::start(Parts {
            link: pico.clone(),
            cameras: Arc::new(MockCameras::with_seed(world.clone(), 3)),
            planner: PLANNER.clone(),
            reader: Arc::new(RealReader),
            store: Arc::new(store.clone()),
            clock: Arc::new(|| 0),
        })
        .unwrap()
    }

    fn status(&self) -> MachineStatus {
        self.machine.snapshot().machine
    }

    fn motors_on(&self) -> bool {
        self.pico.status().is_some_and(|s| s.motors_on)
    }

    /// Until the motors go on.
    async fn begun(&self) {
        let since = Instant::now();
        while !self.motors_on() {
            assert!(since.elapsed() < Duration::from_secs(5), "the self-test never began");
            ms(1).await;
        }
    }

    /// Until the self-test is over. Says how long the motors took.
    async fn over(&self) -> Duration {
        self.begun().await;
        let since = Instant::now();
        while self.motors_on() || self.pico.status().is_some_and(|s| s.may_nudge) {
            assert!(since.elapsed() < Duration::from_secs(10), "the self-test never ended");
            ms(1).await;
        }
        let took = since.elapsed();
        ms(200).await;
        took
    }

    /// What the user sees: why nothing can run, and what else there is to know.
    fn told(&self) -> (Option<String>, Option<String>) {
        let now = self.status();
        (now.blocked.map(|p| p.message), now.notice.map(|p| p.message))
    }

    fn tip(&self, face: Face) -> f32 {
        let w = self.world.lock();
        w.turning[face.motor()] + w.tip_error[face.motor()]
    }

    /// Nothing is off square, and the software knows it.
    fn assert_square(&self, before: &World) {
        let now = self.world.snapshot();
        assert_eq!(now.cube, before.cube);
        for face in Face::MOTORS {
            let i = face.motor();
            let tip = now.turning[i] + now.tip_error[i];
            // As far as the ring or the slack lets a tip go.
            assert!(tip.abs() <= now.hub_play / 2.0 + 0.01, "the {face:?} tip stands at {tip}");
            let still = now.turning[i].abs() <= before.turning[i].abs() + 0.01;
            assert!(still || now.cube.is_none(), "the {face:?} face has moved");
        }
        assert_eq!(now.jams, 0);
        assert!(self.pico.status().unwrap().square_known);
    }
}

/// Nobody has opened anything since the cables were swapped.
#[tokio::test(start_paused = true)]
async fn swapped_camera_cables_look_like_dead_motors_and_are_put_right() {
    let b = Bench::switched_on(Tips::Claw, |w| w.cables_swapped = true).await;
    b.over().await;
    ms(500).await;
    assert_eq!(b.told().1, None, "nobody is told");
    assert!(b.store.memory().calibration.as_ref().unwrap().cables_right);
    b.assert_square(&b.world.snapshot());
}

const NOT_SEEN: &str = "The machine hasn't seen how the cube was put in.";
const NO_CUBE: &str = "The machine sees no cube inside.";

#[tokio::test(start_paused = true)]
async fn it_passes_with_both_tips_with_and_without_a_cube() {
    for tips in [Tips::Claw, Tips::Corner] {
        for cube in [true, false] {
            for ring in [true, false] {
                let b = Bench::switched_on(tips, |w| {
                    w.ring_carries = ring;
                    if !cube {
                        w.cube = None;
                    }
                })
                .await;
                let before = b.world.snapshot();
                let took = b.over().await;
                println!("{tips:?} tips, cube {cube}, ring {ring}: {took:?}");
                assert!(took < Duration::from_millis(3000));
                b.assert_square(&before);
                assert!(!b.world.lock().lights_on);
                let why = if cube { NOT_SEEN } else { NO_CUBE };
                assert_eq!(b.told(), (Some(why.into()), None));
                assert_eq!((b.status().safety, b.status().ring), (SafetyState::Ready, Ring::Blue));
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_stalled_motor_is_named() {
    for face in Face::MOTORS {
        let b = Bench::switched_on(Tips::Claw, |w| w.faults.push(MockFault::StallMotor { face })).await;
        b.over().await;
        let notice = b.status().notice.unwrap();
        println!("{} {}", notice.message, notice.fix.unwrap());
        assert!(notice.message.contains(twist_machine::problem::side(face)), "{}", notice.message);
        assert_eq!(notice.code, "motor_still");
    }
    // One corner tip alone.
    let stall = |w: &mut World| w.faults.push(MockFault::StallMotor { face: Face::F });
    let b = Bench::switched_on(Tips::Corner, stall).await;
    b.over().await;
    let told = (Some(NOT_SEEN.into()), Some("The front motor doesn't turn its tip.".into()));
    assert_eq!(b.told(), told);
}

#[tokio::test(start_paused = true)]
async fn a_tip_that_is_loose_on_its_motor_is_named() {
    // It has so much room on its shaft that the motor turns without it.
    let b = Bench::switched_on(Tips::Claw, |w| (w.hub_play, w.ring_carries) = (20.0, false)).await;
    b.over().await;
    assert_eq!(b.told().1.as_deref(), Some("None of the motors turns its tip."));
}

#[tokio::test(start_paused = true)]
async fn a_tip_that_has_crept_is_left_to_the_next_run() {
    let b = Bench::switched_on(Tips::Claw, |w| w.mount[Face::B.motor()] = 2.5).await;
    b.over().await;
    assert_eq!(b.told(), (Some(NOT_SEEN.into()), None));
}

#[tokio::test(start_paused = true)]
async fn a_motor_that_turns_backwards_is_named() {
    let b = Bench::switched_on(Tips::Claw, |w| w.wired_backwards[Face::L.motor()] = true).await;
    b.over().await;
    assert_eq!(b.told().1.as_deref(), Some("The left motor turns the wrong way."));
}

#[tokio::test(start_paused = true)]
async fn dead_lights_are_named() {
    for closed in [true, false] {
        let b = Bench::switched_on(Tips::Claw, |w| {
            close(w, closed);
            w.faults.push(MockFault::DeadLights);
        })
        .await;
        ms(4000).await;
        let light = Some("The lights inside don't come on.".into());
        let told = if closed { (light, None) } else { (b.told().0, light) };
        assert_eq!(b.told(), told);
        assert!(!b.motors_on());
        b.world.lock().faults.clear();
        close(&mut b.world.lock(), false);
        ms(1000).await;
        assert_eq!(b.told().1, None, "it's seen to be repaired");
    }
}

#[tokio::test(start_paused = true)]
async fn dim_lights_raise_no_alarm() {
    let b = Bench::switched_on(Tips::Claw, |w| w.faults.push(MockFault::DimLights)).await;
    ms(5000).await;
    assert_eq!(b.told(), (Some(NOT_SEEN.into()), None));
}

#[tokio::test(start_paused = true)]
async fn a_camera_that_shows_nothing_is_named() {
    for (camera, name) in [(CameraId::Top, "top"), (CameraId::Lower, "lower")] {
        let b = Bench::switched_on(Tips::Claw, |w| w.faults.push(MockFault::CameraCovered { camera })).await;
        ms(5000).await;
        assert_eq!(b.told(), (Some(format!("The {name} camera's picture is blank.")), None));
        b.world.lock().faults.clear();
        close(&mut b.world.lock(), false);
        ms(1000).await;
        assert_eq!(b.told().1, None);
    }
}

#[tokio::test(start_paused = true)]
async fn an_open_lid_means_no_movement_and_no_word() {
    let b = Bench::switched_on(Tips::Claw, |w| close(w, false)).await;
    ms(1500).await;
    assert!(b.world.lock().lights_on);
    close(&mut b.world.lock(), true);
    for _ in 0..3000 {
        ms(1).await;
        assert!(!b.motors_on());
    }
    assert_eq!(b.told().1, None);
}

#[tokio::test(start_paused = true)]
async fn start_in_the_middle_is_a_press_and_not_a_stop() {
    for wait in [5, 200, 700, 1300] {
        let b = Bench::switched_on(Tips::Claw, |_| {}).await;
        let before = b.world.snapshot();
        b.begun().await;
        ms(wait).await;
        b.world.lock().start_pressed = true;
        ms(100).await;
        assert_ne!(b.status().ring, Ring::Red);
        b.world.lock().start_pressed = false;
        ms(200).await;
        assert!(!b.motors_on(), "the motor isn't back yet");
        ms(300).await;
        // How the cube lies can't be seen with the lever closed, as after every power-up.
        assert_eq!(b.told(), (Some(NOT_SEEN.into()), None));
        assert!(!matches!(b.status().safety, SafetyState::Stopped { .. }));
        b.assert_square(&before);
    }
}

#[tokio::test(start_paused = true)]
async fn the_lid_in_the_middle_leaves_nothing_to_put_right() {
    for (wait, tips) in [(120, Tips::Claw), (450, Tips::Claw), (120, Tips::Corner)] {
        let b = Bench::switched_on(tips, |_| {}).await;
        b.begun().await;
        ms(wait).await;
        close(&mut b.world.lock(), false);
        ms(10).await;
        assert!(!b.motors_on());
        let off = Face::MOTORS.into_iter().any(|f| b.tip(f).abs() > 1.6);
        println!("{tips:?}, after {wait} ms: a tip is off square: {off}");
        ms(2500).await;
        assert_ne!(b.status().ring, Ring::Red);
        close(&mut b.world.lock(), true);
        ms(1500).await;
        assert_eq!(b.told(), (None, None));
        let mut events = b.machine.subscribe().1;
        b.machine.act(Action::Scramble { cube: None }).await.unwrap();
        let run = loop {
            if let twist_api::Event::RunEnded(run) = events.recv().await.unwrap() {
                break run;
            }
        };
        assert_eq!(run.outcome, Outcome::Done);
        b.machine.flush().await;
        let memory = b.store.memory();
        let log = &memory.runs[0].log;
        assert!(log.iter().all(|l| l.level == "info"), "{log:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn it_happens_once_per_power_up() {
    let mut b = Bench::switched_on(Tips::Claw, |_| {}).await;
    b.over().await;
    // The program starts again, with the power still on.
    b.machine = Bench::program(&b.world, &b.pico, &b.store);
    for _ in 0..4000 {
        ms(1).await;
        assert!(!b.motors_on());
    }
    for n in 0..12 {
        b.world.lock().switch(false);
        // The capacitors take their time to drain. Before that nobody knows what the drivers remember.
        ms(20_000 + 7 * n).await;
        b.world.lock().switch(true);
        let took = b.over().await;
        assert!(took > Duration::from_millis(1200), "it was cut off after {took:?}");
        assert_eq!(b.told().1, None);
    }
}

/// The self-test had no chance, so the first run finds out.
#[tokio::test(start_paused = true)]
async fn a_motor_that_stalls_behind_an_open_lid_is_named_by_the_first_run() {
    let b = Bench::switched_on(Tips::Claw, |w| {
        close(w, false);
        w.faults.push(MockFault::StallMotor { face: Face::R });
    })
    .await;
    ms(2500).await;
    close(&mut b.world.lock(), true);
    ms(1000).await;
    let mut events = b.machine.subscribe().1;
    b.machine.act(Action::Turns { text: "U R F2 R2 D' R U2 L".into() }).await.unwrap();
    let run = loop {
        if let twist_api::Event::RunEnded(run) = events.recv().await.unwrap() {
            break run;
        }
    };
    assert_eq!(run.outcome, Outcome::Failed);
    assert_eq!(run.problem.unwrap().message, "The right motor doesn't turn its tip.");
    // Turning slower wouldn't help.
    let data = b.machine.backup().await.unwrap().calibration;
    assert!(data.set(Tips::Claw).easing.is_none());
}

/// The button of the mock panel.
#[tokio::test(start_paused = true)]
async fn switching_off_and_on_leads_to_it() {
    let b = Bench::switched_on(Tips::Claw, |_| {}).await;
    b.over().await;
    let hands = MockMachine::start(b.world.clone(), b.pico.clone());
    hands.act(MockAction::Power { on: false }).unwrap();
    ms(1000).await;
    hands.act(MockAction::Drain).unwrap();
    hands.act(MockAction::Power { on: true }).unwrap();
    assert!(b.over().await > Duration::from_millis(1200));
}

#[tokio::test(start_paused = true)]
async fn an_interrupted_run_is_not_followed_by_a_self_test() {
    let b = Bench::switched_on(Tips::Claw, |w| close(w, false)).await;
    ms(2500).await;
    close(&mut b.world.lock(), true);
    ms(1000).await;
    b.machine.act(Action::Turns { text: "R U F L D B".into() }).await.unwrap();
    while !b.world.lock().turning.iter().any(|t| t.abs() > 20.0) {
        ms(1).await;
    }
    b.world.lock().switch(false);
    ms(20_000).await;
    b.world.lock().switch(true);
    for _ in 0..3000 {
        ms(1).await;
        assert!(!b.motors_on());
    }
    assert!(!b.pico.status().unwrap().square_known);
}

// The cube that is still inside when the power comes on.

impl Bench {
    /// Loads this cube some other way than usual and lets a run scramble it.
    async fn used(tips: Tips, cube: Cube) -> Self {
        let b = Bench::switched_on(tips, |w| {
            close(w, false);
            w.cube = Some(cube);
            (w.up, w.front) = (Face::L, Face::D);
        })
        .await;
        ms(2500).await;
        close(&mut b.world.lock(), true);
        ms(1000).await;
        assert_eq!(b.told(), (None, None));
        assert_eq!(b.run(Action::Scramble { cube: None }).await, Outcome::Done);
        b
    }

    async fn run(&self, action: Action) -> Outcome {
        let mut events = self.machine.subscribe().1;
        self.machine.act(action).await.unwrap();
        Bench::ended(&mut events).await
    }

    async fn ended(events: &mut Receiver<Event>) -> Outcome {
        loop {
            if let Event::RunEnded(run) = events.recv().await.unwrap() {
                return run.outcome;
            }
        }
    }

    /// The button of the mock panel, with something done to the machine in between.
    async fn off_and_on(&self, meanwhile: impl FnOnce(&mut World)) {
        let hands = MockMachine::start(self.world.clone(), self.pico.clone());
        hands.act(MockAction::Power { on: false }).unwrap();
        ms(1000).await;
        meanwhile(&mut self.world.lock());
        hands.act(MockAction::Drain).unwrap();
        hands.act(MockAction::Power { on: true }).unwrap();
        while !self.status().link_up || self.pico.status().is_none() {
            ms(1).await;
        }
    }

    fn is_solved(&self) -> bool {
        self.world.lock().cube.unwrap().is_solved()
    }
}

#[tokio::test(start_paused = true)]
async fn switched_off_and_on_with_a_cube_inside_it_solves() {
    for tips in [Tips::Claw, Tips::Corner] {
        // At once, in the middle of the self-test, and when everything is done.
        for wait in [60, 1500, 5000] {
            let b = Bench::used(tips, Cube::solved()).await;
            assert!(!b.is_solved());
            b.off_and_on(|_| {}).await;
            ms(wait).await;
            if wait == 5000 {
                assert_eq!(b.told(), (None, None));
            }
            assert_eq!(b.run(Action::Solve).await, Outcome::Done, "{tips:?} after {wait} ms");
            assert!(b.is_solved());
            b.machine.flush().await;
            // Neither the self-test nor the power has left anything to put right.
            let memory = b.store.memory();
            let log = &memory.runs.last().unwrap().log;
            assert!(log.iter().all(|l| l.level == "info"), "{log:?}");
        }
    }
}

/// Nothing has run yet.
#[tokio::test(start_paused = true)]
async fn a_cube_that_was_only_put_in_is_solved_after_switching_off_and_on() {
    for tips in [Tips::Claw, Tips::Corner] {
        let b = Bench::switched_on(tips, |w| close(w, false)).await;
        ms(500).await;
        let turns = [Face::R, Face::U, Face::F, Face::L].map(|f| Turn::new(f, Amount::Cw));
        b.world.lock().cube = Some(Cube::solved().turned(turns));
        ms(2500).await;
        close(&mut b.world.lock(), true);
        ms(1000).await;
        assert!(!b.world.lock().lights_on);
        b.off_and_on(|_| {}).await;
        ms(100).await;
        assert_eq!(b.run(Action::Solve).await, Outcome::Done, "{tips:?}");
        assert!(b.is_solved());
    }
}

#[tokio::test(start_paused = true)]
async fn start_solves_too_while_the_machine_still_looks() {
    let b = Bench::used(Tips::Claw, Cube::solved()).await;
    b.off_and_on(|_| {}).await;
    let mut events = b.machine.subscribe().1;
    // The Pico only counts a press that begins with everything in place.
    ms(120).await;
    b.world.lock().start_pressed = true;
    ms(80).await;
    b.world.lock().start_pressed = false;
    assert_eq!(Bench::ended(&mut events).await, Outcome::Done);
    assert!(b.is_solved());
}

#[tokio::test(start_paused = true)]
async fn a_program_that_restarts_alone_goes_on_with_the_cube() {
    for tips in [Tips::Claw, Tips::Corner] {
        let mut b = Bench::used(tips, Cube::solved()).await;
        b.machine.flush().await;
        b.machine = Bench::program(&b.world, &b.pico, &b.store);
        ms(1000).await;
        assert_eq!(b.told(), (None, None));
        assert_eq!(b.run(Action::Solve).await, Outcome::Done);
        assert!(b.is_solved());
    }
}

/// What somebody does while the power is off, and in words.
type Swap = (&'static str, fn(&mut World));

#[tokio::test(start_paused = true)]
async fn a_cube_swapped_while_the_power_was_off_has_to_be_shown() {
    let swaps: [Swap; 3] = [
        ("a solved one", |w| w.cube = Some(Cube::solved())),
        ("the same one, lying another way", |w| {
            let way = |w: &World| Orientation::new(w.up, w.front).unwrap();
            let usual = way(w).unload(&w.cube.unwrap());
            (w.up, w.front) = (Face::U, Face::R);
            w.cube = Some(way(w).load(&usual));
        }),
        ("the same one, with one face turned", |w| {
            w.cube = Some(w.cube.unwrap().turned([Turn::new(Face::F, Amount::Cw)]));
        }),
    ];
    for tips in [Tips::Claw, Tips::Corner] {
        for (what, swap) in swaps {
            let b = Bench::used(tips, Cube::solved()).await;
            b.off_and_on(swap).await;
            ms(100).await;
            // While it still looks, the refusal comes later.
            if let Err(p) = b.machine.act(Action::Solve).await {
                assert_eq!(p.code, "loading_not_seen");
            }
            let before = b.world.lock().cube;
            ms(5000).await;
            assert_eq!(b.told(), (Some(NOT_SEEN.into()), None), "{tips:?}, {what}");
            assert_eq!(b.world.lock().cube, before);
        }
        let b = Bench::used(tips, Cube::solved()).await;
        b.off_and_on(|w| w.cube = None).await;
        ms(5000).await;
        assert_eq!(b.told(), (Some(NO_CUBE.into()), None));
    }
}

// Other tips that were put on while the power was off. Nobody saw the lid open.

impl Bench {
    /// Swaps the tips with the power off, and puts the same cube back as it lay.
    async fn other_tips(&self, tips: Tips) {
        self.machine.flush().await;
        let cube = self.world.lock().cube;
        self.world.lock().switch(false);
        ms(1000).await;
        {
            let mut w = self.world.lock();
            w.cube = None;
            close(&mut w, false);
            w.fit(tips);
        }
        ms(100).await;
        {
            let mut w = self.world.lock();
            // Its faces are square, and the tips stand as they do on their motors.
            (w.tip_error, w.turning) = (w.turning, [0.0; 6]);
            w.cube = cube;
            close(&mut w, true);
        }
        MockMachine::start(self.world.clone(), self.pico.clone()).act(MockAction::Drain).unwrap();
        self.world.lock().switch(true);
        while !self.status().link_up || self.pico.status().is_none() {
            ms(1).await;
        }
    }

    /// Solves, and says how long it took until a face turned.
    async fn solve(&self) -> Duration {
        let since = Instant::now();
        let mut events = self.machine.subscribe().1;
        self.machine.act(Action::Solve).await.unwrap();
        let end = Bench::ended(&mut events);
        tokio::pin!(end);
        let mut first = None;
        loop {
            tokio::select! {
                outcome = &mut end => {
                    assert_eq!(outcome, Outcome::Done);
                    return first.expect("something has turned");
                }
                () = ms(5) => {
                    if self.world.lock().turning.iter().any(|t| t.abs() > 20.0) {
                        first.get_or_insert(since.elapsed());
                    }
                }
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn tips_swapped_while_the_power_was_off_are_seen_before_anything_else() {
    for (old, new) in [(Tips::Claw, Tips::Corner), (Tips::Corner, Tips::Claw)] {
        // At once, while the self-test would try the motors, and later. The program starts along with the power, or
        // has gone on without it.
        for (restarted, wait) in [(true, 60), (true, 1500), (true, 5000), (false, 1500)] {
            let mut b = Bench::used(old, Cube::solved()).await;
            b.other_tips(new).await;
            if restarted {
                b.machine = Bench::program(&b.world, &b.pico, &b.store);
            }
            ms(wait).await;
            let what = format!("{new:?} after {wait} ms, restarted {restarted}");
            if wait > 60 {
                // The remembered cube was recognized with the new tips, and no motor is blamed.
                assert_eq!((b.status().tips, b.told()), (new, (None, None)), "{what}");
            }
            let first = b.solve().await;
            println!("{what}: {first:?} until the first turn");
            assert!(first < Duration::from_secs(5), "{what}: {first:?}");
            assert!(b.is_solved());
            b.machine.flush().await;
            let memory = b.store.memory();
            let log = &memory.runs.last().unwrap().log;
            assert!(log.iter().all(|l| !l.text.contains("all six motors") && l.level == "info"), "{log:?}");
            assert_eq!(b.world.lock().jams, 0);
        }
    }
}

// Power that goes at a bad moment, or a Pico that knows nothing.

impl Bench {
    /// Has a cube inside and does these turns until the motors have gone on.
    async fn turning(tips: Tips, ring: bool, text: &str) -> (Self, Receiver<Event>) {
        // Typed turns are done one by one, so the pairs are planned.
        Bench::turning_so(tips, ring, text, PAIRS.contains(&text)).await
    }

    /// If they are `planned`, opposite sides may turn at once, and it's the way to there that counts.
    async fn turning_so(tips: Tips, ring: bool, text: &str, planned: bool) -> (Self, Receiver<Event>) {
        let b = Bench::switched_on(tips, |w| {
            close(w, false);
            w.cube = Some(Cube::solved());
            w.ring_carries = ring;
        })
        .await;
        if !ring {
            // As the Square step finds it.
            let mut data = b.machine.backup().await.unwrap();
            let set = data.calibration.set_mut(tips);
            set.slack = Some(Slack { overshoot_deg: 8.0, return_deg: 10.0 });
            set.carried = Some(false);
            b.machine.restore(data).await.unwrap();
        }
        ms(2500).await;
        close(&mut b.world.lock(), true);
        ms(1000).await;
        let events = b.machine.subscribe().1;
        if planned {
            let mut data = b.machine.backup().await.unwrap();
            data.settings.values.insert("motion.pair_opposite".into(), true.into());
            b.machine.restore(data).await.unwrap();
        }
        let text = text.to_string();
        let action = if planned { Action::SetScramble { text } } else { Action::Turns { text } };
        b.machine.act(action).await.unwrap();
        b.begun().await;
        (b, events)
    }

    /// The power goes now, and comes back later. Somebody shows the cube, and has it solved. Says how far from
    /// square the motors took the tips when they went on.
    async fn cut_and_solve(&mut self, what: &str) -> f32 {
        self.world.lock().switch(false);
        ms(20_000).await;
        close(&mut self.world.lock(), false);
        self.world.lock().switch(true);
        self.machine = Bench::program(&self.world, &self.pico, &self.store);
        ms(3500).await;
        close(&mut self.world.lock(), true);
        ms(1500).await;
        let mut events = self.machine.subscribe().1;
        self.machine.act(Action::Solve).await.unwrap();
        self.begun().await;
        ms(3).await;
        let jump = Face::MOTORS.into_iter().map(|f| self.tip(f).abs()).fold(0.0, f32::max);
        assert_eq!(Bench::ended(&mut events).await, Outcome::Done, "{what}");
        assert!(self.is_solved(), "{what}");
        assert_eq!(self.world.lock().jams, 0, "{what}");
        jump
    }
}

/// The run is over, and the Pico is storing where the motors stand.
#[tokio::test(start_paused = true)]
async fn power_that_goes_while_the_pico_saves_costs_no_square() {
    for text in ["D B", "R U F L D B"] {
        let (mut b, _events) = Bench::turning(Tips::Corner, true, text).await;
        while b.motors_on() {
            sleep(Duration::from_micros(500)).await;
        }
        let jump = b.cut_and_solve(text).await;
        println!("{text}: the tips jumped by up to {jump}°");
        assert!(jump < 2.0, "{text}: {jump}");
    }
}

/// The switch may be flipped at any moment: before the first turn, at rest, and early, halfway and late in one.
#[tokio::test(start_paused = true)]
async fn after_a_run_that_the_power_cut_off_no_layer_catches_another() {
    let moments = [
        (Tips::Claw, SINGLE, [0, 1250, 1790, 4500].as_slice()),
        (Tips::Claw, PAIRS[0], [100, 300, 500].as_slice()),
        (Tips::Corner, SINGLE, [1450, 2900, 5800, 14_740].as_slice()),
    ];
    for (tips, text, moments) in moments {
        for after in moments {
            let after = Duration::from_millis(*after);
            let it = Bench::cut_after(tips, true, text, after).await.expect("still turning");
            let what = format!("{tips:?}, cut after {after:?}, first turn after {:?}", it.waited);
            println!("{what}, {} jams, {} layers between", it.jams, it.between);
            assert!(!it.opened, "{what}: somebody had to open the lid");
            let run = it.run.unwrap();
            assert_eq!((run.outcome, it.jams), (Outcome::Done, 0), "{what}: {:?}", run.problem);
            // With two sides to put right there may be too few others to go by, and then all six are measured.
            let most = if text == SINGLE { 10 } else { 30 };
            assert!(it.waited < Duration::from_secs(most), "{what}");
        }
    }
}

/// Somebody looks inside in the middle of a turn, takes nothing out and closes the lid again. That is enough.
#[tokio::test(start_paused = true)]
async fn a_lid_that_was_only_opened_and_closed_asks_for_nothing() {
    for (tips, text, after, how) in [
        (Tips::Claw, PAIRS[0], 120, Cut::Lid(2000)),
        (Tips::Claw, PAIRS[1], 120, Cut::LidAlone(2000)),
        (Tips::Claw, SINGLE, 330, Cut::Lid(700)),
        (Tips::Corner, SINGLE, 560, Cut::LidAlone(2000)),
    ] {
        let after = Duration::from_millis(after);
        let it = Bench::stopped_after(tips, true, text, after, how).await.expect("still turning");
        let what = format!("{tips:?}, {text}, {how:?} after {after:?}, {} between", it.between);
        println!("{what}: {:?} until the first turn", it.waited);
        assert!(!it.opened, "{what}: {:?}", it.run);
        assert_eq!((it.run.unwrap().outcome, it.jams), (Outcome::Done, 0), "{what}");
    }
}

/// Then the machine can't know how it lies, says so, and its advice helps.
#[tokio::test(start_paused = true)]
async fn a_cube_put_in_with_crooked_layers_has_to_be_straightened() {
    let (b, mut events) = Bench::turning(Tips::Claw, true, "R U").await;
    assert_eq!(Bench::ended(&mut events).await, Outcome::Done);
    ms(500).await;
    close(&mut b.world.lock(), false);
    ms(2000).await;
    let cube = b.world.lock().cube.take();
    ms(1500).await;
    let put_in = |side: Face, degrees: f32| {
        let mut w = b.world.lock();
        w.cube = cube;
        (w.up, w.front) = (Face::F, Face::R);
        w.turning = [0.0; 6];
        (w.turning[side.motor()], w.turning[side.opposite().motor()]) = (degrees, degrees);
    };
    let mut asked = 0;
    for (side, degrees) in [(Face::U, -35.0), (Face::R, 45.0), (Face::F, -68.0), (Face::R, -40.0)] {
        put_in(side, degrees);
        ms(2500).await;
        close(&mut b.world.lock(), true);
        ms(1500).await;
        let blocked = b.status().blocked;
        println!("{side:?} {degrees}: {blocked:?}");
        match blocked {
            Some(problem) => {
                assert_eq!(problem.code, "layers_crooked");
                asked += 1;
            }
            None => {
                let way = b.machine.snapshot().orientation.unwrap();
                assert_eq!((way.up, way.front), (Face::F, Face::R), "it only seems to know");
            }
        }
        close(&mut b.world.lock(), false);
        b.world.lock().cube = None;
        ms(1500).await;
    }
    assert!(asked > 0);

    put_in(Face::U, 0.0);
    ms(2500).await;
    close(&mut b.world.lock(), true);
    ms(1500).await;
    assert_eq!(b.told().0, None);
    assert_eq!(b.run(Action::Solve).await, Outcome::Done);
    assert!(b.is_solved());
}

/// Every motor jumps to a place that has nothing to do with its tip.
#[tokio::test(start_paused = true)]
async fn a_new_pico_finds_square_without_pushing_a_finger_into_a_layer() {
    let (mut b, mut events) = Bench::turning(Tips::Corner, true, "U D' B2 L F").await;
    assert_eq!(Bench::ended(&mut events).await, Outcome::Done);
    b.pico.replace();
    b.cut_and_solve("a new Pico").await;
}

/// One side after the other, as typed turns are done.
const SINGLE: &str = "R U' F2 D B' L2 U R2 F D' B2 L U2 R' D2 F' L' B U R";
/// Patterns whose quickest way is all opposite pairs, which robot tips turn at once: quarter turns, and half turns.
const PAIRS: [&str; 2] = ["U D' R L' F B' U D'", "R2 L2 U2 D2 F2 B2"];

/// What came of a run after the power had been cut.
struct After {
    /// Or what the machine asks for, if it can't see how the cube lies.
    run: Result<RunSummary, Problem>,
    jams: u32,
    /// From the request to the first turn.
    waited: Duration,
    /// The machine asked for the lid to be opened first, or once more.
    opened: bool,
    /// Layers that stood between two positions after the cut.
    between: usize,
}

/// What stops a run.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cut {
    Power,
    /// Somebody opens the machine for so many milliseconds, and touches nothing inside.
    Lid(u64),
    /// The same, but without the lever.
    LidAlone(u64),
}

impl Bench {
    async fn cut_after(tips: Tips, ring: bool, text: &str, after: Duration) -> Option<After> {
        Bench::stopped_after(tips, ring, text, after, Cut::Power).await
    }

    /// Cuts the power this long after somebody asked for these turns. `None` if they were over by then.
    /// Whoever switches it on again leaves the lid closed unless the machine asks for it, and has the cube solved.
    async fn stopped_after(tips: Tips, ring: bool, text: &str, after: Duration, how: Cut) -> Option<After> {
        let (b, events) = Bench::turning(tips, ring, text).await;
        b.stopped(events, after, how).await
    }

    /// The same for turns that have just begun.
    async fn stopped(self, _events: Receiver<Event>, after: Duration, how: Cut) -> Option<After> {
        let b = self;
        sleep(after).await;
        if !b.motors_on() {
            return None;
        }
        let mut between = 0;
        let mut count = |w: &mut World| between = w.turning.iter().filter(|t| t.abs() > 10.0).count();
        match how {
            Cut::Power => {
                b.off_and_on(count).await;
                ms(5500).await;
            }
            Cut::Lid(open) | Cut::LidAlone(open) => {
                b.world.lock().lid_closed = false;
                b.world.lock().lever_closed = matches!(how, Cut::LidAlone(_));
                ms(20).await;
                count(&mut b.world.lock());
                ms(open).await;
                close(&mut b.world.lock(), true);
                ms(1500).await;
            }
        }
        let opened = b.status().blocked.is_some();
        if opened {
            close(&mut b.world.lock(), false);
            ms(3000).await;
            close(&mut b.world.lock(), true);
            ms(1500).await;
        }
        let since = Instant::now();
        let mut events = b.machine.subscribe().1;
        let after = |run, waited| Some(After { run, jams: b.world.lock().jams, waited, opened, between });
        if let Err(problem) = b.machine.act(Action::Solve).await {
            return after(Err(problem), Duration::ZERO);
        }
        let mut waited = None;
        loop {
            match events.recv().await.unwrap() {
                Event::Run(progress) if progress.stage == Stage::Turn => {
                    waited.get_or_insert(since.elapsed());
                }
                Event::RunEnded(run) => {
                    assert_eq!(run.outcome == Outcome::Done, b.is_solved());
                    return after(Ok(run), waited.unwrap_or_default());
                }
                _ => {}
            }
        }
    }
}

/// A scramble as somebody would type it.
fn random_turns(rng: &mut StdRng) -> String {
    let turns = (0..20).map(|_| {
        let face = ["U", "R", "F", "D", "L", "B"][rng.random_range(0..6)];
        format!("{face}{}", ["", "2", "'"][rng.random_range(0..3)])
    });
    turns.collect::<Vec<_>>().join(" ")
}

/// `TIPS=corner` for those, `RING=0` without rubber rings, and `PAIRS=1` with opposite sides. `SEED=1` cuts random
/// turns off at random moments instead of evenly spread ones, and plans them if there may be pairs.
/// `PARTS` programs can share the `CUTS`, each with its own `PART`.
/// `LID=2000` opens the machine for so long instead of cutting the power, and `ALONE=1` leaves the lever closed.
#[tokio::test(start_paused = true)]
#[ignore = "takes minutes: cargo test -p twist-sim --test selftest -- --ignored --nocapture cut_off_at_any_moment"]
async fn a_run_cut_off_at_any_moment_is_put_right_without_a_jam() {
    let from_env = |name: &str, usual: u32| {
        std::env::var(name).ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(usual)
    };
    let (tips, lasts) = match std::env::var("TIPS").as_deref() {
        Ok("corner") => (Tips::Corner, Duration::from_secs(29)),
        _ if from_env("PAIRS", 0) == 1 => (Tips::Claw, Duration::from_millis(1200)),
        _ => (Tips::Claw, Duration::from_secs(5)),
    };
    let (cuts, part, parts) = (from_env("CUTS", 120), from_env("PART", 0), from_env("PARTS", 1));
    let ring = from_env("RING", 1) == 1;
    let pairs = from_env("PAIRS", 0) == 1;
    let how_long_open = from_env("LID", 0);
    let seed = std::env::var("SEED").ok().map(|v| v.parse::<u64>().unwrap());
    let (mut bad, mut seen, mut opened) = (0, 0, 0);
    for n in (part..cuts).step_by(parts as usize) {
        let mut after = lasts * n / cuts;
        let mut text = if pairs { PAIRS[n as usize / parts as usize % 2] } else { SINGLE }.to_string();
        if let Some(seed) = seed {
            let rng = &mut StdRng::seed_from_u64(seed.wrapping_mul(1_000_003).wrapping_add(n.into()));
            (text, after) =
                (random_turns(rng), Duration::from_millis(rng.random_range(0..lasts.as_millis()) as u64));
        }
        let how = match (how_long_open, from_env("ALONE", 0)) {
            (0, _) => Cut::Power,
            (open, 0) => Cut::Lid(open.into()),
            (open, _) => Cut::LidAlone(open.into()),
        };
        let (b, events) = Bench::turning_so(tips, ring, &text, pairs).await;
        let Some(it) = b.stopped(events, after, how).await else { continue };
        let (done, problem) = match &it.run {
            Ok(run) => (format!("{:?}", run.outcome), run.problem.as_ref()),
            Err(problem) => ("Asked".into(), Some(problem)),
        };
        println!(
            "{tips:?}, {text}, cut after {after:?}: {done}, {} jams, {:?} until the first turn, opened {}, {:?}, {} between",
            it.jams,
            it.waited,
            it.opened,
            problem.map(|p| &*p.message),
            it.between
        );
        seen += 1;
        bad += u32::from(it.jams > 0 || done == "Failed");
        opened += u32::from(it.opened);
    }
    println!("{tips:?}, seed {seed:?}: {bad} of {seen} went wrong, and {opened} had to be opened");
    assert_eq!(bad, 0);
    assert!(opened == 0 || how_long_open > 0);
}
