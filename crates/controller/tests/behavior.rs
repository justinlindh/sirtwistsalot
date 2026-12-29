//! The Start button, arming, the ring, the lights and the link.

mod bench;

use bench::*;
use twist_protocol::{Config, FromPico, LATEST_START_MS, Refusal, ResetReason, Speed, ToPico};
use twist_types::{Activity, Amount, Face, Press, Ring, SafetyState, StopReason, Tips};

fn presses(b: &Bench) -> Vec<Press> {
    let press = |(_, e): &(u64, FromPico)| if let FromPico::StartButton(p) = e { Some(*p) } else { None };
    b.events.iter().filter_map(press).collect()
}

#[test]
fn a_tap_and_a_hold_are_told_apart_at_the_hold_time() {
    for (ms, expected) in [
        (30, vec![Press::Tap]),
        (999, vec![Press::Tap]),
        (1000, vec![Press::HoldReached, Press::Hold]),
        (4999, vec![Press::HoldReached, Press::Hold]),
        (5000, vec![Press::HoldReached, Press::Stuck]),
        (20_000, vec![Press::HoldReached, Press::Stuck]),
    ] {
        let mut b = Bench::ready();
        b.press(ms);
        assert_eq!(presses(&b), expected, "{ms} ms");
        let asked = expected.last() != Some(&Press::Stuck);
        assert_eq!(b.start(FAST, four_turns()).is_ok(), asked, "{ms} ms");
    }
}

#[test]
fn the_time_limits_are_settings() {
    let mut b = Bench::ready();
    b.send(ToPico::Configure(Config { hold_ms: 500, stuck_ms: 3000, ..config() })).unwrap();
    b.press(600);
    b.press(3100);
    assert_eq!(presses(&b), [Press::HoldReached, Press::Hold, Press::HoldReached, Press::Stuck]);
}

#[test]
fn bounces_neither_add_presses_nor_change_their_length() {
    let mut b = Bench::ready();
    let bounce = |b: &mut Bench, to: bool| {
        for i in 0..8 {
            b.set(|x| x.start_pressed = to ^ (i % 2 == 1));
            b.us(1300);
        }
        b.set(|x| x.start_pressed = to);
    };
    bounce(&mut b, true);
    b.ms(970);
    bounce(&mut b, false);
    b.ms(100);
    assert_eq!(presses(&b), [Press::Tap]);

    // A contact that opens for a moment during a hold is still one press.
    b.set(|x| x.start_pressed = true);
    b.ms(995);
    b.set(|x| x.start_pressed = false);
    b.ms(10);
    assert_eq!(presses(&b), [Press::Tap], "may still be the release of a tap");
    b.set(|x| x.start_pressed = true);
    b.ms(500);
    b.set(|x| x.start_pressed = false);
    b.ms(100);
    assert_eq!(presses(&b), [Press::Tap, Press::HoldReached, Press::Hold]);

    // Too short to be a finger.
    b.set(|x| x.start_pressed = true);
    b.ms(14);
    b.set(|x| x.start_pressed = false);
    b.ms(100);
    assert_eq!(presses(&b).len(), 3);
}

#[test]
fn the_ring_is_purple_only_while_letting_go_scrambles() {
    let mut b = Bench::ready();
    b.set(|x| x.start_pressed = true);
    b.ms(990);
    assert_eq!(b.ring(), Ring::Blue);
    b.ms(20);
    assert_eq!(b.ring(), Ring::Purple);
    let out = b.outputs();
    assert_eq!((out.ring_red, out.ring_green, out.ring_blue), (true, false, true));
    b.ms(3900);
    assert_eq!(b.ring(), Ring::Purple);
    b.ms(200);
    assert_eq!(b.ring(), Ring::Blue);
}

#[test]
fn a_press_that_began_before_a_run_or_stopped_it_is_not_reported() {
    let mut b = Bench::asked();
    // Down when the web page starts the run, and until after it.
    b.set(|x| x.start_pressed = true);
    b.ms(100);
    b.run(FAST, four_turns());
    b.ms(100);
    b.set(|x| x.start_pressed = false);
    b.ms(100);
    assert_eq!(presses(&b), [Press::Tap], "only the first one");

    b.start(FAST, four_turns()).unwrap();
    b.press(200);
    assert_eq!(presses(&b), [Press::Tap]);
    assert_eq!(b.safety(), Bench::stopped(StopReason::StartPressed, false));
    b.tap();
    assert_eq!(presses(&b), [Press::Tap, Press::Tap]);
}

#[test]
fn a_request_lasts_through_long_rests_but_not_forever() {
    let mut b = Bench::asked();
    for _ in 0..3 {
        b.run(FAST, four_turns());
        b.ms(10 * 60_000);
    }
    b.run(FAST, four_turns());
    b.ms(16 * 60_000);
    assert_eq!(b.start(FAST, four_turns()), Err(Refusal::NotAsked));
}

#[test]
fn after_a_web_stop_it_goes_on_when_somebody_asks() {
    let ask: [fn(&mut Bench); 2] = [|b| b.tap(), |b| b.send(ToPico::Go).unwrap()];
    for ask in ask {
        let mut b = Bench::asked();
        b.send(ToPico::Stop).unwrap();
        assert_eq!(b.safety(), SafetyState::Ready, "nothing was cut short");
        assert_eq!(b.start(FAST, four_turns()), Err(Refusal::NotAsked));

        let mut b = Bench::mid_turn();
        b.send(ToPico::Stop).unwrap();
        assert!(!b.motors_on());
        assert_eq!(b.safety(), Bench::stopped(StopReason::Requested, false));
        assert_eq!(b.ring(), Ring::Red);
        b.send(ToPico::Activity(Activity::WaitingForStart)).unwrap();
        assert_eq!(b.ring(), Ring::BlueBlink);
        ask(&mut b);
        assert_eq!(b.safety(), SafetyState::Ready);
        b.jog(Face::R, 0);
    }
}

#[test]
fn the_ring_follows_the_table_in_the_spec() {
    let mut b = Bench::new();
    assert_eq!(b.ring(), Ring::Dark);
    b.close_lid();
    for (activity, ring) in [
        (Activity::Idle, Ring::Blue),
        (Activity::WaitingForStart, Ring::BlueBlink),
        (Activity::Reading, Ring::White),
        (Activity::Solved, Ring::Green),
        (Activity::Failed, Ring::Red),
    ] {
        b.send(ToPico::Activity(activity)).unwrap();
        assert_eq!(b.ring(), ring, "{activity:?}");
    }
    // Green lasts until the lid opens, and isn't back when it closes.
    b.send(ToPico::Activity(Activity::Solved)).unwrap();
    b.open_lid();
    assert_eq!(b.ring(), Ring::Dark);
    b.close_lid();
    assert_eq!(b.ring(), Ring::Blue);
    // Or until another run starts.
    b.send(ToPico::Activity(Activity::Solved)).unwrap();
    b.tap();
    b.start(FAST, four_turns()).unwrap();
    assert_eq!(b.ring(), Ring::White);
    b.until("the end", |b| !b.running());
    assert_eq!(b.ring(), Ring::Blue);
    b.heartbeat = false;
    b.ms(2100);
    assert_eq!(b.ring(), Ring::Dark, "no program running");
}

#[test]
fn blinking_is_even_and_starts_lit() {
    let mut b = Bench::ready();
    b.send(ToPico::Activity(Activity::WaitingForStart)).unwrap();
    let mut lit = Vec::new();
    for _ in 0..8 {
        b.ms(125);
        lit.push(b.outputs().ring_blue);
        b.ms(125);
    }
    assert_eq!(lit, [true, false, true, false, true, false, true, false]);
}

#[test]
fn lights_switch_themselves_off() {
    let mut b = Bench::ready();
    b.send(ToPico::Lights { ms: 300 }).unwrap();
    assert!(b.outputs().lights);
    b.ms(310);
    assert!(!b.outputs().lights);
    b.send(ToPico::Lights { ms: u32::MAX }).unwrap();
    b.ms(119_000);
    assert!(b.outputs().lights);
    b.ms(1100);
    assert!(!b.outputs().lights);
    b.send(ToPico::Lights { ms: 5000 }).unwrap();
    b.send(ToPico::Lights { ms: 0 }).unwrap();
    assert!(!b.outputs().lights);
}

#[test]
fn a_repeated_command_is_answered_but_not_done_again() {
    let mut b = Bench::asked();
    b.send_as(500, ToPico::Jog { face: Face::R, microsteps: 40 }).unwrap();
    b.until("the end", |b| !b.running());
    b.send_as(500, ToPico::Jog { face: Face::R, microsteps: 40 }).unwrap();
    b.ms(3000);
    assert_eq!(b.motors[Face::R.motor()].tip, 160);
    assert_eq!(b.count(|e| matches!(e, FromPico::JogDone { .. })), 1);
}

#[test]
fn another_version_may_only_stop() {
    let mut b = Bench::plugged_in(Some(calibrated()));
    assert_eq!(b.send(ToPico::Configure(config())), Err(Refusal::ProtocolMismatch));
    let other = ToPico::Hello { protocol: twist_protocol::PROTOCOL_VERSION + 1 };
    assert_eq!(b.send(other), Err(Refusal::ProtocolMismatch));
    assert_eq!(b.count(|e| matches!(e, FromPico::HelloAck { .. })), 2, "it still tells its version");
    b.heartbeat = false;
    assert_eq!(b.send(ToPico::Lights { ms: 100 }), Err(Refusal::ProtocolMismatch));
    b.send(ToPico::Stop).unwrap();
}

#[test]
fn bad_settings_are_refused() {
    let mut b = Bench::ready();
    for bad in [
        Config { microsteps: 0, ..config() },
        Config { microsteps: 3, ..config() },
        Config { microsteps: 64, ..config() },
        Config { hold_ms: 100, ..config() },
        Config { stuck_ms: 1500, ..config() },
    ] {
        assert_eq!(b.send(ToPico::Configure(bad)), Err(Refusal::BadConfig));
    }
}

#[test]
fn only_one_job_at_a_time() {
    let mut b = Bench::mid_turn();
    assert_eq!(b.send(ToPico::Jog { face: Face::R, microsteps: 1 }), Err(Refusal::Busy));
    assert_eq!(b.send(ToPico::ConfirmSquare), Ok(()), "nothing to confirm");
    assert_eq!(b.send(ToPico::SetSquare { face: Face::R }), Err(Refusal::Busy));
    assert_eq!(b.send(ToPico::Configure(config())), Err(Refusal::Busy));
    assert_eq!(b.start(FAST, four_turns()), Err(Refusal::Busy));
    b.until("the end", |b| !b.running());
    // The second run was loaded meanwhile.
    b.send(ToPico::StartRun { run: 1, late_ms: 0 }).unwrap();
}

#[test]
fn a_run_reports_each_step_and_writes_flash_twice() {
    let mut b = Bench::asked();
    let writes = b.writes;
    b.run(FAST, four_turns());
    b.ms(100);
    assert_eq!(b.writes - writes, 2);
    let mut at = 0;
    let mut story = Vec::new();
    for (_, e) in &b.events {
        let (name, at_us) = match e {
            FromPico::RunStarted { at_us, .. } => ("started", *at_us),
            FromPico::StepDone { step, at_us, .. } => (["0", "1", "2", "3"][usize::from(*step)], *at_us),
            FromPico::RunFinished { at_us, .. } => ("finished", *at_us),
            _ => continue,
        };
        assert!(at_us >= at);
        at = at_us;
        story.push(name);
    }
    assert_eq!(story, ["started", "0", "1", "2", "3", "finished"]);
}

#[test]
fn status_comes_twenty_times_a_second_and_at_once_on_a_change() {
    let mut b = Bench::ready();
    b.ms(200);
    let before = b.count(|e| matches!(e, FromPico::Status(_)));
    b.ms(1000);
    let regular = b.count(|e| matches!(e, FromPico::Status(_))) - before;
    assert!((19..=21).contains(&regular), "{regular}");
    b.ms(7);
    b.set(|i| i.loop_closed = false);
    let last = b.events.iter().rev().find_map(|(at, e)| match e {
        FromPico::Status(s) => Some((*at, s.safety)),
        _ => None,
    });
    assert_eq!(last, Some((b.now, SafetyState::Open)));
}

#[test]
fn a_motor_wired_the_other_way_round_turns_clockwise_when_told() {
    let mut b = Bench::asked();
    let mut reversed = [false; 6];
    reversed[Face::L.motor()] = true;
    b.send(ToPico::Configure(Config { reversed, ..config() })).unwrap();
    b.run(FAST, vec![turn(Face::L, Amount::Cw), turn(Face::R, Amount::Cw)]);
    b.jog(Face::L, 400);
    assert_eq!(b.motors.map(|m| m.tip), [1600, 0, -3200, 0, 0, 0]);
    assert!(b.square_known(), "a jog by a quarter turn ends square");
}

#[test]
fn a_change_of_microsteps_keeps_square() {
    let mut b = Bench::asked();
    for microsteps in [1, 32, 2, 16, 4, 8] {
        b.send(ToPico::Configure(Config { microsteps, ..config() })).unwrap();
        b.run(FAST, four_turns());
        b.run(FAST, vec![turn(Face::D, Amount::Cw)]);
        assert!(b.square_known());
        // Phases that a coarse mode can't reach are off by less than half a step at worst.
        let grid = 32 / i32::from(microsteps);
        for m in b.motors {
            assert!(((m.tip + 800).rem_euclid(1600) - 800).abs() <= grid / 2, "{microsteps}: {}", m.tip);
        }
    }
    assert!(b.is_square());
}

#[test]
fn other_tips_must_find_square_again() {
    let mut b = Bench::ready();
    b.send(ToPico::Configure(Config { tips: Tips::Corner, ..config() })).unwrap();
    assert!(!b.square_known());
    b.tap();
    assert_eq!(b.start(FAST, vec![turn(Face::R, Amount::Cw)]), Err(Refusal::SquareUnknown));
}

#[test]
fn a_failed_write_is_tried_again() {
    let mut c = twist_controller::Controller::new(0, Default::default(), None, ResetReason::PowerUp, "x");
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

#[test]
fn overshoot_and_return_are_held_to_twenty_degrees() {
    let units = |degrees: f32| (degrees / 90.0 * 1600.0) as i32;
    for (overshoot_deg, return_deg, high, low) in
        [(1e9, 0.0, 20.0, 0.0), (20.0, 1e9, 20.0, 0.0), (0.0, 1e9, 0.0, -20.0), (f32::NAN, -5.0, 0.0, 0.0)]
    {
        let mut b = Bench::asked();
        b.start(Speed { overshoot_deg, return_deg, ..FAST }, vec![turn(Face::R, Amount::Cw)]).unwrap();
        let (mut highest, mut last) = (0, 0);
        let mut back = 0;
        while b.running() {
            b.us(100);
            let tip = b.motors[Face::R.motor()].tip;
            // Only what comes after the farthest point is the return.
            back = if tip > highest { tip } else { back.min(tip) };
            highest = highest.max(tip);
            last = tip;
        }
        assert_eq!(last, 1600);
        // To the nearest microstep, which is four units.
        assert!((highest - 1600 - units(high)).abs() <= 4, "{overshoot_deg}: up to {highest}");
        assert!((back - 1600 - units(low)).abs() <= 4, "{return_deg}: back to {back}");
    }
}

#[test]
fn times_of_steps_must_make_sense() {
    let mut b = Bench::asked();
    for bad in [&[0][..], &[0, 1, 2], &[0, 1, 2, 3, 4], &[0, 2, 1, 3], &[0, 1, 2, LATEST_START_MS + 1]] {
        assert_eq!(b.load(FAST, four_turns(), bad), Err(Refusal::BadStarts), "{bad:?}");
    }
    b.load(FAST, four_turns(), &[0, 0, 5, LATEST_START_MS]).unwrap();
}

#[test]
fn a_run_that_is_late_catches_up_in_its_pauses() {
    let ends = |late_ms, starts: &[u32]| {
        let mut b = Bench::asked();
        // Nothing can be later than the clock has been running.
        b.ms(70_000);
        b.load(FAST, four_turns(), starts).unwrap();
        let asked = b.now;
        b.send(ToPico::StartRun { run: 1, late_ms }).unwrap();
        b.until("the end", |b| !b.running());
        assert!(b.is_square() && b.square_known());
        (b.now - asked) / 1000
    };
    let slow = [0, 1000, 2000, 6000];
    let usual = ends(0, &slow);
    for late in [150, 700, 1500] {
        let end = ends(late, &slow);
        assert!((usual - end).abs_diff(u64::from(late)) <= 3, "{late}: {usual}, then {end}");
    }
    // Without any pause there is nothing to catch up with, and the turns stay as they are.
    assert_eq!(ends(u16::MAX, &[]), ends(0, &[]));
    assert!(ends(u16::MAX, &slow).abs_diff(ends(0, &[])) <= 1);
}

#[test]
fn waiting_steps_of_an_open_run_can_be_replaced_until_they_begin() {
    let mut b = Bench::asked();
    let [r, u, r_back, u_back] = four_turns()[..] else { unreachable!() };
    b.follow(FAST).unwrap();
    assert_eq!(b.steps(1, vec![r]), Err(Refusal::BadStep), "there is no step before it");
    b.steps(0, vec![r, u, u]).unwrap();
    b.ms(20);
    // The first one has begun by now.
    assert_eq!(b.steps(0, vec![u]), Err(Refusal::TooLate));
    b.steps(1, vec![r_back, u]).unwrap();
    b.steps(2, vec![u_back]).unwrap();
    b.until("three turns", |b| b.steps_done() == 3);
    b.ms(200);
    assert_eq!(b.steps_done(), 3);
    let tips = [Face::R, Face::U].map(|f| b.motors[f.motor()].tip);
    assert_eq!(tips, [0, -1600]);
    b.steps(3, vec![u, r]).unwrap();
    b.send(ToPico::EndRun { run: 1 }).unwrap();
    b.until("the end", |b| !b.running());
    assert_eq!(b.count(|e| matches!(e, FromPico::RunFinished { .. })), 1);
    assert_eq!(b.steps(4, vec![u]), Err(Refusal::NoSuchRun));
}

#[test]
fn steps_of_an_open_run_flow_into_each_other() {
    let mut b = Bench::asked();
    b.follow(FAST).unwrap();
    b.ms(10);
    let sent = b.now;
    // Each comes while the one before is being done.
    for (n, step) in four_turns().into_iter().enumerate() {
        b.steps(n as u16, vec![step]).unwrap();
        if n < 3 {
            b.until("the one before", |b| b.steps_done() == n);
            b.ms(1);
        }
    }
    b.until("the last one", |b| b.steps_done() == 4);
    let each = twist_motion::turn_seconds(FAST.speed, FAST.accel, Amount::Cw) * 1e6 + 15e3;
    let took = (b.now - sent) as f32;
    assert!((took - 4.0 * each).abs() < 1500.0, "{took} instead of {}", 4.0 * each);
}
