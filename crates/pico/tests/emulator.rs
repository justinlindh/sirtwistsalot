//! The finished program for the Pico, in an emulator of the whole chip. `make pico-emulator` runs this.
//!
//! The test is the Pi, the lid, the drivers and an oscilloscope on every pin. In the emulator each instruction
//! takes one cycle of the clock, which is less than on the real chip.

#[path = "bench/limit.rs"]
mod limit;

use std::io::{BufRead, BufReader, Lines, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use twist_motion::{Drive, Limits, Movement};
use twist_pico::pins::{BLUE, DIR, ENABLE, FAULT, GREEN, LIGHTS, LOOP, MODE, RED, START, STEP};
use twist_protocol::frame::{self, Decoder};
use twist_protocol::{Config, FromPico, PROTOCOL_VERSION, Refusal, ResetReason, Speed, Status, ToPico};
use twist_types::{Activity, Amount, Face, SafetyState, Step, StopReason, Tips, Turn};

const CYCLES_PER_US: u64 = 150;

/// The profile *Full*.
const FULL: Speed =
    Speed { speed: 4500.0, accel: 220_000.0, settle_ms: 8, overshoot_deg: 3.5, return_deg: 3.5 };
/// More than the controller allows, so this gives its limits.
const LIMITS: Speed = Speed { speed: 1e6, accel: 1e9, settle_ms: 8, overshoot_deg: 20.0, return_deg: 20.0 };

#[derive(Clone, Copy, Debug)]
struct Edge {
    cycle: u64,
    pin: usize,
    high: bool,
}

struct Chip {
    process: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    decoder: Decoder,
    seq: u16,
    cycle: u64,
    boots: u64,
    /// Of the main loop, in cycles.
    longest_round: u64,
    lowest_stack: u64,
    writes: u64,
    /// What the bring-up program has said.
    usb: String,
    edges: Vec<Edge>,
    /// The levels before the first of these edges.
    levels: [bool; 32],
    events: Vec<(u64, FromPico)>,
}

impl Drop for Chip {
    fn drop(&mut self) {
        let _ = writeln!(self.input, "quit");
        let _ = self.process.wait();
    }
}

impl Chip {
    fn start() -> Self {
        Self::with("PICO_EMULATOR")
    }

    fn with(variable: &str) -> Self {
        limit::minutes(15);
        let command = std::env::var(variable).expect("make pico-emulator sets this");
        let mut words = command.split_whitespace();
        let mut process = Command::new(words.next().unwrap())
            .args(words)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the emulator starts");
        let mut chip = Chip {
            input: process.stdin.take().unwrap(),
            output: BufReader::new(process.stdout.take().unwrap()).lines(),
            process,
            decoder: Decoder::new(),
            seq: 0,
            cycle: 0,
            boots: 0,
            longest_round: 0,
            lowest_stack: u64::MAX,
            writes: 0,
            usb: String::new(),
            edges: Vec::new(),
            levels: [false; 32],
            events: Vec::new(),
        };
        chip.pin(START, true);
        chip.lid(true);
        chip
    }

    fn tell(&mut self, line: &str) {
        writeln!(self.input, "{line}").unwrap();
    }

    fn pin(&mut self, pin: usize, high: bool) {
        self.tell(&format!("pin {pin} {}", u8::from(high)));
    }

    /// With the motors' power, which takes much longer to go in truth.
    fn lid(&mut self, closed: bool) {
        self.pin(LOOP, closed);
        self.pin(FAULT, closed);
        self.volts(if closed { 24.0 } else { 14.0 });
    }

    /// Sends the drivers home.
    fn open_and_close(&mut self) {
        self.lid(false);
        self.ms(20);
        self.lid(true);
        self.ms(20);
    }

    fn volts(&mut self, volts: f64) {
        self.tell(&format!("adc 0 {}", (volts / 13.0 / 3.3 * 4096.0) as u16));
    }

    fn us(&mut self, us: u64) {
        self.tell(&format!("run {}", us * CYCLES_PER_US));
        self.input.flush().unwrap();
        loop {
            let line = self.output.next().expect("the emulator goes on").unwrap();
            let words: Vec<&str> = line.split_whitespace().collect();
            let number = |i: usize| words[i].parse::<u64>().unwrap();
            match words[0] {
                "e" => self.edges.push(Edge {
                    cycle: number(1),
                    pin: number(2) as usize,
                    high: words[3] == "true",
                }),
                "u" => {
                    let byte = u8::from_str_radix(words[2], 16).unwrap();
                    if let Some(frame) = self.decoder.push(byte) {
                        self.events.push((number(1), frame.expect("no frame is damaged").message));
                    }
                }
                "c" => {
                    let text = (0..words[2].len()).step_by(2).map(|i| &words[2][i..i + 2]);
                    self.usb.extend(text.map(|hex| char::from(u8::from_str_radix(hex, 16).unwrap())));
                }
                _ => {
                    (self.cycle, self.boots) = (number(1), number(2));
                    self.longest_round = self.longest_round.max(number(3));
                    self.lowest_stack = self.lowest_stack.min(u64::from_str_radix(words[4], 16).unwrap());
                    self.writes = number(5);
                    return;
                }
            }
        }
    }

    fn ms(&mut self, ms: u64) {
        // The Pi is alive.
        for _ in 0..ms.div_ceil(100) {
            self.post(&ToPico::Heartbeat);
            self.us(ms.min(100) * 1000);
        }
    }

    fn post(&mut self, command: &ToPico) {
        self.seq += 1;
        let bytes = frame::encode(self.seq, command).unwrap();
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        self.tell(&format!("uart {hex}"));
    }

    fn send(&mut self, command: ToPico) -> Result<(), Refusal> {
        self.post(&command);
        let seq = self.seq;
        let before = self.events.len();
        for _ in 0..40 {
            self.us(500);
            let answer = self.events[before..].iter().find_map(|(_, e)| match e {
                FromPico::Ack { seq: s } if *s == seq => Some(Ok(())),
                FromPico::Refused { seq: s, why } if *s == seq => Some(Err(*why)),
                _ => None,
            });
            if let Some(answer) = answer {
                return answer;
            }
        }
        panic!("no answer to {command:?}");
    }

    fn until(&mut self, what: &str, done: impl Fn(&Chip) -> bool) {
        for _ in 0..200 {
            if done(self) {
                return;
            }
            self.ms(10);
        }
        panic!("never came to {what}: {:?}", self.events.last());
    }

    fn greet(&mut self, microsteps: u8) {
        self.send(ToPico::Hello { protocol: PROTOCOL_VERSION }).unwrap();
        let config =
            Config { tips: Tips::Claw, microsteps, reversed: [false; 6], hold_ms: 1000, stuck_ms: 5000 };
        self.send(ToPico::Configure(config)).unwrap();
    }

    fn tap(&mut self) {
        self.pin(START, false);
        self.ms(50);
        self.pin(START, true);
        self.ms(50);
    }

    fn status(&self) -> Status {
        let status = |(_, e): &(u64, FromPico)| if let FromPico::Status(s) = e { Some(*s) } else { None };
        self.events.iter().rev().find_map(status).expect("there was a status")
    }

    /// Stores every motor's phase as square, as the guided steps do.
    fn calibrate(&mut self) {
        self.tap();
        for face in Face::MOTORS {
            // Each tip sits a little differently on its shaft.
            self.send(ToPico::Jog { face, microsteps: 3 + 4 * face.motor() as i32 }).unwrap();
            self.until("the end of the move", |c| c.status().safety == SafetyState::Ready);
            self.send(ToPico::SetSquare { face }).unwrap();
        }
        self.send(ToPico::ConfirmSquare).unwrap();
        self.ms(100);
        assert!(self.status().square_known);
    }

    fn load(&mut self, speed: Speed, steps: &[Step]) {
        let steps = steps.iter().copied().collect();
        let load = ToPico::LoadRun { run: 1, speed, steps, starts_ms: Default::default() };
        self.send(load).unwrap();
        self.forget();
    }

    /// Everything that was seen so far.
    fn forget(&mut self) {
        for edge in self.edges.drain(..) {
            self.levels[edge.pin] = edge.high;
        }
        self.events.clear();
    }

    /// The level of a pin at this moment, and since when it had that.
    fn level(&self, pin: usize, cycle: u64) -> (bool, Option<u64>) {
        let last = self.edges.iter().rev().find(|e| e.pin == pin && e.cycle <= cycle);
        last.map_or((self.levels[pin], None), |e| (e.high, Some(e.cycle)))
    }

    fn is_over(&self) -> bool {
        let ends = |e: &FromPico| matches!(e, FromPico::RunFinished { .. } | FromPico::RunStopped { .. });
        self.events.iter().any(|(_, e)| ends(e))
    }

    /// When a pin went to this level.
    fn changes(&self, pin: usize, high: bool) -> Vec<u64> {
        self.edges.iter().filter(|e| e.pin == pin && e.high == high).map(|e| e.cycle).collect()
    }
}

fn us(cycles: u64) -> f64 {
    cycles as f64 / CYCLES_PER_US as f64
}

fn a_new_machine() -> Chip {
    let mut chip = Chip::start();
    chip.ms(100);
    chip
}

#[test]
#[ignore = "needs the emulator: make pico-emulator"]
fn it_starts_says_hello_and_keeps_the_motors_off() {
    let mut chip = a_new_machine();
    let Some((at, FromPico::HelloAck { protocol, firmware, reset, square_known })) = chip.events.first()
    else {
        panic!("{:?}", chip.events.first())
    };
    println!("hello from {firmware:?}, {:.0} µs after the start of the program", us(*at));
    assert_eq!((*protocol, *reset, *square_known), (PROTOCOL_VERSION, ResetReason::PowerUp, false));
    assert!(chip.changes(ENABLE, false).is_empty(), "ENABLE never goes low");
    chip.greet(16);
    assert_eq!(chip.status().safety, SafetyState::Ready);
    let mv = chip.status().inputs.motor_mv;
    assert!((23_900..24_100).contains(&mv), "{mv} mV");
    assert_eq!(chip.boots, 1);

    // Lights and ring do as they are told.
    chip.send(ToPico::Lights { ms: 1000 }).unwrap();
    chip.send(ToPico::Activity(Activity::Solved)).unwrap();
    chip.ms(20);
    let high = [LIGHTS, RED, GREEN, BLUE].map(|p| chip.level(p, u64::MAX).0);
    assert_eq!(high, [true, false, true, false]);
    // Frames with an edge missing or bytes changed get no answer, and the next one does.
    chip.tell("uart 00112233");
    chip.tell("uart ffffffffffffff00");
    chip.send(ToPico::Heartbeat).unwrap();
}

#[test]
#[ignore = "needs the emulator: make pico-emulator"]
fn pulses_come_exactly_when_the_movement_says() {
    for (name, speed, mode) in [("Full", FULL, 16), ("Full", FULL, 32), ("the limits", LIMITS, 32)] {
        let mut chip = a_new_machine();
        chip.greet(mode);
        chip.calibrate();
        chip.open_and_close();
        chip.tap();
        let turn = |f, a| Turn::new(f, a);
        let steps = [
            Step::pair(turn(Face::R, Amount::Cw), turn(Face::L, Amount::Half)).unwrap(),
            Step::single(turn(Face::U, Amount::Ccw)),
            Step::pair(turn(Face::F, Amount::Ccw), turn(Face::B, Amount::Ccw)).unwrap(),
        ];
        chip.load(speed, &steps);
        chip.send(ToPico::StartRun { run: 1, late_ms: 0 }).unwrap();
        chip.until("the end of the run", Chip::is_over);
        assert!(chip.events.iter().any(|(_, e)| matches!(e, FromPico::RunFinished { .. })));

        // The motors go on once, and every phase is right within 0.3 ms.
        let on = chip.changes(ENABLE, false);
        assert_eq!(on.len(), 1);
        let aligned = |e: &&Edge| STEP.contains(&e.pin) && e.high && e.cycle < on[0] + 300 * CYCLES_PER_US;
        let aligning: Vec<Edge> = chip.edges.iter().filter(aligned).copied().collect();
        println!(
            "{name}, 1/{mode}: {} pulses to align, {:.2} to {:.1} µs after ENABLE",
            aligning.len(),
            us(aligning[0].cycle - on[0]),
            us(aligning.last().unwrap().cycle - on[0])
        );
        assert!(aligning[0].cycle - on[0] >= 98, "ENABLE comes 650 ns before STEP");

        let limits = Limits::for_tips(Tips::Claw);
        let mut after = on[0] + 300 * CYCLES_PER_US;
        let (mut worst, mut shortest) = (0, u64::MAX);
        for step in steps {
            let drives: Vec<Drive> = step
                .turns()
                .map(|t| {
                    Drive::quarters(t.face.motor(), t.amount.quarters().into(), mode).past(
                        mode,
                        speed.overshoot_deg,
                        speed.return_deg,
                    )
                })
                .collect();
            let movement =
                Movement::turn(mode, &drives, limits.hold(speed.speed, speed.accel), speed.settle_ms);
            // The first pulse of either motor tells when the state machines began.
            let mut began = None;
            for (motor, track) in movement.tracks().iter().enumerate().filter(|(_, t)| t.pulses() > 0) {
                let rises: Vec<u64> = chip.changes(STEP[motor], true);
                let falls: Vec<u64> = chip.changes(STEP[motor], false);
                let first = rises.iter().position(|c| *c > after).unwrap();
                for (n, pulse) in track.clone().enumerate() {
                    let rise = rises[first + n];
                    let planned = pulse.at_ns * 150 / 1000;
                    let began = *began.get_or_insert(rise - planned);
                    worst = worst.max((rise - began).abs_diff(planned));
                    let fall = *falls.iter().find(|c| **c > rise).unwrap();
                    assert!(us(fall - rise) >= 1.9, "STEP is high for {} µs", us(fall - rise));
                    if n > 0 {
                        shortest = shortest.min(rise - rises[first + n - 1]);
                    }
                    let (dir_high, since) = chip.level(DIR[motor], rise);
                    assert_eq!(dir_high, pulse.dir_high, "DIR at pulse {n}");
                    assert!(since.is_none_or(|s| us(rise - s) >= 0.65), "DIR settles before STEP");
                }
            }
            after = began.unwrap() + movement.lasts_ns() * 150 / 1000;
        }
        println!(
            "{name}, 1/{mode}: up to {:.1} kHz, and no pulse more than {:.0} ns from its place",
            CYCLES_PER_US as f64 * 1000.0 / shortest as f64,
            us(worst) * 1000.0
        );
        assert!(worst <= 6, "{worst} cycles");
        let modes = MODE.map(|p| chip.level(p, u64::MAX).0);
        assert_eq!(modes, [mode == 32, false, true]);
        println!(
            "longest round of the main loop {:.0} µs, stack {} bytes",
            us(chip.longest_round),
            0x2000_8000 - chip.lowest_stack
        );
        assert!(us(chip.longest_round) < 500.0);
        chip.ms(50);
        assert!(chip.status().square_known);
    }
}

/// In the middle of a slow, long turn.
fn turning() -> Chip {
    let mut chip = a_new_machine();
    chip.greet(16);
    chip.calibrate();
    chip.tap();
    chip.load(FULL, &[Step::single(Turn::new(Face::R, Amount::Half)); 8]);
    chip.send(ToPico::StartRun { run: 1, late_ms: 0 }).unwrap();
    while chip.changes(STEP[0], true).len() < 500 {
        chip.us(500);
    }
    assert!(!chip.is_over());
    chip.forget();
    chip
}

#[test]
#[ignore = "needs the emulator: make pico-emulator"]
fn the_motors_go_off_at_once() {
    type Cause = (&'static str, fn(&mut Chip), StopReason, u64);
    let causes: [Cause; 6] = [
        ("the loop opens", |c| c.pin(LOOP, false), StopReason::LoopOpened, 500),
        (
            "the loop opens for 1 µs",
            |c| {
                c.pin(LOOP, false);
                c.us(1);
                c.pin(LOOP, true);
            },
            StopReason::LoopOpened,
            500,
        ),
        ("a driver trips", |c| c.pin(FAULT, false), StopReason::DriverFault, 500),
        ("the voltage falls", |c| c.volts(12.0), StopReason::PowerLost, 1000),
        ("Start is pressed", |c| c.pin(START, false), StopReason::StartPressed, 16_000),
        ("the Pi says stop", |c| c.post(&ToPico::Stop), StopReason::Requested, 1000),
    ];
    for (what, cause, reason, within_us) in causes {
        let mut chip = turning();
        let before = chip.cycle;
        cause(&mut chip);
        chip.us(20_000);
        let off = *chip.changes(ENABLE, true).first().expect("the motors go off");
        println!("{what}: ENABLE is high after {:.1} µs", us(off - before));
        assert!(us(off - before) < within_us as f64);
        for motor in STEP {
            assert!(chip.changes(motor, true).iter().all(|c| *c < off), "a pulse after that");
        }
        chip.ms(20);
        let stopped = chip.events.iter().find_map(|(_, e)| match e {
            FromPico::RunStopped { reason, .. } => Some(*reason),
            _ => None,
        });
        assert_eq!(stopped, Some(reason));
    }
}

#[test]
#[ignore = "needs the emulator: make pico-emulator"]
fn a_program_that_breaks_switches_the_motors_off_and_says_why() {
    for (what, breaks, within_us, says) in [
        ("the program hangs", ["poke 2007f000 e7fe", "jump 2007f000"].as_slice(), 10_100.0, None),
        ("a fault", &["fault"], 10.0, Some("Fault at 0x200")),
    ] {
        let mut chip = turning();
        let before = chip.cycle;
        breaks.iter().for_each(|line| chip.tell(line));
        chip.us(15_000);
        let off = chip.changes(ENABLE, true)[0];
        // The clock begins anew with the chip.
        let took = if off > before { us(off - before) } else { us(off) + 10_000.0 };
        println!("{what}: ENABLE is high after {took:.1} µs");
        assert!(took < within_us);
        chip.us(100_000);
        assert_eq!(chip.boots, 2);
        let reset = chip.events.iter().find_map(|(_, e)| match e {
            FromPico::HelloAck { reset, square_known, .. } => Some((*reset, *square_known)),
            _ => None,
        });
        assert_eq!(reset, Some((ResetReason::Watchdog, false)), "it was in the middle of a turn");
        let log = chip.events.iter().find_map(|(_, e)| match e {
            FromPico::Log { text, .. } => Some(text.as_str()),
            _ => None,
        });
        println!("  then it says {log:?}");
        assert_eq!(says.is_some(), log.is_some());
        assert!(says.is_none_or(|s| log.unwrap().contains(s)));
        // The drivers may stand anywhere now.
        chip.greet(16);
        assert_eq!(
            chip.status().safety,
            SafetyState::Stopped { reason: StopReason::PowerLost, needs_lid: true }
        );
        chip.open_and_close();
        assert_eq!(chip.status().safety, SafetyState::Ready);
    }
}

#[test]
#[ignore = "needs the emulator: make pico-emulator"]
fn square_outlasts_the_power_and_the_mark_of_a_run_does_too() {
    let mut chip = a_new_machine();
    chip.greet(8);
    chip.calibrate();
    chip.tap();
    let hello = |chip: &Chip| {
        chip.events.iter().find_map(|(_, e)| match e {
            FromPico::HelloAck { reset, square_known, .. } => Some((*reset, *square_known)),
            _ => None,
        })
    };
    // Enough for both sectors to be used up.
    for _ in 0..20 {
        chip.load(FULL, &[Step::single(Turn::new(Face::U, Amount::Cw))]);
        chip.send(ToPico::StartRun { run: 1, late_ms: 0 }).unwrap();
        chip.until("the end of the run", Chip::is_over);
        chip.ms(60);
    }
    println!("{} writes, longest round {:.0} µs", chip.writes, us(chip.longest_round));
    chip.forget();
    chip.tell("reset");
    chip.ms(100);
    assert_eq!(hello(&chip), Some((ResetReason::PowerUp, true)));

    chip.greet(8);
    chip.tap();
    chip.load(FULL, &[Step::single(Turn::new(Face::U, Amount::Half)); 4]);
    chip.send(ToPico::StartRun { run: 1, late_ms: 0 }).unwrap();
    while chip.changes(STEP[Face::U.motor()], true).len() < 200 {
        chip.us(500);
    }
    chip.forget();
    chip.tell("reset");
    chip.ms(100);
    assert_eq!(hello(&chip), Some((ResetReason::PowerUp, false)), "the run never ended");
}

/// The steps of `flash_pico` in `deploy/files/pico.cfg`, with a power cut after each.
#[test]
#[ignore = "needs the emulator: make pico-emulator"]
fn a_program_that_is_only_partly_written_never_starts() {
    let binary = std::fs::read(std::env::var("PICO_BINARY").expect("make pico-emulator sets this")).unwrap();
    let hex = |part: &[u8]| part.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let (start, rest) = binary.split_at(512);
    let mut chip = a_new_machine();
    chip.greet(16);
    chip.calibrate();
    let mut steps = vec![format!("erase 0 {}", binary.len().next_multiple_of(4096))];
    let mut at = 512;
    for part in rest.chunks(rest.len().div_ceil(5)) {
        steps.push(format!("flash {at:x} {}", hex(part)));
        at += part.len();
    }
    // The chip writes 256 bytes at a time.
    steps.extend(start.chunks(256).enumerate().map(|(i, page)| format!("flash {:x} {}", i * 256, hex(page))));
    let last = steps.len() - 1;
    for (i, step) in steps.iter().enumerate() {
        chip.tell(step);
        chip.forget();
        chip.decoder = Decoder::new();
        chip.tell("reset");
        chip.us(20_000);
        let hello = chip.events.iter().find(|(_, e)| matches!(e, FromPico::HelloAck { .. }));
        assert_eq!(hello.is_some(), i == last, "after step {i}");
        if i < last {
            assert!(
                chip.changes(ENABLE, false).is_empty()
                    && STEP.iter().all(|p| chip.changes(*p, true).is_empty())
            );
        }
    }
    let hello = chip.events.iter().find(|(_, e)| matches!(e, FromPico::HelloAck { .. }));
    let Some((_, FromPico::HelloAck { protocol, square_known, .. })) = hello else { unreachable!() };
    assert_eq!((*protocol, *square_known), (PROTOCOL_VERSION, true), "the square is still stored");
}

#[test]
#[ignore = "needs the emulator: make pico-emulator"]
fn the_bring_up_program_answers_over_usb() {
    let mut chip = Chip::with("PICO_EMULATOR_BRINGUP");
    let mut say = |line: &str, ms: u64| {
        let hex: String = line.bytes().chain(*b"\r").map(|b| format!("{b:02x}")).collect();
        chip.usb.clear();
        chip.tell(&format!("usb {hex}"));
        chip.us(ms * 1000);
        (std::mem::take(&mut chip.usb), std::mem::take(&mut chip.edges))
    };
    // The computer needs a moment to find it.
    say("", 1500);
    let (help, edges) = say("help", 100);
    assert!(help.contains("Every command ends with Enter."), "{help:?}");
    assert!(!edges.iter().any(|e| e.pin == ENABLE));
    let (inputs, _) = say("in", 100);
    println!("{}", inputs.trim());
    assert!(inputs.contains("Loop closed") && inputs.contains(" V "), "{inputs:?}");
    let (stopped, _) = say("", 50);
    assert!(stopped.contains("Stopped."), "{stopped:?}");
    let (_, edges) = say("red", 50);
    assert!(edges.iter().any(|e| e.pin == RED && e.high));
    let (enable, _) = say("enable", 50);
    println!("{}", enable.trim());
    assert!(enable.contains("the resistors hold the motors off"), "{enable:?}");
    let (_, edges) = say("turn F", 1300);
    let steps: Vec<u64> = edges.iter().filter(|e| e.pin == STEP[3] && e.high).map(|e| e.cycle).collect();
    let gaps = steps.windows(2).map(|w| us(w[1] - w[0]));
    println!(
        "{} steps, {:.0} to {:.0} µs apart",
        steps.len(),
        gaps.clone().fold(f64::MAX, f64::min),
        gaps.fold(0.0, f64::max)
    );
    assert!((190..=202).contains(&steps.len()));
    assert_eq!(edges.iter().filter(|e| STEP.contains(&e.pin) && e.pin != STEP[3]).count(), 0);
    let (_, edges) = say("", 50);
    assert!(edges.iter().any(|e| e.pin == ENABLE && e.high), "any key stops it");
}
