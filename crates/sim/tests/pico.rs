//! The simulated Pico and its motors, through the same interface as the real one.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::broadcast::Receiver;
use tokio::time::{sleep, timeout};
use twist_api::MockFault;
use twist_cube::{Amount, Cube, Step, Turn};
use twist_machine::hardware::{LinkError, MotionLink};
use twist_protocol::{Config, FromPico, PROTOCOL_VERSION, Refusal, Speed, ToPico};
use twist_sim::pico::MockPico;
use twist_sim::world::SharedWorld;
use twist_types::{Face, Press, Ring, SafetyState, StopReason, Tips};

const CAREFUL: Speed = Speed { speed: 720.0, accel: 8000.0, settle_ms: 60, backoff_deg: 0.0 };

struct Pi {
    world: SharedWorld,
    pico: Arc<MockPico>,
    events: Receiver<FromPico>,
}

impl Pi {
    /// A machine with a solved cube, closed and armed.
    async fn armed() -> Self {
        let mut pi = Pi::connect().await;
        pi.arm().await;
        pi
    }

    async fn connect() -> Self {
        let world = SharedWorld::default();
        world.lock().cube = Some(Cube::solved());
        let pico = MockPico::start(world.clone());
        let pi = Pi { world, events: pico.events(), pico };
        pi.greet().await;
        let beat = Arc::downgrade(&pi.pico);
        tokio::spawn(async move {
            while let Some(pico) = beat.upgrade() {
                let _ = pico.send(ToPico::Heartbeat).await;
                drop(pico);
                sleep(Duration::from_millis(100)).await;
            }
        });
        pi
    }

    async fn greet(&self) {
        self.pico.send(ToPico::Hello { protocol: PROTOCOL_VERSION }).await.unwrap();
        let config = Config {
            tips: Tips::Claw,
            microsteps: 8,
            reversed: [false; 6],
            arm_ms: 300_000,
            hold_ms: 1000,
            stuck_ms: 5000,
        };
        self.pico.send(ToPico::Configure(config)).await.unwrap();
    }

    fn lid(&self, closed: bool) {
        let mut world = self.world.lock();
        world.lid_closed = closed;
        world.lever_closed = closed;
    }

    async fn arm(&mut self) {
        self.lid(false);
        ms(50).await;
        self.lid(true);
        ms(300).await;
        assert_eq!(self.safety(), SafetyState::Ready);
        self.press(100).await;
        assert_eq!(self.safety(), SafetyState::Armed);
    }

    async fn press(&self, time: u64) {
        self.world.lock().start_pressed = true;
        ms(time).await;
        self.world.lock().start_pressed = false;
        ms(50).await;
    }

    async fn start(&mut self, speed: Speed, steps: &[Step]) -> Result<(), LinkError> {
        self.pico.send(ToPico::LoadRun { run: 1, speed, steps: steps.iter().copied().collect() }).await?;
        self.pico.send(ToPico::StartRun { run: 1 }).await
    }

    /// The next event that isn't a status.
    async fn wait_for(&mut self, wanted: impl Fn(&FromPico) -> bool) -> FromPico {
        let search = async {
            loop {
                let event = self.events.recv().await.unwrap();
                if wanted(&event) {
                    return event;
                }
            }
        };
        timeout(Duration::from_secs(120), search).await.expect("the event never came")
    }

    async fn run(&mut self, speed: Speed, steps: &[Step]) {
        self.start(speed, steps).await.unwrap();
        self.wait_for(|e| matches!(e, FromPico::RunFinished { .. })).await;
    }

    fn safety(&self) -> SafetyState {
        self.pico.status().expect("plugged in").safety
    }
}

async fn ms(ms: u64) {
    sleep(Duration::from_millis(ms)).await;
}

fn step(face: Face, amount: Amount) -> Step {
    Step::single(Turn::new(face, amount))
}

fn some_steps() -> Vec<Step> {
    let pair = Step::pair(Turn::new(Face::U, Amount::Half), Turn::new(Face::D, Amount::Ccw)).unwrap();
    vec![step(Face::R, Amount::Cw), pair, step(Face::F, Amount::Ccw), step(Face::B, Amount::Half)]
}

fn after(steps: &[Step]) -> Cube {
    Cube::solved().turned(steps.iter().flat_map(|s| s.turns()))
}

#[tokio::test(start_paused = true)]
async fn a_run_turns_the_cube() {
    let mut pi = Pi::armed().await;
    let steps = some_steps();
    pi.run(CAREFUL, &steps).await;
    let world = pi.world.snapshot();
    assert_eq!(world.cube, Some(after(&steps)));
    assert_eq!((world.turning, world.tip_error), ([0.0; 6], [0.0; 6]));
}

#[tokio::test(start_paused = true)]
async fn no_picture_shows_a_turn_twice_or_not_at_all() {
    let mut pi = Pi::armed().await;
    pi.start(CAREFUL, &[step(Face::R, Amount::Cw)]).await.unwrap();
    let turned = after(&[step(Face::R, Amount::Cw)]);
    let mut last = 0.0;
    for _ in 0..400 {
        ms(1).await;
        let world = pi.world.snapshot();
        let r = world.turning[Face::R.motor()];
        let angle = if world.cube == Some(turned) { 90.0 + r } else { r };
        assert!((last - 0.01..last + 2.0).contains(&angle), "{last} then {angle}");
        last = angle;
    }
    assert_eq!(last, 90.0);
}

#[tokio::test(start_paused = true)]
async fn square_holds_through_open_lids_and_power_cuts() {
    let mut pi = Pi::armed().await;
    let mut cube = Cube::solved();
    for round in 0..12 {
        let steps = some_steps();
        pi.run(CAREFUL, &steps).await;
        steps.iter().for_each(|s| cube.step(*s));
        ms(50).await;
        if round % 3 == 0 {
            pi.world.lock().power_on = false;
            ms(500).await;
            assert_eq!(pi.pico.status(), None);
            pi.world.lock().power_on = true;
            ms(50).await;
            assert_eq!(pi.pico.send(ToPico::Stop).await, Ok(()));
            assert_eq!(pi.pico.send(ToPico::StartRun { run: 1 }).await, Err(LinkError::Mismatch));
            pi.greet().await;
        }
        pi.arm().await;
        let world = pi.world.snapshot();
        assert_eq!((world.cube, world.turning), (Some(cube), [0.0; 6]), "round {round}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_cut_turn_stays_where_it_is_until_it_is_moved_back() {
    let mut pi = Pi::armed().await;
    pi.start(CAREFUL, &some_steps()).await.unwrap();
    while pi.world.lock().turning[0] < 40.0 {
        ms(1).await;
    }
    pi.lid(false);
    let stopped = pi.wait_for(|e| matches!(e, FromPico::RunStopped { .. })).await;
    assert_eq!(stopped, FromPico::RunStopped { run: 1, steps_done: 0, reason: StopReason::LoopOpened });
    let world = pi.world.snapshot();
    let angle = world.turning[0];
    assert!((40.0..45.0).contains(&angle), "{angle}");
    assert_eq!(world.cube, Some(Cube::solved()));

    pi.arm().await;
    let run = pi.start(CAREFUL, &some_steps()).await;
    assert_eq!(run, Err(LinkError::Refused(Refusal::SquareUnknown)));
    let microsteps = -(angle / 0.225).round() as i32;
    pi.pico.send(ToPico::Jog { face: Face::R, microsteps }).await.unwrap();
    pi.wait_for(|e| matches!(e, FromPico::JogDone { .. })).await;
    pi.pico.send(ToPico::ConfirmSquare).await.unwrap();
    pi.run(CAREFUL, &some_steps()).await;
    let world = pi.world.snapshot();
    assert_eq!((world.cube, world.turning), (Some(after(&some_steps())), [0.0; 6]));
}

#[tokio::test(start_paused = true)]
async fn too_much_acceleration_or_a_stall_loses_the_turn() {
    let wild = Speed { speed: 9000.0, accel: 290_000.0, settle_ms: 10, backoff_deg: 0.0 };
    let mut pi = Pi::armed().await;
    pi.run(wild, &[step(Face::R, Amount::Half)]).await;
    let world = pi.world.snapshot();
    assert_eq!(world.cube, Some(Cube::solved()));

    let mut pi = Pi::armed().await;
    pi.world.lock().faults.push(MockFault::StallMotor { face: Face::U });
    pi.run(CAREFUL, &[step(Face::U, Amount::Cw), step(Face::R, Amount::Cw)]).await;
    let world = pi.world.snapshot();
    assert_eq!(world.cube, Some(after(&[step(Face::R, Amount::Cw)])), "only R turned");
}

#[tokio::test(start_paused = true)]
async fn a_tip_that_lost_a_quarter_turn_stands_two_steps_off() {
    let mut pi = Pi::armed().await;
    pi.world.lock().slip_accel = 1000.0;
    pi.run(CAREFUL, &[step(Face::L, Amount::Cw)]).await;
    let off = pi.world.snapshot().turning[Face::L.motor()];
    assert!((off.abs() - 3.6).abs() < 0.001, "{off}");
}

#[tokio::test(start_paused = true)]
async fn a_layer_out_of_square_blocks_its_neighbors() {
    let mut pi = Pi::armed().await;
    pi.pico.send(ToPico::Jog { face: Face::R, microsteps: 200 }).await.unwrap();
    pi.wait_for(|e| matches!(e, FromPico::JogDone { .. })).await;
    pi.pico.send(ToPico::Jog { face: Face::U, microsteps: 100 }).await.unwrap();
    pi.wait_for(|e| matches!(e, FromPico::JogDone { .. })).await;
    let turning = pi.world.snapshot().turning;
    assert_eq!((turning[Face::R.motor()], turning[Face::U.motor()].abs() < 4.0), (45.0, true));
}

#[tokio::test(start_paused = true)]
async fn the_red_button_stops_a_turn_and_the_voltage_falls_slowly() {
    let mut pi = Pi::armed().await;
    pi.start(CAREFUL, &some_steps()).await.unwrap();
    ms(100).await;
    pi.world.lock().stop_pressed = true;
    let stopped = pi.wait_for(|e| matches!(e, FromPico::RunStopped { .. })).await;
    assert!(matches!(stopped, FromPico::RunStopped { reason: StopReason::PowerLost, .. }), "{stopped:?}");
    let mv = |pi: &Pi| pi.pico.status().unwrap().inputs.motor_mv;
    ms(500).await;
    assert!(mv(&pi) > 12_000);
    ms(14_500).await;
    assert!(mv(&pi) < 12_000);
}

#[tokio::test(start_paused = true)]
async fn a_stuck_switch_is_noticed_and_only_the_plug_clears_it() {
    let pi = Pi::armed().await;
    pi.world.lock().faults.push(MockFault::SwitchStuck);
    pi.lid(false);
    ms(5500).await;
    assert_eq!((pi.safety(), pi.pico.status().unwrap().ring), (SafetyState::SwitchStuck, Ring::Red));
    pi.world.lock().faults.clear();
    pi.lid(true);
    ms(1000).await;
    assert_eq!(pi.safety(), SafetyState::SwitchStuck);
    pi.lid(false);
    pi.world.lock().power_on = false;
    ms(100).await;
    pi.world.lock().power_on = true;
    ms(100).await;
    assert_eq!(pi.safety(), SafetyState::Open);
}

#[tokio::test(start_paused = true)]
async fn an_open_lid_resets_a_tripped_driver() {
    let mut pi = Pi::armed().await;
    pi.start(CAREFUL, &some_steps()).await.unwrap();
    ms(100).await;
    pi.world.lock().faults.push(MockFault::DriverFault);
    ms(20).await;
    let needs_lid = SafetyState::Stopped { reason: StopReason::DriverFault, needs_lid: true };
    assert_eq!(pi.safety(), needs_lid);
    pi.arm().await;
    assert!(pi.world.lock().faults.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_frozen_link_goes_down_and_comes_back() {
    let mut pi = Pi::armed().await;
    let up = pi.pico.is_up();
    assert!(*up.borrow());
    pi.start(Speed { speed: 180.0, accel: 1000.0, ..CAREFUL }, &some_steps()).await.unwrap();
    pi.world.lock().faults.push(MockFault::LinkFrozen);
    ms(600).await;
    assert!(!*up.borrow());
    assert_eq!(pi.pico.send(ToPico::Stop).await, Err(LinkError::Silent));
    ms(2000).await;
    let lost = SafetyState::Stopped { reason: StopReason::LinkLost, needs_lid: false };
    assert_eq!(pi.safety(), lost);
    pi.world.lock().faults.clear();
    ms(100).await;
    assert!(*up.borrow());
    pi.pico.send(ToPico::Stop).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn speed_scales_the_machine_but_not_the_finger() {
    let mut pi = Pi::armed().await;
    pi.world.lock().speed = 20.0;
    let (began, clock) = (pi.pico.now(), tokio::time::Instant::now());
    ms(1000).await;
    let simulated = pi.pico.now() - began;
    assert!((19_000_000..=21_000_000).contains(&simulated), "{simulated}");
    // A run needs heartbeats on the machine's clock, though they come at the usual pace.
    let slow = Speed { speed: 90.0, accel: 1000.0, ..CAREFUL };
    pi.run(slow, &[some_steps(), some_steps()].concat()).await;
    assert!(clock.elapsed() < Duration::from_secs(3));
    pi.press(300).await;
    let press = pi.wait_for(|e| matches!(e, FromPico::StartButton(_))).await;
    assert_eq!(press, FromPico::StartButton(Press::Tap));
}

#[tokio::test(start_paused = true)]
async fn swapped_motor_wires_can_be_found_and_corrected() {
    let mut pi = Pi::armed().await;
    pi.world.lock().wired_backwards[Face::F.motor()] = true;
    pi.pico.send(ToPico::Jog { face: Face::F, microsteps: 100 }).await.unwrap();
    pi.wait_for(|e| matches!(e, FromPico::JogDone { .. })).await;
    assert_eq!(pi.world.snapshot().turning[Face::F.motor()], -22.5);
}

#[tokio::test(start_paused = true)]
async fn lights_follow_the_controller() {
    let pi = Pi::connect().await;
    pi.pico.send(ToPico::Lights { ms: 300 }).await.unwrap();
    assert!(pi.world.lock().lights_on);
    ms(310).await;
    assert!(!pi.world.lock().lights_on);
}
