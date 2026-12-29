//! Whole runs on the pretend machine.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::{Bench, code, kind, scrambled, turns, wait};
use tokio::time::Instant;
use twist_api::{
    Action, CameraId, Event, Outcome, Press, Ring, SafetyState, Stage, StickerCorrection, StopReason,
};
use twist_cube::{Cube, Face};
use twist_machine::brains::{Planner, Seen};
use twist_machine::fakes::{FakePlanner, Looseness, MemoryStore, Trouble};
use twist_machine::orientation::Orientation;
use twist_protocol::{MAX_STEPS, Refusal, ToPico};
use twist_types::Activity;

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

/// All 24 ways to put a cube in.
fn every_way() -> impl Iterator<Item = Orientation> {
    Orientation::all().filter_map(|(up, front)| Orientation::new(up, front))
}

#[tokio::test(start_paused = true)]
async fn a_cube_may_be_put_in_any_way_round() {
    let mut b = Bench::armed(Cube::solved()).await;
    for way in every_way() {
        let start = scrambled("R U2 F'");
        b.rig.open();
        b.rig.put_cube_as(start, way);
        wait(1200).await;
        b.rig.close();
        b.arm().await;
        let shown = b.machine.snapshot().orientation;
        assert_eq!(shown, Some(way.to_api()));

        let solve = b.run(Action::Solve).await;
        assert_eq!((solve.outcome, solve.turns), (Outcome::Done, 3), "{shown:?}");
        assert!(b.rig.truth().in_hand().unwrap().is_solved(), "{shown:?}");
        b.run(Action::SetScramble { text: "F R".into() }).await;
        assert_eq!(b.rig.truth().in_hand(), Some(scrambled("F R")), "{shown:?}");
        b.run(Action::Pattern { id: "stripes".into() }).await;
        assert_eq!(b.rig.truth().in_hand(), Some(FakePlanner.patterns()[0].cube), "{shown:?}");
        b.run(Action::SetState { cube: scrambled("B2 L").to_string() }).await;
        assert_eq!(b.rig.truth().in_hand(), Some(scrambled("B2 L")), "{shown:?}");

        // A previewed scramble is the one that comes out.
        let plan = b.machine.preview(Action::Scramble { cube: None }).await.unwrap();
        assert_eq!(plan.start, Some(scrambled("B2 L").to_string()));
        b.run(plan.action).await;
        assert_eq!(b.rig.truth().in_hand().map(|c| c.to_string()), plan.goal, "{shown:?}");
        assert_eq!(scrambled(&plan.scramble.unwrap()).to_string(), plan.goal.unwrap());

        // Just turning the motor on the right is the same motor, whatever its color.
        let before = b.truth();
        b.run(turns("R")).await;
        assert_eq!(b.truth(), before.turned(FakePlanner.parse("R").unwrap().turns));
    }
    b.machine.flush().await;
    let m = b.store.memory();
    let first = &m.runs[0];
    let way = every_way().next().unwrap();
    assert_eq!(first.orientation, Some(way.to_api()));
    assert_eq!(first.start, Some(scrambled("R U2 F'").to_string()));
}

#[tokio::test(start_paused = true)]
async fn the_orientation_comes_before_what_depends_on_it() {
    let mut b = Bench::ready(scrambled("R")).await;
    b.machine.read().await.unwrap();
    b.events = b.machine.subscribe().1;
    let way = Orientation::new(Face::R, Face::D).unwrap();
    b.rig.open();
    b.rig.put_cube_as(scrambled("R"), way);
    wait(1200).await;
    b.rig.close();
    wait(60).await;
    let now = b.machine.snapshot();
    assert_eq!((now.orientation, now.cube, now.reading.is_none()), (Some(way.to_api()), None, true));
    let reading = b.machine.read().await.unwrap();
    // Stickers have their own color. The cube is relative to the machine.
    assert_eq!(reading.stickers[4].color, Some(Face::R));
    assert_eq!(reading.cube, Some(b.truth().to_string()));
    let mut order = Vec::new();
    while let Ok(event) = b.events.try_recv() {
        match event {
            Event::Orientation(o) => order.push(if o.is_some() { "way" } else { "no way" }),
            Event::Cube(c) => order.push(if c.is_some() { "cube" } else { "no cube" }),
            Event::Reading(_) => order.push("reading"),
            _ => {}
        }
    }
    assert_eq!(order, ["way", "no cube", "reading", "cube"]);

    b.rig.open();
    b.rig.truth().loading = Seen::Empty;
    wait(600).await;
    assert_eq!(b.machine.snapshot().orientation, None);
}

#[tokio::test(start_paused = true)]
async fn caps_that_look_alike_only_bring_a_notice() {
    let mut b = Bench::ready(Cube::solved()).await;
    let way = Orientation::new(Face::D, Face::R).unwrap();
    b.set("load_orientation", "yellow_red".into()).await.unwrap();
    b.rig.open();
    b.rig.put_cube_as(scrambled("R U"), way);
    b.rig.truth().loading = Seen::SameCaps;
    wait(1200).await;
    b.rig.close();
    b.arm().await;
    let now = b.machine.snapshot();
    assert_eq!((now.orientation, b.blocked()), (Some(way.to_api()), None));
    let notice = now.machine.notice.unwrap();
    assert_eq!(notice.code, "same_caps");
    assert!(notice.fix.unwrap().contains("yellow is on top and red in front"));
    assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
    assert!(b.rig.truth().in_hand().unwrap().is_solved());
    // The setting means nothing for a cube that shows how it lies.
    b.load(scrambled("F")).await;
    let now = b.machine.snapshot();
    assert_eq!(now.orientation, Some(Orientation::default().to_api()));
    assert!(now.machine.notice.is_none());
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
    // The repeat looks after every step, so its steps come one by one.
    assert_eq!(speeds, [720.0, 360.0, 360.0, 360.0]);
}

#[tokio::test(start_paused = true)]
async fn a_jam_stops_at_once_until_somebody_has_looked() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Jam(2));
    let run = b.run(Action::Solve).await;
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Failed, "jam"));
    let p = run.problem.unwrap();
    assert!(p.fix.unwrap().contains("look for loose pieces"), "{}", p.message);
    let starts = b.rig.truth().commands.iter().filter(|c| matches!(c, ToPico::StartRun { .. })).count();
    assert_eq!(starts, 1);
    assert_eq!(b.blocked().as_deref(), Some("jam"));
    assert_eq!(b.machine.act(Action::Solve).await.unwrap_err().code, "jam");
    b.load(scrambled("R")).await;
    assert_eq!(b.blocked(), None);
}

/// What the Pico was told to do after the first run began, in short.
fn moves(b: &Bench) -> Vec<&'static str> {
    let commands = b.rig.truth().commands.clone();
    let all = commands.iter().filter_map(|c| match c {
        ToPico::StartRun { .. } => Some("run"),
        ToPico::Jog { .. } => Some("jog"),
        ToPico::ConfirmSquare => Some("square"),
        _ => None,
    });
    let mut all: Vec<_> = all.collect();
    all.dedup_by(|a, b| a == b && *a == "jog");
    all
}

#[tokio::test(start_paused = true)]
async fn new_tips_get_a_look_after_every_step_until_they_have_proven_themselves() {
    for store in [MemoryStore::calibrated(), MemoryStore::with_corner_tips()] {
        let long = "R U F R U F";
        let mut store = store;
        {
            let mut m = store.memory();
            let sets = &mut m.calibration.as_mut().unwrap().sets;
            (sets.claw.good_runs, sets.corner.good_runs) = (0, 0);
        }
        let mut b = Bench::open(std::mem::take(&mut store)).await;
        b.load(Cube::solved()).await;
        b.arm().await;
        let mut starts = Vec::new();
        for _ in 0..4 {
            b.rig.truth().commands.clear();
            assert_eq!(b.run(turns(long)).await.outcome, Outcome::Done);
            starts.push(moves(&b).len());
        }
        assert_eq!(starts, [6, 6, 6, 1]);
        // One problem, and trust has to be earned again.
        b.rig.truth().troubles.push_back(Trouble::Slip(3));
        assert_eq!(b.run(turns(long)).await.outcome, Outcome::Done);
        b.rig.truth().commands.clear();
        b.run(turns(long)).await;
        assert_eq!(moves(&b).len(), 6);
    }
}

/// Corner tips that nobody has used or measured yet, with the usual slack.
async fn new_corner_tips(start: Cube) -> Bench {
    let store = MemoryStore::with_corner_tips();
    {
        let mut m = store.memory();
        let set = &mut m.calibration.as_mut().unwrap().sets.corner;
        (set.good_runs, set.slack) = (0, None);
    }
    let b = Bench::open(store).await;
    b.rig.truth().loose = Looseness { hub: 2.0, finger: 6.0, ring: true };
    b.load(start).await;
    b.arm().await;
    b.rig.truth().commands.clear();
    b
}

#[tokio::test(start_paused = true)]
async fn a_lagging_face_is_carried_nudged_or_found_again() {
    // Up to 3 degrees, the next face can turn.
    let mut b = new_corner_tips(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Lag(0, 2.5));
    assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
    assert_eq!(moves(&b), ["run", "run", "run"]);

    // A little more, and it gets a push.
    let mut b = new_corner_tips(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Lag(0, -4.0));
    let run = b.run(Action::Solve).await;
    assert_eq!((run.outcome, run.turns), (Outcome::Done, 3), "{:?}", run.problem);
    assert_eq!(moves(&b)[..3], ["run", "jog", "run"]);

    // Beyond 5 degrees, square is found again before anything else turns.
    let mut b = new_corner_tips(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Lag(0, 8.0));
    let run = b.run(Action::Solve).await;
    assert_eq!(run.outcome, Outcome::Done, "{:?}", run.problem);
    assert_eq!(moves(&b)[..5], ["run", "jog", "square", "jog", "run"]);
    assert!(b.truth().is_solved());
}

/// What the last run wrote into its log.
async fn log(b: &Bench) -> Vec<String> {
    b.machine.flush().await;
    b.store.memory().runs.last().unwrap().log.iter().map(|l| l.text.clone()).collect()
}

fn says(log: &[String], text: &str) -> bool {
    log.iter().any(|l| l.contains(text))
}

#[tokio::test(start_paused = true)]
async fn slack_that_has_changed_is_measured_again_and_the_run_goes_on() {
    let mut b = new_corner_tips(scrambled("R U F")).await;
    // With this much slack the return is too long, so the first tip stays off square.
    b.rig.truth().loose = Looseness { hub: 3.0, finger: 5.0, ring: false };
    let run = b.run(Action::Solve).await;
    let log = log(&b).await;
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Done, ""), "{log:#?}");
    assert!(b.truth().is_solved() && says(&log, "The slack has changed"), "{log:#?}");
    // The next run needs no repair.
    let run = b.run(turns("R U F")).await;
    assert_eq!((run.outcome, run.turns), (Outcome::Done, 3));
    assert!(!says(&self::log(&b).await, "isn't square"));
}

/// Makes these tips and their speed count as proven, or not.
async fn with_good_speed(good_speed: f32, start: Cube) -> Bench {
    let store = MemoryStore::calibrated();
    store.memory().calibration.as_mut().unwrap().sets.claw.good_speed = good_speed;
    let b = Bench::open(store).await;
    b.load(start).await;
    b.arm().await;
    b.rig.truth().commands.clear();
    b
}

fn speeds(b: &Bench) -> Vec<f32> {
    let commands = b.rig.truth().commands.clone();
    let speed = |c: &ToPico| if let ToPico::LoadRun { speed, .. } = c { Some(speed.speed) } else { None };
    commands.iter().filter_map(speed).collect()
}

const LONG: &str = "R U F R U F";

#[tokio::test(start_paused = true)]
async fn the_first_steps_at_a_new_speed_get_a_look() {
    let mut b = with_good_speed(500.0, Cube::solved()).await;
    b.run(turns(LONG)).await;
    assert_eq!(moves(&b), ["run"; 4], "three steps alone, then the rest");
    b.rig.truth().commands.clear();
    b.run(turns(LONG)).await;
    assert_eq!(moves(&b), ["run"]);
}

#[tokio::test(start_paused = true)]
async fn after_a_miss_the_next_runs_are_slower_until_enough_went_well() {
    let mut b = Bench::armed(Cube::solved()).await;
    b.rig.truth().troubles.push_back(Trouble::Slip(5));
    assert_eq!(b.run(turns(LONG)).await.outcome, Outcome::Done);
    for n in 0..11 {
        b.rig.truth().commands.clear();
        let run = b.run(turns(LONG)).await;
        assert_eq!((run.outcome, code(&run.problem)), (Outcome::Done, ""));
        let (speed, profile) =
            if n < 10 { (504.0, "Careful, held to 504 °/s") } else { (567.0, "Careful, held to 567 °/s") };
        assert!(speeds(&b).iter().all(|s| (s - speed).abs() < 0.1), "run {n}: {:?}", speeds(&b));
        assert_eq!(run.profile, profile, "run {n}");
        assert!(b.machine.snapshot().machine.notice.is_none());
    }
    assert_eq!(b.machine.snapshot().settings.values["motion.profile"], "Careful");
}

#[tokio::test(start_paused = true)]
async fn the_colors_follow_only_what_a_run_has_proven() {
    // The pretend reader moves this number a little each time.
    let learned = |b: &Bench| b.store.memory().calibration.as_ref().unwrap().vision.references[0][0];
    let mut b = Bench::armed(scrambled("R U F")).await;
    let before = learned(&b);
    b.run(Action::Solve).await;
    b.machine.flush().await;
    let after = learned(&b);
    assert!((after - before - 0.002).abs() < 1e-5, "the first and the last pictures count");

    b.rig.truth().troubles.push_back(Trouble::Stop(1, StopReason::Requested));
    b.run(turns("R U")).await;
    b.arm().await;
    b.machine.read().await.unwrap();
    b.rig.truth().troubles.extend([Trouble::Slip(0); 20]);
    assert_eq!(b.run(turns("R")).await.outcome, Outcome::Wrong);
    b.machine.flush().await;
    assert_eq!(learned(&b), after, "neither a stop, nor a reading, nor a wrong result proves anything");
}

#[tokio::test(start_paused = true)]
async fn no_text_about_a_run_asks_for_calibration() {
    use twist_machine::problem as p;
    let all = [
        p::jam(Face::R),
        p::look_inside(),
        p::loose_tip(Face::R),
        p::motor_slips(Face::R),
        p::wrong_result(3),
        p::square_not_found(),
        p::finding_square(true),
        p::finding_square(false),
        p::link_error(&twist_machine::hardware::LinkError::Refused(Refusal::SquareUnknown)),
    ];
    for p in all {
        let text = format!("{} {}", p.message, p.fix.unwrap_or_default());
        assert!(!text.contains("Calibrat") && !text.contains(" step"), "{text}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_lights_stay_on_for_the_whole_run() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.rig.truth().light_log.clear();
    b.run(Action::Solve).await;
    wait(60).await;
    {
        let t = b.rig.truth();
        // Two pictures and three steps.
        assert_eq!(t.light_log, [true; 5]);
        assert!(!t.lit);
    }
    for end in ["stop", "lid"] {
        let mut b = Bench::armed(scrambled("R U F")).await;
        b.rig.truth().troubles.push_back(Trouble::Pause(1));
        b.machine.act(Action::Solve).await.unwrap();
        wait(30_000).await;
        assert!(b.rig.truth().lit, "still turning");
        // They would go out by themselves soon.
        let longest = b
            .rig
            .truth()
            .commands
            .iter()
            .filter_map(|c| match c {
                ToPico::Lights { ms } => Some(*ms),
                _ => None,
            })
            .max();
        assert_eq!(longest, Some(10_000).max(longest.filter(|ms| *ms > 100_000)));
        if end == "stop" {
            b.machine.stop().await
        } else {
            b.rig.open()
        }
        b.ended().await;
        if end == "lid" {
            b.rig.close();
        }
        wait(500).await;
        assert!(!b.rig.truth().lit, "{end}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_lights_may_rest_with_the_machine() {
    let mut b = Bench::armed(Cube::solved()).await;
    b.set("endurance.rest_s", 60.into()).await.unwrap();
    b.machine.act(Action::Endurance { rounds: Some(2), minutes: None }).await.unwrap();
    while b.machine.snapshot().run.is_none_or(|r| r.stage != Stage::Rest) {
        wait(50).await;
    }
    wait(100).await;
    assert!(!b.rig.truth().lit);
    b.rig.truth().light_log.clear();
    assert_eq!(b.ended().await.outcome, Outcome::Done);
    assert!(b.rig.truth().light_log.iter().all(|lit| *lit));
}

#[tokio::test(start_paused = true)]
async fn gives_up_after_the_last_repeat() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.set("run.retries", 1.into()).await.unwrap();
    b.rig.truth().troubles.extend([Trouble::Slip(0); 20]);
    let run = b.run(Action::Solve).await;
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Wrong, "wrong_result"));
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
        (StopReason::StartPressed, "stopped"),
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
    for halfway in [31.0, -31.0, 44.5, -44.5, 20.0] {
        let mut b = Bench::armed(scrambled("R U F")).await;
        b.rig.truth().troubles.push_back(Trouble::Stop(1, StopReason::Requested));
        b.run(Action::Solve).await;
        b.rig.truth().twist(Face::B, halfway);
        b.rig.truth().twist(Face::F, -8.0);
        assert!(!b.machine.snapshot().machine.square_known);
        let mut events = b.machine.subscribe().1;
        let run = b.press(Press::Tap).await;
        let mut notices = Vec::new();
        while let Ok(event) = events.try_recv() {
            if let Event::Machine(m) = event {
                notices.extend(m.notice.map(|n| n.code));
            }
        }
        notices.dedup();
        assert_eq!(notices, ["finding_square"]);
        assert!(b.machine.snapshot().machine.notice.is_none());
        assert_eq!(run.outcome, Outcome::Done, "{:?}", run.problem);
        assert!(b.truth().is_solved());
        assert!(b.rig.truth().shafts.iter().all(|s| s.motor.abs() < 1.0 && s.face.abs() < 1.0));
        assert!(b.rig.truth().commands.contains(&ToPico::ConfirmSquare));
    }
}

#[tokio::test(start_paused = true)]
async fn a_crooked_tip_is_straightened_before_turning() {
    let mut b = Bench::armed(scrambled("R")).await;
    b.rig.truth().twist(Face::L, 9.0);
    let run = b.run(Action::Solve).await;
    assert_eq!(run.outcome, Outcome::Done);
    let commands = b.rig.truth().commands.clone();
    let at = |f: fn(&ToPico) -> bool| commands.iter().position(f).unwrap();
    let straightened = at(|c| matches!(c, ToPico::Jog { face: Face::L, microsteps: ..=-40 }));
    assert!(straightened < at(|c| matches!(c, ToPico::StartRun { .. })));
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
async fn a_choice_from_the_touchscreen_waits_for_start_even_while_armed() {
    let mut b = Bench::armed(scrambled("R")).await;
    b.machine.choose(Action::Solve).await.unwrap();
    wait(5000).await;
    let now = b.machine.snapshot();
    assert!(now.run.is_none() && now.last_run.is_none(), "it started by itself");
    assert!((24_000..=25_000).contains(&now.waiting.unwrap().ms_left));
    assert_eq!(b.rig.truth().activities.last(), Some(&Activity::WaitingForStart));
    assert!(!b.truth().is_solved());

    let run = b.press(Press::Tap).await;
    assert_eq!((kind(&run.action), run.outcome), ("solve", Outcome::Done));
    assert!(b.truth().is_solved() && b.machine.snapshot().waiting.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_choice_from_the_touchscreen_lapses_after_30_seconds() {
    let mut b = Bench::armed(scrambled("F")).await;
    b.machine.choose(turns("R")).await.unwrap();
    wait(29_800).await;
    assert!(b.machine.snapshot().waiting.is_some());
    wait(400).await;
    assert!(b.machine.snapshot().waiting.is_none());
    assert_eq!(kind(&b.press(Press::Tap).await.action), "solve");
}

#[tokio::test(start_paused = true)]
async fn a_choice_lapses_when_the_lid_opens() {
    let b = Bench::armed(Cube::solved()).await;
    b.machine.choose(turns("R")).await.unwrap();
    b.rig.open();
    wait(60).await;
    assert!(b.machine.snapshot().waiting.is_none());
}

/// Reading the cube without a run keeps the machine busy, but a lid is a lid.
#[tokio::test(start_paused = true)]
async fn a_choice_lapses_when_the_lid_opens_and_closes_during_a_reading() {
    let b = Bench::armed(Cube::solved()).await;
    b.machine.choose(turns("R")).await.unwrap();
    let machine = b.machine.clone();
    let reading = tokio::spawn(async move { machine.read().await });
    wait(5).await;
    assert!(b.machine.snapshot().waiting.is_some());
    b.rig.open();
    b.rig.close();
    let _ = reading.await.unwrap();
    wait(100).await;
    assert!(b.machine.snapshot().waiting.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_choice_lapses_after_any_stop() {
    let reasons =
        [StopReason::LoopOpened, StopReason::PowerLost, StopReason::DriverFault, StopReason::Requested];
    for reason in reasons {
        let b = Bench::armed(Cube::solved()).await;
        b.machine.choose(turns("R")).await.unwrap();
        // Over before the next regular status, so only the stop itself shows it.
        b.rig.stop(reason);
        wait(100).await;
        assert!(b.machine.snapshot().waiting.is_none(), "{reason:?}");
    }
    let b = Bench::armed(Cube::solved()).await;
    b.machine.choose(turns("R")).await.unwrap();
    b.machine.stop().await;
    assert!(b.machine.snapshot().waiting.is_none());
    let b = Bench::armed(Cube::solved()).await;
    b.machine.choose(turns("R")).await.unwrap();
    b.rig.link(false);
    wait(100).await;
    assert!(b.machine.snapshot().waiting.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_choice_can_wait_for_the_press_that_clears_a_stop() {
    let mut b = Bench::armed(scrambled("R")).await;
    b.rig.stop(StopReason::Requested);
    wait(100).await;
    b.machine.choose(Action::Solve).await.unwrap();
    wait(5000).await;
    assert!(b.machine.snapshot().waiting.is_some());
    assert_eq!(b.press(Press::Tap).await.outcome, Outcome::Done);
}

#[tokio::test(start_paused = true)]
async fn the_latest_choice_counts_wherever_it_was_made() {
    let mut b = Bench::ready(scrambled("R")).await;
    b.machine.act(turns("U")).await.unwrap();
    b.machine.choose(Action::Solve).await.unwrap();
    assert_eq!(kind(&b.machine.snapshot().waiting.unwrap().action), "solve");
    b.machine.act(turns("U")).await.unwrap();
    assert_eq!(kind(&b.machine.snapshot().waiting.unwrap().action), "turns");

    // While armed, one from the web page starts at once, and nothing waits any more.
    b.arm().await;
    b.machine.choose(Action::Solve).await.unwrap();
    assert_eq!(kind(&b.run(turns("U")).await.action), "turns");
    assert!(b.machine.snapshot().waiting.is_none());
}

#[tokio::test(start_paused = true)]
async fn cancel_drops_what_waits_and_leaves_a_run_alone() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.machine.choose(turns("R")).await.unwrap();
    b.machine.cancel().await;
    assert!(b.machine.snapshot().waiting.is_none());
    assert_eq!(b.rig.truth().activities.last(), Some(&Activity::Idle));

    b.machine.act(Action::Solve).await.unwrap();
    wait(1500).await;
    b.machine.cancel().await;
    assert_eq!(b.ended().await.outcome, Outcome::Done);
}

#[tokio::test(start_paused = true)]
async fn a_result_shows_until_the_lid_opens() {
    let mut b = Bench::armed(scrambled("R")).await;
    b.machine.act(Action::Solve).await.unwrap();
    wait(500).await;
    let during = b.machine.snapshot();
    assert!((400..=500).contains(&during.run_ms.unwrap()) && !during.just_ended);
    b.ended().await;
    let after = b.machine.snapshot();
    assert!(after.run_ms.is_none() && after.just_ended);
    b.rig.open();
    wait(100).await;
    b.rig.close();
    wait(100).await;
    assert!(!b.machine.snapshot().just_ended);
}

#[tokio::test(start_paused = true)]
async fn one_setting_changes_only_while_nothing_goes_on() {
    let mut b = Bench::armed(scrambled("R U F")).await;
    let set = |b: &Bench, key, value: &str| {
        let (machine, value) = (b.machine.clone(), serde_json::json!(value));
        async move { machine.set(key, value).await.map(|s| s.version).map_err(|p| p.code) }
    };
    let before = b.machine.snapshot().settings.version;
    assert_eq!(set(&b, "motion.profile", "Fast").await, Ok(before + 1));
    assert_eq!(set(&b, "motion.profile", "Warp").await, Err("invalid_setting".into()));

    b.machine.act(Action::Solve).await.unwrap();
    wait(100).await;
    assert_eq!(set(&b, "motion.profile", "Careful").await, Err("busy".into()));
    assert_eq!(set(&b, "tips", "corner").await, Err("busy".into()));
    let run = b.ended().await;
    assert_eq!((run.outcome, run.profile.as_str()), (Outcome::Done, "Fast"));
    assert_eq!(set(&b, "tips", "corner").await, Ok(before + 2));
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
    b.rig.truth().loading = Seen::Unclear;
    b.rig.open();
    wait(1000).await;
    b.rig.close();
    wait(200).await;
    b.rig.truth().loading = Seen::Empty;
    let unseen = b.machine.act(Action::Solve).await.unwrap_err();
    assert_eq!(unseen.code, "loading_not_seen");

    b.rig.open();
    wait(1000).await;
    b.rig.close();
    wait(60).await;
    assert_eq!(b.blocked().as_deref(), Some("no_cube"));

    // Closing the lid too soon isn't a reason to refuse, if one more photo shows the cube.
    b.rig.truth().loading = Seen::Unclear;
    b.rig.open();
    b.rig.put_cube(Cube::solved());
    b.rig.close();
    wait(200).await;
    assert_eq!(b.blocked(), None);
}

#[tokio::test(start_paused = true)]
async fn a_hand_in_the_way_until_the_end_refuses() {
    let b = Bench::open(MemoryStore::calibrated()).await;
    b.rig.put_cube(Cube::solved());
    wait(1000).await;
    // A hand hides the caps in the end, so the cube may have been turned since.
    b.rig.truth().loading = Seen::Unclear;
    wait(1000).await;
    b.rig.close();
    wait(200).await;
    let p = b.machine.act(Action::Solve).await.unwrap_err();
    assert_eq!(p.code, "loading_not_seen");
    assert!(p.fix.unwrap().contains("take your hands out"));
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
    b.rig.motor_fuse(true);
    wait(60).await;
    assert_eq!(b.blocked().as_deref(), Some("no_power"));
    b.rig.motor_fuse(false);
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
    b.rig.truth().troubles.push_back(Trouble::Slip(0));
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

/// The cameras report from threads of their own, while the machine's task looks at them.
#[test]
fn cameras_that_report_all_the_time_never_block_the_machine() {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build();
        runtime.unwrap().block_on(async {
            let b = Bench::ready(Cube::solved()).await;
            let (rig, stop) = (b.rig.clone(), Arc::new(AtomicBool::new(false)));
            let stopped = stop.clone();
            let camera = std::thread::spawn(move || {
                while !stopped.load(Ordering::Relaxed) {
                    rig.camera(CameraId::Top, true);
                }
            });
            for _ in 0..3000 {
                b.rig.status(|_| {});
                tokio::task::yield_now().await;
            }
            stop.store(true, Ordering::Relaxed);
            camera.join().unwrap();
        });
        done.send(()).unwrap();
    });
    let limit = std::time::Duration::from_secs(60);
    finished.recv_timeout(limit).expect("the machine's task hangs");
}
