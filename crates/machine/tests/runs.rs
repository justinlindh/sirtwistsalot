//! Whole runs on the pretend machine.

mod common;

use common::{Bench, code, scrambled, turns, wait};
use tokio::time::Instant;
use twist_api::{
    Action, CameraId, Event, Outcome, Press, Ring, SafetyState, Stage, StickerCorrection, StopReason,
};
use twist_cube::{Cube, Face};
use twist_machine::brains::Planner;
use twist_machine::fakes::{FakePlanner, MemoryStore, Trouble};
use twist_protocol::{MAX_STEPS, Refusal, ToPico};
use twist_types::Activity;
use twist_vision::Loading;

#[tokio::test(start_paused = true)]
async fn solves_and_records_the_run() {
    let start = scrambled("R U2 F'");
    let mut b = Bench::armed(start).await;
    let run = b.run(Action::Solve).await;
    assert_eq!((run.outcome, run.turns, code(&run.problem)), (Outcome::Done, 3, ""));
    assert!(b.truth().is_solved());
    let t = &run.times;
    assert!(t.read_ms.is_some() && t.plan_ms.is_some() && t.check_ms.is_some() && t.total_ms.is_some());
    // Two quarters and a half turn at 720 °/s, with 60 ms after each.
    assert!((900..1000).contains(&t.turn_ms.unwrap()), "{t:?}");

    b.machine.flush().await;
    let m = b.store.memory();
    let detail = m.runs.last().unwrap();
    assert_eq!(detail.start, Some(start.to_string()));
    assert_eq!(detail.goal, Some(Cube::solved().to_string()));
    assert_eq!((detail.steps.len(), detail.step_ms.len()), (3, 3));
    assert!(detail.step_ms.is_sorted());
    assert!(detail.reading.is_some() && !detail.log.is_empty());
    assert_eq!(m.pictures.iter().filter(|(r, _)| *r == run.id).count(), 2);
    assert_eq!(b.rig.truth().activities.last(), Some(&Activity::Solved));
    assert!(!b.rig.truth().lit);
}

#[tokio::test(start_paused = true)]
async fn every_goal_is_reached() {
    let mut b = Bench::armed(scrambled("L D")).await;
    let run = b.run(Action::Scramble { cube: None }).await;
    let Action::Scramble { cube: Some(goal) } = &run.action else { panic!("{run:?}") };
    assert_eq!(&b.truth().to_string(), goal);
    assert_eq!(b.rig.truth().activities.last(), Some(&Activity::Idle));

    b.run(Action::SetScramble { text: "F R".into() }).await;
    assert_eq!(b.truth(), scrambled("F R"));
    b.run(Action::SetState { cube: scrambled("B2").to_string() }).await;
    assert_eq!(b.truth(), scrambled("B2"));
    b.run(Action::Pattern { id: "stripes".into() }).await;
    assert_eq!(b.truth(), FakePlanner.patterns()[0].cube);
    let before = b.truth();
    let run = b.run(turns("R U R' U'")).await;
    assert_eq!(b.truth(), before.turned(FakePlanner.parse("R U R' U'").unwrap().turns));
    assert_eq!(run.turns, 4);
}

#[tokio::test(start_paused = true)]
async fn literal_turns_happen_even_if_they_cancel_out() {
    let mut b = Bench::armed(Cube::solved()).await;
    assert_eq!(b.run(turns("R R'")).await.turns, 2);
    // Solving a solved cube needs none.
    let run = b.run(Action::Solve).await;
    assert_eq!((run.outcome, run.turns), (Outcome::Done, 0));
}

#[tokio::test(start_paused = true)]
async fn many_turns_go_in_parts() {
    let mut b = Bench::armed(Cube::solved()).await;
    let run = b.run(turns(&["R"; 70].join(" "))).await;
    assert_eq!((run.outcome, run.turns), (Outcome::Done, 70));
    let loads: Vec<usize> = b
        .rig
        .truth()
        .commands
        .iter()
        .filter_map(|c| match c {
            ToPico::LoadRun { steps, .. } => Some(steps.len()),
            _ => None,
        })
        .collect();
    assert_eq!(loads, [MAX_STEPS, 6]);
    b.machine.flush().await;
    assert!(b.store.memory().runs[0].step_ms.is_sorted());
}

#[tokio::test(start_paused = true)]
async fn a_typed_scramble_follows_the_colors() {
    let mut b = Bench::armed(Cube::solved()).await;
    b.set("load_orientation", "yellow_green".into()).await.unwrap();
    // White is below and red on the left now.
    b.run(Action::SetScramble { text: "U R".into() }).await;
    assert_eq!(b.truth(), scrambled("D L"));
    b.run(turns("U")).await;
    assert_eq!(b.truth(), scrambled("D L U"));
    let plan =
        b.machine.preview(Action::Scramble { cube: Some(scrambled("D L").to_string()) }).await.unwrap();
    assert_eq!(plan.scramble.as_deref(), Some("U R"));
}

#[tokio::test(start_paused = true)]
async fn a_wrong_result_is_repeated_at_half_speed() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Slip(1));
    let mut attempts = Vec::new();
    b.machine.act(Action::Solve).await.unwrap();
    let run = loop {
        match b.events.recv().await.unwrap() {
            Event::Run(p) => attempts.push((p.attempt, p.stage)),
            Event::RunEnded(s) => break s,
            _ => {}
        }
    };
    assert_eq!(run.outcome, Outcome::Done);
    assert!(b.truth().is_solved());
    use Stage::{Check, Plan, Read, Turn};
    let expected = [(1, Read), (1, Plan), (1, Turn), (1, Check), (2, Read), (2, Plan), (2, Turn), (2, Check)];
    assert_eq!(attempts, expected);
    let speeds: Vec<f32> = b
        .rig
        .truth()
        .commands
        .iter()
        .filter_map(|c| match c {
            ToPico::LoadRun { speed, .. } => Some(speed.speed),
            _ => None,
        })
        .collect();
    assert_eq!(speeds, [720.0, 360.0]);
}

#[tokio::test(start_paused = true)]
async fn a_face_stuck_between_positions_is_repeated_too() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Jam(1));
    let run = b.run(Action::Solve).await;
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Done, ""));
    assert!(b.truth().is_solved());
    assert!(b.rig.truth().commands.contains(&ToPico::ConfirmSquare));
}

#[tokio::test(start_paused = true)]
async fn gives_up_after_the_last_repeat() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.set("run.retries", 1.into()).await.unwrap();
    b.rig.truth().troubles.extend([Trouble::Slip(0), Trouble::Slip(0), Trouble::Slip(0)]);
    let run = b.run(Action::Solve).await;
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Wrong, "wrong_result"));
    assert_eq!(b.rig.truth().troubles.len(), 1);
    assert_eq!(b.rig.truth().activities.last(), Some(&Activity::Failed));
}

#[tokio::test(start_paused = true)]
async fn every_stop_ends_the_run_with_its_reason() {
    for (reason, expected) in [
        (StopReason::LoopOpened, "loop_opened"),
        (StopReason::PowerLost, "power_lost"),
        (StopReason::DriverFault, "driver_fault"),
        (StopReason::Requested, "stopped"),
        (StopReason::LinkLost, "link_lost"),
    ] {
        let mut b = Bench::armed(scrambled("R U F")).await;
        b.rig.truth().troubles.push_back(Trouble::Stop(1, reason));
        let run = b.run(Action::Solve).await;
        assert_eq!((run.outcome, code(&run.problem), run.turns), (Outcome::Stopped, expected, 1));
        assert!(run.problem.unwrap().fix.is_some());
        assert!(b.machine.snapshot().run.is_none());
    }
}

#[tokio::test(start_paused = true)]
async fn finds_square_after_a_stop_and_then_solves() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Stop(1, StopReason::Requested));
    b.run(Action::Solve).await;
    b.rig.truth().tip_error = [0.0, 31.0, 0.0, -8.0, 0.0, 0.0];
    assert!(!b.machine.snapshot().machine.square_known);
    let run = b.press(Press::Tap).await;
    assert_eq!(run.outcome, Outcome::Done, "{:?}", run.problem);
    assert!(b.truth().is_solved());
    assert!(b.rig.truth().tip_error.iter().all(|e| e.abs() < 1.5));
    assert!(b.rig.truth().commands.contains(&ToPico::ConfirmSquare));
}

#[tokio::test(start_paused = true)]
async fn a_crooked_tip_is_straightened_before_turning() {
    let mut b = Bench::armed(scrambled("R")).await;
    b.rig.truth().tip_error[Face::L.motor()] = 9.0;
    let run = b.run(Action::Solve).await;
    assert_eq!(run.outcome, Outcome::Done);
    let commands = b.rig.truth().commands.clone();
    let at = |f: fn(&ToPico) -> bool| commands.iter().position(f).unwrap();
    assert!(
        at(|c| matches!(c, ToPico::Jog { face: Face::L, microsteps: -40 }))
            < at(|c| matches!(c, ToPico::StartRun { .. }))
    );
}

#[tokio::test(start_paused = true)]
async fn stop_from_the_web_goes_straight_to_the_pico() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Pause(1));
    b.machine.act(Action::Solve).await.unwrap();
    wait(1500).await;
    assert_eq!(b.machine.snapshot().run.unwrap().steps_done, 1);
    let asked = Instant::now();
    b.machine.stop().await;
    let run = b.ended().await;
    assert!(asked.elapsed().as_millis() < 100);
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Stopped, "stopped"));
    assert!(b.rig.truth().commands.contains(&ToPico::Stop));
}

#[tokio::test(start_paused = true)]
async fn opening_the_lid_while_reading_ends_the_run_before_it_moves() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.machine.act(Action::Solve).await.unwrap();
    wait(200).await;
    b.rig.open();
    let run = b.ended().await;
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Stopped, "loop_opened"));
    assert!(!b.rig.truth().commands.iter().any(|c| matches!(c, ToPico::StartRun { .. })));
}

#[tokio::test(start_paused = true)]
async fn a_silent_or_forgetful_pico_ends_the_run() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Vanish);
    let run = b.run(Action::Solve).await;
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Failed, "run_lost"));

    let mut b = Bench::armed(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Pause(0));
    b.machine.act(Action::Solve).await.unwrap();
    wait(1500).await;
    b.rig.link(false);
    let run = b.ended().await;
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Stopped, "link_lost"));
    wait(100).await;
    assert_eq!(b.blocked().as_deref(), Some("link_down"));
    assert_eq!(b.machine.health().link_errors, 1);
}

#[tokio::test(start_paused = true)]
async fn a_refusal_by_the_pico_is_final() {
    for (why, expected) in [
        (Refusal::NotArmed, "not_armed"),
        (Refusal::NotReady, "not_ready"),
        (Refusal::BadStep, "refused"),
        (Refusal::ProtocolMismatch, "firmware_mismatch"),
    ] {
        let mut b = Bench::armed(scrambled("R")).await;
        b.rig.truth().troubles.push_back(Trouble::Refuse(why));
        let run = b.run(Action::Solve).await;
        assert_eq!((run.outcome, code(&run.problem), run.turns), (Outcome::Failed, expected, 0));
    }
}

#[tokio::test(start_paused = true)]
async fn doubtful_stickers_get_one_more_look_and_then_a_question() {
    let mut b = Bench::armed(scrambled("R")).await;
    b.rig.truth().unclear.push_back(vec![3]);
    assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);

    let mut b = Bench::armed(scrambled("R")).await;
    b.rig.truth().unclear.extend([vec![3, 7], vec![3, 7]]);
    let run = b.run(Action::Solve).await;
    assert_eq!((run.outcome, code(&run.problem), run.turns), (Outcome::Failed, "unsure", 0));
    let reading = b.machine.snapshot().reading.unwrap();
    assert!(reading.problem.unwrap().message.starts_with("2 stickers"));

    // Corrected by the user, it's used for the next run without another look before turning.
    let fix = |index: u8| StickerCorrection { index, color: scrambled("R").0[usize::from(index)] };
    let reading = b.machine.correct(vec![fix(3)]).await.unwrap();
    assert!(reading.cube.is_none());
    let reading = b.machine.correct(vec![fix(7)]).await.unwrap();
    assert_eq!(reading.cube, Some(scrambled("R").to_string()));
    let readings = b.store.memory().readings.len();
    let run = b.run(Action::Solve).await;
    assert_eq!(run.outcome, Outcome::Done);
    assert_eq!(b.store.memory().readings.len(), readings + 1);
}

#[tokio::test(start_paused = true)]
async fn an_impossible_correction_says_why() {
    let b = Bench::armed(Cube::solved()).await;
    assert_eq!(b.machine.correct(Vec::new()).await.unwrap_err().code, "no_reading");
    b.machine.read().await.unwrap();
    let wrong = vec![StickerCorrection { index: 0, color: Face::R }];
    let reading = b.machine.correct(wrong).await.unwrap();
    assert_eq!(code(&reading.problem), "impossible_cube");
    assert!(reading.cube.is_none() && reading.stickers[0].corrected);
    let outside = vec![StickerCorrection { index: 54, color: Face::R }];
    assert_eq!(b.machine.correct(outside).await.unwrap_err().code, "bad_request");
}

#[tokio::test(start_paused = true)]
async fn reading_moves_nothing_and_needs_no_press() {
    let b = Bench::ready(scrambled("R U")).await;
    let reading = b.machine.read().await.unwrap();
    assert_eq!(reading.cube, Some(scrambled("R U").to_string()));
    assert_eq!(b.machine.snapshot().cube, reading.cube);
    assert!(b.machine.frames().is_some());
    assert!(
        !b.rig.truth().commands.iter().any(|c| matches!(c, ToPico::StartRun { .. } | ToPico::Jog { .. }))
    );
}

// Starting.

#[tokio::test(start_paused = true)]
async fn tap_solves_and_hold_scrambles() {
    let mut b = Bench::ready(scrambled("R U F")).await;
    assert!(matches!(b.press(Press::Tap).await.action, Action::Solve));
    assert!(b.truth().is_solved());
    b.rig.press(Press::HoldReached);
    assert!(matches!(b.press(Press::Hold).await.action, Action::Scramble { .. }));
    assert!(!b.truth().is_solved());
    b.rig.press(Press::Stuck);
    wait(2000).await;
    assert!(b.machine.snapshot().run.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_web_action_waits_for_a_tap() {
    let mut b = Bench::ready(Cube::solved()).await;
    let waiting = b.machine.act(turns("R")).await.unwrap().unwrap();
    assert_eq!(waiting.ms_left, 30_000);
    wait(10_000).await;
    assert_eq!(b.rig.truth().activities.last(), Some(&Activity::WaitingForStart));
    assert!((19_000..=20_000).contains(&b.machine.snapshot().waiting.unwrap().ms_left));
    let run = b.press(Press::Tap).await;
    assert!(matches!(run.action, Action::Turns { .. }));
    assert!(b.machine.snapshot().waiting.is_none());
}

#[tokio::test(start_paused = true)]
async fn waiting_ends_after_30_seconds() {
    let mut b = Bench::ready(scrambled("F")).await;
    b.machine.act(turns("R")).await.unwrap();
    wait(29_800).await;
    assert!(b.machine.snapshot().waiting.is_some());
    wait(400).await;
    assert!(b.machine.snapshot().waiting.is_none());
    assert_eq!(b.rig.truth().activities.last(), Some(&Activity::Idle));
    // A later tap is an ordinary one.
    assert!(matches!(b.press(Press::Tap).await.action, Action::Solve));
}

#[tokio::test(start_paused = true)]
async fn a_hold_cancels_what_was_waiting() {
    let mut b = Bench::ready(Cube::solved()).await;
    b.machine.act(turns("R")).await.unwrap();
    assert!(matches!(b.press(Press::Hold).await.action, Action::Scramble { .. }));
    assert!(b.machine.snapshot().waiting.is_none());
}

#[tokio::test(start_paused = true)]
async fn opening_the_lid_or_stop_cancels_what_was_waiting() {
    let b = Bench::ready(Cube::solved()).await;
    b.machine.act(turns("R")).await.unwrap();
    b.rig.open();
    wait(60).await;
    assert!(b.machine.snapshot().waiting.is_none());
    let b = Bench::ready(Cube::solved()).await;
    b.machine.act(turns("R")).await.unwrap();
    b.machine.stop().await;
    assert!(b.machine.snapshot().waiting.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_web_start_warns_for_a_second_and_a_press_does_not() {
    let mut b = Bench::armed(scrambled("R")).await;
    let started = Instant::now();
    b.run(Action::Solve).await;
    assert!(started.elapsed().as_millis() >= 1000);
    assert!(b.rig.truth().activities.contains(&Activity::AboutToMove));

    let mut b = Bench::ready(scrambled("R")).await;
    let started = Instant::now();
    b.press(Press::Tap).await;
    assert!(started.elapsed().as_millis() < 500);
    assert!(!b.rig.truth().activities.contains(&Activity::AboutToMove));
}

#[tokio::test(start_paused = true)]
async fn with_no_arm_time_every_web_action_waits() {
    let mut b = Bench::armed(scrambled("R")).await;
    b.set("safety.arm_minutes", 0.into()).await.unwrap();
    assert!(b.machine.act(Action::Solve).await.unwrap().is_some());
    assert_eq!(b.press(Press::Tap).await.outcome, Outcome::Done);
    let endless = Action::Endurance { rounds: Some(2), minutes: None };
    assert_eq!(b.machine.act(endless).await.unwrap_err().code, "arm_too_short");
}

#[tokio::test(start_paused = true)]
async fn two_runs_never_overlap() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Pause(1));
    b.machine.act(Action::Solve).await.unwrap();
    assert_eq!(b.machine.act(turns("R")).await.unwrap_err().code, "busy");
    assert_eq!(b.machine.read().await.unwrap_err().code, "busy");
    wait(1500).await;
    b.rig.press(Press::Tap);
    wait(50).await;
    assert_eq!(b.blocked().as_deref(), Some("busy"));
    b.machine.stop().await;
    b.ended().await;
    wait(1000).await;
    assert!(b.machine.snapshot().run.is_none());
}

// Loading.

#[tokio::test(start_paused = true)]
async fn the_loading_photo_decides_if_a_run_may_start() {
    let b = Bench::open(MemoryStore::calibrated()).await;
    assert_eq!(b.blocked().as_deref(), Some("lid_open"));
    assert!(b.rig.truth().lit);
    b.rig.close();
    wait(100).await;
    assert!(!b.rig.truth().lit);
    b.rig.truth().loading = Loading::Unclear;
    b.rig.open();
    wait(1000).await;
    b.rig.truth().loading = Loading::Empty;
    b.rig.close();
    wait(100).await;
    let unseen = b.machine.act(Action::Solve).await.unwrap_err();
    assert_eq!(unseen.code, "loading_not_seen");

    b.rig.open();
    wait(1000).await;
    b.rig.close();
    wait(60).await;
    assert_eq!(b.blocked().as_deref(), Some("no_cube"));

    b.rig.open();
    b.rig.put_cube(Cube::solved());
    b.rig.truth().loading = Loading::Wrong { at: Face::R, found: Face::B };
    wait(1000).await;
    b.rig.close();
    wait(60).await;
    let wrong = b.machine.act(Action::Solve).await.unwrap_err();
    assert_eq!(wrong.code, "loaded_wrong");
    assert!(wrong.message.contains("right side is blue and should be red"), "{}", wrong.message);
}

#[tokio::test(start_paused = true)]
async fn the_last_clear_loading_photo_counts() {
    let b = Bench::open(MemoryStore::calibrated()).await;
    b.rig.put_cube(Cube::solved());
    wait(1000).await;
    // The lever and a hand hide the caps while closing.
    b.rig.truth().loading = Loading::Unclear;
    wait(1000).await;
    b.rig.close();
    wait(60).await;
    assert_eq!(b.blocked(), None);
    // It doesn't count for the next cube.
    b.rig.open();
    wait(1000).await;
    b.rig.close();
    wait(60).await;
    assert_eq!(b.blocked().as_deref(), Some("loading_not_seen"));
}

#[tokio::test(start_paused = true)]
async fn the_lights_go_off_after_two_minutes_of_loading() {
    let b = Bench::open(MemoryStore::calibrated()).await;
    let asked = b.rig.truth().commands.iter().any(|c| matches!(c, ToPico::Lights { ms: 119_000..=120_000 }));
    assert!(asked);
    wait(121_000).await;
    b.rig.put_cube(Cube::solved());
    wait(2000).await;
    b.rig.close();
    wait(60).await;
    assert_eq!(b.blocked().as_deref(), Some("loading_not_seen"));
}

#[tokio::test(start_paused = true)]
async fn blocked_says_why_and_what_to_do() {
    let b = Bench::ready(Cube::solved()).await;
    b.rig.camera(CameraId::Lower, false);
    wait(60).await;
    assert_eq!(b.blocked().as_deref(), Some("camera_missing"));
    b.rig.camera(CameraId::Lower, true);
    b.rig.red_button(true);
    wait(60).await;
    assert_eq!(b.blocked().as_deref(), Some("no_power"));
    b.rig.red_button(false);
    wait(60).await;
    assert_eq!(b.blocked().as_deref(), Some("needs_lid"));
    b.rig.status(|s| (s.safety, s.ring) = (SafetyState::SwitchStuck, Ring::Red));
    wait(60).await;
    let p = b.machine.snapshot().machine.blocked.unwrap();
    assert_eq!(p.code, "switch_stuck");
    assert!(p.fix.unwrap().starts_with("Unplug the machine now"));
    assert_eq!(b.machine.health().camera_restarts, 1);
}

#[tokio::test(start_paused = true)]
async fn a_press_that_cannot_run_shows_red() {
    let b = Bench::ready(Cube::solved()).await;
    b.rig.camera(CameraId::Top, false);
    b.rig.press(Press::Tap);
    wait(500).await;
    assert!(b.machine.snapshot().run.is_none());
    assert_eq!(b.rig.truth().activities.last(), Some(&Activity::Failed));
}

// Endurance.

#[tokio::test(start_paused = true)]
async fn endurance_scrambles_solves_and_rests() {
    let mut b = Bench::armed(Cube::solved()).await;
    let started = Instant::now();
    let run = b.run(Action::Endurance { rounds: Some(3), minutes: None }).await;
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Done, "heat_check"));
    // Two rests between three rounds.
    assert!((20..40).contains(&started.elapsed().as_secs()));
    let m = b.store.memory();
    let children: Vec<_> = m.runs.iter().filter(|r| r.summary.part_of == Some(run.id)).collect();
    assert_eq!(children.len(), 6);
    assert!(children.iter().all(|r| r.summary.outcome == Outcome::Done));
    assert_eq!(run.turns, children.iter().map(|r| r.summary.turns).sum::<u32>());
}

#[tokio::test(start_paused = true)]
async fn endurance_ends_on_time_and_at_the_first_failure() {
    let mut b = Bench::armed(Cube::solved()).await;
    let started = Instant::now();
    let run = b.run(Action::Endurance { rounds: None, minutes: Some(1) }).await;
    assert_eq!(run.outcome, Outcome::Done);
    assert!((60..90).contains(&started.elapsed().as_secs()));

    b.set("run.retries", 0.into()).await.unwrap();
    b.rig.truth().slips_above = 10.0;
    let run = b.run(Action::Endurance { rounds: Some(5), minutes: None }).await;
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Wrong, "wrong_result"));
    let b = Bench::armed(Cube::solved()).await;
    let nothing = Action::Endurance { rounds: None, minutes: None };
    assert_eq!(b.machine.act(nothing).await.unwrap_err().code, "bad_request");
}

// Planning without moving.

#[tokio::test(start_paused = true)]
async fn previews_show_the_plan_and_mistakes() {
    let b = Bench::ready(scrambled("R")).await;
    let scramble = b.machine.preview(Action::Scramble { cube: None }).await.unwrap();
    assert!(scramble.steps.is_empty() && scramble.start.is_none() && scramble.goal.is_some());
    assert_eq!(scramble.scramble.unwrap().split(' ').count(), 3);
    b.machine.read().await.unwrap();
    let solve = b.machine.preview(Action::Solve).await.unwrap();
    assert_eq!(solve.steps, [["R'"]]);
    assert_eq!(solve.estimated_ms, Some(275));
    let rotated = b.machine.preview(turns("x2 R")).await.unwrap();
    assert!(rotated.note.unwrap().contains("yellow on top and blue in front"));

    let mistake = b.machine.preview(turns("R U Q")).await.unwrap_err();
    assert_eq!(mistake.code, "bad_notation");
    assert_eq!(b.machine.mistake("R U Q"), Some(4));
    let mut twice = Cube::solved();
    twice.0[0] = Face::R;
    let bad = b.machine.preview(Action::SetState { cube: twice.to_string() }).await.unwrap_err();
    assert_eq!(bad.code, "impossible_cube");
    assert_eq!(b.machine.preview(Action::SetState { cube: "UU".into() }).await.unwrap_err().code, "bad_cube");
    assert_eq!(b.machine.preview(Action::Pattern { id: "x".into() }).await.unwrap_err().code, "not_found");
    assert_eq!(b.machine.preview(turns(" ")).await.unwrap_err().code, "no_turns");
}
