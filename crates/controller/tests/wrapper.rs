//! What a wrapper reports when something goes wrong with it.

mod bench;

use bench::*;
use twist_controller::Controller;
use twist_protocol::{ResetReason, ToPico};

#[test]
fn a_failed_write_is_tried_again() {
    let mut c = Controller::new(0, Default::default(), None, ResetReason::PowerUp, "x");
    let first = c.next_save().expect("blank flash gets a mark");
    c.saved(1000, false);
    assert_eq!(c.next_save(), None);
    c.update(1_100_000, Default::default());
    assert_eq!(c.next_save(), Some(first));
}

#[test]
fn a_movement_that_breaks_off_or_never_ends_stops_the_run() {
    let mut b = Bench::mid_turn();
    b.controller.movement_cut(b.now, [0; 6]);
    assert!(!b.controller.outputs().motors_on);
    assert!(!b.square_known());

    let mut b = Bench::mid_turn();
    let mut now = b.now;
    // Nobody reports the end.
    for _ in 0..60 {
        now += 100_000;
        b.controller.command(now, 9000 + (now / 100_000 % 1000) as u16, ToPico::Heartbeat);
        b.controller.update(now, b.inputs);
    }
    assert!(!b.controller.outputs().motors_on);
}
