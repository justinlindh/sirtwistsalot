//! A machine that is switched on with its cube still inside goes on where it was.

mod common;

use std::sync::Arc;

use common::{Bench, code, scrambled, turns, wait};
use twist_api::{Action, CameraId, Outcome, Press};
use twist_cube::Cube;
use twist_machine::brains::Planner;
use twist_machine::brains::Seen;
use twist_machine::fakes::{FakePlanner, MemoryStore, Rig, Trouble};
use twist_machine::orientation::Orientation;

/// Some way that isn't the usual one.
fn some_way() -> Orientation {
    Orientation::from_key("yellow_red").unwrap()
}

/// A machine that has just scrambled its cube, with the lid still closed.
async fn used() -> Bench {
    let mut b = Bench::open(MemoryStore::calibrated()).await;
    b.rig.put_cube_as(Cube::solved(), some_way());
    wait(1200).await;
    b.rig.close();
    wait(100).await;
    b.events = b.machine.subscribe().1;
    assert_eq!(b.run(Action::SetScramble { text: "R U2 F'".into() }).await.outcome, Outcome::Done);
    b.machine.flush().await;
    b
}

/// The program starts again. The caps can't be seen with the lid closed.
fn start_again(b: Bench) -> Bench {
    let Bench { rig, store, machine, .. } = b;
    // Two programs would greet the Pico in turns forever.
    drop(machine);
    if rig.truth().loading != Seen::Empty {
        rig.truth().loading = Seen::Unclear;
    }
    let machine = rig.machine(Arc::new(store.clone()));
    let events = machine.subscribe().1;
    Bench { rig, store, machine, events }
}

#[tokio::test(start_paused = true)]
async fn the_same_cube_is_ready_after_a_restart() {
    let b = used().await;
    let mut b = start_again(b);
    wait(300).await;
    let now = b.machine.snapshot();
    assert_eq!(b.blocked(), None);
    assert_eq!(now.orientation, Some(some_way().to_api()));
    assert_eq!(now.cube, Some(b.truth().to_string()));
    let run = b.press(Press::Tap).await;
    assert_eq!((run.outcome, run.turns), (Outcome::Done, 3));
    assert!(b.rig.truth().in_hand().unwrap().is_solved());
}

/// Somebody put it in, closed the lid and switched the machine off.
#[tokio::test(start_paused = true)]
async fn a_cube_that_was_only_put_in_is_ready_too() {
    let b = Bench::ready(scrambled("R U2 F'")).await;
    b.machine.flush().await;
    assert!(b.store.memory().readings.is_empty(), "that was no reading that anybody asked for");
    let mut b = start_again(b);
    wait(300).await;
    assert_eq!(b.blocked(), None);
    assert_eq!(b.press(Press::Tap).await.outcome, Outcome::Done);
    assert!(b.truth().is_solved());
}

#[tokio::test(start_paused = true)]
async fn a_solve_or_a_press_meanwhile_waits_for_the_cube() {
    for press in [true, false] {
        for same in [true, false] {
            let b = used().await;
            b.rig.truth().picture_ms = 200;
            if !same {
                b.rig.put_cube_as(scrambled("L"), some_way());
            }
            let mut b = start_again(b);
            wait(100).await;
            if press {
                b.rig.press(Press::Tap);
            } else {
                b.machine.act(Action::Solve).await.unwrap();
            }
            if same {
                assert_eq!(b.ended().await.outcome, Outcome::Done);
                assert!(b.rig.truth().in_hand().unwrap().is_solved());
            } else {
                wait(3000).await;
                assert_eq!(b.blocked().as_deref(), Some("loading_not_seen"));
                assert_eq!(b.rig.truth().activities.last(), Some(&twist_types::Activity::Failed));
                assert!(b.machine.snapshot().last_run.unwrap().id == 1, "nothing ran");
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn it_waits_for_cameras_that_are_still_starting() {
    for come in [true, false] {
        let b = used().await;
        b.rig.camera(CameraId::Top, false);
        let mut b = start_again(b);
        wait(500).await;
        b.rig.press(Press::Tap);
        wait(1500).await;
        assert_ne!(b.rig.truth().activities.last(), Some(&twist_types::Activity::Failed));
        if come {
            b.rig.camera(CameraId::Top, true);
            assert_eq!(b.ended().await.outcome, Outcome::Done);
        } else {
            wait(4000).await;
            // The Pico reports all the time.
            b.rig.status(|_| {});
            wait(50).await;
            assert_eq!(b.rig.truth().activities.last(), Some(&twist_types::Activity::Failed));
        }
    }
}

/// What is different when the power comes back, and in words.
type Change = (&'static str, fn(&Rig));

#[tokio::test(start_paused = true)]
async fn any_other_cube_has_to_be_shown() {
    let cases: [Change; 4] = [
        ("another cube", |rig| rig.put_cube_as(scrambled("R U2 F"), some_way())),
        ("the same cube lying another way", |rig| {
            let usual = rig.truth().in_hand().unwrap();
            rig.put_cube(usual);
        }),
        ("a sticker that isn't clear", |rig| rig.truth().unclear = vec![vec![20]; 9].into()),
        ("no light", |rig| rig.truth().lights_dead = true),
    ];
    for (what, change) in cases {
        let b = used().await;
        change(&b.rig);
        let b = start_again(b);
        wait(1000).await;
        let expected = if what == "no light" { "lights_dead" } else { "loading_not_seen" };
        assert_eq!(b.blocked().as_deref(), Some(expected), "{what}");
    }
    let b = used().await;
    b.rig.truth().loading = Seen::Empty;
    let b = start_again(b);
    wait(1000).await;
    assert_eq!(b.blocked().as_deref(), Some("no_cube"));
}

#[tokio::test(start_paused = true)]
async fn one_unclear_picture_gets_a_second_look() {
    let b = used().await;
    b.rig.truth().unclear = vec![vec![20]].into();
    let b = start_again(b);
    wait(1000).await;
    assert_eq!(b.blocked(), None);
}

#[tokio::test(start_paused = true)]
async fn opening_the_machine_forgets_the_cube_but_losing_power_does_not() {
    let b = used().await;
    // The last thing that the Pi hears while the power goes.
    b.rig.open();
    wait(500).await;
    b.machine.flush().await;
    assert!(b.store.memory().cube.is_some());
    b.rig.close();
    let again = start_again(b);
    wait(500).await;
    assert_eq!(again.blocked(), None);

    for wait_open in [500, 3000] {
        let b = used().await;
        b.rig.truth().loading = Seen::Unclear;
        b.rig.open();
        wait(wait_open).await;
        b.rig.close();
        wait(500).await;
        b.machine.flush().await;
        assert_eq!(b.store.memory().cube, None);
    }
    let b = used().await;
    b.rig.open();
    wait(3000).await;
    b.machine.flush().await;
    assert_eq!(b.store.memory().cube, None, "nobody closed it again");
}

#[tokio::test(start_paused = true)]
async fn a_power_cut_in_the_middle_of_a_run_leaves_a_cube_that_the_run_explains() {
    for (what, by_hand, blocked) in
        [("left alone", None, None), ("turned by hand", Some("F"), Some("loading_not_seen"))]
    {
        let mut b = used().await;
        b.rig.truth().troubles.push_back(Trouble::Pause(2));
        b.machine.act(Action::Solve).await.unwrap();
        wait(1500).await;
        b.rig.link(false);
        b.ended().await;
        let cube = b.truth();
        if let Some(turns) = by_hand {
            b.rig.truth().cube = Some(cube.turned(FakePlanner.parse(turns).unwrap().turns));
        }
        b.rig.link(true);
        let b = start_again(b);
        wait(1000).await;
        assert_eq!(b.blocked().as_deref(), blocked, "{what}");
        if blocked.is_none() {
            assert_eq!(b.machine.snapshot().cube, Some(cube.to_string()), "and it's shown as it is");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn switching_off_and_on_is_no_way_around_a_jam() {
    let mut b = used().await;
    b.rig.truth().troubles.push_back(Trouble::Jam(0));
    // Without a cap to grip, a jam doesn't show as missed steps.
    b.rig.truth().shows_faces = false;
    let run = b.run(turns("R")).await;
    assert_eq!(code(&run.problem), "jam");
    let _ = b.machine.read().await;
    b.machine.flush().await;
    assert_eq!(b.store.memory().cube, None);
}

#[tokio::test(start_paused = true)]
async fn the_link_may_be_lost_for_a_moment() {
    let mut b = used().await;
    b.rig.truth().loading = Seen::Unclear;
    b.rig.link(false);
    wait(1000).await;
    b.rig.link(true);
    b.rig.close();
    wait(500).await;
    assert_eq!(b.blocked(), None);
    assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
}

/// Caps that all look the same show nothing, so the setting decides.
#[tokio::test(start_paused = true)]
async fn a_cube_with_equal_caps_keeps_its_notice_and_its_setting() {
    let used = async || {
        let mut b = Bench::open(MemoryStore::calibrated()).await;
        b.rig.put_cube(scrambled("R"));
        b.rig.truth().loading = Seen::SameCaps;
        wait(1200).await;
        b.rig.close();
        wait(100).await;
        b.events = b.machine.subscribe().1;
        assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
        b
    };
    let b = used().await;
    b.machine.flush().await;
    let b = start_again(b);
    wait(500).await;
    assert_eq!(b.blocked(), None);
    assert_eq!(code(&b.machine.snapshot().machine.notice), "same_caps");

    let b = used().await;
    b.set("load_orientation", "red_white".into()).await.unwrap();
    b.machine.flush().await;
    let b = start_again(b);
    wait(500).await;
    assert_eq!(b.blocked().as_deref(), Some("loading_not_seen"));
}

/// The power goes, but whoever holds the handle goes on.
#[tokio::test(start_paused = true)]
async fn a_halted_machine_does_nothing_and_begins_anew_from_what_is_stored() {
    let mut b = Bench::ready(scrambled("R U F")).await;
    let speed = serde_json::json!("Careful");
    b.set("motion.profile", speed.clone()).await.unwrap();
    let finished = |b: &Bench| b.store.memory().runs.len();
    let runs = finished(&b);
    b.machine.act(Action::Solve).await.unwrap();
    b.machine.halt(twist_machine::problem::switched_off()).await;
    b.rig.truth().commands.clear();
    wait(3000).await;
    assert!(b.rig.truth().commands.is_empty(), "not even a heartbeat");
    assert_eq!(finished(&b), runs, "nothing was stored any more");
    assert_eq!(b.machine.act(Action::Solve).await.unwrap_err().code, "switched_off");
    assert!(b.machine.backup().await.is_err());

    b.machine.begin_anew().await.unwrap();
    wait(1000).await;
    assert_eq!(b.machine.snapshot().settings.values["motion.profile"], speed);
    b.load(scrambled("R U")).await;
    assert_eq!(b.blocked(), None);
    b.events = b.machine.subscribe().1;
    assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
}
