//! One group of tests for each safety rule in the spec, named after it.

mod bench;

use bench::*;
use twist_controller::{Saved, Traces};
use twist_protocol::{Config, FromPico, Refusal, Speed, ToPico};
use twist_types::{Activity, Amount, Face, Inputs, Ring, SafetyState, Step, StopReason, Tips, Turn};

fn nothing_moves(b: &mut Bench, ms: u64) {
    let movements = b.movements;
    b.ms(ms);
    assert_eq!(b.movements, movements, "something moved");
    assert!(!b.motors_on());
}

fn run_stopped(b: &Bench) -> Option<(u16, StopReason)> {
    b.events.iter().rev().find_map(|(_, e)| match e {
        FromPico::RunStopped { steps_done, reason, .. } => Some((*steps_done, *reason)),
        _ => None,
    })
}

#[test]
fn s1_nothing_moves_before_somebody_asks() {
    let mut b = Bench::new();
    assert!(!b.motors_on());
    b.close_lid();
    assert_eq!(b.safety(), SafetyState::Ready);
    assert_eq!(b.start(FAST, four_turns()), Err(Refusal::NotAsked));
    assert_eq!(b.send(ToPico::Jog { face: Face::R, microsteps: 8 }), Err(Refusal::NotAsked));
    nothing_moves(&mut b, 5000);
    b.tap();
    b.run(FAST, four_turns());
    assert_eq!(b.count(|e| matches!(e, FromPico::StepDone { .. })), 4);

    let mut b = Bench::ready();
    b.send(ToPico::Go).unwrap();
    nothing_moves(&mut b, 5000);
    b.run(FAST, four_turns());
    assert_eq!(b.count(|e| matches!(e, FromPico::StepDone { .. })), 4);
}

#[test]
fn s1_start_needs_the_loop_the_voltage_and_healthy_drivers() {
    let good = Inputs { loop_closed: true, motor_mv: 22_000, fault: false, start_pressed: false };
    let bad = [
        Inputs { loop_closed: false, ..good },
        Inputs { motor_mv: 21_999, ..good },
        Inputs { fault: true, ..good },
    ];
    for inputs in bad {
        let mut b = Bench::new();
        b.set(|i| *i = inputs);
        b.ms(100);
        b.tap();
        let ready = |e: &FromPico| matches!(e, FromPico::Status(s) if s.safety == SafetyState::Ready);
        assert_eq!(b.count(ready), 0, "{inputs:?}");
        assert_eq!(b.count(|e| matches!(e, FromPico::StartButton(_))), 0, "{inputs:?}");
        assert_eq!(b.send(ToPico::Go), Err(Refusal::NotReady), "{inputs:?}");
        assert_eq!(b.start(FAST, four_turns()), Err(Refusal::NotReady), "{inputs:?}");
        nothing_moves(&mut b, 100);
    }
    let mut b = Bench::new();
    b.set(|i| *i = good);
    b.ms(100);
    b.tap();
    b.start(FAST, four_turns()).unwrap();
}

#[test]
fn s1_low_voltage_keeps_the_motors_off_whoever_asked() {
    let mut b = Bench::asked();
    b.set(|i| i.motor_mv = 21_000);
    assert_eq!(b.start(FAST, four_turns()), Err(Refusal::NotReady));
    b.set(|i| i.motor_mv = 24_000);
    b.start(FAST, four_turns()).unwrap();
    // It drops before the motors go on.
    assert!(!b.motors_on());
    b.set(|i| i.motor_mv = 21_000);
    nothing_moves(&mut b, 1000);
}

#[test]
fn s1_start_must_be_seen_released_and_acts_on_release() {
    let presses = |b: &Bench| b.count(|e| matches!(e, FromPico::StartButton(_)));
    let mut b = Bench::new();
    b.set(|i| i.start_pressed = true);
    b.ms(100);
    b.close_lid();
    assert_eq!(b.safety(), SafetyState::Ready);
    b.ms(200);
    b.set(|i| i.start_pressed = false);
    b.ms(100);
    assert_eq!(presses(&b), 0, "that press began before everything was in place");

    // The same, but so shortly before that the contact may still have been bouncing.
    b.open_lid();
    b.set(|i| i.start_pressed = true);
    b.ms(5);
    b.close_lid();
    b.set(|i| i.start_pressed = false);
    b.ms(100);
    assert_eq!(presses(&b), 0);
    assert_eq!(b.start(FAST, four_turns()), Err(Refusal::NotAsked));

    b.set(|i| i.start_pressed = true);
    b.ms(200);
    assert_eq!(presses(&b), 0, "still down");
    b.set(|i| i.start_pressed = false);
    b.ms(30);
    assert_eq!(presses(&b), 1);
    b.start(FAST, four_turns()).unwrap();
}

#[test]
fn s1_drivers_must_be_reset_after_a_restart() {
    let mut b = Bench::asked();
    b.run(FAST, vec![turn(Face::R, Amount::Cw)]);
    b.ms(50);
    // Only the Pico restarts. The drivers keep their phase, which it can't know.
    b.restart(Traces::WATCHDOG);
    b.greet();
    b.tap();
    assert_eq!(b.start(FAST, four_turns()), Err(Refusal::NotReady));
    b.cycle_lid();
    b.tap();
    b.run(FAST, four_turns());
    assert!(b.is_square());
}

/// The loop input falls a little sooner than RESET does, and a lid that rattles may close again in between.
#[test]
fn s2_a_loop_that_opens_for_a_moment_leaves_the_drivers_in_doubt() {
    // In the middle of a turn, and with the motors at rest after one.
    for mid_turn in [true, false] {
        let mut b = if mid_turn { Bench::mid_turn() } else { Bench::asked() };
        if !mid_turn {
            b.run(FAST, vec![turn(Face::R, Amount::Cw)]);
            b.ms(20);
        }
        b.set(|i| (i.loop_closed, i.fault) = (false, true));
        assert!(!b.motors_on());
        b.us(2000);
        b.set(|i| (i.loop_closed, i.fault) = (true, false));
        b.ms(50);
        assert_eq!(b.safety(), Bench::stopped(StopReason::PowerLost, true), "{mid_turn}");
        b.tap();
        nothing_moves(&mut b, 100);
        b.cycle_lid();
        assert_eq!(b.safety(), SafetyState::Ready);
    }
}

#[test]
fn s2_a_lid_switch_that_bounces_while_it_closes_asks_for_nothing() {
    let mut b = Bench::asked();
    b.run(FAST, four_turns());
    b.open_lid();
    for _ in 0..3 {
        b.set(|i| *i = Inputs { loop_closed: true, motor_mv: 24_000, fault: false, ..*i });
        b.us(1500);
        // The drivers stood at home already, so it makes no difference if they were reset again.
        b.set(|i| (i.loop_closed, i.fault) = (false, true));
        b.us(1500);
    }
    b.close_lid();
    assert_eq!(b.safety(), SafetyState::Ready);
}

/// Starts anew while the motors have power, which is all that the Pico ever sees: the big capacitor is full within
/// milliseconds, long before it looks for the first time. `drivers` is where they stand.
fn started_with(traces: Traces, drivers: [i32; 6]) -> Bench {
    let mut b = Bench::ready();
    b.motors.iter_mut().zip(drivers).for_each(|(m, d)| m.driver = d);
    b.restart(traces);
    b.greet();
    b.ms(50);
    b
}

const HAD_POR: u32 = 1 << 16;
const HAD_BOR: u32 = 1 << 17;

fn traces(chip_reset: u32) -> Traces {
    Traces { chip_reset, watchdog: false, ran_before: false }
}

fn drivers_were_reset(traces: Traces) {
    let mut b = started_with(traces, [0; 6]);
    assert_eq!(b.safety(), SafetyState::Ready, "nobody has to open anything");
    b.nudge_out(Face::R);
    b.send(ToPico::EndNudges).unwrap();
    b.until("the end of the nudge", |b| !b.motors_on());
    b.tap();
    b.run(FAST, four_turns());
    assert!(b.is_square());
}

/// The drivers stand where the last run has left them, which the Pico can't know.
fn drivers_may_stand_anywhere(traces: Traces) {
    let mut b = started_with(traces, PHASES);
    assert_eq!(b.safety(), Bench::stopped(StopReason::PowerLost, true), "{traces:?}");
    assert_eq!(b.nudge(Face::R, true), Err(Refusal::NotReady));
    b.tap();
    nothing_moves(&mut b, 1000);
    b.cycle_lid();
    assert_eq!(b.safety(), SafetyState::Ready);
}

#[test]
fn s2_a_power_on_of_the_chip_means_that_the_drivers_were_reset() {
    drivers_were_reset(traces(HAD_POR));
}

#[test]
fn s2_a_brown_out_of_the_chip_means_that_the_drivers_were_reset() {
    drivers_were_reset(traces(HAD_BOR));
}

#[test]
fn s2_after_the_watchdog_the_lid_has_to_be_opened() {
    drivers_may_stand_anywhere(Traces { watchdog: true, ran_before: true, ..traces(HAD_POR) });
    // HAD_WATCHDOG_RESET_PSM
    drivers_may_stand_anywhere(Traces { watchdog: true, ran_before: true, ..traces(1 << 28) });
    drivers_may_stand_anywhere(Traces { ran_before: true, ..traces(1 << 28) });
}

#[test]
fn s2_after_a_panic_the_lid_has_to_be_opened() {
    // The program restarts itself with the watchdog.
    drivers_may_stand_anywhere(Traces::WATCHDOG);
}

#[test]
fn s2_after_run_was_low_the_lid_has_to_be_opened() {
    drivers_may_stand_anywhere(traces(1 << 18));
}

#[test]
fn s2_after_a_debugger_or_an_update_the_lid_has_to_be_opened() {
    // OpenOCD resets the processor alone, so the register still tells of the power-on before.
    for had in [HAD_POR, HAD_BOR] {
        drivers_may_stand_anywhere(Traces { ran_before: true, ..traces(had) });
    }
    // HAD_DP_RESET_REQ, HAD_RESCUE and HAD_HZD_SYS_RESET_REQ
    for bit in [19, 21, 27] {
        drivers_may_stand_anywhere(traces(1 << bit));
    }
    // An update over USB restarts the chip with its watchdog, and no program has run before.
    drivers_may_stand_anywhere(Traces { watchdog: true, ..traces(HAD_POR) });
}

#[test]
fn s2_without_a_clear_reason_the_lid_has_to_be_opened() {
    // Nothing, everything, the reasons that nobody expects, and two that contradict each other.
    for had in [0, u32::MAX, 0xffff, 1 << 20, 1 << 25, 1 << 26, HAD_POR | 1 << 18, HAD_BOR | 1 << 28] {
        drivers_may_stand_anywhere(traces(had));
    }
}

// The exception to S1: the self-test after a power-up.

/// Something that ends it, and its name.
type Ending = (&'static str, fn(&mut Bench));

#[test]
fn s1_right_after_power_up_each_motor_may_be_nudged_and_comes_back() {
    let mut b = Bench::switched_on();
    let writes = b.writes;
    for clockwise in [true, false] {
        for face in Face::MOTORS {
            b.nudge(face, clockwise).unwrap();
            let way = if clockwise { 1 } else { -1 };
            b.until("the nudge", |b| b.off_square(face) == 40 * way);
            // The others stand square meanwhile, and the machine looks as ready as it is.
            assert!(Face::MOTORS.into_iter().all(|f| f == face || b.off_square(f) == 0));
            assert_eq!((b.safety(), b.ring()), (SafetyState::Ready, Ring::Blue));
            b.ms(60);
        }
    }
    b.send(ToPico::EndNudges).unwrap();
    b.until("the end", |b| !b.motors_on());
    assert!(b.is_square() && b.square_known());
    assert_eq!(b.count(|e| matches!(e, FromPico::Nudged { .. })), 12);
    assert_eq!(b.writes, writes, "square never got lost, so flash has nothing to learn");
    b.tap();
    b.run(FAST, four_turns());
    assert!(b.is_square());
}

#[test]
fn s1_each_motor_is_nudged_twice_at_most() {
    let mut b = Bench::switched_on();
    b.nudge_out(Face::R);
    b.nudge_out(Face::R);
    assert_eq!(b.nudge(Face::R, true), Err(Refusal::NotAsked));
    b.nudge_out(Face::U);
}

#[test]
fn s1_nudges_need_a_power_up_with_the_loop_closed() {
    let mut b = Bench::ready();
    assert_eq!(b.nudge(Face::R, true), Err(Refusal::NotAsked), "the loop was open when the power came on");

    // Closing it again doesn't bring the permission back.
    let mut b = Bench::switched_on();
    b.cycle_lid();
    assert_eq!(b.nudge(Face::R, true), Err(Refusal::NotAsked));

    // Neither does a restart of the Pico alone, even if the drivers were reset meanwhile.
    let mut b = Bench::switched_on();
    b.motors.iter_mut().for_each(|m| m.driver = 0);
    let on = std::mem::replace(&mut b.inputs.motor_mv, 0);
    b.restart(Traces::WATCHDOG);
    b.greet();
    b.ms(5);
    b.set(|i| i.motor_mv = on);
    b.ms(50);
    assert_eq!(b.safety(), SafetyState::Ready);
    assert_eq!(b.nudge(Face::R, true), Err(Refusal::NotAsked));
    nothing_moves(&mut b, 100);
}

#[test]
fn s1_nudges_end_a_few_minutes_after_the_power_came_on() {
    let mut b = Bench::switched_on();
    b.ms(295_000);
    b.nudge_out(Face::R);

    let mut b = Bench::switched_on();
    b.ms(300_000);
    assert_eq!(b.nudge(Face::R, true), Err(Refusal::NotAsked));
}

#[test]
fn s1_nudges_need_power_healthy_drivers_and_square() {
    let mut b = Bench::switched_on();
    b.set(|i| i.motor_mv = 21_000);
    assert_eq!(b.nudge(Face::R, true), Err(Refusal::NotReady));
    b.set(|i| i.motor_mv = 24_000);
    b.set(|i| i.fault = true);
    assert_eq!(b.nudge(Face::R, true), Err(Refusal::NotReady));
    nothing_moves(&mut b, 100);

    // The power was cut in the middle of a turn.
    let mut b = Bench::mid_turn();
    b.power_cut();
    b.ms(50);
    assert!(!b.square_known());
    assert_eq!(b.nudge(Face::R, true), Err(Refusal::SquareUnknown));
    nothing_moves(&mut b, 100);
}

#[test]
fn s1_nudges_end_with_any_stop_request_or_move() {
    let ends: [Ending; 5] = [
        ("a stop", |b| b.send(ToPico::Stop).unwrap()),
        ("a choice", |b| b.send(ToPico::Go).unwrap()),
        ("a press", |b| b.tap()),
        ("the end of the test", |b| b.send(ToPico::EndNudges).unwrap()),
        ("a run", |b| {
            b.tap();
            b.run(FAST, four_turns());
        }),
    ];
    for (what, end) in ends {
        let mut b = Bench::switched_on();
        end(&mut b);
        b.ms(100);
        assert!(!b.status().may_nudge, "{what}");
        assert_eq!(b.nudge(Face::R, true), Err(Refusal::NotAsked), "{what}");
        nothing_moves(&mut b, 100);
    }
}

#[test]
fn s1_a_program_that_restarts_cannot_go_on_nudging() {
    let mut b = Bench::switched_on();
    b.greet();
    b.nudge_out(Face::R);
    b.send(ToPico::Hello { protocol: twist_protocol::PROTOCOL_VERSION }).unwrap();
    b.ms(300);
    assert!(b.is_square() && !b.motors_on());
    b.greet();
    assert_eq!(b.nudge(Face::B, true), Err(Refusal::NotAsked));
}

#[test]
fn s1_a_nudged_motor_comes_back_by_itself() {
    // The Pi forgets about it.
    let mut b = Bench::switched_on();
    b.nudge_out(Face::R);
    b.ms(1200);
    assert!(b.is_square() && !b.motors_on() && b.square_known());
    assert_eq!(b.nudge(Face::B, true), Err(Refusal::NotAsked));

    // The Pi hangs.
    let mut b = Bench::switched_on();
    b.nudge_out(Face::R);
    b.heartbeat = false;
    b.ms(800);
    assert!(b.is_square() && !b.motors_on() && b.square_known());
    assert_eq!(b.safety(), SafetyState::Ready);
}

#[test]
fn s1_a_nudge_gives_way_to_a_press_and_a_choice() {
    // Start isn't a stop here. The motor is back before the button is up again.
    let mut b = Bench::switched_on();
    b.nudge_out(Face::R);
    b.set(|i| i.start_pressed = true);
    b.ms(200);
    assert!(b.is_square() && !b.motors_on());
    assert_eq!((b.safety(), b.ring()), (SafetyState::Ready, Ring::Blue));
    b.set(|i| i.start_pressed = false);
    b.ms(30);
    assert_eq!(b.count(|e| matches!(e, FromPico::StartButton(twist_types::Press::Tap))), 1);
    b.run(FAST, four_turns());
    assert!(b.is_square());

    // On the way out, and with another one waiting.
    for waiting in [false, true] {
        let mut b = Bench::switched_on();
        b.nudge_out(Face::R);
        b.nudge(Face::B, true).unwrap();
        if !waiting {
            b.until("the next one", |b| b.off_square(Face::B) > 10);
        }
        b.send(ToPico::Go).unwrap();
        let since = b.now;
        b.until("the way back", |b| !b.motors_on());
        assert!(b.now - since < 500_000, "{} µs", b.now - since);
        assert!(b.is_square());
        b.run(FAST, four_turns());
        assert_eq!(b.count(|e| matches!(e, FromPico::StepDone { .. })), 4);
    }
}

#[test]
fn s1_a_nudge_that_is_cut_off_leaves_square_known() {
    let cuts: [Ending; 3] = [
        ("the lid", |b| b.open_lid()),
        ("a stop", |b| b.send(ToPico::Stop).unwrap()),
        ("the power", |b| {
            b.power_cut();
            b.ms(50);
        }),
    ];
    for (what, cut) in cuts {
        for at in [10, 40] {
            let mut b = Bench::switched_on();
            b.nudge(Face::R, false).unwrap();
            b.until("the way out", |b| b.off_square(Face::R) <= -at);
            cut(&mut b);
            assert!(!b.motors_on(), "{what}");
            assert!(b.square_known(), "{what}");
            assert!(!matches!(b.safety(), SafetyState::Stopped { .. }), "{what}: {:?}", b.safety());
            assert_ne!(b.ring(), Ring::Red, "{what}");
            b.close_lid();
            b.tap();
            b.run(FAST, four_turns());
            assert!(b.is_square(), "{what}");
        }
    }
}

/// A name, what happens, the reason to expect, and whether the lid must be opened afterwards.
type Stop = (&'static str, fn(&mut Inputs), StopReason, bool);

fn stops() -> [Stop; 3] {
    [
        ("loop", |i| i.loop_closed = false, StopReason::LoopOpened, false),
        ("fault", |i| i.fault = true, StopReason::DriverFault, true),
        ("voltage", |i| i.motor_mv = 19_499, StopReason::PowerLost, true),
    ]
}

#[test]
fn s2_every_stop_turns_the_motors_off_at_once() {
    for (name, change, reason, needs_lid) in stops() {
        let mut b = Bench::mid_turn();
        assert!(b.motors_on());
        b.set(change);
        assert!(!b.motors_on(), "{name}");
        assert_eq!(b.safety(), Bench::stopped(reason, needs_lid), "{name}");
        assert_eq!(b.ring(), Ring::Red, "{name}");
        b.ms(10);
        assert_eq!(run_stopped(&b), Some((0, reason)), "{name}");
    }
}

#[test]
fn s2_a_stop_forgets_the_run_until_somebody_asks_again() {
    for (name, change, ..) in stops() {
        let mut b = Bench::mid_turn();
        b.load(FAST, four_turns(), &[]).unwrap();
        b.set(change);
        b.ms(20);
        // Everything is well again right away.
        b.set(|i| *i = Inputs { loop_closed: true, motor_mv: 24_000, fault: false, start_pressed: false });
        nothing_moves(&mut b, 3000);
        b.cycle_lid();
        nothing_moves(&mut b, 3000);
        assert_eq!(b.send(ToPico::StartRun { run: 1, late_ms: 0 }), Err(Refusal::NotAsked), "{name}");
        b.tap();
        b.jog(Face::R, 0);
        b.send(ToPico::ConfirmSquare).unwrap();
        assert_eq!(b.send(ToPico::StartRun { run: 1, late_ms: 0 }), Err(Refusal::NoSuchRun), "{name}");
    }
}

#[test]
fn s2_a_stop_ends_a_request_even_when_nothing_moves() {
    for (name, change, ..) in stops() {
        let mut b = Bench::asked();
        b.set(change);
        b.ms(20);
        b.cycle_lid();
        assert_eq!(b.safety(), SafetyState::Ready, "{name}");
        assert_eq!(b.start(FAST, four_turns()), Err(Refusal::NotAsked), "{name}");
    }
}

#[test]
fn s2_after_a_loss_of_power_the_lid_must_be_opened() {
    let mut b = Bench::mid_turn();
    b.set(|i| i.motor_mv = 0);
    b.ms(1000);
    b.set(|i| i.motor_mv = 24_000);
    b.ms(1000);
    b.tap();
    assert_eq!(b.send(ToPico::Go), Err(Refusal::NotReady));
    assert_eq!(b.safety(), Bench::stopped(StopReason::PowerLost, true));
    b.cycle_lid();
    assert_eq!(b.safety(), SafetyState::Ready);
    b.tap();
    b.jog(Face::R, 0);
}

#[test]
fn s2_a_fault_line_that_falls_just_before_the_loop_is_not_blamed() {
    let mut b = Bench::mid_turn();
    b.set(|i| i.fault = true);
    b.us(100);
    b.set(|i| i.loop_closed = false);
    assert_eq!(b.safety(), Bench::stopped(StopReason::LoopOpened, false));
    b.ms(10);
    assert_eq!(run_stopped(&b), Some((0, StopReason::LoopOpened)));
}

#[test]
fn s2_start_pressed_during_a_turn_stops_it_before_it_is_let_go() {
    let mut b = Bench::mid_turn();
    let presses = b.count(|e| matches!(e, FromPico::StartButton(_)));
    b.set(|i| i.start_pressed = true);
    b.ms(16);
    assert!(!b.motors_on());
    assert_eq!(b.safety(), Bench::stopped(StopReason::StartPressed, false));
    assert_eq!(b.ring(), Ring::Red);
    b.ms(10);
    assert_eq!(run_stopped(&b), Some((0, StopReason::StartPressed)));

    // Letting go starts nothing, however long that press was.
    nothing_moves(&mut b, 2000);
    b.set(|i| i.start_pressed = false);
    nothing_moves(&mut b, 2000);
    assert_eq!(b.count(|e| matches!(e, FromPico::StartButton(_))), presses);
    assert_eq!(b.safety(), Bench::stopped(StopReason::StartPressed, false));

    b.tap();
    assert_eq!(b.safety(), SafetyState::Ready);
    assert!(!b.square_known(), "a stop in mid-turn is a slip");
}

#[test]
fn s2_start_stops_a_run_that_is_still_reading() {
    let mut b = Bench::ready();
    b.send(ToPico::Go).unwrap();
    b.load(FAST, four_turns(), &[]).unwrap();
    b.send(ToPico::Activity(Activity::Reading)).unwrap();
    b.set(|i| i.start_pressed = true);
    b.ms(16);
    assert_eq!(b.safety(), Bench::stopped(StopReason::StartPressed, false));
    // The run that was on its way comes too late.
    assert_eq!(b.send(ToPico::StartRun { run: 1, late_ms: 0 }), Err(Refusal::NotReady));
    b.set(|i| i.start_pressed = false);
    nothing_moves(&mut b, 1000);
}

#[test]
fn s2_a_request_during_a_run_changes_nothing() {
    let mut b = Bench::mid_turn();
    assert_eq!(b.send(ToPico::Go), Err(Refusal::Busy));
    b.set(|i| i.loop_closed = false);
    b.ms(20);
    assert_eq!(b.send(ToPico::Go), Err(Refusal::NotReady));
    nothing_moves(&mut b, 1000);
}

#[test]
fn s2_only_a_new_press_stops() {
    // Shorter than a real press, as a spike on the wire would be.
    let mut b = Bench::mid_turn();
    for _ in 0..20 {
        b.set(|i| i.start_pressed = true);
        b.ms(5);
        b.set(|i| i.start_pressed = false);
        b.ms(5);
    }
    b.until("the end of the run", |b| !b.running());
    assert!(b.is_square());

    // Down since before the web page started the run.
    let mut b = Bench::asked();
    b.set(|i| i.start_pressed = true);
    b.ms(100);
    b.run(FAST, four_turns());
    assert_eq!(run_stopped(&b), None);
    assert!(b.is_square());
}

#[test]
fn s3_a_stuck_motor_switch_blocks_everything_until_power_is_removed() {
    let mut b = Bench::ready();
    b.set(|i| *i = Inputs { loop_closed: false, fault: true, ..*i });
    b.ms(4900);
    assert_eq!(b.safety(), SafetyState::Open);
    assert_eq!(b.ring(), Ring::Dark);
    b.ms(200);
    assert_eq!(b.safety(), SafetyState::SwitchStuck);
    assert_eq!(b.ring(), Ring::Red);

    // Neither closing the lid nor pressing Start clears it.
    b.close_lid();
    b.tap();
    assert_eq!(b.safety(), SafetyState::SwitchStuck);
    assert_eq!(b.start(FAST, four_turns()), Err(Refusal::NotReady));
    b.open_lid();
    b.ms(6000);
    b.close_lid();
    assert_eq!(b.safety(), SafetyState::SwitchStuck);

    b.power_cut();
    b.ms(50);
    assert_eq!(b.safety(), SafetyState::Ready);
}

#[test]
fn s3_a_switch_that_opens_in_time_is_fine() {
    let mut b = Bench::ready();
    b.set(|i| *i = Inputs { loop_closed: false, fault: true, ..*i });
    b.ms(4000);
    b.set(|i| i.motor_mv = 19_000);
    b.ms(10_000);
    assert_eq!(b.safety(), SafetyState::Open);
}

#[test]
fn s4_an_odd_count_of_quarter_turns_moves_square_by_half_a_cycle() {
    use Amount::*;
    let mut b = Bench::asked();
    let mut odd = false;
    // After every run the drivers forget their phase, so only the count can tell where square is.
    for amount in [Cw, Cw, Half, Ccw, Ccw, Ccw, Half, Cw] {
        b.run(FAST, vec![turn(Face::F, amount)]);
        b.ms(20);
        odd ^= amount != Half;
        let saved = b.flash.unwrap();
        assert_eq!(saved.odd, [false, false, false, odd, false, false]);
        assert_eq!(saved.phase, calibrated().phase);
        assert!(saved.square);
        b.cycle_lid();
        b.tap();
        assert!(b.is_square(), "after {amount:?}");
    }
}

#[test]
fn s4_the_counts_survive_a_power_cut() {
    let mut b = Bench::asked();
    b.run(FAST, vec![turn(Face::U, Amount::Cw), turn(Face::R, Amount::Cw)]);
    b.ms(20);
    b.power_cut();
    b.cycle_lid();
    b.tap();
    assert!(b.square_known());
    b.run(FAST, four_turns());
    assert!(b.is_square());
}

#[test]
fn s5_each_motor_is_at_its_phase_within_300_us() {
    for microsteps in [8, 16, 32] {
        let mut b = Bench::asked();
        b.send(ToPico::Configure(Config { microsteps, ..config() })).unwrap();
        assert_eq!(b.motors.map(|m| m.driver), [0; 6], "the open lid sent every driver home");
        b.start(FAST, four_turns()).unwrap();
        b.until("motors on", |b| b.motors_on());
        b.us(300);
        assert_eq!(b.motors.map(|m| m.driver), PHASES);
        b.us(200);
        assert!(b.is_square(), "a tip was pulled out of square");

        // Now they stand at other phases, and forget them again.
        b.until("the end", |b| !b.running());
        b.run(FAST, vec![turn(Face::D, Amount::Cw)]);
        let phases = b.motors.map(|m| m.driver);
        assert_ne!(phases, PHASES);
        b.ms(20);
        b.cycle_lid();
        b.tap();
        b.start(FAST, four_turns()).unwrap();
        b.until("motors on", |b| b.motors_on());
        b.us(300);
        assert_eq!(b.motors.map(|m| m.driver), phases);
    }
}

#[test]
fn s5_no_motor_jumps_far_when_its_count_was_lost() {
    // The power goes in the second turn of the run, so flash doesn't know of the first.
    let mut b = Bench::asked();
    b.start(FAST, vec![turn(Face::R, Amount::Cw), turn(Face::U, Amount::Cw)]).unwrap();
    b.until("the second turn", |b| b.motors[Face::U.motor()].tip > 400);
    assert_eq!((b.off_square(Face::R), b.off_square(Face::L)), (0, 0));
    b.power_cut();
    b.cycle_lid();
    b.tap();
    b.jog(Face::F, 0);
    // An odd count and an even one: a full step each, where half a cycle would be two.
    for face in [Face::R, Face::L] {
        assert_eq!(b.off_square(face).abs(), 32, "{face:?}");
    }
}

#[test]
fn s5_drivers_that_remember_are_left_alone() {
    let mut b = Bench::asked();
    for _ in 0..3 {
        b.run(FAST, vec![turn(Face::R, Amount::Cw)]);
        let before = b.motors.map(|m| m.driver);
        b.start(FAST, vec![turn(Face::R, Amount::Cw)]).unwrap();
        b.until("motors on", |b| b.motors_on());
        b.us(1000);
        assert_eq!(b.motors.map(|m| m.driver), before);
        b.until("the end", |b| !b.running());
        assert!(b.is_square());
    }
}

/// A slip leaves only slow moves, until the motors have held the tips and the cameras have confirmed them.
fn only_slow_moves_until_confirmed(b: &mut Bench) {
    assert!(!b.square_known());
    b.cycle_lid();
    b.tap();
    assert_eq!(b.start(FAST, four_turns()), Err(Refusal::SquareUnknown));
    assert_eq!(b.send(ToPico::ConfirmSquare), Err(Refusal::NotReady), "nothing has held the tips yet");
    b.fastest = 0.0;
    for face in Face::MOTORS {
        // What the cameras would measure.
        b.jog(face, 0);
        let off = (b.motors[face.motor()].tip + 800).rem_euclid(1600) - 800;
        b.jog(face, -off / 4);
    }
    assert!(b.fastest < 46.0, "found square at {} degrees per second", b.fastest);
    assert!(b.is_square());
    assert_eq!(b.start(FAST, four_turns()), Err(Refusal::SquareUnknown));
    b.send(ToPico::ConfirmSquare).unwrap();
    b.ms(20);
    assert!(b.square_known());
    assert_eq!(b.flash.map(|f| f.square), Some(true));
    b.run(FAST, four_turns());
    b.cycle_lid();
    b.tap();
    b.run(FAST, four_turns());
    assert!(b.is_square());
}

#[test]
fn s6_a_stop_during_a_turn_is_a_slip() {
    for (_, change, ..) in stops() {
        let mut b = Bench::mid_turn();
        b.set(change);
        b.ms(20);
        only_slow_moves_until_confirmed(&mut b);
    }
    let mut b = Bench::mid_turn();
    b.send(ToPico::Stop).unwrap();
    b.ms(20);
    only_slow_moves_until_confirmed(&mut b);
}

#[test]
fn s6_a_missing_count_is_a_slip() {
    for flash in [None, Some(Saved { square: false, ..calibrated() })] {
        let mut b = Bench::plugged_in(flash);
        b.greet();
        only_slow_moves_until_confirmed(&mut b);
    }
}

#[test]
fn s6_power_lost_during_a_run_is_found_at_the_next_start() {
    let mut b = Bench::mid_turn();
    assert_eq!(b.flash.map(|f| f.square), Some(false), "marked before anything moved");
    b.power_cut();
    only_slow_moves_until_confirmed(&mut b);
}

#[test]
fn s6_a_tip_seen_out_of_square_is_a_slip_once_it_is_moved() {
    let mut b = Bench::asked();
    b.stalled[Face::R.motor()] = true;
    b.run(FAST, vec![turn(Face::R, Amount::Cw)]);
    b.stalled = [false; 6];
    assert!(!b.is_square());
    b.jog(Face::R, 1);
    only_slow_moves_until_confirmed(&mut b);
}

/// A pair that could never be made here, but can arrive over the wire.
fn forged(a: Turn, b: Turn) -> Step {
    postcard::from_bytes(&postcard::to_allocvec(&(a, Some(b))).unwrap()).unwrap()
}

#[test]
fn s7_only_opposite_faces_turn_together() {
    let (r, u, l) = (Face::R, Face::U, Face::L);
    let quarter = |face| Turn::new(face, Amount::Cw);
    for bad in [u, r] {
        let mut b = Bench::asked();
        assert_eq!(b.start(FAST, vec![forged(quarter(r), quarter(bad))]), Err(Refusal::BadStep));
        nothing_moves(&mut b, 100);
    }
    // The bench checks that each movement has one motor, or two opposite ones.
    let mut b = Bench::asked();
    let pair = Step::pair(quarter(r), Turn::new(l, Amount::Half)).unwrap();
    b.run(FAST, vec![pair, turn(u, Amount::Cw), pair]);
    assert_eq!(b.motors.map(|m| m.tip), [3200, 0, 6400, 0, 1600, 0]);
}

#[test]
fn s7_corner_tips_turn_one_face_at_a_time() {
    let mut b = Bench::plugged_in(Some(Saved { tips: Tips::Corner, ..calibrated() }));
    b.greet();
    b.send(ToPico::Configure(Config { tips: Tips::Corner, ..config() })).unwrap();
    let mut b = with_tips_square(b);
    let quarter = |face| Turn::new(face, Amount::Cw);
    let pair = Step::pair(quarter(Face::R), quarter(Face::L)).unwrap();
    assert_eq!(b.start(FAST, vec![pair]), Err(Refusal::BadStep));
    b.run(FAST, four_turns());
    assert!(b.is_square());
}

/// Finds square again, as after a change of tips.
fn with_tips_square(mut b: Bench) -> Bench {
    b.close_lid();
    b.tap();
    b.jog(Face::R, 0);
    for face in Face::MOTORS {
        let off = (b.motors[face.motor()].tip + 800).rem_euclid(1600) - 800;
        b.jog(face, -off / 4);
        b.send(ToPico::SetSquare { face }).unwrap();
    }
    b.send(ToPico::ConfirmSquare).unwrap();
    b.ms(20);
    assert!(b.is_square());
    b
}

#[test]
fn s8_motors_go_off_after_a_run() {
    let mut b = Bench::asked();
    b.run(FAST, four_turns());
    assert!(!b.motors_on());
    let (finished, _) = b.events.iter().rfind(|(_, e)| matches!(e, FromPico::RunFinished { .. })).unwrap();
    assert_eq!(b.off_at, *finished);
}

#[test]
fn s8_motors_go_off_after_two_seconds_without_movement() {
    let mut b = Bench::asked();
    b.jog(Face::R, 40);
    let done = b.now;
    b.ms(1900);
    assert!(b.motors_on(), "it holds the tip for the cameras");
    b.ms(200);
    assert!(!b.motors_on());
    assert!((1_999_000..=2_001_000).contains(&(b.off_at - done)));
}

/// Waits until the first of four turns is done, with the next one due 10 s after the first.
fn in_a_long_pause() -> Bench {
    let mut b = Bench::asked();
    b.start_at(FAST, four_turns(), &[0, 10_000, 20_000, 30_000]).unwrap();
    b.until("the first turn", |b| b.count(|e| matches!(e, FromPico::StepDone { .. })) == 1);
    b.ms(100);
    b
}

#[test]
fn s8_motors_go_off_in_a_long_pause_of_a_run() {
    let mut b = in_a_long_pause();
    let writes = b.writes;
    assert!(!b.motors_on() && b.running());
    assert_eq!(b.ring(), Ring::White);
    b.until("the end", |b| !b.running());
    assert_eq!(b.count(|e| matches!(e, FromPico::StepDone { .. })), 4);
    b.ms(20);
    assert_eq!(b.writes, writes + 1, "only the end of the run is worth a write");
    assert!(b.is_square() && b.square_known());
}

#[test]
fn s8_motors_hold_for_two_seconds_at_most_between_two_steps() {
    for (pause, holds) in [(1_900, true), (2_200, false)] {
        let mut b = Bench::asked();
        b.start_at(FAST, four_turns(), &[0, pause, 2 * pause, 3 * pause]).unwrap();
        b.ms(1000);
        assert_eq!(b.motors_on(), holds, "{pause}");
        b.until("the end", |b| !b.running());
        assert!(b.is_square());
    }
}

#[test]
fn s1_motors_go_on_after_a_pause_only_if_all_is_well() {
    let mut b = in_a_long_pause();
    // Not low enough for a stop, but too low for the motors to go on.
    b.set(|i| i.motor_mv = 21_000);
    let movements = b.movements;
    b.until("the next step", |b| !b.running());
    assert_eq!(b.movements, movements);
    assert_eq!(b.safety(), Bench::stopped(StopReason::PowerLost, true));
}

#[test]
fn s2_a_stop_in_a_pause_ends_the_run_at_once() {
    for (name, change, reason, needs_lid) in stops() {
        let mut b = in_a_long_pause();
        b.set(change);
        assert_eq!(b.safety(), Bench::stopped(reason, needs_lid), "{name}");
        b.ms(10);
        assert_eq!(run_stopped(&b), Some((1, reason)), "{name}");
        b.set(|i| *i = Inputs { loop_closed: true, motor_mv: 24_000, fault: false, start_pressed: false });
        nothing_moves(&mut b, 30_000);
        assert!(b.square_known(), "{name}: nothing was moving");
    }
    let mut b = in_a_long_pause();
    b.set(|i| i.start_pressed = true);
    b.ms(16);
    assert_eq!(b.safety(), Bench::stopped(StopReason::StartPressed, false));
    nothing_moves(&mut b, 30_000);
}

#[test]
fn s2_a_run_that_waits_to_be_started_is_forgotten_with_a_stop() {
    let mut b = Bench::ready();
    b.send(ToPico::Go).unwrap();
    b.load(FAST, four_turns(), &[]).unwrap();
    b.ms(600_000);
    b.cycle_lid();
    assert_eq!(b.send(ToPico::StartRun { run: 1, late_ms: 0 }), Err(Refusal::NotAsked));
    b.send(ToPico::Go).unwrap();
    assert_eq!(b.send(ToPico::StartRun { run: 1, late_ms: 0 }), Err(Refusal::NoSuchRun));
    nothing_moves(&mut b, 1000);

    // Nobody has opened anything, but too long ago somebody asked.
    b.load(FAST, four_turns(), &[]).unwrap();
    b.ms(901_000);
    assert_eq!(b.send(ToPico::StartRun { run: 1, late_ms: 0 }), Err(Refusal::NotAsked));
}

#[test]
fn s6_only_a_stop_during_a_turn_is_a_slip_and_ending_a_run_early_is_none() {
    let mut b = Bench::mid_turn();
    b.send(ToPico::EndRun { run: 1 }).unwrap();
    assert!(b.motors_on(), "the turn under way goes on");
    b.until("the end", |b| !b.running());
    assert_eq!(b.count(|e| matches!(e, FromPico::StepDone { .. })), 1);
    assert_eq!(b.count(|e| matches!(e, FromPico::RunFinished { .. })), 1);
    assert!(b.is_square() && b.square_known() && !b.motors_on());
    // It wasn't a stop, so what was asked for can go on.
    b.run(FAST, four_turns());

    let mut b = in_a_long_pause();
    b.send(ToPico::EndRun { run: 1 }).unwrap();
    assert!(!b.running() && b.square_known());
    nothing_moves(&mut b, 30_000);
    assert_eq!(b.send(ToPico::EndRun { run: 1 }), Err(Refusal::NoSuchRun));

    let mut b = Bench::asked();
    b.start(FAST, four_turns()).unwrap();
    b.send(ToPico::EndRun { run: 1 }).unwrap();
    b.until("the end", |b| !b.running());
    assert_eq!(b.count(|e| matches!(e, FromPico::StepDone { .. })), 0);
}

#[test]
fn s9_speed_is_held_to_the_limit_of_the_tips() {
    let wild = Speed { speed: 1e9, accel: 1e12, settle_ms: 0, overshoot_deg: 0.0, return_deg: 0.0 };
    let mut b = Bench::asked();
    b.run(wild, vec![turn(Face::R, Amount::Half); 3]);
    assert!((5000.0..=9100.0).contains(&b.fastest), "{}", b.fastest);

    let mut b = Bench::new();
    b.send(ToPico::Configure(Config { tips: Tips::Corner, ..config() })).unwrap();
    let mut b = with_tips_square(b);
    b.run(wild, vec![turn(Face::R, Amount::Half); 3]);
    assert!((350.0..=364.0).contains(&b.fastest), "{}", b.fastest);
}

#[test]
fn s9_no_limits_can_be_raised_before_the_tips_are_known() {
    let mut b = Bench::plugged_in(Some(calibrated()));
    b.send(ToPico::Hello { protocol: twist_protocol::PROTOCOL_VERSION }).unwrap();
    b.close_lid();
    b.tap();
    assert_eq!(b.start(FAST, four_turns()), Err(Refusal::BadConfig));
}

#[test]
fn s10_a_silent_pi_stops_the_run_after_the_turn_in_progress() {
    let mut b = Bench::asked();
    let slow = Speed { speed: 180.0, accel: 1000.0, settle_ms: 100, overshoot_deg: 0.0, return_deg: 0.0 };
    b.start(slow, four_turns()).unwrap();
    b.until("the first turn", |b| b.motors[Face::R.motor()].tip > 0);
    b.heartbeat = false;
    b.ms(5000);
    // The first turn takes 0.53 s, so the silence is noticed during it or the second one.
    let (done, reason) = run_stopped(&b).expect("the run went on without the Pi");
    assert_eq!(reason, StopReason::LinkLost);
    assert!((1..=2).contains(&done), "{done}");
    assert!(b.is_square(), "stopped in the middle of a turn");
    assert!(b.square_known());
    assert_eq!(b.safety(), Bench::stopped(StopReason::LinkLost, false));
    assert_eq!(b.ring(), Ring::Red);

    b.heartbeat = true;
    b.ms(100);
    assert_eq!(b.start(slow, four_turns()), Err(Refusal::NotReady));
    b.tap();
    b.run(FAST, four_turns());
}

#[test]
fn s10_a_silent_pi_ends_a_pause_at_once() {
    let mut b = in_a_long_pause();
    b.heartbeat = false;
    b.ms(700);
    b.heartbeat = true;
    assert_eq!(b.safety(), Bench::stopped(StopReason::LinkLost, false));
    nothing_moves(&mut b, 30_000);
}

#[test]
fn s10_a_short_silence_does_no_harm() {
    let mut b = Bench::asked();
    let slow = Speed { speed: 180.0, accel: 1000.0, settle_ms: 100, overshoot_deg: 0.0, return_deg: 0.0 };
    b.start(slow, four_turns()).unwrap();
    for _ in 0..4 {
        b.heartbeat = false;
        b.ms(390);
        b.heartbeat = true;
        b.ms(150);
    }
    b.until("the end", |b| !b.running());
    assert_eq!(b.count(|e| matches!(e, FromPico::RunFinished { .. })), 1);
}

#[test]
fn s11_the_ring_shows_red_without_the_pi() {
    for (_, change, ..) in stops() {
        let mut b = Bench::mid_turn();
        b.heartbeat = false;
        b.set(change);
        b.ms(10_000);
        let out = b.outputs();
        assert_eq!((out.ring_red, out.ring_green, out.ring_blue), (true, false, false));
    }
    let mut b = Bench::ready();
    b.heartbeat = false;
    b.set(|i| i.loop_closed = false);
    b.ms(6000);
    assert_eq!(b.ring(), Ring::Red, "stuck switch");

    let mut b = Bench::ready();
    b.send(ToPico::Activity(Activity::Failed)).unwrap();
    b.heartbeat = false;
    b.ms(10_000);
    assert_eq!(b.ring(), Ring::Red);
}

// ---- Open runs, whose steps come one after the other ----

/// An open run that has done one turn, and waits for more.
fn following() -> Bench {
    let mut b = Bench::asked();
    b.follow(FAST).unwrap();
    b.steps(0, vec![turn(Face::R, Amount::Cw)]).unwrap();
    b.until("the turn", |b| b.steps_done() == 1);
    b
}

/// The open run has ended. Whatever comes for it now is refused, and moves nothing.
fn hears_no_more_steps(b: &mut Bench) {
    let from = b.steps_done() as u16;
    for from in [0, from, from + 1] {
        assert_eq!(b.steps(from, four_turns()), Err(Refusal::NoSuchRun));
    }
    nothing_moves(b, 2000);
}

#[test]
fn s1_an_open_run_needs_a_request_and_steps_alone_begin_nothing() {
    let mut b = Bench::ready();
    assert_eq!(b.steps(0, four_turns()), Err(Refusal::NoSuchRun));
    assert_eq!(b.follow(FAST), Err(Refusal::NotAsked));
    hears_no_more_steps(&mut b);
    b.tap();
    hears_no_more_steps(&mut b);
    // A run that is only loaded, or an ordinary one, takes no steps either.
    b.load(FAST, four_turns(), &[]).unwrap();
    hears_no_more_steps(&mut b);
    b.start(FAST, four_turns()).unwrap();
    assert_eq!(b.steps(4, four_turns()), Err(Refusal::NoSuchRun));
    b.until("the end", |b| !b.running());
    assert_eq!(b.steps_done(), 4);
    b.follow(FAST).unwrap();
    assert_eq!(b.send(ToPico::Steps { run: 2, from: 0, steps: Default::default() }), Err(Refusal::NoSuchRun));
}

#[test]
fn s2_after_any_stop_an_open_run_takes_no_more_steps() {
    let press: Stop = ("press", |i| i.start_pressed = true, StopReason::StartPressed, false);
    for (name, change, reason, _) in stops().into_iter().chain([press]) {
        for moving in [false, true] {
            let mut b = following();
            if moving {
                b.steps(1, four_turns()).unwrap();
                b.ms(20);
            }
            assert!(b.motors_on());
            b.set(change);
            if name == "press" {
                // A button bounces.
                b.ms(20);
            }
            assert!(!b.motors_on(), "{name}");
            // Right after, and once the reason is gone.
            assert_eq!(b.steps(1, four_turns()), Err(Refusal::NoSuchRun), "{name}");
            hears_no_more_steps(&mut b);
            assert_eq!(run_stopped(&b), Some((1, reason)), "{name}");
            b.set(|i| i.start_pressed = false);
            b.cycle_lid();
            hears_no_more_steps(&mut b);
            assert_eq!(b.follow(FAST), Err(Refusal::NotAsked), "{name}");
        }
    }
    let mut b = following();
    b.send(ToPico::Stop).unwrap();
    hears_no_more_steps(&mut b);
    assert_eq!(b.follow(FAST), Err(Refusal::NotReady));
}

#[test]
fn s7_steps_of_an_open_run_are_checked_like_any_others() {
    let mut b = following();
    let bad = forged(Turn::new(Face::U, Amount::Cw), Turn::new(Face::R, Amount::Cw));
    assert_eq!(b.steps(1, vec![turn(Face::U, Amount::Cw), bad]), Err(Refusal::BadStep));
    b.ms(2100);
    nothing_moves(&mut b, 100);
    assert_eq!(b.steps_done(), 1);
}

#[test]
fn s8_motors_hold_for_two_seconds_at_most_in_an_open_run() {
    let mut b = following();
    b.ms(1900);
    assert!(b.motors_on());
    b.ms(200);
    assert!(!b.motors_on() && b.running());
    let writes = b.writes;
    b.steps(1, vec![turn(Face::U, Amount::Cw)]).unwrap();
    b.us(600);
    assert!(b.motors_on(), "it waits for something");
    b.until("the turn", |b| b.steps_done() == 2);
    assert!(b.is_square() && b.writes == writes);
}

#[test]
fn s8_an_open_run_ends_after_half_a_minute_without_a_step() {
    let mut b = following();
    b.ms(29_900);
    assert!(b.running());
    b.steps(1, vec![turn(Face::U, Amount::Cw)]).unwrap();
    b.until("the turn", |b| b.steps_done() == 2);
    b.ms(29_900);
    assert!(b.running());
    // Neither a repeat nor an empty list is a step.
    assert_eq!(b.steps(1, four_turns()), Err(Refusal::TooLate));
    b.steps(2, vec![]).unwrap();
    b.ms(200);
    assert!(!b.running());
    assert_eq!(b.count(|e| matches!(e, FromPico::RunFinished { .. })), 1);
    hears_no_more_steps(&mut b);
    assert!(b.square_known());

    // It never had a step at all.
    b.events.clear();
    b.follow(FAST).unwrap();
    b.ms(30_100);
    assert!(!b.running());
    hears_no_more_steps(&mut b);
}

#[test]
fn s8_an_open_run_is_over_after_a_quarter_of_an_hour() {
    let mut b = Bench::asked();
    b.follow(FAST).unwrap();
    let began = b.now;
    let mut from = 0;
    while b.running() {
        // Always more than it can do.
        let _ = b.steps(from, [four_turns(), four_turns()].concat());
        b.ms(100);
        from = b.steps_done() as u16;
        assert!(b.now - began < 1_000_000_000);
    }
    let lasted = (b.now - began) / 1_000_000;
    assert!((899..=901).contains(&lasted), "{lasted} s");
    assert!(b.is_square() && b.square_known());
    hears_no_more_steps(&mut b);
}

#[test]
fn s9_an_open_run_is_held_to_the_limit_of_the_tips() {
    let mut b = Bench::asked();
    b.follow(Speed { speed: 1e9, accel: 1e9, ..FAST }).unwrap();
    b.steps(0, four_turns()).unwrap();
    b.until("the turns", |b| b.steps_done() == 4);
    assert!(b.fastest <= 9000.0 && b.fastest > 0.0, "{}", b.fastest);
}

#[test]
fn s10_an_open_run_ends_when_the_pi_goes_silent_and_never_in_the_middle_of_a_turn() {
    // While it waits, and while it has more to do than there is time for.
    for more in [vec![], [four_turns(), four_turns(), four_turns()].concat()] {
        let mut b = Bench::asked();
        let slow = Speed { speed: 360.0, accel: 4000.0, settle_ms: 50, ..FAST };
        b.follow(slow).unwrap();
        let waits = more.is_empty();
        b.steps(0, more).unwrap();
        b.heartbeat = false;
        b.ms(1500);
        assert_eq!(run_stopped(&b).unwrap().1, StopReason::LinkLost);
        assert!(b.is_square() && b.square_known());
        assert!((b.steps_done() == 0) == waits && b.steps_done() < 5);
        b.heartbeat = true;
        b.ms(100);
        hears_no_more_steps(&mut b);
        assert_eq!(b.follow(slow), Err(Refusal::NotReady));
    }
}
