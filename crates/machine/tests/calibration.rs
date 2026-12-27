//! The six guided steps, and what they unlock.

mod common;

use common::{Bench, scrambled, wait};
use twist_api::{CalibrationInput, CalibrationSession, CalibrationStep, Press};
use twist_cube::{Cube, Face};
use twist_machine::calibration::STEPS;
use twist_machine::fakes::MemoryStore;
use twist_protocol::ToPico;
use twist_vision::Loading;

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
    assert!(b.machine.snapshot().machine.stop_test_due);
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
        assert_eq!(session(&b).checks.iter().filter(|c| c.passed == Some(true)).count(), part + 1);
    }
    b.rig.red_button(true);
    wait(100).await;
    b.rig.red_button(false);
    wait(100).await;
    assert_eq!(done(&b), [Cutoffs]);
    assert!(b.machine.snapshot().calibration.active.is_none());
    // The red button has now been tested today, but not tomorrow.
    assert!(!b.machine.snapshot().machine.stop_test_due);
    b.rig.pass_days(1);
    wait(100).await;
    assert!(b.machine.snapshot().machine.stop_test_due);
    b.machine.flush().await;
    assert!(b.store.memory().calibration.as_ref().unwrap().is_done(Cutoffs));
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
    b.rig.truth().tip_error = [3.0, -20.0, 0.0, 44.0, 1.0, -7.5];
    b.rig.status(|s| s.square_known = false);
    wait(100).await;
    b.machine.calibrate(Square).await.unwrap();
    wait(2000).await;
    assert_eq!(done(&b), [Cutoffs, Directions, Square], "{}", result(&b, Square));
    assert!(b.rig.truth().tip_error.iter().all(|e| e.abs() <= 1.0));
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
    // The cube was just seen the right way round, so the lid needn't be opened again.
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
async fn changing_tips_clears_square_and_speed() {
    let b = Bench::ready(Cube::solved()).await;
    assert_eq!(done(&b), STEPS);
    b.set("tips", "corner".into()).await.unwrap();
    assert_eq!(done(&b), [Cutoffs, Directions, Cameras, Colors]);
    b.machine.flush().await;
    assert!(!b.store.memory().calibration.as_ref().unwrap().may_run());
}

#[tokio::test(start_paused = true)]
async fn the_daily_test_needs_the_red_button_and_not_the_lid() {
    let b = Bench::ready(Cube::solved()).await;
    b.rig.open();
    wait(60).await;
    b.rig.close();
    wait(60).await;
    assert!(b.machine.snapshot().machine.stop_test_due);
    b.rig.red_button(true);
    wait(60).await;
    assert!(b.machine.snapshot().machine.stop_test_due);
    b.rig.red_button(false);
    wait(60).await;
    assert!(!b.machine.snapshot().machine.stop_test_due);
}

#[tokio::test(start_paused = true)]
async fn loading_photos_wait_for_the_cameras_to_be_calibrated() {
    let b = Bench::open(after(&STEPS[..3])).await;
    b.rig.put_cube(Cube::solved());
    b.rig.truth().loading = Loading::Wrong { at: Face::R, found: Face::B };
    wait(2000).await;
    b.rig.close();
    wait(60).await;
    assert_eq!(b.blocked(), None);
}
