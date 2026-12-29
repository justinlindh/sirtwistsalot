//! The six guided steps, and what they unlock.

mod common;

use common::{Bench, scrambled, wait};
use twist_api::{CalibrationInput, CalibrationSession, CalibrationStep, Press, Tips};
use twist_cube::{Cube, Face};
use twist_machine::brains::Seen;
use twist_machine::calibration::{STEPS, Slack};
use twist_machine::fakes::{Looseness, MemoryStore};
use twist_protocol::ToPico;

use CalibrationStep::{Cameras, Colors, Cutoffs, Directions, Speed, Square};

fn session(b: &Bench) -> CalibrationSession {
    b.machine.snapshot().calibration.active.expect("a step is running")
}

fn done(b: &Bench) -> Vec<CalibrationStep> {
    let steps = b.machine.snapshot().calibration.steps;
    steps.iter().filter(|s| s.done_at.is_some()).map(|s| s.step).collect()
}

fn result(b: &Bench, step: CalibrationStep) -> String {
    let steps = b.machine.snapshot().calibration.steps;
    steps.into_iter().find(|s| s.step == step).unwrap().result.unwrap_or_default()
}

async fn choose(b: &Bench, step: CalibrationStep, value: &str) {
    for _ in 0..200 {
        if b.machine.snapshot().calibration.active.is_some_and(|s| s.choices.iter().any(|c| c.value == value))
        {
            break;
        }
        wait(50).await;
    }
    let input = CalibrationInput::Choose { value: value.into() };
    b.machine.calibration_input(step, input).await.unwrap();
    wait(50).await;
}

/// A store on which these steps have been done.
fn after(steps: &[CalibrationStep]) -> MemoryStore {
    let store = MemoryStore::calibrated();
    store.memory().calibration.as_mut().unwrap().done.retain(|s, _| steps.contains(s));
    {
        let mut m = store.memory();
        let set = &mut m.calibration.as_mut().unwrap().sets.claw;
        set.square.take_if(|_| !steps.contains(&Square));
        set.speed.take_if(|_| !steps.contains(&Speed));
    }
    store
}

#[tokio::test(start_paused = true)]
async fn steps_open_one_after_the_other() {
    let b = Bench::open(MemoryStore::default()).await;
    let open: Vec<_> = b.machine.snapshot().calibration.steps.iter().map(|s| s.blocked.is_none()).collect();
    assert_eq!(open, [true, false, false, true, false, false]);
    let refusal = b.machine.calibrate(Square).await.unwrap_err();
    assert!(refusal.message.contains("Cutoffs"), "{}", refusal.message);
    let nobody = CalibrationInput::Cancel;
    assert_eq!(b.machine.calibration_input(Cutoffs, nobody).await.unwrap_err().code, "no_session");
}

#[tokio::test(start_paused = true)]
async fn cutoffs_follow_the_users_hands() {
    let b = Bench::open(MemoryStore::default()).await;
    assert!(b.machine.snapshot().machine.switch_test_due);
    b.machine.calibrate(Cutoffs).await.unwrap();
    wait(100).await;
    b.rig.close();
    for part in 0..3 {
        wait(100).await;
        assert!(
            session(&b).prompt.starts_with(["Open the lid", "Pull the lever", "Pull out the plug"][part])
        );
        b.rig.open();
        wait(100).await;
        b.rig.close();
        wait(100).await;
        // The last one ends the step.
        if part < 2 {
            assert_eq!(session(&b).checks.iter().filter(|c| c.passed == Some(true)).count(), part + 1);
        }
        assert_eq!(b.machine.snapshot().machine.switch_test_due, part < 1);
    }
    assert_eq!(done(&b), [Cutoffs]);
    assert!(b.machine.snapshot().calibration.active.is_none());
    // The switches have now been tested today, but not tomorrow.
    assert!(!b.machine.snapshot().machine.switch_test_due);
    b.rig.pass_days(1);
    wait(100).await;
    assert!(b.machine.snapshot().machine.switch_test_due);
    b.machine.flush().await;
    assert!(b.store.memory().calibration.as_ref().unwrap().is_done(Cutoffs, Tips::Claw));
}

#[tokio::test(start_paused = true)]
async fn a_switch_that_stays_on_fails_the_cutoffs() {
    let b = Bench::open(MemoryStore::default()).await;
    b.rig.close();
    b.machine.calibrate(Cutoffs).await.unwrap();
    wait(100).await;
    b.rig.status(|s| {
        s.inputs.loop_closed = false;
        s.safety = twist_api::SafetyState::Open;
    });
    wait(6000).await;
    assert!(done(&b).is_empty());
    assert!(result(&b, Cutoffs).contains("motor switch is stuck"));
}

#[tokio::test(start_paused = true)]
async fn directions_are_asked_and_stored() {
    let b = Bench::open(after(&[Cutoffs])).await;
    b.rig.close();
    b.machine.calibrate(Directions).await.unwrap();
    wait(100).await;
    assert!(session(&b).prompt.contains("press Start"));
    b.rig.press(Press::Tap);
    choose(&b, Directions, "again").await;
    for face in Face::MOTORS {
        choose(&b, Directions, if face == Face::L { "counterclockwise" } else { "clockwise" }).await;
    }
    wait(100).await;
    assert_eq!(done(&b), [Cutoffs, Directions]);
    let reversed = b.rig.truth().config.as_ref().unwrap().reversed;
    assert_eq!(reversed, Face::MOTORS.map(|f| f == Face::L));
    let jogs =
        b.rig.truth().commands.iter().filter(|c| matches!(c, ToPico::Jog { microsteps: 400, .. })).count();
    assert_eq!(jogs, 7);
}

#[tokio::test(start_paused = true)]
async fn a_wrong_cable_ends_the_directions_step() {
    let b = Bench::open(after(&[Cutoffs])).await;
    b.rig.close();
    b.rig.press(Press::Tap);
    wait(100).await;
    b.machine.calibrate(Directions).await.unwrap();
    choose(&b, Directions, "other").await;
    assert_eq!(done(&b), [Cutoffs]);
    assert!(result(&b, Directions).contains("cable"));
    assert_eq!(b.blocked(), None);
}

#[tokio::test(start_paused = true)]
async fn square_is_found_for_every_tip() {
    let b = Bench::open(after(&[Cutoffs, Directions])).await;
    b.rig.close();
    b.rig.press(Press::Tap);
    for (face, degrees) in Face::MOTORS.into_iter().zip([3.0, -3.5, 0.0, 2.0, 1.0, -2.5]) {
        b.rig.truth().twist(face, degrees);
    }
    // The tip follows its motor with some slack, so where the tip stands isn't where the motor is.
    b.rig.truth().loose.hub = 3.5;
    b.rig.status(|s| s.square_known = false);
    wait(100).await;
    b.machine.calibrate(Square).await.unwrap();
    wait(300).await;
    b.rig.press(Press::Tap);
    wait(60_000).await;
    assert_eq!(done(&b), [Cutoffs, Directions, Square], "{}", result(&b, Square));
    assert!(b.rig.truth().shafts.iter().all(|s| s.motor.abs() <= 1.0), "{:?}", b.rig.truth().shafts);
    assert!(result(&b, Square).contains("again after the Cameras and Colors steps"));
    assert!(b.machine.snapshot().machine.square_known);
    let stored: Vec<Face> = b
        .rig
        .truth()
        .commands
        .iter()
        .filter_map(|c| match c {
            ToPico::SetSquare { face } => Some(*face),
            _ => None,
        })
        .collect();
    assert_eq!(stored, Face::MOTORS);
}

#[tokio::test(start_paused = true)]
async fn the_square_step_measures_the_slack() {
    let sets = [
        (Tips::Corner, Looseness { hub: 2.0, finger: 5.5, ring: true }),
        (Tips::Corner, Looseness { hub: 3.5, finger: 4.5, ring: false }),
        (Tips::Corner, Looseness { hub: 4.0, finger: 6.0, ring: true }),
        (Tips::Claw, Looseness { hub: 0.0, finger: 3.5, ring: false }),
        (Tips::Claw, Looseness { hub: 2.0, finger: 1.0, ring: true }),
    ];
    for (tips, loose) in sets {
        let store =
            if tips == Tips::Claw { MemoryStore::calibrated() } else { MemoryStore::with_corner_tips() };
        let b = Bench::open(store).await;
        b.rig.truth().loose = loose;
        // With the lid open, the tips hang loose.
        for (face, degrees) in Face::MOTORS.into_iter().zip([2.0, -3.0, 0.0, 1.0, -1.0, 3.0]) {
            b.rig.truth().twist(face, degrees);
        }
        b.machine.calibrate(Square).await.unwrap();
        wait(100).await;
        let cube = if tips == Tips::Claw { "with robot caps" } else { "an ordinary cube" };
        assert!(session(&b).prompt.contains(cube), "{}", session(&b).prompt);
        let start = scrambled("R U F");
        b.load(start).await;
        wait(200).await;
        b.rig.press(Press::Tap);
        while b.machine.snapshot().calibration.active.is_some() {
            wait(50).await;
        }
        b.machine.flush().await;
        let slack = b.store.memory().calibration.as_ref().unwrap().set(tips).slack.expect("measured");
        assert!((slack.overshoot_deg - (loose.hub + loose.finger)).abs() < 0.5, "{loose:?}: {slack:?}");
        // With a ring, the return uses up the slack of the fingers and half of the hub's.
        if loose.ring {
            let right = 2.0 * loose.finger + loose.hub;
            assert!((slack.return_deg - right).abs() < 0.8, "{loose:?}: {slack:?}");
        }
        assert!(result(&b, Square).contains("Overshoot"), "{}", result(&b, Square));
        let t = b.rig.truth();
        assert_eq!(t.cube, Some(start));
        assert!(t.shafts.iter().all(|s| s.motor.abs() < 0.7 && s.face.abs() < 1.5), "{:?}", t.shafts);
    }
}

#[tokio::test(start_paused = true)]
async fn slack_that_cannot_be_measured_gets_the_usual_values() {
    let b = Bench::open(MemoryStore::with_corner_tips()).await;
    b.rig.truth().shows_faces = false;
    b.rig.truth().loose = Looseness { hub: 2.0, finger: 6.0, ring: true };
    b.machine.calibrate(Square).await.unwrap();
    b.load(Cube::solved()).await;
    wait(200).await;
    b.rig.press(Press::Tap);
    while session(&b).choices.is_empty() {
        wait(50).await;
    }
    assert!(session(&b).prompt.contains("overshoot of 8.0° and a return of 13.0°"));
    choose(&b, Square, "usual").await;
    while b.machine.snapshot().calibration.active.is_some() {
        wait(50).await;
    }
    b.machine.flush().await;
    let set = b.store.memory().calibration.as_ref().unwrap().set(Tips::Corner).clone();
    assert!(set.slack.is_none() && set.square.is_some());
    assert_eq!(Slack::usual(Tips::Corner).overshoot_deg, 8.0);
}

#[tokio::test(start_paused = true)]
async fn cameras_check_the_corners() {
    let b = Bench::open(MemoryStore::default()).await;
    b.machine.calibrate(Cameras).await.unwrap();
    choose(&b, Cameras, "ready").await;
    wait(500).await;
    let mut corners = session(&b).corners.unwrap();
    let good = corners.clone();
    corners[2].swap(0, 1);
    b.machine.calibration_input(Cameras, CalibrationInput::Corners { corners }).await.unwrap();
    choose(&b, Cameras, "save").await;
    assert!(session(&b).prompt.contains("front face are crossed"));
    b.machine.calibration_input(Cameras, CalibrationInput::Corners { corners: good }).await.unwrap();
    choose(&b, Cameras, "save").await;
    assert_eq!(done(&b), [Cameras]);
    assert!(!b.rig.truth().lit || !b.rig.truth().status.inputs.loop_closed);
}

#[tokio::test(start_paused = true)]
async fn colors_need_a_solved_cube() {
    let b = Bench::open(after(&[Cameras])).await;
    b.rig.put_cube(scrambled("R"));
    b.rig.close();
    b.machine.calibrate(Colors).await.unwrap();
    choose(&b, Colors, "ready").await;
    wait(100).await;
    assert!(result(&b, Colors).contains("doesn't look solved"));
    b.rig.put_cube(Cube::solved());
    b.machine.calibrate(Colors).await.unwrap();
    choose(&b, Colors, "ready").await;
    wait(100).await;
    assert_eq!(done(&b), [Cameras, Colors]);
    // The cube was just seen, so the lid needn't be opened again.
    assert_eq!(b.blocked(), None);
}

#[tokio::test(start_paused = true)]
async fn speed_stops_at_the_first_miss_and_offers_a_profile() {
    let b = Bench::open(after(&STEPS[..5])).await;
    b.load(scrambled("R U")).await;
    b.rig.truth().slips_above = 1500.0;
    b.machine.calibrate(Speed).await.unwrap();
    wait(100).await;
    b.rig.press(Press::Tap);
    choose(&b, Speed, "use").await;
    wait(100).await;
    let s = b.machine.snapshot().settings;
    let measured = s.profiles.iter().find(|p| p.name == "Measured").unwrap();
    assert_eq!(s.values["motion.profile"], "Measured");
    assert!(measured.speed <= 1500.0, "{measured:?}");
    assert!(done(&b).contains(&Speed));
}

#[tokio::test(start_paused = true)]
async fn cancel_stop_and_the_lid_end_a_step() {
    let b = Bench::open(after(&[Cutoffs])).await;
    b.rig.close();
    b.machine.calibrate(Directions).await.unwrap();
    wait(100).await;
    assert_eq!(b.machine.calibrate(Cutoffs).await.unwrap_err().code, "busy");
    b.machine.calibration_input(Directions, CalibrationInput::Cancel).await.unwrap();
    wait(100).await;
    assert!(b.machine.snapshot().calibration.active.is_none());
    assert_eq!(result(&b, Directions), "");

    b.machine.calibrate(Directions).await.unwrap();
    wait(100).await;
    b.machine.stop().await;
    wait(100).await;
    assert!(b.machine.snapshot().calibration.active.is_none());

    b.rig.press(Press::Tap);
    wait(100).await;
    b.machine.calibrate(Directions).await.unwrap();
    wait(100).await;
    b.rig.open();
    wait(100).await;
    assert!(result(&b, Directions).contains("lid or the lever was opened"));
}

#[tokio::test(start_paused = true)]
async fn a_forgotten_step_ends_by_itself() {
    let b = Bench::open(MemoryStore::default()).await;
    b.machine.calibrate(Cutoffs).await.unwrap();
    wait(599_000).await;
    assert!(b.machine.snapshot().calibration.active.is_some());
    wait(2000).await;
    assert!(b.machine.snapshot().calibration.active.is_none());
}

#[tokio::test(start_paused = true)]
async fn each_set_of_tips_keeps_its_steps() {
    let b = Bench::ready(Cube::solved()).await;
    assert_eq!(done(&b), STEPS);
    b.set("tips", "corner".into()).await.unwrap();
    assert_eq!(done(&b), [Cutoffs, Directions, Cameras, Colors]);
    b.set("tips", "claw".into()).await.unwrap();
    assert_eq!(done(&b), STEPS);
}

#[tokio::test(start_paused = true)]
async fn the_daily_test_is_the_lid_and_the_lever() {
    let b = Bench::ready(Cube::solved()).await;
    let due = || b.machine.snapshot().machine.switch_test_due;
    let open_and_close = async || {
        b.rig.open();
        wait(100).await;
        b.rig.close();
        wait(100).await;
    };
    // Changing a cube shows nothing, since nobody knows which of the two opened the loop.
    open_and_close().await;
    assert!(due());

    b.machine.calibrate(Cutoffs).await.unwrap();
    wait(100).await;
    assert!(session(&b).prompt.starts_with("Open the lid"));
    open_and_close().await;
    assert!(session(&b).prompt.starts_with("Pull the lever"));
    assert!(due());
    open_and_close().await;
    assert!(!due());

    // The heat switch only on request.
    assert_eq!(session(&b).choices.iter().map(|c| &*c.value).collect::<Vec<_>>(), ["done", "heat"]);
    let choose =
        |value: &str| b.machine.calibration_input(Cutoffs, CalibrationInput::Choose { value: value.into() });
    choose("heat").await.unwrap();
    wait(100).await;
    assert!(session(&b).prompt.starts_with("Pull out the plug"));
    open_and_close().await;
    assert!(result(&b, Cutoffs).contains("All three"));

    b.machine.calibrate(Cutoffs).await.unwrap();
    wait(100).await;
    open_and_close().await;
    open_and_close().await;
    choose("done").await.unwrap();
    wait(100).await;
    assert!(result(&b, Cutoffs).contains("lid and the lever"));
    assert_eq!(done(&b), STEPS);
}

#[tokio::test(start_paused = true)]
async fn loading_photos_wait_for_the_cameras_to_be_calibrated() {
    let b = Bench::open(after(&STEPS[..3])).await;
    b.rig.put_cube(Cube::solved());
    b.rig.truth().loading = Seen::Unclear;
    wait(2000).await;
    b.rig.close();
    wait(60).await;
    assert_eq!(b.blocked(), None);
}
