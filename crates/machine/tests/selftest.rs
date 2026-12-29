//! What the machine checks by itself when it starts, and that it holds nobody up.

mod common;

use std::sync::Arc;

use common::{Bench, code, scrambled, wait};
use tokio::time::Instant;
use twist_api::{
    Action, CalibrationInput, CalibrationStep, CameraId, Outcome, Press, SafetyState, StopReason,
};
use twist_cube::{Cube, Face};
use twist_machine::fakes::{Looseness, MemoryStore, Rig};
use twist_protocol::ToPico;

/// The power comes on with a cube inside and everything closed. Pictures take as long as real ones.
async fn switched_on(store: MemoryStore, prepare: impl FnOnce(&Rig)) -> Bench {
    let rig = Rig::default();
    rig.put_cube(scrambled("R U"));
    rig.truth().picture_ms = 100;
    rig.switch_on_closed();
    prepare(&rig);
    let machine = rig.machine(Arc::new(store.clone()));
    let events = machine.subscribe().1;
    Bench { rig, store, machine, events }
}

impl Bench {
    fn notice(&self) -> Option<String> {
        self.machine.snapshot().machine.notice.map(|p| p.message)
    }

    fn nudges(&self) -> Vec<Face> {
        let nudge = |c: &ToPico| if let ToPico::Nudge { face, .. } = c { Some(*face) } else { None };
        self.rig.truth().commands.iter().filter_map(nudge).collect()
    }

    /// Waits until this many motors have been nudged.
    async fn nudged(&self, count: usize) {
        while self.nudges().len() < count {
            wait(1).await;
        }
    }

    /// The self-test has left everything as it was.
    fn is_tidy(&self) -> bool {
        let t = self.rig.truth();
        t.nudged.is_none() && !t.status.motors_on && !t.status.may_nudge && !t.lit
    }
}

#[tokio::test(start_paused = true)]
async fn a_healthy_machine_tries_every_motor_and_says_nothing() {
    let b = switched_on(MemoryStore::calibrated(), |_| {}).await;
    let mut said = b.machine.subscribe().1;
    wait(3000).await;
    assert_eq!(b.nudges(), Face::MOTORS);
    assert!(b.is_tidy());
    assert_eq!((b.blocked(), b.notice()), (None, None));
    while let Ok(event) = said.try_recv() {
        if let twist_api::Event::Machine(m) = event {
            assert!(m.notice.is_none(), "{:?}", m.notice);
            assert_ne!(m.safety, SafetyState::Moving);
        }
    }
    b.machine.flush().await;
    assert!(b.store.memory().runs.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_press_or_a_choice_in_the_middle_starts_the_run_at_once() {
    for at in 1..=6 {
        for press in [true, false] {
            let mut b = switched_on(MemoryStore::calibrated(), |_| {}).await;
            b.nudged(at).await;
            wait(30).await;
            let began = Instant::now();
            if press {
                b.rig.press(Press::Tap);
            } else {
                b.machine.act(Action::Solve).await.unwrap();
            }
            while b.machine.snapshot().run.is_none() {
                assert!(began.elapsed().as_millis() < 500);
                wait(1).await;
            }
            assert!(b.rig.truth().nudged.is_none(), "the motor is still off square");
            let run = b.ended().await;
            assert_eq!((run.outcome, code(&run.problem)), (Outcome::Done, ""), "{at} {press}");
            assert!(b.truth().is_solved());
            assert_eq!(b.nudges().len(), at);
            // Nothing was troubled by it, so the next run needn't be careful.
            b.machine.flush().await;
            let memory = b.store.memory();
            assert!(memory.runs[0].log.iter().all(|l| l.level == "info"), "{:?}", memory.runs[0].log);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_lid_and_stop_end_it_quietly() {
    let b = switched_on(MemoryStore::calibrated(), |_| {}).await;
    b.nudged(3).await;
    b.rig.open();
    wait(1000).await;
    assert_eq!((b.blocked().as_deref(), b.notice()), (Some("lid_open"), None));
    b.rig.close();
    wait(1000).await;
    assert_eq!((b.blocked(), b.notice(), b.nudges().len()), (None, None, 3));

    let b = switched_on(MemoryStore::calibrated(), |_| {}).await;
    b.nudged(3).await;
    b.rig.status(|s| s.may_nudge = false);
    b.machine.stop().await;
    wait(1000).await;
    assert_eq!((b.notice(), b.nudges().len()), (None, 3));
}

#[tokio::test(start_paused = true)]
async fn without_the_picos_permission_nothing_is_tried() {
    let b = switched_on(MemoryStore::calibrated(), |rig| rig.status(|s| s.may_nudge = false)).await;
    wait(3000).await;
    assert_eq!(b.nudges(), []);
    // Before the first guided steps the cameras can't judge anything.
    let b = switched_on(MemoryStore::default(), |_| {}).await;
    wait(3000).await;
    assert_eq!(b.nudges(), []);
}

#[tokio::test(start_paused = true)]
async fn it_happens_again_after_the_next_power_up() {
    let b = switched_on(MemoryStore::calibrated(), |_| {}).await;
    wait(3000).await;
    b.rig.link(false);
    wait(1000).await;
    b.rig.link(true);
    b.rig.switch_on_closed();
    wait(3000).await;
    assert_eq!(b.nudges().len(), 12);
}

#[tokio::test(start_paused = true)]
async fn a_dead_motor_is_named_and_blocks_nothing() {
    let b = switched_on(MemoryStore::calibrated(), |rig| rig.truth().dead = vec![Face::R]).await;
    wait(3500).await;
    assert_eq!(b.notice().as_deref(), Some("The right motor doesn't turn its tip."));
    assert_eq!(b.blocked(), None);
    // A second look, the other way.
    assert_eq!(b.nudges().len(), 7);
    b.rig.open();
    wait(1000).await;
    b.rig.close();
    wait(500).await;
    assert_eq!((b.blocked(), b.notice()), (None, None));
}

/// It was a false alarm, then.
#[tokio::test(start_paused = true)]
async fn a_run_that_comes_out_as_planned_takes_it_back() {
    let mut b = switched_on(MemoryStore::calibrated(), |rig| rig.truth().dead = vec![Face::R]).await;
    wait(3500).await;
    assert!(b.notice().is_some());
    assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
    assert_eq!(b.notice(), None);
}

/// A motor that turns the wrong way is put right there, with the lid closed.
#[tokio::test(start_paused = true)]
async fn a_guided_step_takes_back_what_was_wrong_with_a_motor() {
    let b = switched_on(MemoryStore::calibrated(), |rig| rig.truth().dead = vec![Face::R]).await;
    wait(3500).await;
    assert!(b.notice().is_some());
    let step = CalibrationStep::Directions;
    b.machine.calibrate(step).await.unwrap();
    wait(200).await;
    b.machine.calibration_input(step, CalibrationInput::Cancel).await.unwrap();
    wait(200).await;
    assert_eq!(b.notice(), None);
}

#[tokio::test(start_paused = true)]
async fn several_dead_motors_are_named_together() {
    let message = async |dead: &[Face]| {
        let b = switched_on(MemoryStore::calibrated(), |rig| rig.truth().dead = dead.to_vec()).await;
        wait(5000).await;
        assert!(b.is_tidy());
        assert_eq!(b.blocked(), None);
        b.machine.snapshot().machine.notice.unwrap()
    };
    let two = message(&[Face::U, Face::B]).await;
    assert_eq!(two.message, "The back and upper motors don't turn their tips.");
    let all = message(&Face::ALL).await;
    assert_eq!(all.message, "None of the motors turns its tip.");
    let five = message(&[Face::U, Face::B, Face::D, Face::L, Face::F]).await;
    // As much as the touchscreen has room for.
    for text in [five.message, five.fix.unwrap(), two.fix.unwrap(), all.fix.unwrap()] {
        assert!(text.len() <= 96, "{text}");
    }
}

#[tokio::test(start_paused = true)]
async fn loose_corner_tips_raise_no_false_alarm() {
    let loose = |rig: &Rig| rig.truth().loose = Looseness { hub: 2.0, finger: 5.5, ring: false };
    let b = switched_on(MemoryStore::with_corner_tips(), loose).await;
    wait(4000).await;
    assert!(b.is_tidy());
    assert_eq!((b.blocked(), b.notice()), (None, None));

    // One alone stands out.
    let dead = |rig: &Rig| rig.truth().dead = vec![Face::D];
    let b = switched_on(MemoryStore::with_corner_tips(), dead).await;
    wait(4000).await;
    assert_eq!(b.notice().as_deref(), Some("The lower motor doesn't turn its tip."));
    assert_eq!(b.blocked(), None);
}

#[tokio::test(start_paused = true)]
async fn dead_lights_are_named_with_the_lid_open_and_closed() {
    let b = switched_on(MemoryStore::calibrated(), |rig| rig.truth().lights_dead = true).await;
    wait(3000).await;
    assert_eq!(b.blocked().as_deref(), Some("lights_dead"));

    let rig = Rig::default();
    rig.truth().lights_dead = true;
    let machine = rig.machine(Arc::new(MemoryStore::calibrated()));
    wait(1000).await;
    let seen = machine.snapshot().machine;
    assert_eq!((code(&seen.blocked), code(&seen.notice)), ("lid_open", "lights_dead"));
    // Repaired, and seen by the next photo.
    rig.truth().lights_dead = false;
    wait(1000).await;
    assert!(machine.snapshot().machine.notice.is_none());
}

#[tokio::test(start_paused = true)]
async fn the_lights_come_on_soon_even_without_cameras() {
    let rig = Rig::default();
    rig.camera(CameraId::Top, false);
    let machine = rig.machine(Arc::new(MemoryStore::calibrated()));
    wait(3200).await;
    assert!(rig.truth().lit);
    // It comes late, when there is no picture without the lights any more.
    rig.camera(CameraId::Top, true);
    wait(1000).await;
    assert!(machine.snapshot().machine.notice.is_none());
}

#[tokio::test(start_paused = true)]
async fn cameras_that_come_late_still_look_at_the_cube_and_the_motors() {
    let b = switched_on(MemoryStore::calibrated(), |rig| rig.camera(CameraId::Lower, false)).await;
    wait(2000).await;
    assert_eq!((b.blocked().as_deref(), b.nudges().len()), (Some("camera_missing"), 0));
    b.rig.camera(CameraId::Lower, true);
    wait(3000).await;
    assert_eq!((b.blocked(), b.nudges().len()), (None, 6));
}

#[tokio::test(start_paused = true)]
async fn a_start_button_that_stays_down_is_named_and_blocks_nothing() {
    let mut b = Bench::ready(Cube::solved()).await;
    b.rig.status(|s| s.inputs.start_pressed = true);
    wait(4000).await;
    assert_eq!(b.notice(), None, "somebody may be holding it");
    wait(1500).await;
    assert_eq!(b.notice().as_deref(), Some("The Start button is stuck down."));
    let run = b.run(Action::Scramble { cube: None }).await;
    assert_eq!(run.outcome, Outcome::Done);
    b.rig.status(|s| s.inputs.start_pressed = false);
    wait(100).await;
    assert_eq!(b.notice(), None);
}

#[tokio::test(start_paused = true)]
async fn a_driver_that_trips_in_the_middle_is_reported_as_ever() {
    let b = switched_on(MemoryStore::calibrated(), |_| {}).await;
    b.nudged(2).await;
    b.rig.status(|s| {
        (s.may_nudge, s.motors_on, s.inputs.fault) = (false, false, true);
        s.safety = SafetyState::Stopped { reason: StopReason::DriverFault, needs_lid: true };
    });
    wait(1000).await;
    assert_eq!((b.blocked().as_deref(), b.nudges().len()), (Some("driver_fault"), 2));
}
