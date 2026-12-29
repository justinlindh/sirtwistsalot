//! What only the main loop decides: the serial line, moments that are too short to see, and falling behind.

mod bench;

use bench::*;
use twist_pico::volts::{READINGS, READINGS_PER_S, motor_mv};
use twist_protocol::{FromPico, ToPico, frame};
use twist_types::{Amount, Face, SafetyState, StopReason};

#[test]
fn an_input_that_was_low_for_a_moment_stops_the_motors() {
    let mut b = Bench::mid_turn();
    b.blip.0 = true;
    b.round();
    assert!(!b.motors_on(), "in the same round");
    b.ms(10);
    assert_eq!(b.count(|e| matches!(e, FromPico::RunStopped { reason: StopReason::LoopOpened, .. })), 1);

    let mut b = Bench::mid_turn();
    b.blip.1 = true;
    b.round();
    assert!(!b.motors_on());
    assert_eq!(b.safety(), Bench::stopped(StopReason::DriverFault, true));
}

#[test]
fn a_stop_from_the_pi_takes_one_round() {
    let mut b = Bench::mid_turn();
    let frame = frame::encode(999, &ToPico::Stop).unwrap();
    b.from_pi.extend(frame);
    b.round();
    assert!(!b.motors_on());
}

#[test]
fn a_loop_that_falls_behind_ends_the_run_and_forgets_square() {
    let mut b = Bench::ready();
    b.tap();
    b.start(FAST, vec![turn(Face::R, Amount::Half)]).unwrap();
    b.until("the turn", |b| b.motors[Face::R.motor()].tip > 0);
    // Not all of its pulses are ready yet.
    let hardware: &mut Hardware = &mut b;
    hardware.pass(400_000);
    b.round();
    assert!(!b.motors_on());
    assert!(!b.square_known());
}

#[test]
fn damaged_bytes_and_a_line_that_breaks_off_cost_nothing_but_themselves() {
    let mut b = Bench::ready();
    let mut half = frame::encode(500, &ToPico::Go).unwrap();
    half.truncate(5);
    b.from_pi.extend(half);
    b.from_pi.extend([0xff; 3000]);
    b.from_pi.extend([0; 40]);
    b.ms(50);
    // `send` insists on an answer.
    b.send(ToPico::Go).unwrap();
}

#[test]
fn a_blocked_line_keeps_the_latest_news() {
    let mut b = Bench::asked();
    b.events.clear();
    b.heartbeat = false;
    b.line_blocked = true;
    b.ms(100);
    b.open_lid();
    b.ms(2000);
    assert!(b.events.is_empty());
    b.line_blocked = false;
    b.ms(1);
    let last = b.events.last().map(|(_, e)| e.clone());
    assert!(matches!(last, Some(FromPico::Status(s)) if s.safety == SafetyState::Open), "{last:?}");
}

#[test]
fn a_silent_pi_ends_a_run_after_the_present_turn() {
    let mut b = Bench::asked();
    b.heartbeat = false;
    let slow = twist_protocol::Speed { speed: 180.0, accel: 1000.0, settle_ms: 100, ..FAST };
    b.start(slow, four_turns()).unwrap();
    b.until("the end", |b| !b.motors_on() && !b.running());
    assert!(b.is_square());
    assert_eq!(b.steps_done(), 1);
}

#[test]
fn the_voltage_is_the_mean_of_many_readings() {
    // 24 V at the motors are 1.846 V at the pin.
    let steady = [2291u16; READINGS];
    assert!((23_990..24_010).contains(&motor_mv(&steady)), "{}", motor_mv(&steady));
    assert_eq!(motor_mv(&[0; READINGS]), 0);
    assert_eq!(motor_mv(&[4095; READINGS]) / 100, 428);
    // The drivers' switching shows as a ripple of a volt and more, and one reading is far off.
    let mut noisy: [u16; READINGS] =
        std::array::from_fn(|i| if i % 3 == 0 { 2291 - 200 } else { 2291 + 100 });
    noisy[7] = 0;
    assert!((23_000..24_500).contains(&motor_mv(&noisy)), "{}", motor_mv(&noisy));
    // They take less time than the controller allows between two looks.
    assert!(READINGS as u32 * 1_000_000 / READINGS_PER_S < 500);
}

#[test]
fn the_last_words_before_a_restart_reach_the_pi() {
    let mut hardware = Hardware::new(Default::default(), Chip::new(3));
    hardware.now = 5;
    let words = format!("Panic in somewhere.rs:7: {}", "ä long story ".repeat(20));
    let reset = twist_protocol::ResetReason::Watchdog;
    let mut program = twist_pico::Program::new(hardware, reset, "test", Some(&words));
    program.round();
    let mut decoder = frame::Decoder::new();
    let first = program.hardware.to_pi.iter().find_map(|b| decoder.push::<FromPico>(*b)).unwrap().unwrap();
    assert!(
        matches!(first.message, FromPico::Log { text, .. } if text.starts_with("Panic in somewhere.rs:7"))
    );
}

#[test]
fn a_dead_flash_chip_is_told_and_keeps_the_motors_off_without_hanging() {
    let mut chip = Chip::new(4);
    chip.dead = true;
    let inputs = twist_types::Inputs { loop_closed: true, motor_mv: 24_000, ..Default::default() };
    let reset = twist_protocol::ResetReason::PowerUp;
    let mut program = twist_pico::Program::new(Hardware::new(inputs, chip), reset, "test", None);
    for _ in 0..20_000 {
        program.hardware.pass(100);
        program.round();
        assert!(!program.hardware.on);
    }
    let mut decoder = frame::Decoder::new();
    let told = std::mem::take(&mut program.hardware.to_pi);
    let told: Vec<FromPico> =
        told.iter().filter_map(|b| decoder.push(*b)).map(|f| f.unwrap().message).collect();
    let says = |e: &FromPico| matches!(e, FromPico::Log { text, .. } if text.contains("flash chip"));
    assert!(told.iter().any(says));
    assert!(told.iter().any(|e| matches!(e, FromPico::Status(s) if !s.square_known)));
}
