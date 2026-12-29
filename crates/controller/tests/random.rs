//! Random runs, stopped at random moments.

mod bench;

use bench::*;
use rand::{Rng, SeedableRng, rngs::StdRng, seq::IndexedRandom};
use twist_protocol::{FromPico, Refusal, Speed, ToPico};
use twist_types::{Amount, Face, Step, Turn};

fn some_turn(rng: &mut StdRng) -> Turn {
    let amount = *[Amount::Cw, Amount::Half, Amount::Ccw].choose(rng).unwrap();
    Turn::new(*Face::ALL.choose(rng).unwrap(), amount)
}

fn some_steps(rng: &mut StdRng, count: usize) -> Vec<Step> {
    let step = |_| {
        let a = some_turn(rng);
        let b = Turn::new(a.face.opposite(), some_turn(rng).amount);
        if rng.random_bool(0.3) { Step::pair(a, b).unwrap() } else { Step::single(a) }
    };
    (0..count).map(step).collect()
}

fn some_speed(rng: &mut StdRng) -> Speed {
    Speed {
        speed: rng.random_range(700.0..9000.0),
        accel: rng.random_range(8000.0..300_000.0),
        settle_ms: rng.random_range(0..40),
        overshoot_deg: if rng.random_bool(0.3) { rng.random_range(0.0..15.0) } else { 0.0 },
        return_deg: if rng.random_bool(0.3) { rng.random_range(0.0..15.0) } else { 0.0 },
    }
}

/// Turns each tip back to square, going by what the cameras would see.
fn find_square(b: &mut Bench) {
    for face in Face::MOTORS {
        b.jog(face, 0);
        let off = (b.motors[face.motor()].tip + 800).rem_euclid(1600) - 800;
        b.jog(face, -off / 4);
    }
    b.send(ToPico::ConfirmSquare).unwrap();
    b.ms(10);
    assert!(b.square_known() && b.is_square());
}

#[test]
fn thousands_of_turns_end_at_the_exact_angle() {
    let mut rng = StdRng::seed_from_u64(10);
    let mut b = Bench::asked();
    let mut expected = [0; 6];
    let mut turns = 0;
    while turns < 5000 {
        let steps = some_steps(&mut rng, 20);
        for t in steps.iter().flat_map(|s| s.turns()) {
            expected[t.face.motor()] += i32::from(t.amount.quarters()) * 1600;
            turns += 1;
        }
        let speed = some_speed(&mut rng);
        b.run(speed, steps);
        assert_eq!(b.motors.map(|m| m.tip), expected);
        b.events.clear();
        b.ms(20);
        match rng.random_range(0..4) {
            0 => b.cycle_lid(),
            1 => b.power_cut(),
            _ => continue,
        }
        b.ms(10);
        b.tap();
    }
}

#[test]
fn each_step_begins_when_it_is_due_or_right_after_the_one_before() {
    const SEED: u64 = 14;
    println!("seed {SEED}");
    let mut rng = StdRng::seed_from_u64(SEED);
    let mut b = Bench::asked();
    for _ in 0..150 {
        let count = rng.random_range(1..=64);
        let (speed, steps) = (some_speed(&mut rng), some_steps(&mut rng, count));
        let longest = *[20, 200, 3000].choose(&mut rng).unwrap();
        let mut starts: Vec<u32> = (0..count).map(|_| rng.random_range(0..longest * count as u32)).collect();
        starts.sort_unstable();
        let first = starts[0];
        starts.iter_mut().for_each(|s| *s -= first);
        b.events.clear();
        b.start_at(speed, steps.clone(), &starts).unwrap();
        b.until("the end", |b| !b.running());
        assert!(b.is_square());
        let began = b.events.iter().find_map(|(_, e)| match e {
            FromPico::RunStarted { at_us, .. } => Some(*at_us),
            _ => None,
        });
        let done = b.events.iter().filter_map(|(_, e)| match e {
            FromPico::StepDone { at_us, .. } => Some(at_us - began.unwrap()),
            _ => None,
        });
        // What the steps take without any times.
        let lasts = steps.iter().map(|step| {
            let half = step.turns().any(|t| t.amount == Amount::Half);
            let amount = if half { Amount::Half } else { Amount::Cw };
            let limits =
                twist_motion::Limits::for_tips(twist_types::Tips::Claw).hold(speed.speed, speed.accel);
            let turn = twist_motion::full_turn_seconds(
                limits.speed(),
                limits.accel(),
                amount,
                speed.overshoot_deg,
                speed.return_deg,
            );
            turn * 1e6 + f32::from(speed.settle_ms) * 1e3
        });
        let mut free = 0;
        for ((done, start), lasts) in done.zip(starts).zip(lasts) {
            let expected = (u64::from(start) * 1000).max(free) + lasts as u64;
            // The motors may have to go on first.
            assert!(
                (expected.saturating_sub(1000)..expected + 5000).contains(&done),
                "{done}, not {expected}"
            );
            free = done;
        }
        b.ms(20);
    }
}

#[test]
fn the_lid_opening_at_any_moment_stops_everything_within_a_millisecond() {
    let mut rng = StdRng::seed_from_u64(11);
    let mut b = Bench::asked();
    let mut cut = 0;
    for _ in 0..300 {
        let steps = some_steps(&mut rng, 5);
        let speed = some_speed(&mut rng);
        b.start(speed, steps).unwrap();
        b.us(rng.random_range(0..400_000));
        let was_on = b.motors_on();
        cut += u32::from(was_on);

        // Only the pin changes. The next regular call has to notice.
        b.inputs.loop_closed = false;
        b.inputs.fault = true;
        let opened = b.now;
        let movements = b.movements;
        b.us(1000);
        assert!(!b.motors_on());
        if was_on {
            assert!(b.off_at - opened <= 1000);
        }
        b.ms(rng.random_range(0..2000));
        b.close_lid();
        b.ms(1000);
        assert_eq!(b.start(speed, some_steps(&mut rng, 1)), Err(Refusal::NotAsked));
        assert_eq!(b.movements, movements, "moved without a new press");

        b.tap();
        if !b.square_known() {
            assert!(was_on);
            find_square(&mut b);
        }
        b.run(FAST, some_steps(&mut rng, 2));
        assert!(b.is_square());
        b.events.clear();
    }
    assert!(cut > 100, "only {cut} runs were cut short");
}

#[test]
fn a_power_cut_at_any_moment_never_leaves_a_wrong_square() {
    let mut rng = StdRng::seed_from_u64(12);
    let mut b = Bench::asked();
    let (mut known, mut unknown) = (0, 0);
    for _ in 0..400 {
        let steps = some_steps(&mut rng, 3);
        b.start(some_speed(&mut rng), steps).unwrap();
        b.us(rng.random_range(0..350_000));
        b.power_cut();
        b.ms(20);
        b.cycle_lid();
        b.tap();
        if b.square_known() {
            known += 1;
            assert!(b.is_square(), "it trusts a count that is wrong");
        } else {
            unknown += 1;
            find_square(&mut b);
        }
        b.run(FAST, some_steps(&mut rng, 2));
        assert!(b.is_square());
        b.ms(20);
        b.events.clear();
    }
    assert!(known > 10 && unknown > 100, "{known} known, {unknown} unknown");
}

#[test]
fn a_self_test_cut_off_at_any_moment_leaves_every_motor_where_it_belongs() {
    let mut rng = StdRng::seed_from_u64(13);
    let mut b = Bench::ready();
    for n in 0..400 {
        b.power_cut();
        b.ms(50);
        for _ in 0..rng.random_range(1..4) {
            let face = *Face::ALL.choose(&mut rng).unwrap();
            let _ = b.nudge(face, rng.random_bool(0.5));
            b.us(rng.random_range(0..300_000));
        }
        match n % 5 {
            0 => b.cycle_lid(),
            1 => b.power_cut(),
            2 => b.send(ToPico::Stop).unwrap(),
            3 => b.send(ToPico::Go).unwrap(),
            _ => {}
        }
        // A press only counts once the button has been seen released.
        b.ms(50);
        b.tap();
        b.ms(200);
        assert!(b.square_known() && !b.motors_on());
        b.run(FAST, some_steps(&mut rng, 2));
        assert!(b.is_square());
        b.ms(20);
        b.events.clear();
    }
}

#[test]
fn an_open_run_does_what_was_said_last_whenever_that_came() {
    let seed = rand::rng().random();
    println!("seed {seed}");
    let mut rng = StdRng::seed_from_u64(seed);
    let mut b = Bench::asked();
    for _ in 0..40 {
        b.events.clear();
        let before = b.motors.map(|m| m.tip);
        b.follow(some_speed(&mut rng)).unwrap();
        // What the Pico has, as far as the Pi knows.
        let mut all: Vec<Step> = Vec::new();
        for _ in 0..rng.random_range(1..60) {
            let from = b.steps_done() + rng.random_range(0..4);
            let count = rng.random_range(0..5);
            let steps = some_steps(&mut rng, count);
            match b.steps(from as u16, steps.clone()) {
                Ok(()) => {
                    all.truncate(from);
                    all.extend(steps);
                }
                Err(why) => {
                    let begun = if from > all.len() { Refusal::BadStep } else { Refusal::TooLate };
                    assert_eq!(why, begun);
                }
            }
            b.us(rng.random_range(0..300_000));
        }
        b.until("all steps", |b| b.steps_done() == all.len());
        let mut expected = before;
        for t in all.iter().flat_map(|s| s.turns()) {
            expected[t.face.motor()] += i32::from(t.amount.quarters()) * 1600;
        }
        assert_eq!(b.motors.map(|m| m.tip), expected);
        b.send(ToPico::EndRun { run: 1 }).unwrap();
        b.until("the end", |b| !b.running());
        b.ms(20);
    }
}
