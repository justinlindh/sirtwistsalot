//! A pretend machine for tests. It performs runs at once, and shows its cube to the software only
//! through pictures, which here are nothing but coded bytes.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::{broadcast, watch};
use twist_api::{CameraId, PracticeSet, Reading, RunDetail, Settings, SolveStage};
use twist_cube::check::Impossible;
use twist_cube::notation::{NotationError, Parsed};
use twist_cube::patterns::Pattern;
use twist_cube::{Cube, Step};
use twist_protocol::{Config, FromPico, PROTOCOL_VERSION, Refusal, ResetReason, Speed, Status, ToPico};
use twist_solver::{Options, Plan, SolveError};
use twist_types::{Activity, Amount, Face, Inputs, Press, Ring, SafetyState, StopReason, Tips, Turn};
use twist_vision::{Calibration, Glow, Picture, ReadingFrames, Recognized, Shots, Sticker, Unreadable};

use crate::brains::{Angles, Planner, Reader, Seen, Watch};
use crate::calibration::{CalibrationData, PROVEN, STEPS, Slack};
use crate::hardware::{CameraConfig, CameraError, CameraSource, LinkError, MotionLink};
use crate::memory::KnownCube;
use crate::orientation::Orientation;
use crate::settings::{Pace, estimate};
use crate::store::{Result as Stored, Saved, Store};
use crate::{Clock, Machine, Parts};

/// Something that goes wrong in the next run.
#[derive(Clone, Copy, Debug)]
pub enum Trouble {
    /// Reports the turns as done, but this step didn't move the cube.
    Slip(usize),
    /// This step got stuck between two positions, and its motor lost its place.
    Jam(usize),
    /// The face of this step stops this many degrees from square.
    Lag(usize, f32),
    /// Stops after this many steps.
    Stop(usize, StopReason),
    /// Waits after this many steps until something else happens.
    Pause(usize),
    /// Never says how it ended.
    Vanish,
    Refuse(Refusal),
}

/// One motor with its tip and face. Angles are clockwise from square, in degrees.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shaft {
    pub motor: f32,
    pub tip: f32,
    pub face: f32,
}

/// How far a motor turns before its tip follows, and a tip before its face does, each way.
#[derive(Clone, Copy, Debug, Default)]
pub struct Looseness {
    pub hub: f32,
    pub finger: f32,
    /// The tip turns along with its motor until the face holds it back.
    pub ring: bool,
}

impl Shaft {
    fn go(&mut self, degrees: f32, loose: Looseness) {
        self.motor += degrees;
        if loose.ring {
            self.tip = (self.tip + degrees).clamp(self.face - loose.finger, self.face + loose.finger);
        }
        self.tip = self.tip.clamp(self.motor - loose.hub, self.motor + loose.hub);
        self.face = self.face.clamp(self.tip - loose.finger, self.tip + loose.finger);
    }

    /// Counts from the nearest square position. Every quarter turn looks alike.
    fn settle(&mut self) {
        let quarter = (self.tip / 90.0).round() * 90.0;
        self.motor -= quarter;
        self.tip -= quarter;
        self.face -= quarter;
    }
}

pub struct Truth {
    /// As it stands in the machine.
    pub cube: Option<Cube>,
    /// Which way round it lies there.
    pub way: Orientation,
    /// In `Face::MOTORS` order.
    pub shafts: [Shaft; 6],
    pub loose: Looseness,
    /// How the loading photos look.
    pub loading: Seen,
    /// Layers between two positions hide the caps, but the photos show that a cube is there.
    pub layers_in_the_way: bool,
    pub lit: bool,
    /// The lights, each time a picture was taken or a step was done.
    pub light_log: Vec<bool>,
    /// Stands for everything in the open machine that isn't in here. Shows with and without the lights.
    pub scene: u8,
    /// What is on the motors, in `Face::MOTORS` order. `None` where the pictures can't tell.
    pub tips: [Option<Tips>; 6],
    /// The cameras can measure how the faces stand.
    pub shows_faces: bool,
    /// Stickers that can't be made out, for the coming readings.
    pub unclear: VecDeque<Vec<usize>>,
    pub troubles: VecDeque<Trouble>,
    /// Degrees per second above which every motor loses its place.
    pub slips_above: f32,
    /// Motors that don't turn.
    pub dead: Vec<Face>,
    /// The motor that the self-test holds off square, and by how much.
    pub nudged: Option<(Face, f32)>,
    /// The cameras show the same with and without the lights.
    pub lights_dead: bool,
    pub status: Status,
    /// The program on the Pico, and the version of the messages it speaks.
    pub firmware: (String, u16),
    pub config: Option<Config>,
    pub camera_config: Option<CameraConfig>,
    pub commands: Vec<ToPico>,
    pub activities: Vec<Activity>,
    loaded: Option<(u32, Vec<Step>, Speed, Vec<u32>)>,
    paused: Option<(u32, u16)>,
    /// The motors have held the tips since the lid was closed.
    held: bool,
    /// Somebody has asked for something since the last stop.
    asked: bool,
    /// How long the cameras take for a picture.
    pub picture_ms: u64,
    clock_us: u64,
}

impl Truth {
    /// Turns a motor and all that hangs on it out of square.
    pub fn twist(&mut self, face: Face, degrees: f32) {
        self.shafts[face.motor()] = Shaft { motor: degrees, tip: degrees, face: degrees };
    }

    /// The cube as somebody holds it with white up and green in front.
    pub fn in_hand(&self) -> Option<Cube> {
        self.cube.map(|c| self.way.unload(&c))
    }

    /// Whether this face can turn, or runs into a neighbor that isn't square.
    fn is_free(&self, face: Face) -> bool {
        let neighbors = Face::MOTORS.into_iter().filter(|f| *f != face && *f != face.opposite());
        neighbors.map(|f| self.shafts[f.motor()]).all(|s| s.tip.abs() < 2.5 && s.face.abs() < 5.0)
    }

    fn step(&mut self, step: Step, speed: &Speed, trouble: Option<Trouble>, n: usize) {
        self.light_log.push(self.lit);
        let hits = |i: usize| i == n;
        for turn in step.turns() {
            let slips = speed.speed > self.slips_above;
            let i = turn.face.motor();
            if matches!(trouble, Some(Trouble::Jam(j)) if hits(j)) || slips || !self.is_free(turn.face) {
                self.twist(turn.face, 14.4);
                continue;
            }
            let quarters = f32::from(turn.amount.quarters());
            let past = speed.overshoot_deg * quarters.signum();
            let back = speed.return_deg.max(speed.overshoot_deg) * quarters.signum();
            let loose = self.loose;
            for part in [90.0 * quarters + past, -back, back - past] {
                self.shafts[i].go(part, loose);
            }
            self.shafts[i].settle();
            if let Some(Trouble::Lag(j, degrees)) = trouble
                && hits(j)
            {
                self.shafts[i].face = degrees;
            }
            let slipped = matches!(trouble, Some(Trouble::Slip(j)) if hits(j));
            if let Some(cube) = &mut self.cube
                && !slipped
            {
                cube.turn(turn);
            }
        }
    }
}

/// The pretend machine. Tests play the user's hands through it.
#[derive(Clone)]
pub struct Rig {
    truth: Arc<Mutex<Truth>>,
    events: broadcast::Sender<FromPico>,
    up: watch::Sender<bool>,
    cameras_up: [watch::Sender<bool>; 2],
    previews: [watch::Sender<Option<Arc<[u8]>>>; 2],
    now: Arc<Mutex<i64>>,
}

impl Default for Rig {
    /// Lid open, power on, nothing inside.
    fn default() -> Self {
        let inputs = Inputs { loop_closed: false, motor_mv: 0, fault: true, start_pressed: false };
        let truth = Truth {
            cube: None,
            way: Orientation::default(),
            shafts: [Shaft::default(); 6],
            loose: Looseness::default(),
            loading: Seen::Empty,
            layers_in_the_way: false,
            lit: false,
            light_log: Vec::new(),
            scene: 0,
            tips: [Some(Tips::Claw); 6],
            shows_faces: true,
            unclear: VecDeque::new(),
            troubles: VecDeque::new(),
            slips_above: f32::MAX,
            dead: Vec::new(),
            nudged: None,
            lights_dead: false,
            status: Status {
                inputs,
                safety: SafetyState::Open,
                ring: Ring::Dark,
                motors_on: false,
                lights_on: false,
                square_known: true,
                may_nudge: false,
            },
            firmware: ("fake".into(), PROTOCOL_VERSION),
            config: None,
            camera_config: None,
            commands: Vec::new(),
            activities: Vec::new(),
            loaded: None,
            paused: None,
            held: false,
            asked: false,
            picture_ms: 1,
            clock_us: 1_000_000,
        };
        Rig {
            truth: Arc::new(Mutex::new(truth)),
            events: broadcast::channel(4096).0,
            up: watch::channel(true).0,
            cameras_up: [watch::channel(true).0, watch::channel(true).0],
            previews: [watch::channel(None).0, watch::channel(None).0],
            now: Arc::new(Mutex::new(1_700_000_000_000)),
        }
    }
}

impl Rig {
    pub fn truth(&self) -> MutexGuard<'_, Truth> {
        self.truth.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn clock(&self) -> Clock {
        let now = self.now.clone();
        Arc::new(move || *now.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// The machine's software, on top of this rig, with the tips on the motors that it believes in.
    pub fn machine(&self, store: Arc<dyn Store>) -> Machine {
        if let Ok(Saved { calibration: Some(data), .. }) = store.load() {
            self.truth().tips = [Some(data.fitted()); 6];
        }
        let parts = Parts {
            link: Arc::new(self.clone()),
            cameras: Arc::new(self.clone()),
            planner: Arc::new(FakePlanner),
            reader: Arc::new(FakeReader),
            store,
            clock: self.clock(),
        };
        Machine::start(parts).expect("the fake store loads")
    }

    pub fn emit(&self, message: FromPico) {
        let _ = self.events.send(message);
    }

    /// Changes the Pico's status and reports it.
    pub fn status(&self, change: impl FnOnce(&mut Status)) {
        let status = {
            let mut t = self.truth();
            change(&mut t.status);
            t.status
        };
        self.emit(FromPico::Status(status));
    }

    /// Puts in a cube with white up and green in front.
    pub fn put_cube(&self, cube: Cube) {
        self.put_cube_as(cube, Orientation::default());
    }

    /// Puts in a cube, given as it looks with white up and green in front, some other way round.
    pub fn put_cube_as(&self, usual: Cube, way: Orientation) {
        let mut t = self.truth();
        (t.cube, t.way) = (Some(way.load(&usual)), way);
        t.loading = Seen::Cube(way);
        // Putting it in aligns every face with its tip.
        t.shafts.iter_mut().for_each(|s| s.face = s.tip);
    }

    pub fn close(&self) {
        self.status(|s| {
            s.inputs = Inputs { loop_closed: true, motor_mv: 24_000, fault: false, start_pressed: false };
            s.safety = SafetyState::Ready;
        });
    }

    pub fn open(&self) {
        self.stop(StopReason::LoopOpened);
        self.truth().held = false;
        self.status(|s| {
            s.may_nudge = false;
            s.inputs = Inputs { loop_closed: false, motor_mv: 0, fault: true, start_pressed: false };
            s.safety = SafetyState::Open;
        });
    }

    /// Blows the MOTORS fuse, or puts in a new one.
    pub fn motor_fuse(&self, blown: bool) {
        if blown {
            self.stop(StopReason::PowerLost);
        }
        self.status(|s| {
            s.inputs.motor_mv = if blown { 0 } else { 24_000 };
            s.safety = SafetyState::Stopped { reason: StopReason::PowerLost, needs_lid: true };
        });
    }

    /// Presses Start.
    pub fn press(&self, press: Press) {
        self.emit(FromPico::StartButton(press));
        if matches!(press, Press::Tap | Press::Hold) {
            let _ = self.asked();
        }
    }

    /// Lets the next runs start, unless something is open.
    fn asked(&self) -> Result<(), Refusal> {
        if self.truth().status.may_nudge {
            self.end_nudges();
        }
        let status = self.truth().status;
        let closed = status.inputs.loop_closed && status.inputs.motor_mv > 22_000;
        if !closed || matches!(status.safety, SafetyState::Stopped { needs_lid: true, .. }) {
            return Err(Refusal::NotReady);
        }
        self.truth().asked = true;
        self.status(|s| s.safety = SafetyState::Ready);
        Ok(())
    }

    /// Stops a paused run, as the Pico does by itself.
    pub fn stop(&self, reason: StopReason) {
        let paused = {
            let mut t = self.truth();
            t.loaded = None;
            t.asked = false;
            t.held &= t.paused.is_none();
            t.paused.take()
        };
        if let Some((run, steps_done)) = paused {
            self.emit(FromPico::RunStopped { run, steps_done, reason });
        }
        self.status(|s| {
            if matches!(s.safety, SafetyState::Ready | SafetyState::Moving) {
                s.safety = SafetyState::Stopped { reason, needs_lid: reason == StopReason::PowerLost };
                s.square_known = paused.is_none() && s.square_known;
            }
        });
    }

    pub fn link(&self, up: bool) {
        self.up.send_replace(up);
    }

    pub fn camera(&self, camera: CameraId, up: bool) {
        self.cameras_up[camera as usize].send_replace(up);
    }

    pub fn show(&self, camera: CameraId, jpeg: &[u8]) {
        self.previews[camera as usize].send_replace(Some(jpeg.into()));
    }

    fn start_run(&self, run: u32, late_ms: u16) -> Result<(), Refusal> {
        let (steps, speed, starts, trouble, began) = {
            let mut t = self.truth();
            let trouble = t.troubles.pop_front();
            if let Some(Trouble::Refuse(why)) = trouble {
                return Err(why);
            }
            if t.status.safety != SafetyState::Ready {
                return Err(Refusal::NotReady);
            }
            if !t.asked {
                return Err(Refusal::NotAsked);
            }
            if !t.status.square_known {
                return Err(Refusal::SquareUnknown);
            }
            let (_, steps, speed, starts) =
                t.loaded.take().filter(|l| l.0 == run).ok_or(Refusal::NoSuchRun)?;
            (steps, speed, starts, trouble, t.clock_us)
        };
        self.status(|s| s.safety = SafetyState::Moving);
        self.emit(FromPico::RunStarted { run, at_us: began });
        for (i, step) in steps.iter().enumerate() {
            match trouble {
                Some(Trouble::Pause(n)) if n == i => {
                    self.truth().paused = Some((run, i as u16));
                    return Ok(());
                }
                Some(Trouble::Stop(n, reason)) if n == i => {
                    self.truth().paused = Some((run, i as u16));
                    self.stop(reason);
                    return Ok(());
                }
                _ => {}
            }
            let at_us = {
                let mut t = self.truth();
                t.step(*step, &speed, trouble, i);
                let pace = Pace {
                    speed: speed.speed,
                    accel: speed.accel,
                    settle_ms: speed.settle_ms,
                    slack: Slack { overshoot_deg: speed.overshoot_deg, return_deg: speed.return_deg },
                };
                let start = u64::from(starts.get(i).copied().unwrap_or(0));
                let due = began + start.saturating_sub(late_ms.into()) * 1000;
                t.clock_us = t.clock_us.max(due) + estimate(&[*step], &pace).as_micros() as u64;
                t.clock_us
            };
            self.emit(FromPico::StepDone { run, step: i as u16, at_us });
        }
        self.status(|s| s.safety = SafetyState::Ready);
        if !matches!(trouble, Some(Trouble::Vanish)) {
            let at_us = self.truth().clock_us;
            self.emit(FromPico::RunFinished { run, at_us });
        }
        Ok(())
    }

    /// The power comes on with everything closed.
    pub fn switch_on_closed(&self) {
        self.truth().status.may_nudge = true;
        self.close();
    }

    fn nudge_back(&self) {
        let mut t = self.truth();
        if let Some((face, far)) = t.nudged.take() {
            let loose = t.loose;
            t.shafts[face.motor()].go(-far, loose);
        }
    }

    /// The Pico does this by itself when anything happens.
    fn end_nudges(&self) {
        self.nudge_back();
        self.status(|s| (s.may_nudge, s.motors_on) = (false, false));
    }

    fn perform(&self, command: ToPico) -> Result<(), Refusal> {
        match command {
            ToPico::Hello { .. } => {
                let (firmware, protocol) = self.truth().firmware.clone();
                self.emit(FromPico::HelloAck {
                    protocol,
                    firmware: firmware.as_str().try_into().unwrap_or_default(),
                    reset: ResetReason::PowerUp,
                    square_known: true,
                });
            }
            ToPico::Configure(config) => {
                let mut t = self.truth();
                // Other tips have their square elsewhere.
                t.status.square_known &= t.config.as_ref().is_none_or(|old| old.tips == config.tips);
                t.config = Some(config);
            }
            ToPico::LoadRun { run, speed, steps, starts_ms } => {
                self.truth().loaded = Some((run, steps.to_vec(), speed, starts_ms.to_vec()));
            }
            // Only a run that waits is still there.
            ToPico::EndRun { run } => {
                if self.truth().paused.take_if(|p| p.0 == run).is_none() {
                    return Err(Refusal::NoSuchRun);
                }
                self.status(|s| s.safety = SafetyState::Ready);
                let at_us = self.truth().clock_us;
                self.emit(FromPico::RunFinished { run, at_us });
            }
            ToPico::Go => return self.asked(),
            ToPico::StartRun { run, late_ms } => return self.start_run(run, late_ms),
            ToPico::Stop => self.stop(StopReason::Requested),
            ToPico::Jog { face, microsteps } => {
                {
                    let mut t = self.truth();
                    if t.status.safety != SafetyState::Ready {
                        return Err(Refusal::NotReady);
                    }
                    if !t.asked {
                        return Err(Refusal::NotAsked);
                    }
                    t.held = true;
                    let per_step = 1.8 / f32::from(t.config.as_ref().map_or(8, |c| c.microsteps));
                    let loose = t.loose;
                    let shaft = &mut t.shafts[face.motor()];
                    shaft.go(microsteps as f32 * per_step, loose);
                    let before = shaft.face;
                    shaft.settle();
                    // A slow quarter turn moves the cube as well.
                    let quarters = ((before - shaft.face) / 90.0).round() as i32;
                    if let Some(cube) = &mut t.cube {
                        for _ in 0..quarters.rem_euclid(4) {
                            cube.turn(Turn::new(face, Amount::Cw));
                        }
                    }
                }
                self.emit(FromPico::JogDone { face });
            }
            ToPico::ConfirmSquare | ToPico::SetSquare { .. } if !self.truth().held => {
                return Err(Refusal::NotReady);
            }
            ToPico::ConfirmSquare => self.status(|s| s.square_known = true),
            ToPico::Lights { ms } => {
                self.truth().lit = ms > 0;
                self.status(|s| s.lights_on = ms > 0);
            }
            ToPico::Activity(activity) => self.truth().activities.push(activity),
            ToPico::SetSquare { .. } | ToPico::Heartbeat => {}
            ToPico::Nudge { face, clockwise } => {
                if !self.truth().status.may_nudge {
                    return Err(Refusal::NotAsked);
                }
                self.nudge_back();
                {
                    let mut t = self.truth();
                    let dead = t.dead.contains(&face);
                    let far = if clockwise { NUDGE } else { -NUDGE };
                    let loose = t.loose;
                    if !dead {
                        t.shafts[face.motor()].go(far, loose);
                        t.nudged = Some((face, far));
                    }
                }
                self.status(|s| s.motors_on = true);
                self.emit(FromPico::Nudged { face });
            }
            ToPico::EndNudges => self.end_nudges(),
            // Nothing here needs open runs. The mock's Pico has them.
            ToPico::Follow { .. } | ToPico::Steps { .. } => return Err(Refusal::NoSuchRun),
        }
        Ok(())
    }
}

#[async_trait]
impl MotionLink for Rig {
    async fn send(&self, command: ToPico) -> Result<(), LinkError> {
        if !*self.up.borrow() {
            return Err(LinkError::Silent);
        }
        if command != ToPico::Heartbeat {
            self.truth().commands.push(command.clone());
        }
        let first = matches!(command, ToPico::Hello { .. });
        let result = self.perform(command).map_err(LinkError::Refused);
        if first {
            self.status(|_| {});
        }
        result
    }

    fn events(&self) -> broadcast::Receiver<FromPico> {
        self.events.subscribe()
    }

    fn is_up(&self) -> watch::Receiver<bool> {
        self.up.subscribe()
    }
}

// Pictures: light, loading, the colors up and in front, six tips and six faces as hundredths of a
// degree, then 54 stickers by their own color.

/// How far the self-test moves a motor, in degrees.
const NUDGE: f32 = 2.25;

const TIPS: usize = 4;
const FACES: usize = TIPS + 12;
const KINDS: usize = FACES + 12;
const STICKERS: usize = KINDS + 6;
const CODED: usize = 93;
const UNKNOWN: i16 = i16::MAX;

fn picture(bytes: &[u8]) -> Picture {
    Picture { width: (CODED / 3) as u32, height: 1, rgb: bytes.into() }
}

fn angles_at(bytes: &[u8], start: usize) -> [Option<f32>; 6] {
    std::array::from_fn(|i| {
        let coded = i16::from_le_bytes([bytes[start + 2 * i], bytes[start + 2 * i + 1]]);
        (bytes[0] == 1 && coded != UNKNOWN).then(|| f32::from(coded) / 100.0)
    })
}

#[async_trait]
impl CameraSource for Rig {
    async fn configure(&self, config: CameraConfig) -> Result<(), CameraError> {
        self.truth().camera_config = Some(config);
        Ok(())
    }

    async fn read(&self) -> Result<ReadingFrames, CameraError> {
        let time = self.truth().picture_ms;
        tokio::time::sleep(Duration::from_millis(time)).await;
        for camera in [CameraId::Top, CameraId::Lower] {
            if !*self.cameras_up[camera as usize].borrow() {
                return Err(CameraError::Missing(camera));
            }
        }
        let mut t = self.truth();
        let lit = t.lit && !t.lights_dead;
        t.light_log.push(lit);
        let mut bytes = vec![0u8; CODED];
        bytes[CODED - 1] = t.scene;
        if lit {
            bytes[0] = 1;
            let way = t.way.to_api();
            (bytes[2], bytes[3]) = (way.up.index() as u8, way.front.index() as u8);
            bytes[1] = match t.loading {
                Seen::Empty => 0,
                _ if t.layers_in_the_way => 4,
                Seen::Unclear => 1,
                Seen::Cube(_) => 2,
                Seen::SameCaps => 3,
            };
            for (i, shaft) in t.shafts.into_iter().enumerate() {
                let code = |degrees: f32| ((degrees * 100.0).round() as i16).to_le_bytes();
                let seen = t.shows_faces && t.cube.is_some();
                // From the nearest quarter turn, at any angle.
                let off = shaft.face - (shaft.face / 90.0).round() * 90.0;
                let face = if seen { code(off) } else { UNKNOWN.to_le_bytes() };
                // Close to halfway, a tip can't be told from the next square position.
                let tip = if shaft.tip.abs() < 29.0 { code(shaft.tip) } else { UNKNOWN.to_le_bytes() };
                bytes[TIPS + 2 * i..][..2].copy_from_slice(&tip);
                bytes[FACES + 2 * i..][..2].copy_from_slice(&face);
            }
            for (b, tips) in bytes[KINDS..].iter_mut().zip(t.tips) {
                *b = match tips {
                    None => 0,
                    Some(Tips::Claw) => 1,
                    Some(Tips::Corner) => 2,
                };
            }
            if let Some(cube) = t.cube {
                for (b, side) in bytes[STICKERS..STICKERS + 54].iter_mut().zip(cube.0) {
                    *b = t.way.color_at(side).letter() as u8;
                }
            }
            // A face between two positions can't be read.
            for (face, _) in Face::MOTORS.iter().zip(t.shafts).filter(|(_, s)| s.face.abs() > 5.0) {
                bytes[STICKERS + face.index() * 9] = b'?';
            }
            // Loading photos don't use up the unclear readings.
            if t.status.inputs.loop_closed {
                for i in t.unclear.pop_front().unwrap_or_default() {
                    bytes[STICKERS + i] = b'?';
                }
            }
        }
        let shots = Shots { short: picture(&bytes), long: picture(&bytes) };
        Ok(ReadingFrames { top: shots.clone(), lower: shots })
    }

    fn preview(&self, camera: CameraId) -> watch::Receiver<Option<Arc<[u8]>>> {
        self.previews[camera as usize].subscribe()
    }

    fn swap(&self) {}

    fn is_up(&self, camera: CameraId) -> watch::Receiver<bool> {
        self.cameras_up[camera as usize].subscribe()
    }
}

pub struct FakeReader;

/// Goes by the latest photo alone, except for whether the cube was taken out.
struct FakeWatch {
    seen: Seen,
    there: bool,
    moved: bool,
    crooked: bool,
}

impl Watch for FakeWatch {
    fn add(&mut self, frames: &ReadingFrames, _: &Calibration) {
        let bytes = &frames.top.long.rgb;
        let face = |code: u8| Face::ALL[usize::from(code)];
        let code = if bytes[0] == 0 { 1 } else { bytes[1] };
        self.moved |= code == 0;
        (self.there, self.crooked) = (code >= 2, code == 4);
        self.seen = match bytes[1] {
            _ if bytes[0] == 0 => Seen::Unclear,
            0 => Seen::Empty,
            2 => Orientation::new(face(bytes[2]), face(bytes[3])).map_or(Seen::Unclear, Seen::Cube),
            3 => Seen::SameCaps,
            _ => Seen::Unclear,
        };
    }

    fn result(&self) -> Seen {
        self.seen
    }

    fn stayed(&self) -> bool {
        self.there && !self.moved
    }

    fn is_crooked(&self) -> bool {
        self.crooked
    }
}

impl Reader for FakeReader {
    fn read(
        &self,
        frames: &ReadingFrames,
        _: &Calibration,
        way: &Orientation,
        min_confidence: f32,
    ) -> twist_vision::Reading {
        let bytes = &frames.top.long.rgb;
        let color = |i: usize| Face::from_letter(char::from(bytes[STICKERS + i]));
        let stickers: Vec<Sticker> = (0..54)
            .map(|i| Sticker {
                color: color(i),
                rgb: [0.5; 3],
                distances: [0.01; 6],
                confidence: if color(i).is_some() { 0.95 } else { min_confidence / 2.0 },
                hidden: false,
                outline: [[0.0, 0.0], [0.1, 0.0], [0.1, 0.1], [0.0, 0.1]],
            })
            .collect();
        let sides: Vec<Face> = stickers.iter().filter_map(|s| s.color.map(|c| way.side_of(c))).collect();
        let cube = match <[Face; 54]>::try_from(sides) {
            _ if bytes[0] == 0 => Err(Unreadable::TooDark),
            Ok(sides) => {
                FakePlanner.check(&Cube(sides)).map(|()| Cube(sides)).map_err(Unreadable::Impossible)
            }
            Err(_) => Err(Unreadable::Unsure),
        };
        twist_vision::Reading { stickers, cube }
    }

    fn watch(&self) -> Box<dyn Watch> {
        Box::new(FakeWatch { seen: Seen::Unclear, there: false, moved: false, crooked: false })
    }

    fn angles(&self, frames: &ReadingFrames, _: &Calibration) -> Angles {
        let bytes = &frames.top.long.rgb;
        Angles { tips: angles_at(bytes, TIPS), faces: angles_at(bytes, FACES) }
    }

    fn recognize(
        &self,
        frames: &ReadingFrames,
        calibration: &Calibration,
        way: &Orientation,
        cubes: &[Cube],
        min_confidence: f32,
    ) -> Option<Recognized> {
        let seen = self.read(frames, calibration, way, min_confidence).cube.ok()?;
        Some(cubes.iter().position(|known| *known == seen).map_or(Recognized::Other, Recognized::This))
    }

    fn tips(&self, frames: &ReadingFrames, calibration: &Calibration) -> [Option<f32>; 6] {
        self.angles(frames, calibration).tips
    }

    fn glow(&self, frames: &ReadingFrames) -> [Glow; 2] {
        let share = if frames.top.long.rgb[0] == 1 { 0.4 } else { 0.0 };
        [Glow { level: share, contrast: share }; 2]
    }

    fn tips_unmeasurable(&self, _: &ReadingFrames, _: &Calibration) -> bool {
        false
    }

    fn kinds(&self, frames: &ReadingFrames, _: &Calibration) -> [Option<Tips>; 6] {
        std::array::from_fn(|i| match frames.top.long.rgb[KINDS + i] {
            1 => Some(Tips::Claw),
            2 => Some(Tips::Corner),
            _ => None,
        })
    }

    fn brightest(&self, _: &ReadingFrames, _: &Calibration) -> f32 {
        0.55
    }

    /// Counts its calls in the light of the first sticker.
    fn follow_colors(&self, _: &ReadingFrames, old: &Calibration, _: &Cube) -> Calibration {
        let mut new = old.clone();
        new.references[0][0] += 0.001;
        new
    }

    fn learn_colors(&self, frames: &ReadingFrames, old: &Calibration) -> Result<Calibration, Unreadable> {
        let stickers = &frames.top.long.rgb[STICKERS..STICKERS + 54];
        let solved = stickers.chunks(9).all(|face| face.iter().all(|s| *s == face[0] && *s != 0));
        if solved { Ok(old.clone()) } else { Err(Unreadable::Unsure) }
    }
}

/// Solves cubes that are at most six turns from their goal, by trying everything from both ends.
pub struct FakePlanner;

const AMOUNTS: [Amount; 3] = [Amount::Cw, Amount::Half, Amount::Ccw];

fn every_turn() -> impl Iterator<Item = Turn> {
    Face::ALL.into_iter().flat_map(|f| AMOUNTS.map(|a| Turn::new(f, a)))
}

/// Everything within three turns, with the way there.
fn around(cube: &Cube) -> HashMap<Cube, Vec<Turn>> {
    let mut seen = HashMap::from([(*cube, Vec::new())]);
    let mut edge = vec![*cube];
    for _ in 0..3 {
        let mut next = Vec::new();
        for c in edge {
            let way = seen[&c].clone();
            for t in every_turn() {
                let there = c.turned([t]);
                if let std::collections::hash_map::Entry::Vacant(slot) = seen.entry(there) {
                    slot.insert(way.iter().copied().chain([t]).collect());
                    next.push(there);
                }
            }
        }
        edge = next;
    }
    seen
}

impl Planner for FakePlanner {
    /// A turn from solved, whatever the case.
    fn practice(&self, set: PracticeSet, cases: &[String]) -> Option<(Option<&'static str>, Cube)> {
        let (case, _) = twist_practice::deal(set, cases, &mut rand::rng())?;
        Some((case, Cube::solved().turned([Turn::new(Face::U, Amount::Cw)])))
    }

    /// Within three turns.
    fn plan_up_to(
        &self,
        start: &Cube,
        cross: Face,
        stage: SolveStage,
        options: &Options,
    ) -> Result<Plan, SolveError> {
        let fits = |cube: &Cube| twist_solver::stage(cube, cross) == Some(crate::brains::stage_of(stage));
        let near = around(start);
        let nearest = near.iter().filter(|(cube, _)| fits(cube)).min_by_key(|(_, way)| way.len());
        self.plan(start, nearest.expect("tests use cubes within three turns").0, options)
    }

    /// Counts colors and looks at the centers, which is enough for the cubes in tests.
    fn check(&self, cube: &Cube) -> Result<(), Impossible> {
        let nine = |f: Face| cube.0.iter().filter(|s| **s == f).count() == 9;
        if !Face::ALL.into_iter().all(nine) {
            Err(Impossible::ColorCount)
        } else if Face::ALL.into_iter().any(|f| cube.sticker(f, 4) != f) {
            Err(Impossible::Centers)
        } else {
            Ok(())
        }
    }

    /// Three turns from solved.
    fn random(&self) -> Cube {
        use rand::seq::SliceRandom;
        let mut faces = Face::ALL;
        faces.shuffle(&mut rand::rng());
        Cube::solved().turned(faces.into_iter().zip(AMOUNTS).map(|(f, a)| Turn::new(f, a)))
    }

    /// Face turns with spaces between them. A leading `x2` stands for turning the whole cube.
    fn parse(&self, text: &str) -> Result<Parsed, NotationError> {
        let mut turns = Vec::new();
        let mut hold = None;
        let mut at = 0;
        for word in text.split([' ', '\n']) {
            let turn = every_turn().find(|t| t.to_string() == word);
            match turn {
                Some(t) => turns.push(t),
                None if word == "x2" => {
                    hold = Some(twist_cube::notation::Hold { up: Face::D, front: Face::B })
                }
                None if word.is_empty() => {}
                None => return Err(NotationError { at, message: format!("“{word}” isn't a turn.") }),
            }
            at += word.chars().count() + 1;
        }
        Ok(Parsed { turns, hold })
    }

    fn patterns(&self) -> Vec<Pattern> {
        let turns = [Face::U, Face::D, Face::R].map(|f| Turn::new(f, Amount::Half));
        vec![Pattern { id: "stripes", name: "Stripes", cube: Cube::solved().turned(turns) }]
    }

    fn plan(&self, start: &Cube, goal: &Cube, options: &Options) -> Result<Plan, SolveError> {
        let (from, to) = (around(start), around(goal));
        let ways = from.iter().filter_map(|(cube, way)| {
            let back = to.get(cube)?.iter().rev().map(|t| t.inverse());
            Some(way.iter().copied().chain(back).map(Step::single).collect::<Vec<_>>())
        });
        let steps = ways.min_by_key(Vec::len).expect("tests use cubes within six turns");
        let pace = Pace {
            speed: options.speed,
            accel: options.accel,
            settle_ms: options.settle.as_millis() as u16,
            slack: Slack { overshoot_deg: 0.0, return_deg: 0.0 },
        };
        Ok(Plan { time: estimate(&steps, &pace), steps })
    }
}

/// Keeps everything in memory. Clones share it, as if a program restarted on the same card.
#[derive(Clone, Default)]
pub struct MemoryStore(Arc<Mutex<Memory>>);

#[derive(Default)]
pub struct Memory {
    pub settings: Vec<Settings>,
    /// What the store has to say about its data.
    pub notice: Option<twist_api::Problem>,
    pub calibration: Option<CalibrationData>,
    pub begun: Vec<i64>,
    pub runs: Vec<RunDetail>,
    pub readings: Vec<(Option<i64>, Reading)>,
    pub pictures: Vec<(i64, i64)>,
    pub cube: Option<KnownCube>,
}

impl MemoryStore {
    /// As after all six guided steps with the fitted tips, which have proven themselves.
    fn set_up(tips: Tips, profile: &str) -> Self {
        let mut data = CalibrationData { tips: Some(tips), ..CalibrationData::default() };
        for step in STEPS {
            data.finish(step, tips, 1, "Done.".into());
        }
        data.set_mut(tips).good_runs = PROVEN;
        data.set_mut(tips).good_speed = f32::MAX;
        // Without slack, turns end exactly square.
        data.set_mut(tips).slack = Some(Slack { overshoot_deg: 0.0, return_deg: 0.0 });
        let mut settings = crate::settings::defaults();
        settings.values.insert("motion.profile".into(), profile.into());
        let store = MemoryStore::default();
        {
            let mut memory = store.memory();
            memory.calibration = Some(data);
            memory.settings.push(settings);
        }
        store
    }

    /// Set up with claw tips, and with the speed set to Careful.
    pub fn calibrated() -> Self {
        Self::set_up(Tips::Claw, "Careful")
    }

    /// Set up with corner tips.
    pub fn with_corner_tips() -> Self {
        Self::set_up(Tips::Corner, crate::settings::STANDARD_TIPS)
    }

    pub fn memory(&self) -> MutexGuard<'_, Memory> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Store for MemoryStore {
    fn load(&self) -> Stored<Saved> {
        let m = self.memory();
        Ok(Saved {
            settings: m.settings.last().cloned(),
            calibration: m.calibration.clone(),
            last_run: m.runs.last().map(|r| r.summary.clone()),
            cube: m.cube.clone(),
            next_run: m.begun.iter().max().map_or(1, |n| n + 1),
            next_reading: m.readings.iter().map(|(_, r)| r.id).max().map_or(1, |n| n + 1),
            notice: m.notice.clone(),
        })
    }

    fn save_settings(&self, settings: &Settings, _: i64, _: &[String]) -> Stored<()> {
        self.memory().settings.push(settings.clone());
        Ok(())
    }

    fn settings_version(&self, version: i64) -> Stored<Option<Settings>> {
        Ok(self.memory().settings.iter().find(|s| s.version == version).cloned())
    }

    fn save_calibration(&self, calibration: &CalibrationData, _: i64) -> Stored<()> {
        self.memory().calibration = Some(calibration.clone());
        Ok(())
    }

    fn save_cube(&self, cube: Option<&KnownCube>) -> Stored<()> {
        self.memory().cube = cube.cloned();
        Ok(())
    }

    fn begin_run(&self, run: &RunDetail) -> Stored<()> {
        self.memory().begun.push(run.summary.id);
        Ok(())
    }

    fn finish_run(&self, run: &RunDetail) -> Stored<()> {
        self.memory().runs.push(run.clone());
        Ok(())
    }

    fn save_reading(&self, run: Option<i64>, reading: &Reading) -> Stored<()> {
        self.memory().readings.push((run, reading.clone()));
        Ok(())
    }

    fn update_reading(&self, reading: &Reading) -> Stored<()> {
        let mut m = self.memory();
        if let Some((_, old)) = m.readings.iter_mut().find(|(_, r)| r.id == reading.id) {
            *old = reading.clone();
        }
        Ok(())
    }

    fn save_pictures(&self, run: i64, reading: i64, _: &ReadingFrames) -> Stored<()> {
        self.memory().pictures.push((run, reading));
        Ok(())
    }

    fn prune_pictures(&self, _: u32) -> Stored<()> {
        Ok(())
    }
}
