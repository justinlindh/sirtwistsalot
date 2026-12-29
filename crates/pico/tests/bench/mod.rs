//! The controller's bench once more, but around the real main loop: the same tests go through frames, state
//! machines and flash pages here.
//!
//! It checks in every round what must hold at all times, whatever a test does.
#![allow(dead_code)] // Each test program uses a part of it.

mod hardware;
mod limit;

use std::ops::{Deref, DerefMut};

use twist_controller::{Outputs, STOP_MV, Saved};
use twist_pico::Program;
use twist_pico::journal::Journal;
use twist_protocol::frame::{self, Decoder};
use twist_protocol::{Config, FromPico, PROTOCOL_VERSION, Refusal, ResetReason, Speed, Status, ToPico};
use twist_types::{Amount, Face, Inputs, Ring, SafetyState, Step, StopReason, Tips, Turn};

pub use hardware::{Chip, Hardware, PHASES};

pub const FAST: Speed =
    Speed { speed: 2400.0, accel: 60_000.0, settle_ms: 15, overshoot_deg: 0.0, return_deg: 0.0 };

pub struct Bench {
    /// Only `None` while it starts anew.
    program: Option<Program<Hardware>>,
    decoder: Decoder,
    /// The newest record in flash.
    pub flash: Option<Saved>,
    /// Off for a Pi that hangs.
    pub heartbeat: bool,
    pub events: Vec<(u64, FromPico)>,
    pub writes: u32,
    /// When the inputs last allowed the motors to be on.
    good_at: u64,
    seq: u16,
    beat_at: u64,
}

/// What the test's hands can reach.
impl Deref for Bench {
    type Target = Hardware;

    fn deref(&self) -> &Hardware {
        &self.program.as_ref().unwrap().hardware
    }
}

impl DerefMut for Bench {
    fn deref_mut(&mut self) -> &mut Hardware {
        &mut self.program.as_mut().unwrap().hardware
    }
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
        limit::minutes(3);
        let mut chip = Chip::new(1);
        if let Some(saved) = flash {
            store(&mut chip, saved);
        }
        let program = Program::new(Hardware::new(inputs, chip), ResetReason::PowerUp, "bench", None);
        let mut b = Bench {
            program: Some(program),
            decoder: Decoder::new(),
            flash,
            heartbeat: true,
            events: Vec::new(),
            writes: 0,
            good_at: 0,
            seq: 0,
            beat_at: 0,
        };
        b.round();
        b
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
        self.round();
    }

    pub fn send(&mut self, command: ToPico) -> Result<(), Refusal> {
        self.seq += 1;
        self.send_as(self.seq, command)
    }

    pub fn send_as(&mut self, seq: u16, command: ToPico) -> Result<(), Refusal> {
        let before = self.events.len();
        self.from_pi.extend(frame::encode(seq, &command).unwrap());
        // A frame takes a few rounds, and time stands still meanwhile.
        for _ in 0..20 {
            self.round();
            let answer = self.events[before..].iter().find_map(|(_, e)| match e {
                FromPico::Ack { seq: s } if *s == seq => Some(Ok(())),
                FromPico::Refused { seq: s, why } if *s == seq => Some(Err(*why)),
                _ => None,
            });
            if let Some(answer) = answer {
                return answer;
            }
        }
        panic!("every command gets an answer");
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
        self.program().controller().status()
    }

    pub fn safety(&self) -> SafetyState {
        self.status().safety
    }

    pub fn ring(&self) -> Ring {
        self.status().ring
    }

    pub fn motors_on(&self) -> bool {
        self.on
    }

    pub fn outputs(&self) -> Outputs {
        self.shown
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
            let tick = if self.on { 100 } else { 500 };
            let tick = tick.min(end - self.now);
            self.pass(tick);
            if self.heartbeat && self.now >= self.beat_at {
                self.beat_at = self.now + 100_000;
                self.send(ToPico::Heartbeat).unwrap();
            }
            self.round();
        }
    }

    pub fn until(&mut self, what: &str, done: impl Fn(&Bench) -> bool) {
        let give_up = self.now + 600_000_000;
        while !done(self) {
            assert!(self.now < give_up, "never came to {what}");
            self.us(if self.on { 100 } else { 500 });
        }
    }

    /// Power goes without warning, and comes back with the lid as it is.
    pub fn power_cut(&mut self) {
        let hardware = &mut **self;
        hardware.flash.power_cut();
        hardware.motors.iter_mut().for_each(|m| m.driver = 0);
        let mv = std::mem::take(&mut hardware.inputs.motor_mv);
        self.restart(ResetReason::PowerUp);
        self.greet();
        self.ms(5);
        self.set(|i| i.motor_mv = mv);
    }

    /// The Pico starts anew, with the inputs as they are. The drivers go on.
    pub fn restart(&mut self, reset: ResetReason) {
        let hardware = self.program.take().unwrap().hardware;
        self.program = Some(Program::new(hardware.restarted(), reset, "bench", None));
        self.decoder = Decoder::new();
        self.round();
    }

    pub fn program(&self) -> &Program<Hardware> {
        self.program.as_ref().unwrap()
    }

    pub fn round(&mut self) {
        let program = self.program.as_mut().unwrap();
        let writes = program.hardware.flash.writes;
        program.round();
        let hardware = &mut program.hardware;
        assert_eq!(hardware.fed_at, hardware.now, "every round feeds the watchdog");
        self.writes += hardware.flash.writes - writes;
        for byte in std::mem::take(&mut hardware.to_pi) {
            if let Some(frame) = self.decoder.push(byte) {
                self.events.push((hardware.now, frame.unwrap().message));
            }
        }
        if !hardware.flash.is_busy() && std::mem::take(&mut hardware.flash.changed) {
            self.flash = Journal::open(&mut hardware.flash).1;
        }
        if hardware.on {
            let Inputs { loop_closed, motor_mv, fault, .. } = hardware.inputs;
            if loop_closed && !fault && motor_mv >= STOP_MV {
                self.good_at = hardware.now;
            }
            assert!(hardware.now - self.good_at <= 1000, "motors on with {:?}", hardware.inputs);
        }
        if !hardware.inputs.loop_closed || hardware.inputs.motor_mv < 5000 {
            hardware.motors.iter_mut().for_each(|m| m.driver = 0);
        }
    }
}

/// Puts a record into a chip that is otherwise blank or full of anything.
fn store(chip: &mut Chip, saved: Saved) {
    let (mut journal, _) = Journal::open(chip);
    journal.save(saved);
    let mut now = 0;
    while journal.poll(chip, false) != Some(true) {
        now += 500;
        assert!(now < 1_000_000, "the record was never written");
        chip.pass(now);
    }
    chip.rest();
}
