//! The bring-up program's commands, on pretend pins.

use std::collections::VecDeque;
use std::fmt;

use twist_pico::bringup::{Bench, Bringup};
use twist_pico::pins::{BLUE, DIR, ENABLE, FAULT, GREEN, LOOP, RED, START, STEP};
use twist_protocol::ResetReason;

struct Pins {
    now: u64,
    out: [bool; 32],
    inputs: [bool; 32],
    fallen: [bool; 32],
    resistors: bool,
    released: bool,
    mv: u32,
    text: String,
    from_pi: VecDeque<u8>,
    to_pi: Vec<u8>,
    /// Steps of each motor, counted with their direction, while ENABLE was low.
    at: [i32; 6],
    /// Rises of STEP while the drivers were off.
    ignored: u32,
}

impl fmt::Write for Pins {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.text.push_str(s);
        Ok(())
    }
}

impl Bench for Pins {
    fn now(&mut self) -> u64 {
        // Waiting takes time.
        self.now += u64::from(self.released);
        self.now
    }
    fn write(&mut self, pin: usize, high: bool) {
        if let Some(m) = STEP.iter().position(|p| *p == pin)
            && high
            && !self.out[pin]
        {
            if self.out[ENABLE] {
                self.ignored += 1;
            } else {
                self.at[m] += if self.out[DIR[m]] { 1 } else { -1 };
            }
        }
        self.out[pin] = high;
    }
    fn read(&mut self, pin: usize) -> bool {
        match pin {
            ENABLE if self.released => self.resistors,
            LOOP | FAULT | START => self.inputs[pin],
            _ => self.out[pin],
        }
    }
    fn release(&mut self, pin: usize, released: bool) {
        assert_eq!(pin, ENABLE);
        self.released = released;
    }
    fn has_fallen(&mut self, pin: usize) -> bool {
        std::mem::take(&mut self.fallen[pin])
    }
    fn motor_mv(&mut self) -> u32 {
        self.mv
    }
    fn send_to_pi(&mut self, byte: u8) {
        self.to_pi.push(byte);
    }
    fn receive_from_pi(&mut self) -> Option<u8> {
        self.from_pi.pop_front()
    }
}

struct Evening {
    pins: Pins,
    bringup: Bringup,
    /// No computer at the USB plug.
    alone: bool,
}

impl Evening {
    /// Everything is closed and powered.
    fn new() -> Self {
        let mut pins = Pins {
            now: 1000,
            out: [false; 32],
            inputs: [true; 32],
            fallen: [false; 32],
            resistors: true,
            released: false,
            mv: 24_100,
            text: String::new(),
            from_pi: VecDeque::new(),
            to_pi: Vec::new(),
            at: [0; 6],
            ignored: 0,
        };
        pins.out[ENABLE] = true;
        Evening { pins, bringup: Bringup::new(ResetReason::PowerUp), alone: false }
    }

    /// Gives what it answers at once.
    fn say(&mut self, line: &str) -> String {
        self.pins.text.clear();
        for key in line.bytes().chain(*b"\r") {
            self.bringup.key(&mut self.pins, key);
        }
        std::mem::take(&mut self.pins.text)
    }

    /// Gives what it says meanwhile.
    fn ms(&mut self, ms: u64) -> String {
        self.pins.text.clear();
        for _ in 0..ms {
            self.pins.now += 1;
            self.bringup.poll(&mut self.pins, self.alone);
        }
        std::mem::take(&mut self.pins.text)
    }
}

#[test]
fn no_command_but_the_two_for_motors_touches_enable() {
    let mut e = Evening::new();
    let lines = [
        "", "?", "in", "red", "lights", "m0", "step R", "dir D", "enable", "pi", "nonsense", "turn", "turn X",
    ];
    for line in lines {
        e.say(line);
        for _ in 0..3000 {
            e.pins.now += 1;
            e.bringup.poll(&mut e.pins, false);
            assert!(e.pins.out[ENABLE], "{line:?}");
        }
        // Any key ends it.
        e.bringup.key(&mut e.pins, b' ');
        e.say("");
    }
    assert_eq!(e.pins.at, [0; 6]);
    assert_eq!(e.pins.ignored, 2, "the pin did move");
}

#[test]
fn outputs_go_on_and_off() {
    let mut e = Evening::new();
    assert!(e.say("red").contains("GP27 is high."));
    assert!(e.say("GREEN").contains("Every command"), "names are written small");
    assert!(e.say("green").contains("GP28 is high."));
    assert!(e.pins.out[RED] && e.pins.out[GREEN]);
    assert!(e.say("red").contains("GP27 is low."));
    assert!(!e.pins.out[RED] && e.pins.out[GREEN]);
}

#[test]
fn inputs_show_live_with_drops_too_short_to_see() {
    let mut e = Evening::new();
    e.say("in");
    let shown = e.ms(10);
    assert!(shown.contains("Loop closed") && shown.contains("24.1 V"), "{shown}");
    assert!(shown.contains("Start released"));
    e.pins.inputs[START] = false;
    assert!(e.ms(2).contains("Start pressed"), "at once");
    e.pins.fallen[FAULT] = true;
    assert!(e.ms(600).contains("loop 0, FAULT 1"));
}

#[test]
fn enable_tells_whether_the_resistors_are_there() {
    let mut e = Evening::new();
    assert!(e.say("enable").contains("the resistors hold the motors off"));
    e.pins.resistors = false;
    assert!(e.say("enable").contains("Check the 1.5 k"));
    assert!(e.pins.out[ENABLE] && !e.pins.released);
}

#[test]
fn a_motor_turns_a_quarter_and_back() {
    let mut e = Evening::new();
    e.say("turn u");
    let mut furthest = 0;
    for _ in 0..2400 {
        e.ms(1);
        furthest = furthest.max(e.pins.at[4]);
    }
    assert_eq!(furthest, 400, "50 full steps");
    assert!(e.ms(2200).contains("Done."));
    assert_eq!(e.pins.at, [0; 6]);
    assert!(e.pins.out[ENABLE]);
}

#[test]
fn a_turn_needs_everything_in_place_and_ends_with_any_key_or_the_lid() {
    let mut e = Evening::new();
    e.pins.mv = 21_000;
    assert!(e.say("turn R").contains("less than 22 V"));
    e.pins.mv = 24_000;
    for pin in [LOOP, FAULT] {
        e.pins.inputs[pin] = false;
        e.say("turn R");
        e.say("cutoff R");
        assert!(e.pins.out[ENABLE]);
        e.pins.inputs[pin] = true;
        e.say("turn R");
        e.ms(1000);
        assert!(!e.pins.out[ENABLE]);
        e.pins.inputs[pin] = false;
        assert!(e.ms(1).contains("The loop opened"));
        assert!(e.pins.out[ENABLE]);
        e.pins.inputs[pin] = true;
    }
    e.say("turn R");
    e.ms(1000);
    e.bringup.key(&mut e.pins, b'x');
    assert!(e.pins.out[ENABLE]);
}

#[test]
fn the_cutoff_test_goes_on_with_an_open_lid_for_a_minute() {
    let mut e = Evening::new();
    e.say("cutoff R");
    e.ms(5000);
    e.pins.inputs[LOOP] = false;
    e.pins.inputs[FAULT] = false;
    e.ms(10_000);
    assert!(!e.pins.out[ENABLE], "only the wiring may stop the motor");
    let mut furthest = 0;
    for _ in 0..4000 {
        e.ms(1);
        furthest = furthest.max(e.pins.at[0].abs());
    }
    assert!((399..=400).contains(&furthest), "{furthest}");
    assert!(e.ms(60_000).contains("The minute is over."));
    assert!(e.pins.out[ENABLE]);
}

#[test]
fn the_line_to_the_pi_shows_both_ways() {
    let mut e = Evening::new();
    e.say("pi");
    e.pins.from_pi.extend(b"ok\n");
    assert!(e.ms(3000).contains(r"o k \n"));
    assert_eq!(e.pins.to_pi, b"???");
}

impl Evening {
    /// Gives how long the drivers were on, and how far all motors have turned.
    fn press_start(&mut self) -> (u32, i32) {
        let before = self.pins.at;
        let mut on = 0;
        self.pins.inputs[START] = false;
        for ms in 0..3000 {
            self.pins.inputs[START] = ms > 100;
            self.ms(1);
            on += u32::from(!self.pins.out[ENABLE]);
        }
        let turned = std::array::from_fn::<i32, 6, _>(|m| self.pins.at[m] - before[m]);
        assert_eq!(turned, [turned[0]; 6]);
        assert!(self.pins.out[ENABLE]);
        (on, turned[0])
    }

    fn lid(&mut self, closed: bool) {
        self.pins.inputs[LOOP] = closed;
        self.pins.inputs[FAULT] = closed;
    }

    fn ring(&self) -> [bool; 3] {
        [RED, GREEN, BLUE].map(|pin| self.pins.out[pin])
    }
}

const RED_RING: [bool; 3] = [true, false, false];
const GREEN_RING: [bool; 3] = [false, true, false];
const BLUE_RING: [bool; 3] = [false, false, true];

#[test]
fn without_a_computer_start_shows_whether_the_drivers_forget() {
    let mut e = Evening::new();
    e.alone = true;
    e.ms(10);
    assert_eq!(e.ring(), GREEN_RING, "it has just got power");
    // Nobody knows where the drivers stand, so this only switches them on.
    assert!(matches!(e.press_start(), (1200..=1400, 0)));
    // A loop that opens for a moment proves nothing.
    e.lid(false);
    e.ms(50);
    e.lid(true);
    assert_eq!(e.press_start().1, 0);

    e.lid(false);
    e.ms(300);
    e.lid(true);
    assert_eq!(e.press_start().1, 12);
    assert_eq!(e.ring(), BLUE_RING);
    // Again and again, without moving it any further.
    assert_eq!((e.press_start().1, e.press_start().1), (0, 0));
    assert_eq!(e.ring(), BLUE_RING);

    // The Pico restarts.
    for (reason, ring) in [
        (ResetReason::PowerUp, GREEN_RING),
        (ResetReason::Requested, RED_RING),
        (ResetReason::Watchdog, RED_RING),
    ] {
        e.bringup = Bringup::new(reason);
        e.ms(10);
        assert_eq!(e.ring(), ring);
        assert!(matches!(e.press_start(), (1200..=1400, 0)), "it only looks");
    }
}

#[test]
fn start_moves_nothing_while_a_computer_is_there_or_something_is_missing() {
    let mut e = Evening::new();
    e.lid(false);
    e.ms(300);
    e.lid(true);
    assert_eq!(e.press_start(), (0, 0));
    e.alone = true;
    e.pins.mv = 5000;
    assert_eq!(e.press_start(), (0, 0));
    e.pins.inputs[START] = false;
    e.ms(50);
    assert_eq!(e.ring(), [true; 3], "not ready");
    e.pins.inputs[START] = true;
    e.ms(1);
    assert_eq!(e.ring(), GREEN_RING);
    // With everything there, an open lid and a computer both end it.
    e.pins.mv = 24_000;
    for by_lid in [true, false] {
        e.pins.inputs[START] = false;
        e.ms(100);
        assert!(!e.pins.out[ENABLE]);
        e.pins.inputs[START] = true;
        if by_lid {
            e.lid(false)
        } else {
            e.alone = false
        }
        e.ms(1);
        assert!(e.pins.out[ENABLE]);
        e.lid(true);
        e.ms(10);
    }
    assert_eq!(e.ring(), [false; 3], "the ring belongs to the terminal again");
}
