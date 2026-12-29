//! A bench for the controller: a clock, six motors, flash and a Pi, all simulated in the plainest way.
//!
//! It checks on every tick what must hold at all times, whatever a test does.
#![allow(dead_code)] // Each test program uses a part of it.

use std::iter::Peekable;

use twist_controller::{Controller, Outputs, STOP_MV, Saved};
use twist_motion::{Movement, Pulse, Track};
use twist_protocol::{Config, FromPico, PROTOCOL_VERSION, Refusal, ResetReason, Speed, Status, ToPico};
use twist_types::{Amount, Face, Inputs, Ring, SafetyState, Step, StopReason, Tips, Turn};

/// The phase at which each tip is square, a fact about how it sits on its shaft.
pub const PHASES: [i32; 6] = [20, 96, 4, 64, 120, 36];

pub const FAST: Speed =
    Speed { speed: 2400.0, accel: 60_000.0, settle_ms: 15, overshoot_deg: 0.0, return_deg: 0.0 };

#[derive(Clone, Copy, Default)]
pub struct Motor {
    /// The driver's place in the electrical cycle, 0 to 127. Zero is home.
    pub driver: i32,
    /// Where the tip stands. Square is every 1600.
    pub tip: i32,
}

struct Playing {
    began: u64,
    tracks: [Peekable<Track>; 6],
    pulses: [u32; 6],
    ends: u64,
}

pub struct Bench {
    pub now: u64,
    pub controller: Controller,
    pub inputs: Inputs,
    pub motors: [Motor; 6],
    pub flash: Option<Saved>,
    /// Off for a Pi that hangs.
    pub heartbeat: bool,
    pub events: Vec<(u64, FromPico)>,
    /// When the motors last went on and off.
    pub on_at: u64,
    pub off_at: u64,
    pub writes: u32,
    pub movements: u32,
    /// Fastest that any motor was told to turn, in degrees per second, not counting alignments.
    pub fastest: f32,
    /// Motors that don't follow their drivers.
    pub stalled: [bool; 6],
    /// When the inputs last allowed the motors to be on.
    good_at: u64,
    out: Outputs,
    playing: Option<Playing>,
    write: Option<(u64, Saved)>,
    seq: u16,
    beat_at: u64,
    /// Microsteps per full step, as on the mode pins.
    mode: i32,
}

pub fn config() -> Config {
    Config { tips: Tips::Claw, microsteps: 8, reversed: [false; 6], hold_ms: 1000, stuck_ms: 5000 }
}

pub fn calibrated() -> Saved {
    Saved {
        phase: PHASES.map(|p| p as u8),
        stored: [true; 6],
        odd: [false; 6],
        square: true,
        tips: Tips::Claw,
    }
}

pub fn turn(face: Face, amount: Amount) -> Step {
    Step::single(Turn::new(face, amount))
}

/// R U R' U'
pub fn four_turns() -> Vec<Step> {
    use Amount::*;
    vec![turn(Face::R, Cw), turn(Face::U, Cw), turn(Face::R, Ccw), turn(Face::U, Ccw)]
}

impl Bench {
    /// Just plugged in, lid open.
    pub fn plugged_in(flash: Option<Saved>) -> Self {
        let inputs = Inputs { loop_closed: false, motor_mv: 0, fault: true, start_pressed: false };
        let motors = std::array::from_fn(|_| Motor::default());
        Bench {
            now: 0,
            controller: Controller::new(0, inputs, flash, ResetReason::PowerUp, "bench"),
            inputs,
            motors,
            flash,
            heartbeat: true,
            events: Vec::new(),
            on_at: 0,
            off_at: 0,
            writes: 0,
            movements: 0,
            fastest: 0.0,
            stalled: [false; 6],
            good_at: 0,
            out: Outputs::default(),
            playing: None,
            write: None,
            seq: 0,
            beat_at: 0,
            mode: 1,
        }
    }

    /// Greeted and configured, lid open.
    pub fn new() -> Self {
        let mut b = Bench::plugged_in(Some(calibrated()));
        b.greet();
        b
    }

    pub fn greet(&mut self) {
        self.send(ToPico::Hello { protocol: PROTOCOL_VERSION }).unwrap();
        self.send(ToPico::Configure(config())).unwrap();
    }

    pub fn ready() -> Self {
        let mut b = Bench::new();
        b.close_lid();
        assert_eq!(b.safety(), SafetyState::Ready);
        b
    }

    /// The power came on with everything closed.
    pub fn switched_on() -> Self {
        let mut b = Bench::ready();
        b.power_cut();
        b.ms(50);
        assert_eq!(b.safety(), SafetyState::Ready);
        b
    }

    /// Off square by this many units, of which a full step has 32.
    pub fn off_square(&self, face: Face) -> i32 {
        (self.motors[face.motor()].tip + 800).rem_euclid(1600) - 800
    }

    pub fn nudge(&mut self, face: Face, clockwise: bool) -> Result<(), Refusal> {
        self.send(ToPico::Nudge { face, clockwise })
    }

    /// Nudges a motor, and waits until it stands off square.
    pub fn nudge_out(&mut self, face: Face) {
        let out = |b: &Bench| b.count(|e| *e == FromPico::Nudged { face });
        let before = out(self);
        self.nudge(face, true).unwrap();
        self.until("the nudge", |b| out(b) > before);
        assert_eq!(self.off_square(face), 40);
    }

    /// Somebody has pressed Start.
    pub fn asked() -> Self {
        let mut b = Bench::ready();
        b.tap();
        b
    }

    /// In the middle of the first of four turns.
    pub fn mid_turn() -> Self {
        let mut b = Bench::asked();
        b.start(FAST, four_turns()).unwrap();
        b.until("the first turn", |b| b.motors[Face::R.motor()].tip > 400);
        b
    }

    pub fn close_lid(&mut self) {
        self.set(|i| *i = Inputs { loop_closed: true, motor_mv: 24_000, fault: false, ..*i });
        self.ms(50);
    }

    pub fn open_lid(&mut self) {
        self.set(|i| *i = Inputs { loop_closed: false, motor_mv: 0, fault: true, ..*i });
        self.ms(50);
    }

    pub fn cycle_lid(&mut self) {
        self.open_lid();
        self.close_lid();
    }

    pub fn press(&mut self, ms: u64) {
        self.set(|i| i.start_pressed = true);
        self.ms(ms);
        self.set(|i| i.start_pressed = false);
        self.ms(30);
    }

    pub fn tap(&mut self) {
        self.press(100);
    }

    pub fn set(&mut self, change: impl FnOnce(&mut Inputs)) {
        change(&mut self.inputs);
        self.controller.update(self.now, self.inputs);
        self.apply();
    }

    pub fn send(&mut self, command: ToPico) -> Result<(), Refusal> {
        self.seq += 1;
        self.send_as(self.seq, command)
    }

    pub fn send_as(&mut self, seq: u16, command: ToPico) -> Result<(), Refusal> {
        let before = self.events.len();
        self.controller.command(self.now, seq, command);
        self.apply();
        self.events[before..]
            .iter()
            .find_map(|(_, e)| match e {
                FromPico::Ack { seq: s } if *s == seq => Some(Ok(())),
                FromPico::Refused { seq: s, why } if *s == seq => Some(Err(*why)),
                _ => None,
            })
            .expect("every command gets an answer")
    }

    pub fn start(&mut self, speed: Speed, steps: Vec<Step>) -> Result<(), Refusal> {
        self.start_at(speed, steps, &[])
    }

    /// With a time for each step.
    pub fn start_at(&mut self, speed: Speed, steps: Vec<Step>, starts_ms: &[u32]) -> Result<(), Refusal> {
        self.load(speed, steps, starts_ms)?;
        self.send(ToPico::StartRun { run: 1, late_ms: 0 })
    }

    pub fn load(&mut self, speed: Speed, steps: Vec<Step>, starts_ms: &[u32]) -> Result<(), Refusal> {
        let starts_ms = starts_ms.iter().copied().collect();
        self.send(ToPico::LoadRun { run: 1, speed, steps: steps.into_iter().collect(), starts_ms })
    }

    /// Begins an open run with number 1.
    pub fn follow(&mut self, speed: Speed) -> Result<(), Refusal> {
        self.send(ToPico::Follow { run: 1, speed })
    }

    /// What the open run does from this step on.
    pub fn steps(&mut self, from: u16, steps: Vec<Step>) -> Result<(), Refusal> {
        self.send(ToPico::Steps { run: 1, from, steps: steps.into_iter().collect() })
    }

    pub fn steps_done(&self) -> usize {
        self.count(|e| matches!(e, FromPico::StepDone { .. }))
    }

    pub fn run(&mut self, speed: Speed, steps: Vec<Step>) {
        self.start(speed, steps).unwrap();
        self.until("the end of the run", |b| {
            matches!(b.events.last(), Some((_, FromPico::RunFinished { .. }))) || !b.running()
        });
    }

    pub fn jog(&mut self, face: Face, microsteps: i32) {
        self.send(ToPico::Jog { face, microsteps }).unwrap();
        self.until("the end of the move", |b| !b.running());
    }

    pub fn running(&self) -> bool {
        self.safety() == SafetyState::Moving
    }

    pub fn status(&self) -> Status {
        self.controller.status()
    }

    pub fn safety(&self) -> SafetyState {
        self.status().safety
    }

    pub fn ring(&self) -> Ring {
        self.status().ring
    }

    pub fn motors_on(&self) -> bool {
        self.out.motors_on
    }

    pub fn outputs(&self) -> Outputs {
        self.out
    }

    pub fn square_known(&self) -> bool {
        self.status().square_known
    }

    pub fn stopped(reason: StopReason, needs_lid: bool) -> SafetyState {
        SafetyState::Stopped { reason, needs_lid }
    }

    /// Every tip really stands square.
    pub fn is_square(&self) -> bool {
        self.motors.iter().all(|m| m.tip % 1600 == 0)
    }

    pub fn count(&self, f: impl Fn(&FromPico) -> bool) -> usize {
        self.events.iter().filter(|(_, e)| f(e)).count()
    }

    pub fn ms(&mut self, ms: u64) {
        self.us(ms * 1000);
    }

    pub fn us(&mut self, us: u64) {
        let end = self.now + us;
        while self.now < end {
            let tick = if self.out.motors_on { 100 } else { 500 };
            self.now = (self.now + tick).min(end);
            self.tick();
        }
    }

    pub fn until(&mut self, what: &str, done: impl Fn(&Bench) -> bool) {
        let give_up = self.now + 600_000_000;
        while !done(self) {
            assert!(self.now < give_up, "never came to {what}");
            self.us(if self.out.motors_on { 100 } else { 500 });
        }
    }

    /// Power goes without warning, and comes back with the lid as it is.
    pub fn power_cut(&mut self) {
        self.playing = None;
        // Flash is torn if it was being written.
        if self.write.take().is_some() {
            self.flash = None;
        }
        self.out = Outputs::default();
        self.motors.iter_mut().for_each(|m| m.driver = 0);
        let mv = std::mem::take(&mut self.inputs.motor_mv);
        self.restart(ResetReason::PowerUp);
        self.greet();
        self.ms(5);
        self.set(|i| i.motor_mv = mv);
    }

    /// The Pico starts anew, with the inputs as they are. The drivers go on.
    pub fn restart(&mut self, reset: ResetReason) {
        self.controller = Controller::new(self.now, self.inputs, self.flash, reset, "bench");
        self.apply();
    }

    fn tick(&mut self) {
        if self.heartbeat && self.now >= self.beat_at {
            self.beat_at = self.now + 100_000;
            self.send(ToPico::Heartbeat).unwrap();
        }
        self.play();
        self.controller.update(self.now, self.inputs);
        self.apply();
        if self.playing.as_ref().is_some_and(|p| self.now >= p.ends) {
            self.playing = None;
            // A motor that lost its place settles where its driver's field is nearest.
            for i in 0..6 {
                self.settle(i);
            }
            self.controller.movement_finished(self.now);
            self.apply();
        }
        if let Some((at, saved)) = self.write
            && self.now >= at
        {
            self.write = None;
            self.flash = Saved::from_bytes(&saved.to_bytes());
            assert_eq!(self.flash, Some(saved));
            self.controller.saved(self.now, true);
            self.apply();
        }
    }

    /// The pulses up to now.
    fn play(&mut self) {
        let Some(p) = &mut self.playing else { return };
        for (i, track) in p.tracks.iter_mut().enumerate() {
            while let Some(Pulse { dir_high, .. }) = track.next_if(|x| p.began + x.at_ns / 1000 <= self.now) {
                p.pulses[i] += 1;
                let m = &mut self.motors[i];
                let units = 32 / self.mode * if dir_high { 1 } else { -1 };
                m.driver = (m.driver + units).rem_euclid(128);
                // Too heavy to follow in the first 0.3 ms.
                if p.began >= self.on_at + 300 && !self.stalled[i] {
                    m.tip += units;
                }
            }
        }
        let aligning = p.began == self.on_at;
        if self.out.motors_on && self.now >= self.on_at + 300 && aligning {
            for i in 0..6 {
                self.settle(i);
            }
        }
    }

    fn settle(&mut self, i: usize) {
        let m = &mut self.motors[i];
        let away = (m.driver - PHASES[i] - m.tip + 64).rem_euclid(128) - 64;
        m.tip += away;
    }

    /// Does what the wrapper of a controller must do after every call.
    fn apply(&mut self) {
        let out = self.controller.outputs();
        if out.motors_on != self.out.motors_on {
            *(if out.motors_on { &mut self.on_at } else { &mut self.off_at }) = self.now;
        }
        self.out = out;
        if out.motors_on {
            let Inputs { loop_closed, motor_mv, fault, .. } = self.inputs;
            if loop_closed && !fault && motor_mv >= STOP_MV {
                self.good_at = self.now;
            }
            assert!(self.now - self.good_at <= 1000, "motors on with {:?}", self.inputs);
            assert!(self.write.is_none(), "motors on while flash is written");
        } else if let Some(p) = self.playing.take() {
            self.controller.movement_cut(self.now, p.pulses);
        }
        if !self.inputs.loop_closed || self.inputs.motor_mv < 5000 {
            self.motors.iter_mut().for_each(|m| m.driver = 0);
        }
        if let Some(movement) = self.controller.next_movement() {
            assert!(self.out.motors_on && self.playing.is_none(), "two movements at once");
            self.begin(movement);
        }
        if let Some(saved) = self.controller.next_save() {
            assert!(!self.out.motors_on, "flash written while the motors are on");
            self.write = Some((self.now + 3000, saved));
            self.writes += 1;
        }
        while let Some(event) = self.controller.next_event() {
            self.events.push((self.now, event));
        }
    }

    fn begin(&mut self, movement: Movement) {
        self.movements += 1;
        self.mode = i32::from(movement.microsteps());
        if self.now > self.on_at {
            let active: Vec<_> =
                Face::MOTORS.iter().filter(|f| movement.tracks()[f.motor()].pulses() > 0).collect();
            match active[..] {
                [] | [_] => {}
                [a, b] => assert_eq!(a.opposite(), *b),
                _ => panic!("{active:?} at once"),
            }
            for track in movement.tracks() {
                let mut last = None;
                for p in track.clone() {
                    let gap = last.replace(p.at_ns).map(|last| p.at_ns - last);
                    let speed = gap.map_or(0.0, |ns| 1.8 / self.mode as f32 / (ns as f32 / 1e9));
                    self.fastest = self.fastest.max(speed);
                }
            }
        }
        self.playing = Some(Playing {
            began: self.now,
            tracks: movement.tracks().clone().map(|t| t.peekable()),
            pulses: [0; 6],
            ends: self.now + movement.lasts_ns() / 1000,
        });
    }
}
