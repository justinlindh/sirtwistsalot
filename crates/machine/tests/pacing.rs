//! Runs with a clock on the pretend machine: given times, repeated solves, and runs that wait to be begun.

mod common;

use std::time::Duration;

use common::{Bench, code, scrambled, wait};
use tokio::time::Instant;
use twist_api::{Action, Event, Outcome, RepeatPace, Stage, Tips};
use twist_cube::Cube;
use twist_machine::Early;
use twist_machine::calibration::PROVEN;
use twist_machine::fakes::Trouble;
use twist_machine::orientation::Orientation;
use twist_protocol::ToPico;
use twist_types::{Activity, Press};

fn solve_in(ms: impl Into<Option<u32>>) -> Action {
    Action::SolveIn { total_ms: ms.into() }
}

fn repeat(scramble: &str, turns: &str, ms: u32, pace: RepeatPace) -> Action {
    Action::Repeat {
        name: "Ada".into(),
        scramble: scramble.into(),
        turns: Some(turns.into()),
        turns_by: None,
        total_ms: Some(ms),
        done_ms: None,
        pace,
    }
}

fn speeds(b: &Bench) -> Vec<f32> {
    let speed = |c: &ToPico| if let ToPico::LoadRun { speed, .. } = c { Some(speed.speed) } else { None };
    b.rig.truth().commands.iter().filter_map(speed).collect()
}

#[tokio::test(start_paused = true)]
async fn a_solve_ends_at_the_given_time() {
    let mut b = Bench::ready(scrambled("R U F")).await;
    for ms in [2_000, 5_000, 90_000, 600_000] {
        b.run(Action::SetScramble { text: "R U F".into() }).await;
        let run = b.run(solve_in(ms)).await;
        assert_eq!((run.outcome, run.turns, code(&run.problem)), (Outcome::Done, 3, ""));
        let clock = run.times.clock.unwrap();
        assert!(clock.ms.abs_diff(ms) <= 2 && !clock.limited, "{clock:?}");
        assert_eq!(clock.wanted_ms, Some(ms));
        assert_eq!(b.rig.truth().activities.last(), Some(&Activity::Solved));
    }
}

#[tokio::test(start_paused = true)]
async fn too_short_a_time_gives_the_real_one_and_says_so() {
    let mut b = Bench::ready(scrambled("R U F")).await;
    let run = b.run(solve_in(100)).await;
    let clock = run.times.clock.unwrap();
    // Three quarter turns at 720 °/s, with 60 ms after the first two.
    assert!(clock.limited && (740..800).contains(&clock.ms), "{clock:?}");

    b.run(Action::SetScramble { text: "R U F".into() }).await;
    let fastest = b.run(solve_in(None)).await.times.clock.unwrap();
    assert!(!fastest.limited && fastest.ms == clock.ms && fastest.wanted_ms.is_none(), "{fastest:?}");
}

#[tokio::test(start_paused = true)]
async fn impossible_times_are_refused() {
    let b = Bench::ready(scrambled("R U F")).await;
    for ms in [0, 900_001] {
        assert_eq!(b.machine.act(solve_in(ms)).await.unwrap_err().code, "bad_request");
    }
}

#[tokio::test(start_paused = true)]
async fn gentle_turns_teach_nothing_about_the_speed() {
    let mut b = Bench::ready(scrambled("R U F R' U' F'")).await;
    let set = |b: &Bench| b.store.memory().calibration.as_ref().unwrap().set(Tips::Claw).clone();
    b.run(Action::Solve).await;
    b.machine.flush().await;
    let before = set(&b);
    for _ in 0..12 {
        b.run(Action::SetScramble { text: "R".into() }).await;
        b.run(solve_in(5_000)).await;
    }
    b.machine.flush().await;
    let after = set(&b);
    assert!(speeds(&b).iter().any(|s| *s < 500.0), "{:?}", speeds(&b));
    assert_eq!((after.easing, after.good_speed), (before.easing, before.good_speed));

    // A motor that misses a slow turn has another problem than the speed.
    b.run(Action::SetScramble { text: "R U F".into() }).await;
    b.rig.truth().troubles.push_back(Trouble::Slip(1));
    let run = b.run(solve_in(5_000)).await;
    assert_eq!(run.outcome, Outcome::Done);
    b.machine.flush().await;
    let after = set(&b);
    assert_eq!((after.easing, after.good_speed), (before.easing, before.good_speed));
    assert!(after.good_runs < PROVEN, "but the tips get a closer look again");
}

#[tokio::test(start_paused = true)]
async fn the_clock_goes_on_through_a_second_try() {
    let mut b = Bench::ready(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Slip(1));
    let run = b.run(solve_in(100)).await;
    assert_eq!(run.outcome, Outcome::Done);
    assert!(b.truth().is_solved());
    let clock = run.times.clock.unwrap();
    assert!(clock.limited && clock.wanted_ms == Some(100), "{clock:?}");
}

/// The stages that everybody sees, with the count and whether the cube still gets its scramble.
fn seen(b: &mut Bench) -> Vec<(Stage, Option<u32>, bool)> {
    let mut stages = Vec::new();
    while let Ok(event) = b.events.try_recv() {
        if let Event::Run(run) = event {
            stages.push((run.stage, run.countdown, run.preparing));
        }
    }
    stages
}

#[tokio::test(start_paused = true)]
async fn a_solve_is_repeated_in_one_go() {
    let mut b = Bench::ready(scrambled("L D")).await;
    let mut events = b.machine.subscribe().1;
    let run = b.run(repeat("R U F", "F' U' U U' R'", 10_000, RepeatPace::Real)).await;
    assert_eq!((run.outcome, run.turns, code(&run.problem)), (Outcome::Done, 5, ""));
    assert!(b.truth().is_solved());
    assert!(run.times.clock.unwrap().ms.abs_diff(10_000) <= 2);
    assert_eq!(b.rig.truth().activities.last(), Some(&Activity::Solved));

    std::mem::swap(&mut b.events, &mut events);
    let stages = seen(&mut b);
    let counts: Vec<_> = stages.iter().filter_map(|(_, count, _)| *count).collect();
    assert_eq!(counts, [3, 2, 1]);
    let first = stages.iter().position(|(.., preparing)| !preparing).unwrap();
    assert!(stages[..first].iter().any(|(stage, ..)| *stage == Stage::Check));
    let after: Vec<_> = stages[first..].iter().map(|(stage, ..)| *stage).collect();
    use Stage::*;
    assert_eq!(after, [Read, Plan, Countdown, Countdown, Countdown, Turn, Check]);

    b.machine.flush().await;
    let m = b.store.memory();
    let [scramble, whole] = &m.runs[..] else { panic!("{} runs", m.runs.len()) };
    assert_eq!(scramble.summary.part_of, Some(whole.summary.id));
    assert_eq!(whole.start, Some(scrambled("R U F").to_string()));
    assert_eq!(whole.steps.len(), 5);
}

#[tokio::test(start_paused = true)]
async fn other_paces_stretch_or_squeeze_it() {
    let mut b = Bench::ready(Cube::solved()).await;
    for (pace, ms) in [(RepeatPace::Quarter, 40_000), (RepeatPace::Double, 5_000)] {
        let run = b.run(repeat("R U F", "F' U' R'", 10_000, pace)).await;
        assert!(run.times.clock.unwrap().ms.abs_diff(ms) <= 2, "{pace:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_machines_own_way_takes_its_own_turns() {
    let mut b = Bench::ready(Cube::solved()).await;
    let own = Action::Repeat {
        name: "Ada".into(),
        scramble: "R U F".into(),
        turns: None,
        turns_by: None,
        total_ms: None,
        done_ms: None,
        pace: RepeatPace::Real,
    };
    let run = b.run(own).await;
    assert_eq!((run.outcome, run.turns), (Outcome::Done, 3));
    assert!(b.truth().is_solved() && run.times.clock.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_repeated_solve_works_any_way_round_and_need_not_end_solved() {
    let mut b = Bench::ready(Cube::solved()).await;
    for (up, front) in Orientation::all() {
        b.rig.open();
        b.rig.put_cube_as(scrambled("L"), Orientation::new(up, front).unwrap());
        wait(1200).await;
        b.rig.close();
        wait(100).await;
        let run = b.run(repeat("R U", "U' F2", 3_000, RepeatPace::Real)).await;
        assert_eq!(run.outcome, Outcome::Done);
        assert_eq!(b.rig.truth().in_hand(), Some(scrambled("R F2")), "{up:?} {front:?}");
    }
    assert_eq!(b.rig.truth().activities.last(), Some(&Activity::Idle));
}

#[tokio::test(start_paused = true)]
async fn a_stop_at_any_moment_ends_all_of_it() {
    // While it scrambles, while it counts, and while it repeats.
    for (when, turned) in [(0, 0), (1_500, 0), (4_500, 1)] {
        let mut b = Bench::ready(scrambled("L D")).await;
        b.rig.truth().troubles.extend(match turned {
            // The first run is the scramble.
            1 => vec![Trouble::Jam(99), Trouble::Pause(1)],
            _ if when == 0 => vec![Trouble::Pause(1)],
            _ => vec![],
        });
        b.machine.act(repeat("R U F", "F' U' R'", 10_000, RepeatPace::Real)).await.unwrap();
        wait(if when == 0 { 200 } else { when }).await;
        b.machine.stop().await;
        let run = b.ended().await;
        assert_eq!((run.outcome, code(&run.problem)), (Outcome::Stopped, "stopped"), "{when}");
        wait(20_000).await;
        assert!(b.machine.snapshot().run.is_none());
        if when > 0 {
            let left = Cube::solved().turned(twist_cube::notation::parse("R U F").unwrap().turns);
            let turns = twist_cube::notation::parse("F'").unwrap().turns;
            assert_eq!(b.truth(), left.turned(turns.into_iter().take(turned)), "{when}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn mistakes_name_the_part_they_are_in() {
    let b = Bench::ready(Cube::solved()).await;
    for (scramble, turns, start) in [("R Q", "R", "Scramble: "), ("R", "R Q", "Turns: ")] {
        let p = b.machine.act(repeat(scramble, turns, 9_000, RepeatPace::Real)).await.unwrap_err();
        assert!(p.code == "bad_notation" && p.message.starts_with(start), "{}", p.message);
    }
    let p = b.machine.act(repeat("R", "", 9_000, RepeatPace::Real)).await.unwrap_err();
    assert_eq!(p.code, "no_turns");
}

#[tokio::test(start_paused = true)]
async fn a_preview_shows_how_a_repeated_solve_ends() {
    let b = Bench::ready(Cube::solved()).await;
    let plan = b.machine.preview(repeat("R U", "x2 D' R'", 4_000, RepeatPace::Real)).await.unwrap();
    assert_eq!(plan.start, Some(scrambled("R U").to_string()));
    assert_eq!(plan.goal, Some(Cube::solved().to_string()));
    let timing = plan.timing.unwrap();
    assert!(timing.total_ms.abs_diff(4_000) <= 1 && !timing.limited);
    assert_eq!((plan.steps.len(), timing.starts_ms.len()), (2, 2));
    let written: Vec<_> = plan.written.iter().map(|w| (w.text.as_str(), w.steps)).collect();
    assert_eq!(written, [("x2", 0), ("D'", 1), ("R'", 1)]);
}

#[tokio::test(start_paused = true)]
async fn an_armed_solve_begins_at_once_without_looking_again() {
    let mut b = Bench::ready(scrambled("R U F")).await;
    let armed = b.machine.arm(solve_in(8_000)).await.unwrap();
    assert!(armed.total.abs_diff(Duration::from_secs(8)) < Duration::from_millis(2) && !armed.limited);
    assert_eq!(*b.machine.armed().borrow(), Some(armed));
    assert!(b.machine.snapshot().run.is_none() && b.blocked().is_none());
    wait(300_000).await;
    assert_eq!(b.truth(), scrambled("R U F"), "nothing moves before somebody begins");
    let loads = speeds(&b).len();
    assert_eq!(loads, 1, "the Pico has it already");

    let mut events = b.machine.subscribe().1;
    b.machine.begin(Instant::now()).await.unwrap();
    let run = b.ended().await;
    assert_eq!((run.outcome, run.turns), (Outcome::Done, 3));
    let first = std::iter::from_fn(|| events.try_recv().ok()).find_map(|e| match e {
        Event::Run(run) => Some(run),
        _ => None,
    });
    assert_eq!(first.unwrap().plan.unwrap().steps.len(), 3, "everybody sees its turns");
    assert!(run.times.read_ms.is_none() && run.times.clock.unwrap().ms.abs_diff(8_000) <= 2);
    assert_eq!(speeds(&b).len(), loads);
    assert!(b.machine.armed().borrow().is_none());
    assert_eq!(b.machine.begin(Instant::now()).await.unwrap_err().code, "not_ready");
}

#[tokio::test(start_paused = true)]
async fn whatever_happens_meanwhile_ends_the_wait() {
    for what in ["lid", "stop", "start", "settings", "read", "restart", "nobody"] {
        let mut b = Bench::ready(scrambled("R U F")).await;
        b.machine.arm(solve_in(8_000)).await.unwrap();
        match what {
            "lid" => {
                b.rig.open();
                wait(10).await;
                b.rig.close();
            }
            "stop" => b.machine.stop().await,
            // Every press of Start solves, with no second one.
            "start" => assert_eq!(b.press(Press::Tap).await.outcome, Outcome::Done),
            "settings" => drop(b.set("run.retries", 1.into()).await.unwrap()),
            "read" => drop(b.machine.read().await.unwrap()),
            "restart" => b.rig.emit(twist_protocol::FromPico::HelloAck {
                protocol: twist_protocol::PROTOCOL_VERSION,
                firmware: "fake".try_into().unwrap(),
                reset: twist_protocol::ResetReason::Watchdog,
                square_known: true,
            }),
            _ => wait(601_000).await,
        }
        wait(1_500).await;
        assert!(b.machine.armed().borrow().is_none(), "{what}");
        let before = b.truth();
        assert_eq!(b.machine.begin(Instant::now()).await.unwrap_err().code, "not_ready", "{what}");
        wait(20_000).await;
        assert_eq!(b.truth(), before, "{what}");
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_can_be_armed_with_the_lid_open() {
    let b = Bench::ready(scrambled("R U F")).await;
    b.rig.open();
    wait(10).await;
    assert_eq!(b.machine.arm(solve_in(8_000)).await.unwrap_err().code, "lid_open");
}

#[tokio::test(start_paused = true)]
async fn a_solve_can_be_skipped_without_a_stop() {
    let mut b = Bench::ready(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Pause(1));
    b.machine.act(solve_in(60_000)).await.unwrap();
    wait(1_000).await;
    b.machine.end_early(Early::Skip).await;
    let run = b.ended().await;
    assert_eq!((run.outcome, run.turns, run.problem.is_none()), (Outcome::Stopped, 1, true));
    {
        let truth = b.rig.truth();
        assert!(!truth.commands.contains(&ToPico::Stop) && truth.status.square_known);
        assert_eq!(truth.activities.last(), Some(&Activity::Idle));
    }
    // The next run needs nothing more than any other.
    assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
}

#[tokio::test(start_paused = true)]
async fn a_solve_can_hurry_through_the_rest() {
    let mut b = Bench::ready(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Pause(1));
    b.machine.act(solve_in(60_000)).await.unwrap();
    wait(1_000).await;
    b.machine.end_early(Early::Hurry).await;
    let run = b.ended().await;
    assert_eq!((run.outcome, run.turns), (Outcome::Done, 3));
    assert!(b.truth().is_solved());
    assert_eq!(speeds(&b).last(), Some(&720.0));
    assert!(!b.rig.truth().commands.contains(&ToPico::Stop));
}

#[tokio::test(start_paused = true)]
async fn only_a_solve_with_a_clock_can_be_ended_early() {
    let mut b = Bench::ready(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Pause(1));
    b.machine.act(Action::Solve).await.unwrap();
    wait(1_000).await;
    b.machine.end_early(Early::Skip).await;
    wait(1_000).await;
    assert!(b.machine.snapshot().run.is_some());
    b.machine.stop().await;
    assert_eq!(code(&b.ended().await.problem), "stopped");
}
