//! Holding the machine back while something else needs all of it.

mod common;

use common::{Bench, scrambled, wait};
use twist_api::{Action, CalibrationStep, Outcome, Press, Problem};
use twist_machine::problem;

#[track_caller]
fn refused(answer: Result<(), Problem>) -> String {
    answer.expect_err("this is refused").code
}

#[tokio::test(start_paused = true)]
async fn nothing_begins_while_it_is_held_and_everybody_hears_why() {
    let mut b = Bench::ready(scrambled("R U")).await;
    b.machine.hold(problem::flashing()).await.unwrap();
    assert_eq!(b.blocked().as_deref(), Some("flashing"));
    let before = b.truth();
    assert_eq!(refused(b.machine.act(Action::Solve).await), "flashing");
    assert_eq!(refused(b.machine.arm(Action::Solve).await.map(drop)), "flashing");
    assert_eq!(refused(b.machine.calibrate(CalibrationStep::Directions).await), "flashing");
    // Start on the machine itself.
    b.rig.press(Press::Tap);
    wait(2000).await;
    assert!(b.machine.snapshot().run.is_none());
    assert_eq!(b.truth(), before);
    b.machine.release().await;
    wait(50).await;
    assert_eq!(b.blocked(), None);
    assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
}

#[tokio::test(start_paused = true)]
async fn it_cannot_be_held_while_something_goes_on_or_waits() {
    let mut b = Bench::ready(scrambled("R U R' U'")).await;
    b.machine.act(Action::Solve).await.unwrap();
    assert_eq!(refused(b.machine.hold(problem::flashing()).await), "busy");
    assert_eq!(b.ended().await.outcome, Outcome::Done);
    wait(100).await;

    b.machine.arm(Action::Scramble { cube: None }).await.unwrap();
    assert_eq!(refused(b.machine.hold(problem::flashing()).await), "busy");
    b.machine.stop().await;
    b.machine.hold(problem::flashing()).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_hold_that_nobody_ends_is_over_after_two_minutes() {
    let b = Bench::ready(scrambled("R")).await;
    b.machine.hold(problem::flashing()).await.unwrap();
    wait(119_000).await;
    assert_eq!(b.blocked().as_deref(), Some("flashing"));
    wait(2000).await;
    assert_eq!(b.blocked(), None);
}

#[tokio::test(start_paused = true)]
async fn an_explanation_counts_only_while_the_pico_cannot_be_used() {
    let b = Bench::ready(scrambled("R")).await;
    b.machine.explain_pico(Some(problem::pico_unreachable())).await;
    wait(100).await;
    assert_eq!(b.blocked(), None);
    b.rig.link(false);
    wait(100).await;
    assert_eq!(b.blocked().as_deref(), Some("pico_unreachable"));
    b.machine.explain_pico(None).await;
    wait(100).await;
    assert_eq!(b.blocked().as_deref(), Some("link_down"));
}
