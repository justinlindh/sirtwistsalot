//! The one task that owns the machine.
//!
//! Commands, messages from the Pico and timers all arrive here, one at a time. A run or a guided
//! step is a job done by this same task. While a job waits for something, it keeps handling what
//! arrives, so a stop is noticed at once and two jobs can never overlap.

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, Interval, MissedTickBehavior};
use twist_api::{
    Action, Calibration, CalibrationInput, CalibrationSession, CalibrationStep, CameraId, Event, LogLine,
    MachineStatus, Problem, Reading, RunProgress, SafetyState, Settings, StickerCorrection, WaitingAction,
};
use twist_cube::{Cube, Step};
use twist_protocol::{Config, FromPico, LogLevel, PROTOCOL_VERSION, Status, ToPico};
use twist_types::{Activity, Face, Inputs as PicoInputs, Press, Ring, StopReason};
use twist_vision::Loading;

use crate::actions::{self, Aim, Prepared};
use crate::brains::{Planner, Reader};
use crate::calibration::CalibrationData;
use crate::handle::{Clock, Command, Machine, Parts, Reply, Shared, Snapshot, lock};
use crate::hardware::{CameraConfig, CameraError, CameraSource, LinkError, MotionLink};
use crate::orientation::color_name;
use crate::problem;
use crate::settings::{self, Tuning};
use crate::store::StoreError;
use crate::writer::Writer;

/// Motor voltages that count as on and off, as in the Pico's rules S1 and S2.
pub(crate) const POWER_ON_MV: u32 = 22_000;
pub(crate) const POWER_OFF_MV: u32 = 19_500;

const TICK: Duration = Duration::from_millis(50);
const HEARTBEAT: Duration = Duration::from_millis(100);
/// Without a sign of life from this task for this long, the heartbeat stops and the Pico stops the run.
const LONGEST_SILENCE: Duration = Duration::from_millis(300);
const WAIT_FOR_START: Duration = Duration::from_secs(30);
const LOADING_LIGHTS: Duration = Duration::from_secs(120);
const LOADING_PHOTOS: Duration = Duration::from_millis(400);
/// A run that the Pico no longer performs, without having said how it ended.
const LOST_AFTER: Duration = Duration::from_secs(1);

/// Why a job ended early.
#[derive(Clone, Debug)]
pub(crate) enum Halt {
    Stopped(Problem),
    Failed(Problem),
    /// The user left a guided step.
    Cancelled,
}

enum Input {
    Command(Command),
    Pico(FromPico),
    Missed(u64),
    Link(bool),
    Cameras,
    Photo(u64, Result<Loading, CameraError>),
    Tick,
    /// Nobody holds a handle to the machine any more.
    Closed,
}

struct Inputs {
    commands: Option<mpsc::Receiver<Command>>,
    pico: Option<broadcast::Receiver<FromPico>>,
    link: Option<watch::Receiver<bool>>,
    top: Option<watch::Receiver<bool>>,
    lower: Option<watch::Receiver<bool>>,
    photos: mpsc::UnboundedReceiver<(u64, Result<Loading, CameraError>)>,
    tick: Interval,
}

/// Waits for a change. Whoever stopped reporting is dropped, and then waits forever.
async fn changed(source: &mut Option<watch::Receiver<bool>>) -> bool {
    if let Some(rx) = source
        && rx.changed().await.is_ok()
    {
        return *rx.borrow_and_update();
    }
    *source = None;
    std::future::pending().await
}

async fn received(source: &mut Option<broadcast::Receiver<FromPico>>) -> Input {
    if let Some(rx) = source {
        match rx.recv().await {
            Ok(message) => return Input::Pico(message),
            Err(broadcast::error::RecvError::Lagged(n)) => return Input::Missed(n),
            Err(broadcast::error::RecvError::Closed) => {}
        }
    }
    *source = None;
    std::future::pending().await
}

async fn asked(source: &mut Option<mpsc::Receiver<Command>>) -> Input {
    let Some(rx) = source else { return std::future::pending().await };
    match rx.recv().await {
        Some(command) => Input::Command(command),
        None => {
            *source = None;
            Input::Closed
        }
    }
}

impl Inputs {
    /// Losing the race against something else never loses an input.
    async fn next(&mut self) -> Input {
        tokio::select! {
            biased;
            command = asked(&mut self.commands) => command,
            message = received(&mut self.pico) => message,
            up = changed(&mut self.link) => Input::Link(up),
            _ = changed(&mut self.top) => Input::Cameras,
            _ = changed(&mut self.lower) => Input::Cameras,
            Some((shot, seen)) = self.photos.recv() => Input::Photo(shot, seen),
            _ = self.tick.tick() => Input::Tick,
        }
    }
}

enum Job {
    Run { prepared: Prepared, web: bool },
    Read(Reply<Reading>),
    Calibrate(CalibrationStep),
}

/// What is known about how the cube was put in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Loaded {
    Unseen,
    Empty,
    Right,
    Wrong { at: Face, found: Face },
}

/// Steps that the Pico is performing.
pub(crate) struct Motion {
    pub pico_run: u32,
    pub steps: Vec<Step>,
    /// Steps of the same plan that were sent before these.
    pub offset: u32,
    pub accepted: bool,
    pub finished: bool,
    pub started_us: u64,
    /// When each step finished, from the first movement.
    pub done_us: Vec<u64>,
    pub ended_us: u64,
}

type Sending = (ToPico, Option<oneshot::Sender<Result<(), LinkError>>>);

pub(crate) struct Owner {
    inputs: Inputs,
    pub shared: Arc<Shared>,
    pub cameras: Arc<dyn CameraSource>,
    pub planner: Arc<dyn Planner>,
    pub reader: Arc<dyn Reader>,
    pub writer: Writer,
    pub picture_writer: Writer,
    pub clock: Clock,
    link_up: watch::Receiver<bool>,
    camera_up: [watch::Receiver<bool>; 2],
    outbox: mpsc::UnboundedSender<Sending>,
    photo_done: mpsc::UnboundedSender<(u64, Result<Loading, CameraError>)>,
    alive: Arc<Mutex<Instant>>,
    helpers: JoinSet<()>,

    pub settings: Settings,
    pub calibration: CalibrationData,
    pub failures: BTreeMap<CalibrationStep, Problem>,
    pub status: Option<Status>,
    mismatch: bool,
    /// A greeting to the Pico that it hasn't answered yet.
    greeting: bool,
    configured: Option<Config>,
    cameras_were_up: [bool; 2],
    published: Option<(MachineStatus, Instant)>,

    job: Option<Job>,
    pub busy: bool,
    /// Whether an open lid, a lost link and the like end the present job.
    pub watch_stops: bool,
    pub halt: Option<Halt>,
    closed: bool,

    waiting: Option<(Prepared, Instant)>,
    /// A press that is waiting for the Pico to say that it's armed.
    pressed: Option<Prepared>,

    loaded: Loaded,
    photo_shot: u64,
    photo_running: bool,
    next_photo: Instant,
    /// Set while the loop is open, for as long as the lights may stay on.
    loading_until: Option<Instant>,
    lights_until: Option<Instant>,

    pub cube: Option<Cube>,
    pub reading: Option<Reading>,
    /// The reading still shows the cube as it is now.
    pub reading_fresh: bool,
    /// The cube as corrected by the user, to be used once.
    pub corrected: Option<Cube>,
    pub next_reading: i64,
    pub next_run: i64,
    pub next_pico_run: u32,

    pub progress: Option<RunProgress>,
    pub log: Vec<LogLine>,
    pub motion: Option<Motion>,
    not_moving_since: Option<Instant>,
    pub jogged: Option<Face>,

    pub session: Option<CalibrationSession>,
    pub answers: VecDeque<CalibrationInput>,
    /// The voltage fell while the loop was closed, as when the red button is pressed.
    power_fell: bool,
}

impl Machine {
    /// Starts the machine's task. It ends when the last handle is dropped.
    pub fn start(parts: Parts) -> Result<Machine, StoreError> {
        let saved = parts.store.load()?;
        let calibration = saved.calibration.unwrap_or_default();
        let settings = saved.settings.map_or_else(settings::defaults, settings::repair);
        let (commands, command_queue) = mpsc::channel(32);
        let (photo_done, photos) = mpsc::unbounded_channel();
        let (outbox, sending) = mpsc::unbounded_channel();
        let pico = parts.link.events();
        let link_up = parts.link.is_up();
        let camera_up = [CameraId::Top, CameraId::Lower].map(|c| parts.cameras.is_up(c));
        let writer = Writer::start(parts.store.clone());
        let picture_writer = Writer::start(parts.store.clone());
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let blank = MachineStatus {
            link_up: *link_up.borrow(),
            top_camera_up: false,
            lower_camera_up: false,
            inputs: PicoInputs::default(),
            safety: SafetyState::Open,
            ring: Ring::Dark,
            motors_on: false,
            lights_on: false,
            armed_ms_left: 0,
            square_known: false,
            blocked: Some(problem::link_down()),
            stop_test_due: true,
        };
        let shared = Arc::new(Shared::new(Snapshot {
            machine: blank,
            cube: None,
            run: None,
            waiting: None,
            last_run: saved.last_run,
            reading: None,
            settings: settings.clone(),
            calibration: Calibration { steps: calibration.statuses(&BTreeMap::new()), active: None },
        }));
        let alive = Arc::new(Mutex::new(Instant::now()));
        let mut helpers = JoinSet::new();
        helpers.spawn(send_in_order(parts.link.clone(), sending));
        helpers.spawn(beat(parts.link.clone(), alive.clone()));
        let up = *link_up.borrow();
        let cameras_were_up = [*camera_up[0].borrow(), *camera_up[1].borrow()];
        let owner = Owner {
            inputs: Inputs {
                commands: Some(command_queue),
                pico: Some(pico),
                link: Some(link_up.clone()),
                top: Some(camera_up[0].clone()),
                lower: Some(camera_up[1].clone()),
                photos,
                tick,
            },
            shared: shared.clone(),
            cameras: parts.cameras.clone(),
            planner: parts.planner.clone(),
            reader: parts.reader,
            writer: writer.clone(),
            picture_writer: picture_writer.clone(),
            clock: parts.clock.clone(),
            link_up,
            camera_up,
            outbox,
            photo_done,
            alive,
            helpers,
            settings,
            calibration,
            failures: BTreeMap::new(),
            status: None,
            mismatch: false,
            greeting: false,
            configured: None,
            cameras_were_up,
            published: None,
            job: None,
            busy: false,
            watch_stops: false,
            halt: None,
            closed: false,
            waiting: None,
            pressed: None,
            loaded: Loaded::Unseen,
            photo_shot: 0,
            photo_running: false,
            next_photo: Instant::now(),
            loading_until: None,
            lights_until: None,
            cube: None,
            reading: None,
            reading_fresh: false,
            corrected: None,
            next_reading: saved.next_reading.max(1),
            next_run: saved.next_run.max(1),
            next_pico_run: 0,
            progress: None,
            log: Vec::new(),
            motion: None,
            not_moving_since: None,
            jogged: None,
            session: None,
            answers: VecDeque::new(),
            power_fell: false,
        };
        tokio::spawn(owner.work(up));
        Ok(Machine {
            commands,
            shared,
            link: parts.link,
            cameras: parts.cameras,
            planner: parts.planner,
            store: parts.store,
            writer,
            picture_writer,
            clock: parts.clock,
        })
    }
}

async fn send_in_order(link: Arc<dyn MotionLink>, mut queue: mpsc::UnboundedReceiver<Sending>) {
    while let Some((command, reply)) = queue.recv().await {
        let result = link.send(command.clone()).await;
        match (reply, result) {
            (Some(reply), result) => drop(reply.send(result)),
            // Its silence is reported once, and not for everything that couldn't be sent.
            (None, Err(LinkError::Silent)) => tracing::debug!("{command:?} got no answer"),
            (None, Err(e)) => tracing::warn!("{command:?} failed: {e}"),
            (None, Ok(())) => {}
        }
    }
}

/// Tells the Pico that the Pi is alive, for as long as the machine's own task is.
async fn beat(link: Arc<dyn MotionLink>, alive: Arc<Mutex<Instant>>) {
    let mut tick = tokio::time::interval(HEARTBEAT);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let seen = *lock(&alive);
        if seen.elapsed() < LONGEST_SILENCE {
            // A silent Pico shows in `is_up`.
            let _ = link.send(ToPico::Heartbeat).await;
        }
    }
}

impl Owner {
    async fn work(mut self, link_up: bool) {
        self.apply_cameras();
        if link_up {
            self.on_link(true);
        }
        self.publish_machine();
        while !self.closed {
            let input = self.inputs.next().await;
            self.handle(input);
            while let Some(job) = self.job.take() {
                self.perform(job).await;
            }
        }
    }

    async fn perform(&mut self, job: Job) {
        self.busy = true;
        self.halt = None;
        self.publish_machine();
        match job {
            Job::Run { prepared, web } => self.run(prepared, web).await,
            Job::Read(reply) => {
                let result = self.read_only().await;
                let _ = reply.send(result);
            }
            Job::Calibrate(step) => self.guide(step).await,
        }
        self.busy = false;
        self.watch_stops = false;
        self.halt = None;
        self.motion = None;
        self.progress = None;
        self.configure();
        self.set_lights();
        if self.waiting.is_some() {
            self.post(ToPico::Activity(Activity::WaitingForStart));
        }
        self.publish_machine();
    }

    // Waiting without going deaf.

    /// Handles one input, and says if the job must end.
    pub async fn pump(&mut self) -> Result<(), Halt> {
        let input = self.inputs.next().await;
        self.handle(input);
        self.check_halt()
    }

    pub fn check_halt(&mut self) -> Result<(), Halt> {
        self.halt.take().map_or(Ok(()), Err)
    }

    /// Waits for `work`, and gives up as soon as something stops the job.
    pub async fn during<T>(&mut self, work: impl Future<Output = T>) -> Result<T, Halt> {
        let mut work = pin!(work);
        self.check_halt()?;
        loop {
            tokio::select! {
                biased;
                input = self.inputs.next() => {
                    self.handle(input);
                    self.check_halt()?;
                }
                done = &mut work => return Ok(done),
            }
        }
    }

    /// Waits for `work` whatever happens. A stop is noticed at the next chance.
    pub async fn through<T>(&mut self, work: impl Future<Output = T>) -> T {
        let mut work = pin!(work);
        loop {
            tokio::select! {
                biased;
                input = self.inputs.next() => self.handle(input),
                done = &mut work => return done,
            }
        }
    }

    /// Runs slow work on another thread.
    pub async fn think<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Halt> {
        self.during(tokio::task::spawn_blocking(work)).await?.map_err(|e| {
            tracing::error!("a calculation crashed: {e}");
            Halt::Failed(problem::internal())
        })
    }

    // Talking to the Pico.

    /// Sends without waiting for an answer. Everything arrives in the order it was sent.
    pub fn post(&self, command: ToPico) {
        let _ = self.outbox.send((command, None));
    }

    pub async fn send(&mut self, command: ToPico) -> Result<(), Halt> {
        let (reply, answer) = oneshot::channel();
        let _ = self.outbox.send((command, Some(reply)));
        match self.during(answer).await? {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(Halt::Failed(problem::link_error(&e))),
            Err(_) => Err(Halt::Failed(problem::internal())),
        }
    }

    pub fn tuning(&self) -> Tuning {
        Tuning::new(&self.settings, self.calibration.may_run())
    }

    fn greet(&mut self) {
        self.greeting = true;
        self.configured = None;
        self.post(ToPico::Hello { protocol: PROTOCOL_VERSION });
    }

    /// Tells the Pico about the present settings, if it doesn't know them yet.
    pub fn configure(&mut self) {
        let config = self.tuning().pico_config(self.calibration.reversed);
        if self.is_link_up() && !self.mismatch && !self.greeting && self.configured.as_ref() != Some(&config)
        {
            self.post(ToPico::Configure(config.clone()));
            self.configured = Some(config);
        }
    }

    pub fn camera_config(&self) -> CameraConfig {
        let tuning = self.tuning();
        CameraConfig {
            short_us: tuning.short_us,
            long_us: tuning.long_us,
            gain: tuning.gain,
            white_balance: self.calibration.white_balance,
            focus: self.calibration.focus,
        }
    }

    pub fn apply_cameras(&mut self) {
        let (cameras, config) = (self.cameras.clone(), self.camera_config());
        self.helpers.spawn(async move {
            if let Err(e) = cameras.configure(config).await {
                tracing::warn!("setting up the cameras failed: {e}");
            }
        });
    }

    pub fn is_link_up(&self) -> bool {
        *self.link_up.borrow()
    }

    pub fn missing_camera(&self) -> Option<CameraId> {
        [CameraId::Top, CameraId::Lower]
            .into_iter()
            .zip(&self.camera_up)
            .find(|(_, up)| !*up.borrow())
            .map(|(c, _)| c)
    }

    /// Adds a line to the log of the program and of the present run.
    pub fn note(&mut self, level: LogLevel, text: impl Into<String>) {
        let text = text.into();
        let name = match level {
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        };
        match level {
            LogLevel::Debug => tracing::debug!("{text}"),
            LogLevel::Info => tracing::info!("{text}"),
            LogLevel::Warn => tracing::warn!("{text}"),
            LogLevel::Error => tracing::error!("{text}"),
        }
        if self.busy {
            self.log.push(LogLine { at: (self.clock)(), level: name.into(), source: "machine".into(), text });
        }
    }

    // Lights.

    /// Puts the lights back to what the user or the open lid asked for.
    pub fn set_lights(&self) {
        let until = self.lights_until.max(self.loading_until);
        let ms = until.map_or(0, |t| t.saturating_duration_since(Instant::now()).as_millis() as u32);
        self.post(ToPico::Lights { ms });
    }

    pub fn keep_lights(&mut self, time: Duration) {
        self.lights_until = (!time.is_zero()).then(|| Instant::now() + time);
    }

    // Everything that arrives.

    fn handle(&mut self, input: Input) {
        *lock(&self.alive) = Instant::now();
        match input {
            Input::Command(command) => self.on_command(command),
            Input::Pico(message) => self.on_pico(message),
            Input::Missed(n) => tracing::warn!("missed {n} messages from the motor controller"),
            Input::Link(up) => self.on_link(up),
            Input::Cameras => self.on_cameras(),
            Input::Photo(shot, seen) => self.on_photo(shot, seen),
            Input::Tick => self.on_tick(),
            Input::Closed => {
                self.closed = true;
                self.halt = Some(Halt::Stopped(problem::stopped_by_user()));
                self.post(ToPico::Stop);
            }
        }
    }

    /// The first reason to stop is the one the user hears.
    pub fn stop_job(&mut self, halt: Halt) {
        if self.busy && self.halt.is_none() {
            self.halt = Some(halt);
        }
    }

    fn on_command(&mut self, command: Command) {
        match command {
            Command::Act(prepared, reply) => {
                let _ = reply.send(self.on_act(prepared));
            }
            Command::Stop(reply) => {
                self.cancel_waiting("Cancelled.");
                self.pressed = None;
                self.stop_job(Halt::Stopped(problem::stopped_by_user()));
                let _ = reply.send(());
            }
            Command::Read(reply) => {
                let refusal = if self.is_occupied() {
                    Some(self.occupied())
                } else if !self.calibration.can_see() {
                    Some(problem::cannot_see())
                } else if !self.is_link_up() {
                    // Without it there is no light.
                    Some(problem::link_down())
                } else {
                    self.missing_camera().map(problem::camera_missing)
                };
                match refusal {
                    Some(p) => drop(reply.send(Err(p))),
                    None => self.job = Some(Job::Read(reply)),
                }
            }
            Command::Correct(stickers, reply) => {
                let _ = reply.send(self.on_correct(&stickers));
            }
            Command::Lights(time, reply) => {
                let result = if self.is_link_up() {
                    self.keep_lights(time);
                    self.set_lights();
                    Ok(())
                } else {
                    Err(problem::link_down())
                };
                let _ = reply.send(result);
            }
            Command::Settings(new, reply) => {
                match settings::edit(&self.settings, new, self.calibration.may_run()) {
                    Ok(new) if self.busy && self.is_basic_change(&new) => {
                        drop(reply.send(Err(self.occupied())));
                    }
                    Ok(new) => self.use_settings(new, reply),
                    Err(p) => drop(reply.send(Err(p))),
                }
            }
            Command::Restore(backup, reply) => self.on_restore(*backup, reply),
            Command::Backup(reply) => {
                let backup =
                    crate::Backup { settings: self.settings.clone(), calibration: self.calibration.clone() };
                let _ = reply.send(backup);
            }
            Command::Calibrate(step, reply) => {
                let refusal =
                    if self.is_occupied() { Some(self.occupied()) } else { self.step_blocked(step) };
                if refusal.is_none() {
                    self.cancel_waiting("Calibration was started instead.");
                    self.job = Some(Job::Calibrate(step));
                }
                let _ = reply.send(refusal.map_or(Ok(()), Err));
            }
            Command::CalibrationInput(step, input, reply) => {
                let open = self.session.as_ref().is_some_and(|s| s.step == step);
                match input {
                    _ if !open => {}
                    CalibrationInput::Cancel => self.stop_job(Halt::Cancelled),
                    input => self.answers.push_back(input),
                }
                let gone =
                    || problem::problem("no_session", "That step isn't running any more.", "Start it again.");
                let _ = reply.send(if open { Ok(()) } else { Err(gone()) });
            }
        }
    }

    /// Whether this changes something that the present job is based on.
    fn is_basic_change(&self, new: &Settings) -> bool {
        let basic = ["tips", "load_orientation", "motion.microsteps"];
        basic.iter().any(|key| new.values.get(*key) != self.settings.values.get(*key))
    }

    fn is_occupied(&self) -> bool {
        self.busy || self.job.is_some()
    }

    fn occupied(&self) -> Problem {
        if self.session.is_some() { problem::calibrating() } else { problem::busy() }
    }

    fn on_act(&mut self, prepared: Prepared) -> Result<Option<WaitingAction>, Problem> {
        if self.is_occupied() {
            return Err(self.occupied());
        }
        if let Some(p) = self.blocked_for(&prepared) {
            return Err(p);
        }
        if self.is_armed() && self.tuning().arm_minutes > 0 {
            self.cancel_waiting("Another action was chosen.");
            self.job = Some(Job::Run { prepared, web: true });
            return Ok(None);
        }
        let ms_left = WAIT_FOR_START.as_millis() as u32;
        let waiting = WaitingAction { action: prepared.action.clone(), ms_left };
        self.waiting = Some((prepared, Instant::now() + WAIT_FOR_START));
        self.shared.publish(Event::Waiting(Some(waiting.clone())));
        self.post(ToPico::Activity(Activity::WaitingForStart));
        Ok(Some(waiting))
    }

    fn cancel_waiting(&mut self, why: &str) {
        if self.waiting.take().is_some() {
            tracing::info!("An action was waiting for Start. {why}");
            self.shared.publish(Event::Waiting(None));
            self.post(ToPico::Activity(Activity::Idle));
        }
    }

    fn on_correct(&mut self, stickers: &[StickerCorrection]) -> Result<Reading, Problem> {
        if self.is_occupied() {
            return Err(self.occupied());
        }
        let nothing =
            || problem::problem("no_reading", "There is no reading to correct.", "Press Read now first.");
        let mut reading = self.reading.clone().ok_or_else(nothing)?;
        for s in stickers {
            let slot = reading.stickers.get_mut(usize::from(s.index)).ok_or_else(|| {
                problem::problem(
                    "bad_request",
                    format!("There is no sticker {}.", s.index),
                    "Stickers go from 0 to 53.",
                )
            })?;
            slot.color = Some(s.color);
            slot.confidence = 1.0;
            slot.corrected = true;
        }
        let colors: Vec<Face> = reading.stickers.iter().filter_map(|s| s.color).collect();
        reading.cube = None;
        match <[Face; 54]>::try_from(colors) {
            Ok(colors) => match self.planner.check(&Cube(colors)) {
                Ok(()) => {
                    reading.cube = Some(Cube(colors).to_string());
                    reading.problem = None;
                    if self.reading_fresh {
                        self.corrected = Some(Cube(colors));
                        self.set_cube(Some(Cube(colors)));
                    }
                }
                Err(why) => reading.problem = Some(problem::impossible("This cube", why)),
            },
            Err(colors) => {
                let left = 54 - colors.len();
                reading.problem = Some(problem::unreadable(twist_vision::Unreadable::Unsure, left));
            }
        }
        self.reading = Some(reading.clone());
        self.shared.publish(Event::Reading(reading.clone()));
        let saved = reading.clone();
        self.writer.write(move |store| store.update_reading(&saved));
        Ok(reading)
    }

    pub fn use_settings(&mut self, new: Settings, reply: Reply<Settings>) {
        let changed = settings::changed(&self.settings, &new);
        let old = std::mem::replace(&mut self.settings, new.clone());
        if old.values.get("tips") != new.values.get("tips") {
            self.calibration.tips_changed();
            self.save_calibration();
        }
        self.shared.publish(Event::Settings(new.clone()));
        if !self.busy {
            self.configure();
        }
        self.apply_cameras();
        self.publish_machine();
        let at = (self.clock)();
        let answer = new.clone();
        let written = self.writer.write(move |store| store.save_settings(&new, at, &changed));
        self.helpers.spawn(async move {
            let saved = written.await.ok().flatten().is_some();
            let _ = reply.send(if saved { Ok(answer) } else { Err(problem::storage()) });
        });
    }

    fn on_restore(&mut self, backup: crate::Backup, reply: Reply<Settings>) {
        if self.is_occupied() {
            let _ = reply.send(Err(self.occupied()));
            return;
        }
        let settings = Settings { version: self.settings.version, ..settings::repair(backup.settings) };
        // The backup's own calibration says which profiles it may use.
        match settings::edit(&self.settings, settings, true) {
            Ok(new) => {
                self.use_settings(new, reply);
                self.calibration = backup.calibration;
                self.failures.clear();
                self.save_calibration();
                self.configure();
                self.apply_cameras();
                self.publish_machine();
            }
            Err(p) => drop(reply.send(Err(p))),
        }
    }

    // The state of the machine.

    pub fn is_armed(&self) -> bool {
        self.status.is_some_and(|s| s.safety == SafetyState::Armed)
    }

    /// Why nothing can run now, apart from being busy.
    pub fn blocked(&self) -> Option<Problem> {
        let Some(status) = self.status.filter(|_| self.is_link_up()) else {
            return Some(if self.mismatch { problem::firmware_mismatch() } else { problem::link_down() });
        };
        if self.mismatch {
            return Some(problem::firmware_mismatch());
        }
        let power = status.inputs.motor_mv >= POWER_OFF_MV;
        match status.safety {
            SafetyState::SwitchStuck => return Some(problem::switch_stuck()),
            _ if !status.inputs.loop_closed => return Some(problem::lid_open()),
            SafetyState::Open => return Some(problem::lid_open()),
            SafetyState::NoPower => return Some(problem::no_power()),
            SafetyState::Stopped { reason: StopReason::PowerLost, .. } if !power => {
                return Some(problem::no_power());
            }
            SafetyState::Stopped { reason: StopReason::DriverFault, .. } if status.inputs.fault => {
                return Some(problem::driver_fault());
            }
            SafetyState::Stopped { needs_lid: true, .. } => return Some(problem::needs_lid()),
            _ => {}
        }
        if !self.calibration.can_see() {
            return None;
        }
        if let Some(camera) = self.missing_camera() {
            return Some(problem::camera_missing(camera));
        }
        match self.loaded {
            Loaded::Right => None,
            Loaded::Unseen => Some(problem::not_seen()),
            Loaded::Empty => Some(problem::empty()),
            Loaded::Wrong { at, found } => {
                let colors = self.tuning().orientation;
                let name = |f| color_name(colors.color_at(f));
                Some(problem::loaded_wrong(at, name(found), name(at)))
            }
        }
    }

    fn blocked_for(&self, prepared: &Prepared) -> Option<Problem> {
        if let Some(p) = self.blocked() {
            return Some(p);
        }
        if !self.calibration.may_run() && !prepared.is_single_turn() {
            return Some(problem::not_calibrated());
        }
        if !self.calibration.can_see() && !matches!(prepared.aim, Aim::Turns(_)) {
            return Some(problem::cannot_see());
        }
        let tuning = self.tuning();
        let armed = Duration::from_secs(u64::from(tuning.arm_minutes) * 60);
        if matches!(prepared.aim, Aim::Endurance { .. }) && armed <= tuning.rest {
            return Some(problem::problem(
                "arm_too_short",
                "Endurance needs one press of Start to last longer than its rests.",
                "On the Tune page, raise “Time for web starts” or lower “Rest during endurance”.",
            ));
        }
        None
    }

    /// Why this guided step can't be started now.
    fn step_blocked(&self, step: CalibrationStep) -> Option<Problem> {
        if let Some(p) = self.calibration.gate(step) {
            return Some(p);
        }
        if !self.is_link_up() {
            return Some(problem::link_down());
        }
        if self.mismatch {
            return Some(problem::firmware_mismatch());
        }
        let needs_cameras = !matches!(step, CalibrationStep::Cutoffs | CalibrationStep::Directions);
        self.missing_camera().filter(|_| needs_cameras).map(problem::camera_missing)
    }

    pub fn publish_machine(&mut self) {
        let status = self.status.unwrap_or(Status {
            inputs: PicoInputs::default(),
            safety: SafetyState::Open,
            ring: Ring::Dark,
            motors_on: false,
            lights_on: false,
            armed_ms_left: 0,
            square_known: false,
        });
        let new = MachineStatus {
            link_up: self.is_link_up(),
            top_camera_up: *self.camera_up[0].borrow(),
            lower_camera_up: *self.camera_up[1].borrow(),
            inputs: status.inputs,
            safety: status.safety,
            ring: status.ring,
            motors_on: status.motors_on,
            lights_on: status.lights_on,
            armed_ms_left: status.armed_ms_left,
            square_known: status.square_known,
            blocked: if self.busy { Some(self.occupied()) } else { self.blocked() },
            stop_test_due: self.stop_test_due(),
        };
        // The Pico reports 20 times a second. Voltage ripple and a running countdown aren't news.
        let news = self.published.as_ref().is_none_or(|(old, at)| {
            let calm = MachineStatus {
                armed_ms_left: new.armed_ms_left,
                inputs: PicoInputs { motor_mv: new.inputs.motor_mv, ..old.inputs },
                ..old.clone()
            };
            let differs = format!("{calm:?}") != format!("{new:?}")
                || old.inputs.motor_mv.abs_diff(new.inputs.motor_mv) > 250
                || (old.armed_ms_left == 0) != (new.armed_ms_left == 0)
                || old.armed_ms_left < new.armed_ms_left;
            differs || (new.armed_ms_left != old.armed_ms_left && at.elapsed() >= Duration::from_secs(1))
        });
        if news {
            self.shared.publish(Event::Machine(new.clone()));
            self.published = Some((new, Instant::now()));
        }
    }

    pub fn publish_calibration(&self) {
        let steps = self.calibration.statuses(&self.failures);
        self.shared.publish(Event::Calibration(Calibration { steps, active: self.session.clone() }));
    }

    pub fn save_calibration(&self) {
        let (data, at) = (self.calibration.clone(), (self.clock)());
        self.writer.write(move |store| store.save_calibration(&data, at));
        self.publish_calibration();
    }

    fn stop_test_due(&self) -> bool {
        let day = |ms: i64| {
            chrono::DateTime::from_timestamp_millis(ms).map(|t| t.with_timezone(&chrono::Local).date_naive())
        };
        self.calibration.stop_tested_at.is_none_or(|at| day(at) != day((self.clock)()))
    }

    pub fn set_cube(&mut self, cube: Option<Cube>) {
        if self.cube != cube {
            self.cube = cube;
            self.shared.publish(Event::Cube(cube.map(|c| c.to_string())));
        }
    }

    // Messages from the hardware.

    fn on_link(&mut self, up: bool) {
        if up {
            self.greet();
        } else {
            tracing::warn!("The motor controller stopped answering.");
            lock(&self.shared.health).link_errors += 1;
            self.cancel_waiting("The motor controller stopped answering.");
            self.status = None;
            self.pressed = None;
            // Nobody knows if the lid was opened in the meantime.
            self.loaded = Loaded::Unseen;
            self.loading_until = None;
            if self.watch_stops {
                self.stop_job(Halt::Stopped(problem::stopped(StopReason::LinkLost)));
            }
        }
        self.publish_machine();
    }

    fn on_cameras(&mut self) {
        let up = [*self.camera_up[0].borrow(), *self.camera_up[1].borrow()];
        for (was, is) in self.cameras_were_up.iter().zip(up) {
            if *was && !is {
                lock(&self.shared.health).camera_restarts += 1;
            }
        }
        if up != self.cameras_were_up && up == [true, true] {
            self.apply_cameras();
        }
        self.cameras_were_up = up;
        self.publish_machine();
    }

    fn on_pico(&mut self, message: FromPico) {
        match message {
            FromPico::HelloAck { protocol, firmware, .. } => {
                self.mismatch = protocol != PROTOCOL_VERSION;
                let mut health = lock(&self.shared.health);
                health.firmware = Some(firmware.as_str().into());
                health.firmware_matches = !self.mismatch;
                drop(health);
                if std::mem::take(&mut self.greeting) {
                    self.configured = None;
                    self.configure();
                } else {
                    // It restarted, and has forgotten its settings.
                    self.greet();
                }
                self.publish_machine();
            }
            FromPico::Status(status) => self.on_status(status),
            FromPico::StartButton(press) => self.on_press(press),
            FromPico::RunStarted { run, at_us } => {
                if let Some(m) = self.motion.as_mut().filter(|m| m.pico_run == run) {
                    m.started_us = at_us;
                }
            }
            FromPico::StepDone { run, step, at_us } => self.on_step(run, step, at_us),
            FromPico::RunFinished { run, at_us } => {
                if let Some(m) = self.motion.as_mut().filter(|m| m.pico_run == run) {
                    m.ended_us = at_us;
                    m.finished = true;
                }
            }
            FromPico::RunStopped { run, reason, .. } => {
                if self.motion.as_ref().is_some_and(|m| m.pico_run == run) {
                    self.stop_job(Halt::Stopped(problem::stopped(reason)));
                }
            }
            FromPico::JogDone { face } => self.jogged = Some(face),
            FromPico::Log { level, text } => match level {
                LogLevel::Debug => tracing::debug!(target: "pico", "{text}"),
                LogLevel::Info => tracing::info!(target: "pico", "{text}"),
                LogLevel::Warn => tracing::warn!(target: "pico", "{text}"),
                LogLevel::Error => tracing::error!(target: "pico", "{text}"),
            },
            FromPico::Ack { .. } | FromPico::Refused { .. } => {}
        }
    }

    fn on_step(&mut self, run: u32, step: u8, at_us: u64) {
        let Some(m) = self.motion.as_mut().filter(|m| m.pico_run == run) else { return };
        // A message that got lost still means that its step was done.
        while m.done_us.len() <= usize::from(step) {
            let Some(done) = m.steps.get(m.done_us.len()).copied() else { return };
            m.done_us.push(at_us.saturating_sub(m.started_us));
            self.reading_fresh = false;
            if let Some(cube) = &mut self.cube {
                cube.step(done);
            }
            let count = m.offset + m.done_us.len() as u32;
            if let Some(progress) = &mut self.progress {
                progress.steps_done = count;
                let cube = self.cube.map(|c| c.to_string()).unwrap_or_default();
                self.shared.publish(Event::StepDone { run: progress.id, step: count, cube });
            }
        }
    }

    fn on_status(&mut self, new: Status) {
        let old = self.status.replace(new);
        let closed = new.inputs.loop_closed;
        let was_closed = old.is_some_and(|s| s.inputs.loop_closed);
        if !closed && (was_closed || old.is_none()) {
            self.loaded = Loaded::Unseen;
            self.reading_fresh = false;
            self.corrected = None;
            self.photo_shot += 1;
            self.loading_until = Some(Instant::now() + LOADING_LIGHTS);
            self.next_photo = Instant::now();
            self.set_lights();
        } else if closed && !was_closed {
            // A photo that began before this still counts, since the lid was open then.
            self.loading_until = None;
            self.set_lights();
        }

        if closed && was_closed && new.inputs.motor_mv < POWER_OFF_MV {
            self.power_fell |= old.is_some_and(|s| s.inputs.motor_mv >= POWER_OFF_MV);
        } else if !closed {
            self.power_fell = false;
        } else if new.inputs.motor_mv >= POWER_ON_MV && std::mem::take(&mut self.power_fell) {
            tracing::info!("The red button cut the motor power and gave it back.");
            self.calibration.stop_tested_at = Some((self.clock)());
            self.save_calibration();
        }

        if new.safety == SafetyState::Moving {
            self.not_moving_since = None;
        } else if self.not_moving_since.is_none() {
            self.not_moving_since = Some(Instant::now());
        }

        if self.watch_stops {
            let reason = match new.safety {
                SafetyState::Open => Some(StopReason::LoopOpened),
                SafetyState::NoPower => Some(StopReason::PowerLost),
                SafetyState::Stopped { reason, .. } => Some(reason),
                _ => None,
            };
            if new.safety == SafetyState::SwitchStuck {
                self.stop_job(Halt::Failed(problem::switch_stuck()));
            } else if let Some(reason) = reason {
                self.stop_job(Halt::Stopped(problem::stopped(reason)));
            }
        }
        if !self.busy {
            if let Some(p) = self.blocked()
                && self.waiting.is_some()
            {
                self.cancel_waiting(&p.message);
            }
            if let Some(prepared) = self.pressed.take() {
                self.start_pressed(prepared);
            }
        }
        self.publish_machine();
    }

    /// From here on, a Pico that isn't moving has lost the run.
    pub fn started_moving(&mut self) {
        if let Some(m) = &mut self.motion {
            m.accepted = true;
        }
        let moving = self.status.is_some_and(|s| s.safety == SafetyState::Moving);
        self.not_moving_since = (!moving).then(Instant::now);
    }

    fn on_press(&mut self, press: Press) {
        if self.is_occupied() {
            return;
        }
        let action = match press {
            Press::HoldReached => return,
            Press::Stuck => {
                tracing::warn!("Start was held for too long and ignored. The button may be stuck.");
                return;
            }
            Press::Tap => match self.waiting.take() {
                Some((prepared, _)) => {
                    self.shared.publish(Event::Waiting(None));
                    Ok(prepared)
                }
                None => Err(Action::Solve),
            },
            Press::Hold => {
                self.cancel_waiting("Start was held, so the cube is scrambled instead.");
                Err(Action::Scramble { cube: None })
            }
        };
        let prepared = action.or_else(|a| actions::prepare(a, &*self.planner, &self.tuning()));
        match prepared {
            Ok(prepared) => match self.status.map(|s| s.safety) {
                Some(SafetyState::Armed | SafetyState::Ready) => self.start_pressed(prepared),
                // The press may have ended this. The next status says so.
                _ => self.pressed = Some(prepared),
            },
            Err(p) => tracing::error!("{}", p.message),
        }
    }

    fn start_pressed(&mut self, prepared: Prepared) {
        let unarmed = !matches!(self.status.map(|s| s.safety), Some(SafetyState::Armed | SafetyState::Ready));
        if let Some(p) = self.blocked_for(&prepared).or_else(|| unarmed.then(problem::needs_lid)) {
            tracing::warn!("Start was pressed, but: {} {}", p.message, p.fix.unwrap_or_default());
            self.post(ToPico::Activity(Activity::Failed));
            return;
        }
        self.job = Some(Job::Run { prepared, web: false });
    }

    fn on_tick(&mut self) {
        while self.helpers.try_join_next().is_some() {}
        let now = Instant::now();
        if self.waiting.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.cancel_waiting("Nobody pressed it in time.");
        }
        let quiet = self.not_moving_since.is_some_and(|t| now - t >= LOST_AFTER);
        if quiet && self.motion.as_ref().is_some_and(|m| m.accepted && !m.finished) {
            self.stop_job(Halt::Failed(problem::went_quiet()));
        }
        if self.loading_until.is_some_and(|until| now >= until) {
            // The lights are off and the lid is still open, so nobody sees what changes from here on.
            self.loading_until = None;
            self.photo_shot += 1;
            self.loaded = Loaded::Unseen;
        }
        let looking = matches!(self.session.as_ref().map(|s| s.step), Some(CalibrationStep::Cameras));
        if self.loading_until.is_some_and(|until| now < until)
            && now >= self.next_photo
            && !self.photo_running
            && !looking
            && self.calibration.can_see()
            && self.missing_camera().is_none()
        {
            self.take_photo();
        }
        self.publish_machine();
    }

    /// Looks at the side caps, without holding up anything else.
    fn take_photo(&mut self) {
        self.photo_running = true;
        self.next_photo = Instant::now() + LOADING_PHOTOS;
        let (cameras, reader, done, shot) =
            (self.cameras.clone(), self.reader.clone(), self.photo_done.clone(), self.photo_shot);
        let calibration = self.vision();
        self.helpers.spawn(async move {
            let seen = match cameras.read().await {
                Ok(frames) => {
                    // Caps near the lights need the short exposure, and the others the long one.
                    let look = move || match reader.check_loading(
                        &frames.top.long,
                        &frames.lower.long,
                        &calibration,
                    ) {
                        Loading::Unclear => {
                            reader.check_loading(&frames.top.short, &frames.lower.short, &calibration)
                        }
                        seen => seen,
                    };
                    Ok(tokio::task::spawn_blocking(look).await.unwrap_or(Loading::Unclear))
                }
                Err(e) => Err(e),
            };
            let _ = done.send((shot, seen));
        });
    }

    fn on_photo(&mut self, shot: u64, seen: Result<Loading, CameraError>) {
        self.photo_running = false;
        // The lid has moved since.
        if shot != self.photo_shot {
            return;
        }
        match seen {
            Ok(Loading::Right) => self.loaded = Loaded::Right,
            Ok(Loading::Wrong { at, found }) => self.loaded = Loaded::Wrong { at, found },
            Ok(Loading::Empty) => {
                self.loaded = Loaded::Empty;
                self.set_cube(None);
            }
            // A hand or the lever is in the way. The last clear picture still counts.
            Ok(Loading::Unclear) => {}
            Err(e) => tracing::warn!("no loading photo: {e}"),
        }
        self.publish_machine();
    }

    /// Says that the cube in the machine is known to be the right way round.
    pub fn seen_loaded(&mut self) {
        self.loaded = Loaded::Right;
    }

    pub fn vision(&self) -> twist_vision::Calibration {
        let tuning = self.tuning();
        self.calibration
            .vision_for(&tuning.orientation, tuning.long_us as f32 / tuning.short_us.max(1) as f32)
    }
}

impl From<CameraError> for Halt {
    fn from(e: CameraError) -> Self {
        Halt::Failed(problem::camera_error(&e))
    }
}
