//! A simulated Pico: the real `controller`, on simulated pins and a simulated clock.
//!
//! [`Board`] is the hardware: the Pico with its flash, the drivers and the six motors. It moves only when
//! told how much time has passed, so tests are exact. [`MockPico`] runs a board against the real clock, and
//! talks to it in the same frames that go over the real serial line.

use std::iter::Peekable;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::{broadcast, watch};
use tokio::time::{Instant, MissedTickBehavior};
use twist_api::MockFault;
use twist_controller::{Controller, Outputs, Saved};
use twist_cube::{Amount, Turn};
use twist_machine::hardware::{LinkError, MotionLink};
use twist_motion::{CYCLE_UNITS, Movement, QUARTER_UNITS, STEP_DEGREES, Track, UNITS_PER_STEP};
use twist_protocol::frame::{self, Decoder};
use twist_protocol::{FromPico, Refusal, ResetReason, Status, ToPico};
use twist_types::{Face, Inputs, Tips};

use crate::world::{SharedWorld, World};

const FIRMWARE: &str = concat!("mock ", env!("CARGO_PKG_VERSION"));

const SUPPLY_V: f64 = 24.1;
/// The capacitors charge fast through the motor switch. After it opens the motors drain them fast, or else
/// they take their time.
const CHARGE_S: f64 = 0.02;
const DISCHARGE_ON_S: f64 = 0.05;
const DISCHARGE_OFF_S: f64 = 10.0;
/// A driver forgets its phase below this.
const DRIVER_RESET_V: f64 = 6.0;

/// How long a tip takes to answer when the motors go on.
const INERTIA_US: u64 = 300;
const FLASH_WRITE_US: u64 = 3_000;

const TICK_ON_US: u64 = 250;
const TICK_OFF_US: u64 = 500;

const DEGREES_PER_UNIT: f32 = STEP_DEGREES / UNITS_PER_STEP as f32;
/// A face closer to a quarter turn than this counts as turned.
const TURNED_DEGREES: f32 = 10.0;

/// The driver phase at which each tip is square. A matter of how the tip was fitted to its shaft.
const SQUARE_PHASES: [i32; 6] = [20, 96, 4, 64, 120, 36];

#[derive(Clone, Copy, Default)]
struct Motor {
    /// The driver's place in the electrical cycle. Zero is home.
    driver: i32,
    /// Where the tip stands, in units, positive with DIR high. Square is at every quarter turn.
    tip: i32,
    /// Lost its place in this movement.
    lost: bool,
}

struct Playing {
    began: u64,
    movement: Movement,
    tracks: [Peekable<Track>; 6],
    pulses: [u32; 6],
}

/// What stops working when the plug is pulled.
struct Chip {
    controller: Controller,
    decoder: Decoder,
    out: Outputs,
    on_since: u64,
    /// The tips have come to rest where the drivers hold them.
    settled: bool,
    playing: Option<Playing>,
    write: Option<(u64, Saved)>,
    seq: u16,
}

pub struct Board {
    world: SharedWorld,
    now: u64,
    volts: f64,
    motors: [Motor; 6],
    flash: Option<[u8; Saved::BYTES]>,
    /// `None` while unplugged.
    chip: Option<Chip>,
    to_pi: Vec<u8>,
}

impl Board {
    /// A machine that has been set up: its square phases are stored.
    pub fn new(world: SharedWorld) -> Self {
        let mut board = Board {
            world,
            now: 0,
            volts: 0.0,
            motors: [Motor::default(); 6],
            flash: None,
            chip: None,
            to_pi: Vec::new(),
        };
        let world = board.world.snapshot();
        for (i, m) in board.motors.iter_mut().enumerate() {
            m.tip = (tip_degrees(&world, i) / DEGREES_PER_UNIT).round() as i32 * way(&world, i);
        }
        board.store_square(Tips::default());
        board.advance(0);
        board
    }

    /// Simulated microseconds since the mock began.
    pub fn now(&self) -> u64 {
        self.now
    }

    /// `None` while unplugged.
    pub fn status(&self) -> Option<Status> {
        self.chip.as_ref().map(|c| c.controller.status())
    }

    /// Flash as it leaves the factory. Takes effect at the next power-up.
    pub fn erase_flash(&mut self) {
        self.flash = None;
    }

    /// Puts every tip square and stores its phase, as after calibration. Takes effect at the next power-up.
    pub fn set_up_again(&mut self) {
        let tips = self.flash.and_then(|f| Saved::from_bytes(&f)).map_or(Tips::default(), |s| s.tips);
        self.motors.iter_mut().for_each(|m| m.tip = 0);
        let mut world = self.world.lock();
        world.turning = [0.0; 6];
        world.tip_error = [0.0; 6];
        drop(world);
        self.store_square(tips);
    }

    fn store_square(&mut self, tips: Tips) {
        let saved = Saved {
            phase: SQUARE_PHASES.map(|p| p as u8),
            stored: [true; 6],
            odd: [false; 6],
            square: true,
            tips,
        };
        self.flash = Some(saved.to_bytes());
    }

    /// Bytes from the Pi.
    pub fn receive(&mut self, bytes: &[u8]) {
        if self.world.lock().has(&MockFault::LinkFrozen) {
            return;
        }
        let now = self.now;
        if let Some(chip) = &mut self.chip {
            for byte in bytes {
                // A damaged frame gets no answer, so the Pi repeats it.
                if let Some(Ok(frame)) = chip.decoder.push::<ToPico>(*byte) {
                    chip.controller.command(now, frame.seq, frame.message);
                }
            }
        }
        self.advance(0);
    }

    /// Bytes to the Pi.
    pub fn take_sent(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.to_pi)
    }

    /// Lets time pass. With none, it only acts on what has changed.
    pub fn advance(&mut self, us: u64) {
        let shared = self.world.clone();
        let mut world = shared.lock();
        let end = self.now + us;
        self.tick(&mut world, 0);
        while self.now < end {
            let on = self.chip.as_ref().is_some_and(|c| c.out.motors_on);
            let tick = if on { TICK_ON_US } else { TICK_OFF_US }.min(end - self.now);
            self.tick(&mut world, tick);
        }
    }

    fn tick(&mut self, world: &mut World, us: u64) {
        self.now += us;
        self.power(world, us as f64 / 1e6);
        if !world.power_on {
            self.unplug(world);
            return;
        }
        let inputs = Inputs {
            loop_closed: world.loop_closed(),
            motor_mv: (self.volts * 1000.0) as u32,
            fault: !world.loop_closed() || world.has(&MockFault::DriverFault),
            start_pressed: world.start_pressed,
        };
        if self.chip.is_none() {
            let saved = self.flash.and_then(|f| Saved::from_bytes(&f));
            self.chip = Some(Chip {
                controller: Controller::new(self.now, inputs, saved, ResetReason::PowerUp, FIRMWARE),
                decoder: Decoder::new(),
                out: Outputs::default(),
                on_since: self.now,
                settled: false,
                playing: None,
                write: None,
                seq: 0,
            });
        }
        self.play(world);
        let now = self.now;
        self.with_chip(world, |c| c.controller.update(now, inputs));

        let Some(chip) = &mut self.chip else { return };
        if chip.playing.as_ref().is_some_and(|p| now >= p.began + p.movement.lasts_ns() / 1000) {
            chip.playing = None;
            self.settle(world);
            self.with_chip(world, |c| c.controller.movement_finished(now));
        }
        if let Some(chip) = &mut self.chip
            && let Some((_, saved)) = chip.write.take_if(|(at, _)| now >= *at)
        {
            self.flash = Some(saved.to_bytes());
            self.with_chip(world, |c| c.controller.saved(now, true));
        }
    }

    fn power(&mut self, world: &mut World, seconds: f64) {
        let switch = world.loop_closed() || world.has(&MockFault::SwitchStuck);
        let fed = world.power_on && !world.stop_pressed && switch;
        let on = self.chip.as_ref().is_some_and(|c| c.out.motors_on);
        let (goal, time) = match (fed, on) {
            (true, _) => (SUPPLY_V, CHARGE_S),
            (false, true) => (0.0, DISCHARGE_ON_S),
            (false, false) => (0.0, DISCHARGE_OFF_S),
        };
        self.volts = goal + (self.volts - goal) * (-seconds / time).exp();
        if !world.loop_closed() {
            // The loop also resets the drivers, which clears a fault.
            world.faults.retain(|f| *f != MockFault::DriverFault);
        }
        if !world.loop_closed() || self.volts < DRIVER_RESET_V {
            self.motors.iter_mut().for_each(|m| m.driver = 0);
        }
    }

    fn unplug(&mut self, world: &mut World) {
        if let Some(chip) = self.chip.take() {
            if chip.write.is_some() {
                // Half written.
                self.flash = None;
            }
            self.commit(world);
        }
        world.lights_on = false;
        self.to_pi.clear();
    }

    /// Calls the controller, then does everything that its wrapper must do.
    fn with_chip(&mut self, world: &mut World, call: impl FnOnce(&mut Chip)) {
        let Some(chip) = &mut self.chip else { return };
        call(chip);
        let out = chip.controller.outputs();
        if out.motors_on && !chip.out.motors_on {
            chip.on_since = self.now;
            chip.settled = false;
        }
        chip.out = out;
        world.lights_on = out.lights;
        if !out.motors_on
            && let Some(p) = chip.playing.take()
        {
            chip.controller.movement_cut(self.now, p.pulses);
        }
        if let Some(movement) = chip.controller.next_movement() {
            chip.playing = Some(Playing {
                began: self.now,
                tracks: movement.tracks().clone().map(Iterator::peekable),
                movement,
                pulses: [0; 6],
            });
        }
        if let Some(saved) = chip.controller.next_save() {
            chip.write = Some((self.now + FLASH_WRITE_US, saved));
        }
        let frozen = world.has(&MockFault::LinkFrozen);
        while let Some(event) = chip.controller.next_event() {
            if let Ok(bytes) = frame::encode(chip.seq, &event)
                && !frozen
            {
                self.to_pi.extend_from_slice(&bytes);
            }
            chip.seq = chip.seq.wrapping_add(1);
        }
        if !out.motors_on {
            self.commit(world);
        } else if let Some(movement) = self.starting().cloned() {
            self.judge(world, &movement);
        }
    }

    /// A movement that starts in this very moment.
    fn starting(&self) -> Option<&Movement> {
        let playing = self.chip.as_ref()?.playing.as_ref()?;
        (playing.began == self.now).then_some(&playing.movement)
    }

    /// Finds motors that won't be able to follow.
    fn judge(&mut self, world: &World, movement: &Movement) {
        for (i, face) in Face::MOTORS.into_iter().enumerate() {
            let too_fast = movement.rate().is_some_and(|r| r.accel() > world.slip_accel);
            // A layer that isn't square blocks every face next to it.
            let blocked = world.cube.is_some()
                && Face::MOTORS.into_iter().enumerate().any(|(j, other)| {
                    other != face && other != face.opposite() && world.turning[j].abs() > TURNED_DEGREES
                });
            self.motors[i].lost = movement.rate().is_some() && (too_fast || blocked);
        }
    }

    /// The pulses up to now.
    fn play(&mut self, world: &mut World) {
        let now = self.now;
        let Some(chip) = &mut self.chip else { return };
        if let Some(p) = &mut chip.playing {
            let units = UNITS_PER_STEP / i32::from(p.movement.microsteps());
            for (i, track) in p.tracks.iter_mut().enumerate() {
                let m = &mut self.motors[i];
                m.lost |= world.has(&MockFault::StallMotor { face: Face::MOTORS[i] });
                while let Some(pulse) = track.next_if(|x| p.began + x.at_ns / 1000 <= now) {
                    p.pulses[i] += 1;
                    let by = if pulse.dir_high { units } else { -units };
                    m.driver = (m.driver + by).rem_euclid(CYCLE_UNITS);
                    if chip.settled && !m.lost {
                        turn_tip(world, m, i, by);
                    }
                }
            }
        }
        if chip.out.motors_on && !chip.settled && now >= chip.on_since + INERTIA_US {
            chip.settled = true;
            self.settle(world);
        }
    }

    /// Each tip goes to the nearest place where its driver's field holds it.
    fn settle(&mut self, world: &mut World) {
        for (i, m) in self.motors.iter_mut().enumerate() {
            let half = CYCLE_UNITS / 2;
            let away = (m.driver - SQUARE_PHASES[i] - m.tip + half).rem_euclid(CYCLE_UNITS) - half;
            if away != 0 && !world.has(&MockFault::StallMotor { face: Face::MOTORS[i] }) {
                turn_tip(world, m, i, away);
            }
            m.lost = false;
        }
        self.commit(world);
    }

    /// Applies faces that have arrived at a quarter turn to the cube.
    fn commit(&self, world: &mut World) {
        for (i, m) in self.motors.iter().enumerate() {
            // Taken from the motor, since the sum of many small angles isn't exact. The tip looks the same
            // after every quarter turn, so the sum only says how many there were.
            let tip = (m.tip * way(world, i)).rem_euclid(QUARTER_UNITS) as f32 * DEGREES_PER_UNIT;
            let face = tip - world.tip_error[i];
            let angle = face + ((world.turning[i] - face) / 90.0).round() * 90.0;
            let quarters = (angle / 90.0).round();
            let off = angle - quarters * 90.0;
            if off.abs() > TURNED_DEGREES {
                world.turning[i] = angle;
                continue;
            }
            world.turning[i] = off;
            let amount = match (quarters as i32).rem_euclid(4) {
                1 => Amount::Cw,
                2 => Amount::Half,
                3 => Amount::Ccw,
                _ => continue,
            };
            if let Some(cube) = &mut world.cube {
                cube.turn(Turn::new(Face::MOTORS[i], amount));
            }
        }
    }
}

/// Clockwise from square, of the tip itself.
fn tip_degrees(world: &World, motor: usize) -> f32 {
    world.turning[motor] + world.tip_error[motor]
}

/// 1 if DIR high turns this motor clockwise.
fn way(world: &World, motor: usize) -> i32 {
    if world.wired_backwards[motor] { -1 } else { 1 }
}

fn turn_tip(world: &mut World, motor: &mut Motor, i: usize, units: i32) {
    motor.tip += units;
    world.turning[i] += (units * way(world, i)) as f32 * DEGREES_PER_UNIT;
}

const WAKE: Duration = Duration::from_millis(2);
/// When the computer was busy for longer, the mock loses that time instead of hurrying through it.
const MOST_AT_ONCE: Duration = Duration::from_millis(50);
const ANSWER: Duration = Duration::from_millis(50);
const TRIES: usize = 3;
/// The link counts as down after this much simulated silence.
const SILENT_US: u64 = 500_000;
const BEAT_US: u64 = 100_000;

/// The mock's end of the serial line, to be used like the real one.
///
/// Like the real one it needs a [`ToPico::Heartbeat`] several times a second during a run. After a power cut
/// the Pico tells its version unasked, and needs `Hello` and `Configure` again before anything else.
pub struct MockPico {
    shared: Arc<Shared>,
}

struct Shared {
    line: Mutex<Line>,
    /// One command at a time.
    sending: tokio::sync::Mutex<()>,
    events: broadcast::Sender<FromPico>,
    up: watch::Sender<bool>,
}

struct Line {
    board: Board,
    decoder: Decoder,
    seq: u16,
    answer: Option<Result<(), Refusal>>,
    /// On the simulated clock.
    heard_at: u64,
    clock: Instant,
    /// The last command from the software.
    spoken_at: Instant,
}

impl MockPico {
    /// Starts the clock. Must be called inside a Tokio runtime. Ends when the last user lets go.
    pub fn start(world: SharedWorld) -> Arc<Self> {
        let now = Instant::now();
        let line = Line {
            board: Board::new(world),
            decoder: Decoder::new(),
            seq: 0,
            answer: None,
            heard_at: 0,
            clock: now,
            spoken_at: now,
        };
        let shared = Arc::new(Shared {
            line: Mutex::new(line),
            sending: tokio::sync::Mutex::new(()),
            events: broadcast::channel(1024).0,
            up: watch::channel(true).0,
        });
        tokio::spawn(run_clock(Arc::downgrade(&shared)));
        Arc::new(MockPico { shared })
    }

    /// Simulated microseconds since the mock began.
    pub fn now(&self) -> u64 {
        self.shared.line().board.now()
    }

    /// What someone standing at the machine sees. `None` while unplugged.
    pub fn status(&self) -> Option<Status> {
        self.shared.line().board.status()
    }

    /// Direct access to the hardware, for the hands of the mock's user.
    pub(crate) fn board<T>(&self, change: impl FnOnce(&mut Board) -> T) -> T {
        change(&mut self.shared.line().board)
    }
}

async fn run_clock(shared: Weak<Shared>) {
    let mut wake = tokio::time::interval(WAKE);
    wake.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        wake.tick().await;
        let Some(shared) = shared.upgrade() else { return };
        let mut line = shared.line();
        shared.catch_up(&mut line);
    }
}

impl Shared {
    fn line(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Brings the board up to the present.
    fn catch_up(&self, line: &mut Line) {
        let real = line.clock.elapsed();
        line.clock += real;
        let world = line.board.world.lock();
        // A finger on the button presses for as long as it does, whatever the speed of the machine.
        let speed = if world.start_pressed { 1.0 } else { world.speed.max(0.0) };
        drop(world);
        let mut us = (real.min(MOST_AT_ONCE).as_secs_f64() * f64::from(speed) * 1e6) as u64;
        // Heartbeats come by the real clock. When the machine runs faster, fill in the missing ones.
        let fill_in = speed > 1.0 && line.spoken_at.elapsed() < Duration::from_micros(SILENT_US);
        loop {
            let part = us.min(BEAT_US);
            line.board.advance(part);
            us -= part;
            if us == 0 {
                break;
            }
            if fill_in && let Ok(beat) = frame::encode(0, &ToPico::Heartbeat) {
                line.board.receive(&beat);
            }
        }
        if fill_in && let Ok(beat) = frame::encode(0, &ToPico::Heartbeat) {
            line.board.receive(&beat);
        }
        self.listen(line);
        let up = line.board.now() - line.heard_at < SILENT_US;
        self.up.send_if_modified(|was| std::mem::replace(was, up) != up);
    }

    fn listen(&self, line: &mut Line) {
        for byte in line.board.take_sent() {
            let Some(Ok(frame)) = line.decoder.push::<FromPico>(byte) else { continue };
            line.heard_at = line.board.now();
            match frame.message {
                FromPico::Ack { seq } if seq == line.seq => line.answer = Some(Ok(())),
                FromPico::Refused { seq, why } if seq == line.seq => line.answer = Some(Err(why)),
                FromPico::Ack { .. } | FromPico::Refused { .. } => {}
                event => drop(self.events.send(event)),
            }
        }
    }
}

#[async_trait]
impl MotionLink for MockPico {
    async fn send(&self, command: ToPico) -> Result<(), LinkError> {
        let _one = self.shared.sending.lock().await;
        let bytes = {
            let mut line = self.shared.line();
            // Zero is for the heartbeats that the mock fills in.
            line.seq = line.seq.checked_add(1).unwrap_or(1);
            line.answer = None;
            line.spoken_at = Instant::now();
            frame::encode(line.seq, &command).map_err(|_| LinkError::Silent)?
        };
        for _ in 0..TRIES {
            {
                let mut line = self.shared.line();
                self.shared.catch_up(&mut line);
                line.board.receive(&bytes);
                self.shared.listen(&mut line);
                match line.answer {
                    Some(Ok(())) => return Ok(()),
                    Some(Err(Refusal::ProtocolMismatch)) => return Err(LinkError::Mismatch),
                    Some(Err(why)) => return Err(LinkError::Refused(why)),
                    None => {}
                }
            }
            tokio::time::sleep(ANSWER).await;
        }
        Err(LinkError::Silent)
    }

    fn events(&self) -> broadcast::Receiver<FromPico> {
        self.shared.events.subscribe()
    }

    fn is_up(&self) -> watch::Receiver<bool> {
        self.shared.up.subscribe()
    }
}
