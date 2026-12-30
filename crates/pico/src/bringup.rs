//! Trying out the wiring, one thing at a time. Only the bring-up program uses this.
//!
//! It takes lines of text and answers in text. The motors' drivers are off, except while `turn` or `cutoff` goes on.
//! Any key ends whatever goes on.
//!
//! Without a computer at the USB plug, the Start button and the ring show whether the drivers forget their phase
//! whenever the Pico takes them for reset. A driver that forgets goes back to its home phase. So the first press
//! turns the motors away from there and switches the drivers off, and the next one switches them on again: a motor
//! that jumps had a driver that was reset meanwhile.

use core::fmt::Write;

use twist_controller::START_MV;
use twist_protocol::ResetReason;
use twist_types::Face;

use crate::pins::{BLUE, DIR, ENABLE, FAULT, GREEN, LIGHTS, LOOP, MODE, RED, START, STEP, mode_bits};

/// The pins as such, and a text to somebody.
pub trait Bench: Write {
    /// Milliseconds since the start.
    fn now(&mut self) -> u64;
    fn write(&mut self, pin: usize, high: bool);
    fn read(&mut self, pin: usize) -> bool;
    /// Lets go of a pin, or drives it again.
    fn release(&mut self, pin: usize, released: bool);
    /// Whether the pin has gone low since the last time somebody asked.
    fn has_fallen(&mut self, pin: usize) -> bool;
    fn motor_mv(&mut self) -> u32;
    fn send_to_pi(&mut self, byte: u8);
    fn receive_from_pi(&mut self) -> Option<u8>;
}

/// 45° a second, slow enough for a motor to start and stop at once.
const MICROSTEPS: u8 = 8;
const STEP_MS: u64 = 5;
const QUARTER: u32 = 50 * MICROSTEPS as u32;
/// Lets the motor find its place before it turns.
const SETTLE_MS: u64 = 300;
const CUTOFF_MS: u64 = 60_000;
const SHOW_MS: u64 = 500;
/// 2.7° from home. There a motor stands well without current, so only a driver that was reset makes it jump. At
/// 3.6° it wouldn't know which way to go.
const AWAY: u32 = 12;
/// Long enough to see whether a motor jumps.
const LOOK_MS: u64 = 1000;
/// The drivers are at home once the loop has been open for this long.
const HOME_MS: u64 = 200;
/// A press of Start that isn't a bounce.
const PRESS_MS: u64 = 20;

pub const HELP: &str = "\
Every command ends with Enter. Any key ends what goes on.\r
  in            shows all inputs, live\r
  red, green, blue, lights, m0, m1, m2\r
                switches this output on, and off again\r
  step X, dir X switches this pin of motor X on and off, once a second\r
  enable        checks what holds the motors off without the Pico\r
  pi            sends a ? to the Pi every second, and shows what comes back\r
  turn X        turns motor X slowly by a quarter and back\r
  cutoff X      the same for a minute, whatever the lid does\r
X is one of R B L F U D.\r
";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Doing {
    Nothing,
    Inputs {
        shown_at: u64,
    },
    /// Switches a pin once a second.
    Blinking {
        pin: usize,
        since: u64,
    },
    Pi {
        sent_at: u64,
    },
    Turning {
        motor: usize,
        since: u64,
        done: u32,
        heeds_loop: bool,
    },
    /// The drivers of all motors are on, to turn them away from home, or only to look.
    Flicking {
        since: u64,
        done: u32,
        steps: u32,
    },
}

/// Red, green and blue of the ring.
type Color = [bool; 3];
const STARTED_WITH_POWER: Color = [false, true, false];
const STARTED_OTHERWISE: Color = [true, false, false];
const AWAY_FROM_HOME: Color = [false, false, true];
const NOT_READY: Color = [true, true, true];

/// How often a pin has gone low for a moment.
#[derive(Default)]
struct Spikes {
    closed: u32,
    fault: u32,
}

pub struct Bringup {
    line: heapless::String<32>,
    doing: Doing,
    spikes: Spikes,
    /// What `in` has shown last.
    levels: (bool, bool, bool),
    on: heapless::Vec<usize, 8>,
    /// Nobody is at the USB plug.
    alone: bool,
    /// What the ring shows then.
    color: Color,
    open_since: Option<u64>,
    /// The open loop has sent all drivers home, and none has stepped since.
    at_home: bool,
    /// Since when Start is pressed, until that has had its effect. `None` while released.
    pressed: Option<Option<u64>>,
}

fn motor(name: &str) -> Option<usize> {
    let mut letters = name.chars();
    let face = Face::from_letter(letters.next()?.to_ascii_uppercase())?;
    letters.next().is_none().then(|| face.motor())
}

impl Bringup {
    pub fn new(reason: ResetReason) -> Self {
        let color = if reason == ResetReason::PowerUp { STARTED_WITH_POWER } else { STARTED_OTHERWISE };
        Bringup {
            line: heapless::String::new(),
            doing: Doing::Nothing,
            spikes: Spikes::default(),
            levels: (false, false, false),
            on: heapless::Vec::new(),
            alone: false,
            color,
            open_since: None,
            at_home: false,
            pressed: None,
        }
    }

    /// Somebody has pressed a key.
    pub fn key(&mut self, bench: &mut impl Bench, key: u8) {
        if self.doing != Doing::Nothing {
            self.stop(bench, "Stopped.");
            return;
        }
        match key {
            b'\r' | b'\n' => {
                let _ = bench.write_str("\r\n");
                let line = core::mem::take(&mut self.line);
                if !line.is_empty() {
                    self.obey(bench, line.trim());
                }
                self.prompt(bench);
            }
            // Backspace, as either kind of terminal sends it.
            0x08 | 0x7f => {
                if self.line.pop().is_some() {
                    let _ = bench.write_str("\x08 \x08");
                }
            }
            b' '..=b'~' if self.line.push(key.into()).is_ok() => {
                let _ = bench.write_char(key.into());
            }
            _ => {}
        }
    }

    fn prompt(&self, bench: &mut impl Bench) {
        if self.doing == Doing::Nothing {
            let _ = bench.write_str("> ");
        }
    }

    fn obey(&mut self, bench: &mut impl Bench, line: &str) {
        let (word, what) = line.split_once(' ').unwrap_or((line, ""));
        let now = bench.now();
        let output = |name: &str| {
            Some(match name {
                "red" => RED,
                "green" => GREEN,
                "blue" => BLUE,
                "lights" => LIGHTS,
                "m0" => MODE[0],
                "m1" => MODE[1],
                "m2" => MODE[2],
                _ => return None,
            })
        };
        match (word, motor(what)) {
            ("in", _) => {
                self.spikes = Spikes::default();
                // Whatever came before doesn't count.
                let _ = (bench.has_fallen(LOOP), bench.has_fallen(FAULT));
                self.doing = Doing::Inputs { shown_at: 0 };
            }
            ("enable", _) => self.check_enable(bench),
            ("pi", _) => self.doing = Doing::Pi { sent_at: 0 },
            ("step" | "dir", Some(m)) => {
                let pin = if word == "step" { STEP[m] } else { DIR[m] };
                let _ = write!(bench, "GP{pin} is high for a second, then low for a second.\r\n");
                self.doing = Doing::Blinking { pin, since: now };
            }
            ("turn", Some(m)) => self.turn(bench, m, true),
            ("cutoff", Some(m)) => self.turn(bench, m, false),
            ("step" | "dir" | "turn" | "cutoff", None) => {
                let _ = write!(bench, "Which motor? Such as: {word} R\r\n");
            }
            _ => match output(word) {
                Some(pin) => {
                    let was_on = self.on.iter().position(|p| *p == pin);
                    match was_on {
                        Some(at) => drop(self.on.swap_remove(at)),
                        None => drop(self.on.push(pin)),
                    }
                    Bench::write(bench, pin, was_on.is_none());
                    let level = if was_on.is_none() { "high" } else { "low" };
                    let _ = write!(bench, "GP{pin} is {level}.\r\n");
                }
                None => {
                    let _ = bench.write_str(HELP);
                }
            },
        }
    }

    fn check_enable(&mut self, bench: &mut impl Bench) {
        let driven = bench.read(ENABLE);
        bench.release(ENABLE, true);
        let until = bench.now() + 5;
        while bench.now() < until {}
        let released = bench.read(ENABLE);
        bench.release(ENABLE, false);
        let _ = match (driven, released) {
            (true, true) => bench.write_str(
                "ENABLE is high, also when the Pico lets go of it. So the resistors hold the motors off.\r\n",
            ),
            (true, false) => bench.write_str(
                "ENABLE falls when the Pico lets go of it. Check the 1.5 k to the fused 5 V, and the 3 k to ground.\r\n",
            ),
            (false, _) => bench.write_str("ENABLE is low although the Pico drives it high. Look for a short.\r\n"),
        };
    }

    fn turn(&mut self, bench: &mut impl Bench, motor: usize, heeds_loop: bool) {
        if let Some(trouble) = trouble(bench) {
            let _ = write!(bench, "{trouble}\r\n");
            return;
        }
        self.at_home = false;
        let _ = bench.write_str(if heeds_loop {
            "A quarter turn and back, at 45 degrees a second.\r\n"
        } else {
            "To and fro for a minute. This does not heed the loop, so what stops the motor now is the wiring.\r\n"
        });
        set_mode(bench);
        Bench::write(bench, STEP[motor], false);
        Bench::write(bench, DIR[motor], true);
        self.spikes = Spikes::default();
        let _ = (bench.has_fallen(LOOP), bench.has_fallen(FAULT));
        // Low switches the drivers on.
        Bench::write(bench, ENABLE, false);
        self.doing = Doing::Turning { motor, since: bench.now() + SETTLE_MS, done: 0, heeds_loop };
    }

    fn stop(&mut self, bench: &mut impl Bench, why: &str) {
        // Before anything else.
        Bench::write(bench, ENABLE, true);
        if let Doing::Turning { motor, .. } = self.doing {
            Bench::write(bench, STEP[motor], false);
            Bench::write(bench, DIR[motor], false);
            for pin in MODE {
                Bench::write(bench, pin, self.on.contains(&pin));
            }
            self.count(bench);
            let Spikes { closed, fault } = self.spikes;
            let _ = write!(bench, "Short drops meanwhile: loop {closed}, FAULT {fault}.\r\n");
        }
        if let Doing::Blinking { pin, .. } = self.doing {
            Bench::write(bench, pin, false);
        }
        self.doing = Doing::Nothing;
        let _ = write!(bench, "\r\n{why}\r\n");
        self.prompt(bench);
    }

    /// Drops that were over before anybody could see them.
    fn count(&mut self, bench: &mut impl Bench) {
        for (pin, count) in [(LOOP, &mut self.spikes.closed), (FAULT, &mut self.spikes.fault)] {
            if bench.has_fallen(pin) && bench.read(pin) {
                *count += 1;
            }
        }
    }

    /// Call this every millisecond or more often. `alone` says that nobody is at the USB plug, so nobody could
    /// press a key either.
    pub fn poll(&mut self, bench: &mut impl Bench, alone: bool) {
        let now = bench.now();
        if bench.read(LOOP) {
            self.open_since = None;
        } else if now >= *self.open_since.get_or_insert(now) + HOME_MS {
            self.at_home = true;
        }
        if alone != self.alone {
            self.alone = alone;
            if self.doing != Doing::Nothing {
                self.stop(bench, "Stopped, since the USB plug went in or out.");
            }
            for pin in [RED, GREEN, BLUE] {
                Bench::write(bench, pin, self.on.contains(&pin));
            }
            if alone {
                show(bench, self.color);
            }
        }
        if alone {
            return self.flick(bench, now);
        }
        match &mut self.doing {
            Doing::Nothing | Doing::Flicking { .. } => {}
            Doing::Inputs { shown_at } => {
                let levels = (bench.read(LOOP), bench.read(FAULT), !bench.read(START));
                if levels == self.levels && now < *shown_at + SHOW_MS {
                    self.count(bench);
                    return;
                }
                *shown_at = now;
                self.levels = levels;
                self.count(bench);
                let (closed, no_fault, pressed) = levels;
                let mv = bench.motor_mv();
                let Spikes { closed: a, fault: b } = self.spikes;
                let _ = write!(
                    bench,
                    "\rLoop {:6}  FAULT {:4}  Start {:8}  {:2}.{} V  short drops: loop {a}, FAULT {b}   ",
                    if closed { "closed" } else { "open" },
                    if no_fault { "high" } else { "low" },
                    if pressed { "pressed" } else { "released" },
                    mv / 1000,
                    mv % 1000 / 100,
                );
            }
            Doing::Blinking { pin, since } => {
                let (pin, high) = (*pin, ((now - *since) / 1000).is_multiple_of(2));
                Bench::write(bench, pin, high);
            }
            Doing::Pi { sent_at } => {
                if now >= *sent_at + 1000 {
                    *sent_at = now;
                    bench.send_to_pi(b'?');
                }
                while let Some(byte) = bench.receive_from_pi() {
                    let _ = write!(bench, "{} ", byte.escape_ascii());
                }
            }
            Doing::Turning { motor, since, done, heeds_loop } => {
                let (motor, since, heeds_loop) = (*motor, *since, *heeds_loop);
                if now < since {
                    return;
                }
                if heeds_loop {
                    if !bench.read(LOOP) || !bench.read(FAULT) {
                        return self.stop(bench, "The loop opened, or a driver tripped.");
                    }
                    if *done == 2 * QUARTER {
                        return self.stop(bench, "Done.");
                    }
                } else if now >= since + CUTOFF_MS {
                    return self.stop(bench, "The minute is over.");
                }
                // High in the first half of its time, and low in the second.
                let part = (now - since) % STEP_MS;
                let due = ((now - since) / STEP_MS) as u32 + 1;
                if part >= STEP_MS / 2 {
                    Bench::write(bench, STEP[motor], false);
                } else if due > *done {
                    *done += 1;
                    Bench::write(bench, STEP[motor], true);
                }
                if part >= STEP_MS / 2 && done.is_multiple_of(QUARTER) {
                    // The next step is half of its time away.
                    let there = (*done / QUARTER).is_multiple_of(2);
                    Bench::write(bench, DIR[motor], there);
                }
                self.count(bench);
            }
        }
    }

    /// Whether the drivers forget whenever the Pico believes so. See the README for what to look at.
    fn flick(&mut self, bench: &mut impl Bench, now: u64) {
        if let Doing::Flicking { since, done, steps } = &mut self.doing {
            let (elapsed, steps) = (now.saturating_sub(*since + SETTLE_MS), *steps);
            let last = if steps > 0 { u64::from(steps) * STEP_MS + SETTLE_MS } else { LOOK_MS };
            if !bench.read(LOOP) || !bench.read(FAULT) || now >= *since + SETTLE_MS + last {
                Bench::write(bench, ENABLE, true);
                set_steps(bench, false);
                // Unless something went wrong on the way.
                if *done == steps && steps > 0 {
                    self.color = AWAY_FROM_HOME;
                    show(bench, self.color);
                }
                self.doing = Doing::Nothing;
            } else if now >= *since + SETTLE_MS {
                let high = elapsed % STEP_MS < STEP_MS / 2;
                if !high {
                    set_steps(bench, false);
                } else if (elapsed / STEP_MS) as u32 == *done && *done < steps {
                    *done += 1;
                    set_steps(bench, true);
                }
            }
            return;
        }
        if bench.read(START) {
            if self.pressed.take().is_some() {
                show(bench, self.color);
            }
            return;
        }
        let press = self.pressed.get_or_insert(Some(now));
        if press.take_if(|began| now >= *began + PRESS_MS).is_none() {
            return;
        }
        if trouble(bench).is_some() {
            return show(bench, NOT_READY);
        }
        set_mode(bench);
        set_steps(bench, false);
        for pin in DIR {
            Bench::write(bench, pin, true);
        }
        let steps = if core::mem::take(&mut self.at_home) { AWAY } else { 0 };
        Bench::write(bench, ENABLE, false);
        self.doing = Doing::Flicking { since: now, done: 0, steps };
    }
}

/// Why no motor can turn.
fn trouble(bench: &mut impl Bench) -> Option<&'static str> {
    if !bench.read(LOOP) {
        Some("The loop is open. Close lid and lever, and plug in HEAT.")
    } else if !bench.read(FAULT) {
        Some("FAULT is low, so a driver has tripped or one isn't plugged in well.")
    } else if bench.motor_mv() < START_MV {
        Some("The motors have less than 22 V.")
    } else {
        None
    }
}

fn set_mode(bench: &mut impl Bench) {
    for (i, pin) in MODE.into_iter().enumerate() {
        Bench::write(bench, pin, mode_bits(MICROSTEPS) >> i & 1 == 1);
    }
}

/// STEP of all motors at once.
fn set_steps(bench: &mut impl Bench, high: bool) {
    for pin in STEP {
        Bench::write(bench, pin, high);
    }
}

fn show(bench: &mut impl Bench, color: Color) {
    for (pin, on) in [RED, GREEN, BLUE].into_iter().zip(color) {
        Bench::write(bench, pin, on);
    }
}
