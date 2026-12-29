//! The simulated Pico and its motors, through the same interface as the real one.

use std::sync::Arc;
use std::time::Duration;

use rand::{Rng, SeedableRng, rngs::StdRng, seq::IndexedRandom};
use tokio::sync::broadcast::Receiver;
use tokio::time::{sleep, timeout};
use twist_api::MockFault;
use twist_cube::{Amount, Cube, Step, Turn};
use twist_machine::hardware::{LinkError, MotionLink};
use twist_protocol::{Config, FromPico, PROTOCOL_VERSION, Refusal, Speed, ToPico};
use twist_sim::pico::MockPico;
use twist_sim::world::SharedWorld;
use twist_types::{Face, Press, Ring, SafetyState, StopReason, Tips};

const CAREFUL: Speed =
    Speed { speed: 720.0, accel: 8000.0, settle_ms: 60, overshoot_deg: 3.5, return_deg: 3.5 };

struct Pi {
    world: SharedWorld,
    pico: Arc<MockPico>,
    events: Receiver<FromPico>,
    tips: Tips,
}

impl Pi {
    /// A machine with a solved cube, closed, and Start pressed.
    async fn asked() -> Self {
        let mut pi = Pi::connect().await;
        pi.arm().await;
        pi
    }

    async fn connect() -> Self {
        Pi::fitted(Tips::Claw, Tips::Claw).await
    }

    /// The machine was set up with the first kind of tips. `believed` is what the software says.
    async fn fitted(tips: Tips, believed: Tips) -> Self {
        let world = SharedWorld::default();
        world.lock().fit(tips);
        world.lock().cube = Some(Cube::solved());
        let pico = MockPico::start(world.clone());
        let pi = Pi { world, events: pico.events(), pico, tips: believed };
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
        let config =
            Config { tips: self.tips, microsteps: 8, reversed: [false; 6], hold_ms: 1000, stuck_ms: 5000 };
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
        assert_eq!(self.safety(), SafetyState::Ready);
    }

    async fn press(&self, time: u64) {
        self.world.lock().start_pressed = true;
        ms(time).await;
        self.world.lock().start_pressed = false;
        ms(50).await;
    }

    async fn start(&mut self, speed: Speed, steps: &[Step]) -> Result<(), LinkError> {
        self.pico
            .send(ToPico::LoadRun {
                run: 1,
                speed,
                steps: steps.iter().copied().collect(),
                starts_ms: Default::default(),
            })
            .await?;
        self.pico.send(ToPico::StartRun { run: 1, late_ms: 0 }).await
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

    async fn jog(&mut self, face: Face, degrees: f32) {
        let microsteps = (degrees / 0.225).round() as i32;
        self.pico.send(ToPico::Jog { face, microsteps }).await.unwrap();
        self.wait_for(|e| matches!(e, FromPico::JogDone { .. })).await;
    }

    /// The only angle that the cameras measure, from the nearest quarter turn.
    fn tip(&self, face: Face) -> f32 {
        let world = self.world.snapshot();
        let angle = world.turning[face.motor()] + world.tip_error[face.motor()];
        angle - (angle / 90.0).round() * 90.0
    }

    /// Brings one face back to square after a stop, by what the cameras can see.
    async fn find_square(&mut self, face: Face, speed: Speed) {
        self.jog(face, 0.0).await;
        self.jog(face, -self.tip(face)).await;
        // The tip may stand to either side of its hub. Coming from both sides shows it on both, and the hub is
        // in the middle. This has to go far enough to use up all the slack.
        const FAR: f32 = 12.0;
        // The face may be at the far end of its slack, so the first push alone might not reach it.
        self.jog(face, -FAR).await;
        self.jog(face, FAR).await;
        let mut hub = 0.0;
        for way in [FAR, -FAR] {
            self.jog(face, way).await;
            self.jog(face, -way).await;
            hub += self.tip(face) / 2.0;
        }
        self.jog(face, -hub).await;
        // Now push the face to the middle from both sides, and free the tip as after a turn.
        let (over, back) = (speed.overshoot_deg, speed.return_deg);
        for by in [-over, 2.0 * over, -back, back - over] {
            self.jog(face, by).await;
        }
        self.pico.send(ToPico::ConfirmSquare).await.unwrap();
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
    let mut pi = Pi::asked().await;
    let steps = some_steps();
    pi.run(CAREFUL, &steps).await;
    assert_eq!(pi.world.lock().cube, Some(after(&steps)));
    assert_square(&pi, 0.12, 0.0);
}

#[tokio::test(start_paused = true)]
async fn no_picture_shows_a_turn_twice_or_not_at_all() {
    let mut pi = Pi::asked().await;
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
    assert!((last - 90.0).abs() < 0.12, "{last}");
}

#[tokio::test(start_paused = true)]
async fn square_holds_through_open_lids_and_power_cuts() {
    let mut pi = Pi::asked().await;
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
            assert_eq!(pi.pico.send(ToPico::StartRun { run: 1, late_ms: 0 }).await, Err(LinkError::Mismatch));
            pi.greet().await;
        }
        pi.arm().await;
        assert_eq!(pi.world.lock().cube, Some(cube), "round {round}");
        assert_square(&pi, 0.12, 0.0);
    }
}

#[tokio::test(start_paused = true)]
async fn a_cut_turn_stays_where_it_is_until_it_is_moved_back() {
    let mut pi = Pi::asked().await;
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
    pi.find_square(Face::R, CAREFUL).await;
    pi.run(CAREFUL, &some_steps()).await;
    assert_eq!(pi.world.lock().cube, Some(after(&some_steps())));
    assert_square(&pi, 0.12, 0.0);
}

#[tokio::test(start_paused = true)]
async fn too_much_acceleration_or_a_stall_loses_the_turn() {
    let wild = Speed { speed: 9000.0, accel: 290_000.0, settle_ms: 10, ..CAREFUL };
    let mut pi = Pi::asked().await;
    pi.run(wild, &[step(Face::R, Amount::Half)]).await;
    let world = pi.world.snapshot();
    assert_eq!(world.cube, Some(Cube::solved()));

    let mut pi = Pi::asked().await;
    pi.world.lock().faults.push(MockFault::StallMotor { face: Face::U });
    pi.run(CAREFUL, &[step(Face::U, Amount::Cw), step(Face::R, Amount::Cw)]).await;
    let world = pi.world.snapshot();
    assert_eq!(world.cube, Some(after(&[step(Face::R, Amount::Cw)])), "only R turned");
}

#[tokio::test(start_paused = true)]
async fn a_tip_that_lost_a_quarter_turn_stands_two_steps_off() {
    let mut pi = Pi::asked().await;
    pi.world.lock().slip_accel = 1000.0;
    pi.run(CAREFUL, &[step(Face::L, Amount::Cw)]).await;
    let off = pi.tip(Face::L);
    assert!((off.abs() - 3.6).abs() < 0.001, "{off}");
}

#[tokio::test(start_paused = true)]
async fn a_layer_out_of_square_blocks_its_neighbors() {
    let mut pi = Pi::asked().await;
    pi.pico.send(ToPico::Jog { face: Face::R, microsteps: 200 }).await.unwrap();
    pi.wait_for(|e| matches!(e, FromPico::JogDone { .. })).await;
    pi.pico.send(ToPico::Jog { face: Face::U, microsteps: 100 }).await.unwrap();
    pi.wait_for(|e| matches!(e, FromPico::JogDone { .. })).await;
    let turning = pi.world.snapshot().turning;
    assert!((turning[Face::R.motor()] - 41.5).abs() < 0.1, "the slack comes off");
    assert_eq!((turning[Face::U.motor()], pi.world.lock().jams), (0.0, 1));
}

#[tokio::test(start_paused = true)]
async fn a_blown_fuse_stops_a_turn_and_the_voltage_falls_slowly() {
    let mut pi = Pi::asked().await;
    pi.start(CAREFUL, &some_steps()).await.unwrap();
    ms(100).await;
    pi.world.lock().faults.push(MockFault::MotorFuse);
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
    let pi = Pi::asked().await;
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
    let mut pi = Pi::asked().await;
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
    let mut pi = Pi::asked().await;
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
    let mut pi = Pi::asked().await;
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
    let mut pi = Pi::asked().await;
    pi.world.lock().wired_backwards[Face::F.motor()] = true;
    pi.pico.send(ToPico::Jog { face: Face::F, microsteps: 100 }).await.unwrap();
    pi.wait_for(|e| matches!(e, FromPico::JogDone { .. })).await;
    assert!((pi.tip(Face::F) + 22.5).abs() < 0.001);
}

#[tokio::test(start_paused = true)]
async fn lights_follow_the_controller() {
    let pi = Pi::connect().await;
    pi.pico.send(ToPico::Lights { ms: 300 }).await.unwrap();
    assert!(pi.world.lock().lights_on);
    ms(310).await;
    assert!(!pi.world.lock().lights_on);
}

/// As fast as the firmware allows with corner tips.
fn corner_speed(overshoot_deg: f32, return_deg: f32) -> Speed {
    Speed { speed: 360.0, accel: 8000.0, settle_ms: 20, overshoot_deg, return_deg }
}

/// Works with the slack of the drawings, whether or not a ring carries the tips.
const CORNER: (f32, f32) = (8.0, 11.5);

/// Slack from side to side in degrees, and whether a ring carries the tips.
#[derive(Clone, Copy, Debug)]
struct Slack {
    hub_to_tip: f32,
    tip_to_face: f32,
    ring: bool,
}

impl Slack {
    /// Anywhere in the range that the parts allow.
    fn some(tips: Tips, rng: &mut StdRng) -> Self {
        let ring = rng.random();
        match tips {
            Tips::Claw => {
                let all = rng.random_range(0.0..7.0);
                let hub_to_tip = rng.random_range(0.0..=all);
                Slack { hub_to_tip, tip_to_face: all - hub_to_tip, ring }
            }
            Tips::Corner => Slack {
                hub_to_tip: rng.random_range(2.0..8.0),
                tip_to_face: rng.random_range(8.0..14.0),
                ring,
            },
        }
    }

    fn put_into(self, pi: &Pi) {
        let mut world = pi.world.lock();
        (world.play, world.hub_play, world.ring_carries) = (self.tip_to_face, self.hub_to_tip, self.ring);
    }

    /// The overshoot and return that leave both the face and the tip square.
    fn best(self) -> (f32, f32) {
        let over = (self.hub_to_tip + self.tip_to_face) / 2.0;
        let back = if self.ring { self.tip_to_face } else { over } + self.hub_to_tip / 2.0;
        (over, back)
    }
}

async fn corner_tips() -> Pi {
    let mut pi = Pi::fitted(Tips::Corner, Tips::Corner).await;
    pi.arm().await;
    pi
}

fn assert_square(pi: &Pi, face_most: f32, tip_most: f32) {
    let world = pi.world.snapshot();
    for face in Face::MOTORS {
        let (layer, tip) = (world.turning[face.motor()], pi.tip(face));
        assert!(layer.abs() <= face_most, "{face:?} face at {layer}");
        assert!(tip.abs() <= tip_most + 0.001, "{face:?} tip at {tip}");
    }
}

fn some_turns(rng: &mut StdRng, count: usize) -> Vec<Step> {
    let amounts = [Amount::Cw, Amount::Half, Amount::Ccw];
    let turn = |_| step(Face::ALL[rng.random_range(0..6)], *amounts.choose(rng).unwrap());
    (0..count).map(turn).collect()
}

/// Runs some turns, and expects each of them to have worked.
async fn run_well(pi: &mut Pi, speed: Speed, steps: &[Step], about: &str) {
    let before = pi.world.snapshot();
    pi.run(speed, steps).await;
    let world = pi.world.snapshot();
    assert_eq!(world.jams, before.jams, "{about}");
    let cube = before.cube.map(|c| c.turned(steps.iter().flat_map(|s| s.turns())));
    assert_eq!(world.cube, cube, "{about}");
}

#[tokio::test(start_paused = true)]
async fn thousands_of_turns_with_any_slack_end_square() {
    const SEED: u64 = 21;
    println!("seed {SEED}");
    let mut rng = StdRng::seed_from_u64(SEED);
    for tips in [Tips::Claw, Tips::Corner] {
        let mut pi = Pi::fitted(tips, tips).await;
        pi.arm().await;
        pi.world.lock().speed = 20.0;
        // The most that a ring has to deal with, and then anything.
        let most = Slack { hub_to_tip: 8.0, tip_to_face: 14.0, ring: true };
        let first = if tips == Tips::Corner { Some(most) } else { None };
        let others: Vec<_> = (0..60).map(|_| Slack::some(tips, &mut rng)).collect();
        for slack in first.into_iter().chain(others) {
            let (over, back) = slack.best();
            slack.put_into(&pi);
            let speed = Speed { overshoot_deg: over, return_deg: back, ..corner_speed(0.0, 0.0) };
            // Take up the new slack before judging where things stand.
            let around = Face::ALL.map(|f| step(f, Amount::Cw));
            let steps = [&around[..], &some_turns(&mut rng, 50)].concat();
            run_well(&mut pi, speed, &steps, &format!("{slack:?}")).await;
            // Overshoot and return are rounded to half a microstep each, and the slack to a unit.
            assert_square(&pi, 0.2, 0.35);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn one_pair_of_settings_fits_most_corner_tips() {
    let mut rng = StdRng::seed_from_u64(22);
    let mut pi = corner_tips().await;
    pi.world.lock().speed = 20.0;
    for hub_to_tip in [2.0, 3.0, 4.0, 4.7, 6.0, 8.0] {
        for tip_to_face in [8.0, 9.5, 11.0, 12.5, 14.0] {
            for ring in [false, true] {
                // A ring holds a tip behind its hub by half their slack, and that has to stay below 2.5.
                if ring && hub_to_tip > 4.8 {
                    continue;
                }
                let slack = Slack { hub_to_tip, tip_to_face, ring };
                slack.put_into(&pi);
                let steps = [&Face::ALL.map(|f| step(f, Amount::Cw))[..], &some_turns(&mut rng, 30)].concat();
                run_well(&mut pi, corner_speed(CORNER.0, CORNER.1), &steps, &format!("{slack:?}")).await;
                assert_square(&pi, 3.2, 2.5);
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn hub_tip_and_face_follow_each_other() {
    // How far the motor goes each time, then where tip and face must be.
    let loose = [(1.8, 0.0, 0.0), (3.6, 3.4, 0.0), (3.6, 7.0, 1.5), (-3.6, 7.0, 1.5), (-9.0, -1.6, 1.5)];
    let carried = [(1.8, 1.8, 0.0), (3.6, 5.4, 0.0), (3.6, 7.0, 1.5), (-3.6, 3.4, 1.5), (-9.0, -4.0, 1.5)];
    for (ring, moves) in [(false, loose), (true, carried)] {
        let mut pi = corner_tips().await;
        pi.world.lock().ring_carries = ring;
        for (by, tip, face) in moves {
            pi.jog(Face::R, by).await;
            let (t, f) = (pi.tip(Face::R), pi.world.snapshot().turning[0]);
            assert!(
                (t - tip).abs() < 0.12 && (f - face).abs() < 0.12,
                "ring {ring}: {t} {f}, not {tip} {face}"
            );
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_layer_comes_into_line_up_to_five_degrees_and_then_jams() {
    let steps = [step(Face::R, Amount::Cw), step(Face::U, Amount::Cw)];
    // Half the slack is 7.5, so the first face ends that much minus the overshoot short.
    for (over, works) in [(8.0, true), (4.5, true), (2.8, true), (2.2, false), (0.0, false)] {
        let mut pi = corner_tips().await;
        pi.run(corner_speed(over, over), &steps).await;
        let world = pi.world.snapshot();
        assert_eq!((world.jams == 0, world.cube == Some(after(&steps))), (works, works), "{over}");
        assert_eq!(world.turning[0] == 0.0, works, "{over}: R at {}", world.turning[0]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_finger_blocks_from_two_and_a_half_degrees() {
    for (off, blocks) in [(2.25, false), (2.7, true), (-2.25, false), (-2.7, true)] {
        let mut pi = corner_tips().await;
        pi.jog(Face::R, off).await;
        assert!((pi.tip(Face::R) - off).abs() < 0.001);
        assert_eq!(pi.world.lock().turning[0], 0.0, "only the tip is off");
        pi.jog(Face::U, 90.0).await;
        assert_eq!(pi.world.lock().jams == 1, blocks, "{off}");
        assert_eq!(pi.world.lock().cube == Some(Cube::solved()), blocks, "{off}");
    }
}

#[tokio::test(start_paused = true)]
async fn claws_need_no_overshoot_to_turn_but_leave_the_last_faces_short() {
    let steps = some_steps();
    let mut pi = Pi::asked().await;
    run_well(&mut pi, Speed { overshoot_deg: 0.0, return_deg: 0.0, ..CAREFUL }, &steps, "none").await;
    let short = pi.world.snapshot().turning[Face::B.motor()];
    assert!((short + 3.5).abs() < 0.1, "{short}");

    let mut pi = Pi::asked().await;
    run_well(&mut pi, CAREFUL, &steps, "as much as the slack").await;
    assert_square(&pi, 0.12, 0.0);
    // The slack may be smaller than that. Then the way back takes the face along.
    for tip_to_face in [0.0, 1.0, 3.5, 5.0] {
        pi.world.lock().play = tip_to_face;
        run_well(&mut pi, CAREFUL, &steps, "less slack").await;
        assert_square(&pi, 1.9, 0.0);
    }
}

#[tokio::test(start_paused = true)]
async fn corner_tips_with_the_settings_for_claws_fail() {
    for speed in [CAREFUL, Speed { accel: 60_000.0, ..CAREFUL }, Speed { overshoot_deg: 0.0, ..CAREFUL }] {
        // Set up with claws, and then the tips were swapped without telling the software.
        let mut pi = Pi::connect().await;
        pi.world.lock().cube = None;
        pi.world.lock().fit(Tips::Corner);
        ms(50).await;
        {
            let mut world = pi.world.lock();
            assert!(world.turning.iter().any(|t| t.abs() > 1.5), "other tips sit at other angles");
            // Every face of a cube that goes in is square, whatever the tips are.
            world.tip_error = std::mem::take(&mut world.turning);
            world.cube = Some(Cube::solved());
        }
        pi.arm().await;
        pi.run(speed, &some_steps()).await;
        assert_ne!(pi.world.lock().cube, Some(after(&some_steps())), "{speed:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn claws_with_the_settings_for_corner_tips_only_turn_slowly() {
    let mut pi = Pi::fitted(Tips::Claw, Tips::Corner).await;
    pi.arm().await;
    let speed = corner_speed(CORNER.0, CORNER.1);
    let steps = [step(Face::R, Amount::Cw), step(Face::U, Amount::Half), step(Face::R, Amount::Ccw)];
    let run = pi.start(speed, &steps).await;
    assert_eq!(run, Err(LinkError::Refused(Refusal::SquareUnknown)), "other tips need a new square");
    pi.jog(Face::R, 0.0).await;
    pi.pico.send(ToPico::ConfirmSquare).await.unwrap();
    run_well(&mut pi, speed, &steps, "claws").await;
    assert_square(&pi, 3.6, 0.0);
}

#[tokio::test(start_paused = true)]
async fn fingers_jump_off_at_the_acceleration_of_claws() {
    for (accel, holds) in [(8000.0, true), (60_000.0, false)] {
        let mut pi = Pi::fitted(Tips::Corner, Tips::Claw).await;
        pi.arm().await;
        pi.jog(Face::R, 0.0).await;
        pi.pico.send(ToPico::ConfirmSquare).await.unwrap();
        pi.run(Speed { accel, ..corner_speed(8.0, 11.5) }, &[step(Face::R, Amount::Cw)]).await;
        let world = pi.world.snapshot();
        assert_eq!((world.cube != Some(Cube::solved()), world.jams), (holds, 0));
    }
}

#[tokio::test(start_paused = true)]
async fn square_is_found_again_after_any_stop_with_any_slack() {
    const SEED: u64 = 23;
    println!("seed {SEED}");
    let mut rng = StdRng::seed_from_u64(SEED);
    let mut stops = 0;
    while stops < 200 {
        let tips = if stops % 2 == 0 { Tips::Claw } else { Tips::Corner };
        let slack = Slack::some(tips, &mut rng);
        let speed = match tips {
            Tips::Claw => CAREFUL,
            // A ring with this much slack needs settings of its own.
            Tips::Corner if slack.ring && slack.hub_to_tip > 4.8 => {
                let (over, back) = slack.best();
                corner_speed(over, back)
            }
            Tips::Corner => corner_speed(CORNER.0, CORNER.1),
        };
        stops += 1;
        let mut pi = Pi::fitted(tips, tips).await;
        slack.put_into(&pi);
        pi.arm().await;
        let first = some_turns(&mut rng, 1);
        let face = first[0].turns().next().unwrap().face;
        pi.start(speed, &first).await.unwrap();
        while !pi.pico.status().unwrap().motors_on {
            ms(1).await;
        }
        ms(rng.random_range(2..250)).await;
        pi.lid(false);
        ms(20).await;
        pi.arm().await;
        if pi.pico.status().unwrap().square_known {
            continue; // The turn had already ended.
        }
        pi.find_square(face, speed).await;
        run_well(&mut pi, speed, &some_turns(&mut rng, 30), &format!("{tips:?} {slack:?}")).await;
        assert_square(&pi, 3.6, 2.5);
    }
}
