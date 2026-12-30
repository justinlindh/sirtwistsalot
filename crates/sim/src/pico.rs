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
use twist_controller::{Controller, Outputs, Saved, Traces};
use twist_cube::{Amount, Turn};
use twist_machine::hardware::{LinkError, MotionLink};
use twist_motion::{CYCLE_UNITS, Movement, QUARTER_UNITS, STEP_DEGREES, Track, UNITS_PER_STEP};
use twist_protocol::frame::{self, Decoder};
use twist_protocol::{FromPico, Refusal, Status, ToPico};
use twist_types::{Face, Inputs, Tips};

use crate::world::{SharedWorld, World};

/// The bit `HAD_RUN_LOW` of the chip's register `CHIP_RESET`.
const RUN_WAS_LOW: Traces = Traces { chip_reset: 1 << 18, watchdog: false, ran_before: false };

const FIRMWARE: &str = concat!("mock ", env!("CARGO_PKG_VERSION"));

const SUPPLY_V: f64 = 24.1;
/// The motor supply's capacitors charge fast through the motor switch, and motors that are on drain them fast.
/// These are time constants: how long the voltage takes to come within 37% of where it's going.
const CHARGE_S: f64 = 0.001;
const DISCHARGE_ON_S: f64 = 0.05;
/// The same with the motors off: the big capacitor, and the resistor that drains it.
const DISCHARGE_OFF_S: f64 = 10.0;
/// A driver forgets its phase below this.
const DRIVER_RESET_V: f64 = 6.0;

/// The 5 V for the Pico and the drivers' RESET outlast the power switch by this much.
pub(crate) const FIVE_VOLTS_US: u64 = 5_000;
/// From the 5 V to the Pico's first look at anything. The motors have all of their voltage by then.
const START_US: u64 = 10_000;

/// How long a motor takes to answer when the motors go on.
const INERTIA_US: u64 = 300;
const FLASH_WRITE_US: u64 = 3_000;

const TICK_ON_US: u64 = 250;
const TICK_OFF_US: u64 = 500;

const DEGREES_PER_UNIT: f32 = STEP_DEGREES / UNITS_PER_STEP as f32;
/// A face closer to a quarter turn than this counts as turned.
const TURNED: i32 = degrees(10.0);

/// A finger of a corner tip that stands further from square than this touches the layers beside its own.
const FINGER_REACH: i32 = degrees(2.5);
/// A layer that is off by this much still comes into line when a face beside it turns, since the pieces have
/// rounded edges. Beyond that they catch.
const LINING_UP: i32 = degrees(5.0);
/// Fingers jump off their corners when they are pushed harder than this, in degrees per second squared.
const CORNER_TIP_ACCEL: f32 = 12_000.0;

/// The driver phase at which each tip is square. Every tip sits a little differently on its shaft.
const fn square_phases(tips: Tips) -> [i32; 6] {
    match tips {
        Tips::Claw => [20, 96, 4, 64, 120, 36],
        Tips::Corner => [48, 60, 20, 100, 104, 0],
    }
}

#[derive(Clone, Copy, Default)]
struct Motor {
    /// The driver's place in the electrical cycle. Zero is home.
    driver: i32,
    /// Where the hub stands, in units, positive with DIR high. Square is at every quarter turn.
    hub: i32,
    /// Lost its place in this movement.
    lost: bool,
    /// Ran into a neighbor in this movement.
    jammed: bool,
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
    /// Since when the power switch is off.
    off_since: Option<u64>,
    /// When the Pico begins to run.
    starts_at: u64,
    motors: [Motor; 6],
    /// The tips that the angles in `motors` belong to.
    fitted: Tips,
    flash: Option<[u8; Saved::BYTES]>,
    /// The version of the program. `None` if there is none that starts.
    program: Option<String>,
    /// Why the chip starts the next time.
    traces: Traces,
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
            off_since: None,
            starts_at: 0,
            motors: [Motor::default(); 6],
            fitted: Tips::default(),
            flash: None,
            program: Some(FIRMWARE.into()),
            traces: Traces::POWER_ON,
            chip: None,
            to_pi: Vec::new(),
        };
        let world = board.world.snapshot();
        for (i, m) in board.motors.iter_mut().enumerate() {
            m.hub = units(world.turning[i] + world.tip_error[i]) * way(&world, i);
        }
        board.fitted = world.tips;
        board.store_square(world.tips);
        board.advance(0);
        board
    }

    /// Simulated microseconds since the mock began.
    pub fn now(&self) -> u64 {
        self.now
    }

    /// Restarts the chip over its RUN pin, with this program. Without one it does nothing any more.
    pub fn restart(&mut self, program: Option<String>) {
        let world = self.world.clone();
        self.unplug(&mut world.lock());
        self.program = program;
        self.traces = RUN_WAS_LOW;
        self.starts_at = self.now + START_US;
    }

    /// `None` while unplugged, or without a program.
    pub fn status(&self) -> Option<Status> {
        self.chip.as_ref().map(|c| c.controller.status())
    }

    /// The tips that the software believes are fitted, or did before the plug was pulled.
    pub fn believed_tips(&self) -> Tips {
        let told = self.chip.as_ref().and_then(|c| c.controller.config()).map(|c| c.tips);
        let saved = || self.flash.and_then(|f| Saved::from_bytes(&f)).map(|s| s.tips);
        told.or_else(saved).unwrap_or_default()
    }

    /// Flash as it leaves the factory. Takes effect at the next power-up.
    pub fn erase_flash(&mut self) {
        self.flash = None;
    }

    /// The capacitors have had time to empty, if nothing feeds them.
    pub fn drain(&mut self) {
        if !self.world.lock().power_on {
            self.volts = 0.0;
        }
    }

    /// Puts every tip square and stores its phase, as after calibration. Takes effect at the next power-up.
    pub fn set_up_again(&mut self) {
        self.motors.iter_mut().for_each(|m| m.hub = 0);
        let mut world = self.world.lock();
        world.turning = [0.0; 6];
        world.tip_error = [0.0; 6];
        world.mount = [0.0; 6];
        let tips = world.tips;
        drop(world);
        self.fitted = tips;
        self.store_square(tips);
    }

    fn store_square(&mut self, tips: Tips) {
        let saved = Saved {
            phase: square_phases(tips).map(|p| p as u8),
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
        self.fit(world);
        let five_volts = self.five_volts(world);
        self.power(world, five_volts, us as f64 / 1e6);
        if !five_volts {
            self.unplug(world);
            self.traces = Traces::POWER_ON;
            return;
        }
        if self.now < self.starts_at {
            return;
        }
        let Some(program) = &self.program else { return };
        let inputs = Inputs {
            loop_closed: world.loop_closed(),
            motor_mv: (self.volts * 1000.0) as u32,
            fault: !world.loop_closed() || world.has(&MockFault::DriverFault),
            start_pressed: world.start_pressed,
        };
        if self.chip.is_none() {
            let saved = self.flash.and_then(|f| Saved::from_bytes(&f));
            self.chip = Some(Chip {
                controller: Controller::new(self.now, inputs, saved, self.traces, program),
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

    /// Other tips on the same shafts. Each goes on as near to square as its shaft allows.
    fn fit(&mut self, world: &mut World) {
        if self.fitted == world.tips {
            return;
        }
        let (old, new) = (square_phases(self.fitted), square_phases(world.tips));
        self.fitted = world.tips;
        for (i, m) in self.motors.iter_mut().enumerate() {
            m.hub += old[i] - new[i];
            world.tip_error[i] = 0.0;
            world.turning[i] = from_square(m.hub * way(world, i)) as f32 * DEGREES_PER_UNIT;
        }
    }

    fn five_volts(&mut self, world: &World) -> bool {
        if !world.power_on {
            return self.now < *self.off_since.get_or_insert(self.now) + FIVE_VOLTS_US;
        }
        if self.off_since.take().is_some() && self.chip.is_none() {
            self.starts_at = self.now + START_US;
        }
        true
    }

    fn power(&mut self, world: &mut World, five_volts: bool, seconds: f64) {
        let switch = world.loop_closed() || world.has(&MockFault::SwitchStuck);
        let fed = world.power_on && !world.has(&MockFault::MotorFuse) && switch;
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
        // Their RESET is on the loop, which hangs on the same 5 V as the Pico.
        if !world.loop_closed() || !five_volts || self.volts < DRIVER_RESET_V {
            self.motors.iter_mut().for_each(|m| m.driver = 0);
        }
    }

    fn unplug(&mut self, world: &mut World) {
        // A write that was under way is lost with it, and what flash held before still counts.
        if self.chip.take().is_some() {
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
    fn judge(&mut self, world: &mut World, movement: &Movement) {
        let most = match world.tips {
            Tips::Claw => world.slip_accel,
            Tips::Corner => world.slip_accel.min(CORNER_TIP_ACCEL),
        };
        let too_fast = movement.rate().is_some_and(|r| r.accel() > most || r.speed() > world.slip_speed);
        for (i, units) in
            movement.units().into_iter().enumerate().filter(|(_, u)| u.abs() >= QUARTER_UNITS / 2)
        {
            world.mount[i] -= world.loose_mount[i] * (units * way(world, i)).signum() as f32;
        }
        self.motors.iter_mut().for_each(|m| (m.lost, m.jammed) = (too_fast, false));
    }

    /// The pulses up to now.
    fn play(&mut self, world: &mut World) {
        let now = self.now;
        let Some(chip) = &mut self.chip else { return };
        if let Some(p) = &mut chip.playing {
            let units = UNITS_PER_STEP / i32::from(p.movement.microsteps());
            for (i, track) in p.tracks.iter_mut().enumerate() {
                self.motors[i].lost |= world.has(&MockFault::StallMotor { face: Face::MOTORS[i] });
                while let Some(pulse) = track.next_if(|x| p.began + x.at_ns / 1000 <= now) {
                    p.pulses[i] += 1;
                    let by = if pulse.dir_high { units } else { -units };
                    self.motors[i].driver = (self.motors[i].driver + by).rem_euclid(CYCLE_UNITS);
                    if chip.settled && !self.motors[i].lost {
                        turn_hub(world, &mut self.motors, i, by);
                    }
                }
            }
        }
        if chip.out.motors_on && !chip.settled && now >= chip.on_since + INERTIA_US {
            chip.settled = true;
            self.settle(world);
        }
    }

    /// Each hub goes to the nearest place where its driver's field holds it.
    fn settle(&mut self, world: &mut World) {
        let square = square_phases(self.fitted);
        for i in 0..6 {
            let m = self.motors[i];
            let half = CYCLE_UNITS / 2;
            let mount = units(world.mount[i]) * way(world, i);
            let away = (m.driver - square[i] + mount - m.hub + half).rem_euclid(CYCLE_UNITS) - half;
            if away != 0 && !world.has(&MockFault::StallMotor { face: Face::MOTORS[i] }) {
                turn_hub(world, &mut self.motors, i, away);
            }
            self.motors[i].lost = false;
        }
        self.commit(world);
    }

    /// Applies faces that have arrived at a quarter turn to the cube.
    fn commit(&self, world: &mut World) {
        for (i, face) in Face::MOTORS.into_iter().enumerate() {
            let turned = units(world.turning[i]);
            let off = from_square(turned);
            if off.abs() > TURNED {
                continue;
            }
            world.turning[i] = off as f32 * DEGREES_PER_UNIT;
            let amount = match ((turned - off) / QUARTER_UNITS).rem_euclid(4) {
                1 => Amount::Cw,
                2 => Amount::Half,
                3 => Amount::Ccw,
                _ => continue,
            };
            world.turn(Turn::new(face, amount));
        }
    }
}

/// 1 if DIR high turns this motor clockwise.
fn way(world: &World, motor: usize) -> i32 {
    if world.wired_backwards[motor] { -1 } else { 1 }
}

const fn degrees(degrees: f32) -> i32 {
    (degrees / DEGREES_PER_UNIT) as i32
}

/// The world's angles are always whole units, so sums of them stay exact.
fn units(degrees: f32) -> i32 {
    (degrees / DEGREES_PER_UNIT).round() as i32
}

/// From the nearest quarter turn, in units.
fn from_square(units: i32) -> i32 {
    let half = QUARTER_UNITS / 2;
    (units + half).rem_euclid(QUARTER_UNITS) - half
}

/// Keeps `it` within half the `play` of what it sits in. If it got further off by other means, as a cube may
/// when it's put in, it stays at most that far off.
fn within(it: i32, base: i32, was_off: i32, play: i32) -> i32 {
    let half = play / 2;
    it.clamp(base + was_off.min(-half), base + was_off.max(half))
}

/// Turns a motor's hub. The hub takes the tip along once the slack between them is used up, or before if the
/// ring carries it, and the tip does the same with the face. Friction holds whatever isn't pushed.
///
/// A motor that pushes against a blocked face stops there and loses its place.
fn turn_hub(world: &mut World, motors: &mut [Motor; 6], i: usize, by: i32) {
    let way = way(world, i);
    let by = by * way;
    let (play, hub_play) = (units(world.play), units(world.hub_play));
    let face = units(world.turning[i]);
    let on_face = units(world.tip_error[i]);
    let tip = face + on_face;
    let on_hub = from_square(tip - motors[i].hub * way);
    // On the same turn as the tip.
    let mut hub = tip - on_hub + by;

    let mut new_tip = tip;
    if world.ring_carries {
        new_tip += by;
        if world.cube.is_some() {
            new_tip = within(new_tip, face, on_face, play);
        }
    }
    new_tip = within(new_tip, hub, on_hub, hub_play);
    let mut new_face = new_tip;
    if world.cube.is_some() {
        new_face = within(face, new_tip, -on_face, play);
        if new_face != face && !clear_the_way(world, motors, i) {
            new_face = face;
            new_tip = within(new_tip, face, on_face, play);
            hub = within(hub, new_tip, -on_hub, hub_play);
        }
    }
    motors[i].hub += (hub - (tip - on_hub)) * way;
    world.turning[i] = new_face as f32 * DEGREES_PER_UNIT;
    world.tip_error[i] = (new_tip - new_face) as f32 * DEGREES_PER_UNIT;
}

/// Brings the layers beside a face into line as it starts to turn. False if one of them catches.
fn clear_the_way(world: &mut World, motors: &mut [Motor; 6], i: usize) -> bool {
    let turning = Face::MOTORS[i];
    for face in Face::MOTORS.into_iter().filter(|f| *f != turning && *f != turning.opposite()) {
        let j = face.motor();
        let layer = units(world.turning[j]);
        let tip = from_square(layer + units(world.tip_error[j]));
        // Claws only touch the cap in the middle of their face.
        let finger_catches = world.tips == Tips::Corner && tip.abs() > FINGER_REACH;
        // A layer may push its tip along on the hub, but it can't turn the motor.
        let play = units(world.play);
        let slack = (play + units(world.hub_play)) / 2;
        let holds_layer = layer != 0 && from_square(motors[j].hub).abs() > slack;
        if finger_catches || layer.abs() > LINING_UP || holds_layer {
            if !motors[i].jammed {
                let what = if finger_catches { "tip" } else { "layer" };
                tracing::warn!("Mock: the {turning:?} face jams, because the {face:?} {what} isn't square.");
                world.jams += 1;
            }
            (motors[i].jammed, motors[i].lost) = (true, true);
            return false;
        }
        if layer != 0 {
            world.turning[j] = 0.0;
            world.tip_error[j] = within(tip, 0, 0, play) as f32 * DEGREES_PER_UNIT;
        }
    }
    true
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

    /// Another Pico, on which nothing was ever stored. Takes effect at the next power-up.
    pub fn replace(&self) {
        self.board(Board::erase_flash);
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
