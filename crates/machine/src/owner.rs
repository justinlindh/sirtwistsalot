//! The one task that owns the machine.
//!
//! Commands, messages from the Pico and timers all arrive here, one at a time. A run or a guided
//! step is a job done by this same task. While a job waits for something, it keeps handling what
//! arrives, so a stop is noticed at once and two jobs can never overlap.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::Future;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, Interval, MissedTickBehavior};
use twist_api::{
    Action, Calibration, CalibrationInput, CalibrationSession, CalibrationStep, CameraId, Event, LogLine,
    MachineStatus, Problem, Reading, RunProgress, SafetyState, Settings, StickerCorrection,
};
use twist_cube::{Cube, Step};
use twist_protocol::{Config, FromPico, LogLevel, PROTOCOL_VERSION, ResetReason, Status, ToPico};
use twist_solver::Options;
use twist_types::{Activity, Face, Inputs as PicoInputs, Press, Ring, StopReason, Tips};
use twist_vision::{Cables, ReadingFrames, Recognized, Scene};

use crate::actions::{self, Aim, Prepared};
use crate::bench::PhotoSet;
use crate::brains::{Planner, Reader, Seen, Watch};
use crate::cables::Watcher;
use crate::calibration::CalibrationData;
use crate::guide::GO;
use crate::handle::{Clock, Command, Life, Machine, Parts, Reply, Shared, Snapshot, blank_status, lock};
use crate::hardware::{CameraConfig, CameraError, CameraSource, LinkError, MotionLink};
use crate::memory::{Expected, KnownCube, Memory};
use crate::movement::Movement;
use crate::orientation::{Orientation, color_name};
use crate::problem;
use crate::puppet::{Chase, Hand, HandNews};
use crate::run::{Armed, Early, Waiting};
use crate::selftest::{Light, SelfTest};
use crate::settings::{self, Tuning};
use crate::store::{Saved, Store, StoreError};
use crate::tips::{TipsSeen, kinds_at_square, with_tips_of};
use crate::writer::Writer;

/// Motor voltages that count as on and off, as in the Pico's rules S1 and S2.
pub(crate) const POWER_ON_MV: u32 = 22_000;
pub(crate) const POWER_OFF_MV: u32 = 19_500;

const TICK: Duration = Duration::from_millis(50);
const HEARTBEAT: Duration = Duration::from_millis(100);
/// Without a sign of life from this task for this long, the heartbeat stops and the Pico stops the run.
const LONGEST_SILENCE: Duration = Duration::from_millis(300);
/// Renewed while a run goes on, so they go out soon if this program doesn't end it properly.
const LIGHTS_FOR_RUN: Duration = Duration::from_secs(10);
const LOADING_PHOTOS: Duration = Duration::from_millis(400);
/// Nobody can open the lid and the lever, take the cube out and put one back in this time.
const NOBODY_SO_FAST: Duration = Duration::from_millis(1500);
const LIGHTS_FOR_PHOTO: Duration = Duration::from_secs(2);
/// The lights need this long to be steady.
pub(crate) const LIGHT_RISE: Duration = Duration::from_millis(20);
/// A run that the Pico no longer performs, without having said how it ended.
const LOST_AFTER: Duration = Duration::from_secs(1);
/// A run that nobody begins for this long is off. The Pico forgets the request after 15 minutes.
const LONGEST_WAIT: Duration = Duration::from_secs(10 * 60);
/// Longer than a regular status takes to arrive.
const STATUS_LATE: Duration = Duration::from_millis(300);
/// Whoever holds the machine back is done by then, or gone.
const LONGEST_HOLD: Duration = Duration::from_secs(120);

/// Why a job ended early.
#[derive(Clone, Debug)]
pub(crate) enum Halt {
    Stopped(Problem),
    Failed(Problem),
    /// The user left a guided step.
    Cancelled,
    /// The pictures show other tips than the ones in use.
    OtherTips(Tips),
    /// Somebody doesn't want to see the rest.
    Skipped,
}

enum Input {
    Command(Command),
    Pico(FromPico),
    Missed(u64),
    Link(bool),
    Cameras,
    Photo(Photo),
    /// The machine without its lights, and the opening that this belongs to.
    Dark(u64, Option<Scene>),
    /// From the cube that the machine follows. `None` once nothing more can come.
    Hand(Option<HandNews>),
    /// The Pico didn't take the steps from this one on.
    Refused(u16),
    /// The solver's answer to the question with this number.
    Found(u64, Option<Vec<Step>>),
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
    photos: mpsc::UnboundedReceiver<Photo>,
    dark: mpsc::UnboundedReceiver<(u64, Option<Scene>)>,
    hand: Option<mpsc::UnboundedReceiver<HandNews>>,
    refused: mpsc::UnboundedReceiver<u16>,
    found: mpsc::UnboundedReceiver<(u64, Option<Vec<Step>>)>,
    tick: Interval,
}

/// Waits forever without a hand to follow.
async fn heard(hand: &mut Option<mpsc::UnboundedReceiver<HandNews>>) -> Option<HandNews> {
    let news = match hand {
        Some(hand) => hand.recv().await,
        None => std::future::pending().await,
    };
    if news.is_none() {
        *hand = None;
    }
    news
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
            Some(from) = self.refused.recv() => Input::Refused(from),
            news = heard(&mut self.hand) => Input::Hand(news),
            Some((id, way)) = self.found.recv() => Input::Found(id, way),
            up = changed(&mut self.link) => Input::Link(up),
            _ = changed(&mut self.top) => Input::Cameras,
            _ = changed(&mut self.lower) => Input::Cameras,
            Some(photo) = self.photos.recv() => Input::Photo(photo),
            Some((opening, scene)) = self.dark.recv() => Input::Dark(opening, scene),
            _ = self.tick.tick() => Input::Tick,
        }
    }
}

enum Job {
    Run {
        prepared: Prepared,
        ask: bool,
    },
    Read(Reply<Reading>),
    PhotoSet(bool, Reply<PhotoSet>),
    Calibrate(CalibrationStep),
    /// Get everything ready for a run that begins later.
    Arm(Prepared, Reply<Armed>),
    Begin(Box<Waiting>, Instant),
}

/// A cube that lay inside when the machine was opened, and that was known to lie this way.
struct Before {
    seen: Seen,
    opened: Instant,
    /// A photo has shown it in time.
    there: bool,
}

/// A loading photo that has been looked at.
struct Photo {
    /// The opening of the lid that it belongs to.
    opening: u64,
    watch: Box<dyn Watch>,
    seen: Result<Seen, CameraError>,
    light: Option<Light>,
    cables: Cables,
    /// The remembered cube, if that was looked for, and whether this is it.
    compared: Option<(Expected, Option<Recognized>)>,
    /// The cube, if this photo was only taken to remember it.
    read: Option<Cube>,
    kinds: [Option<Tips>; 6],
    scene: Option<Scene>,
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
    /// The same by this computer's clock.
    pub started_at: Option<Instant>,
    /// How much too late that was.
    pub late: Duration,
    /// When each step finished, from the first movement.
    pub done_us: Vec<u64>,
    pub ended_us: u64,
}

impl Motion {
    pub fn new(pico_run: u32, steps: Vec<Step>) -> Self {
        Motion {
            pico_run,
            steps,
            offset: 0,
            accepted: false,
            finished: false,
            started_us: 0,
            started_at: None,
            late: Duration::ZERO,
            done_us: Vec::new(),
            ended_us: 0,
        }
    }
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
    photo_done: mpsc::UnboundedSender<Photo>,
    dark_done: mpsc::UnboundedSender<(u64, Option<Scene>)>,
    refusals: mpsc::UnboundedSender<u16>,
    ways: mpsc::UnboundedSender<(u64, Option<Vec<Step>>)>,
    alive: Arc<Mutex<Instant>>,
    helpers: JoinSet<()>,

    pub settings: Settings,
    pub calibration: CalibrationData,
    pub failures: BTreeMap<CalibrationStep, Problem>,
    pub status: Option<Status>,
    mismatch: bool,
    /// Why nothing may begin now, and until when that counts.
    held: Option<(Problem, Instant)>,
    /// Why the Pico can't be used, if somebody knows more.
    explained: Option<Problem>,
    /// A greeting to the Pico that it hasn't answered yet.
    greeting: bool,
    configured: Option<Config>,
    cameras_were_up: [bool; 2],
    published: Option<MachineStatus>,

    job: Option<Job>,
    pub busy: bool,
    /// The present job needs the cameras for itself.
    cameras_taken: bool,
    /// Whether an open lid, a lost link and the like end the present job.
    pub watch_stops: bool,
    pub halt: Option<Halt>,
    closed: bool,

    /// What was asked for while the machine was still looking at the cube, or before the Pico said that a stop
    /// is over.
    /// Whether the Pico has yet to hear of it comes with it.
    pressed: Option<(Prepared, bool)>,

    /// What the photos of the present loading show.
    pub loaded: Seen,
    pub memory: Memory,
    /// How the cube lay when the machine was opened.
    before: Option<Before>,
    /// Layers between two positions hide how it lies.
    crooked: bool,
    /// Away while a photo is being looked at.
    watch: Option<Box<dyn Watch>>,
    opening: u64,
    photo_running: bool,
    /// A picture in the dark is on its way, so it's too early for the next one.
    pub scene_running: bool,
    /// The lid is closed, and one last photo has been taken.
    pub looked_again: bool,
    /// Which way round the cube is, as last told to everybody.
    shown: Option<Orientation>,
    /// The power came on, and since then the motors could never have moved.
    just_switched_on: bool,
    /// A face jammed, and nobody has looked inside yet.
    pub jammed: bool,
    pub next_photo: Instant,
    pub movement: Movement,
    pub cables: Watcher,
    /// Set while the loop is open, for as long as the lights may stay on.
    pub loading_until: Option<Instant>,
    pub lights_until: Option<Instant>,
    /// The lights stay on for everybody to watch.
    pub lit_for_run: bool,
    /// When the Pico turns the lights off by itself.
    lit_until: Option<Instant>,
    /// Since when the Pico has reported the lights on.
    pub lit_since: Option<Instant>,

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
    /// Somebody wants the machine to follow this cube.
    pub to_follow: Option<Hand>,
    /// While it does.
    pub chase: Option<Chase>,
    /// Steps that the Pico has already, for the run that begins now.
    pub loaded_run: Option<u32>,
    /// When the run that begins now should have begun.
    pub due_since: Option<Instant>,
    /// How the present turning is to be ended.
    pub early: Option<Early>,
    /// It does the rest as fast as it goes already.
    pub hurries: bool,
    /// A run that only waits for the moment to begin. Anything else that happens ends the wait.
    waiting: Option<Box<Waiting>>,
    not_moving_since: Option<Instant>,
    pub jogged: Option<Face>,
    /// Faces that may have stopped anywhere since square was last confirmed. `None` is any of them.
    pub suspects: Option<BTreeSet<Face>>,
    /// What to tell the user while square is being looked for.
    pub finding_square: Option<Problem>,
    /// About the stored data. Shown when there's nothing more pressing.
    stored: Option<Problem>,
    pub self_test: SelfTest,
    pub seen_tips: TipsSeen,
    pub last_frames: Option<Arc<ReadingFrames>>,
    /// How far each motor was moved from the place that the Pico has stored for it, in microsteps and in
    /// `Face::MOTORS` order. `None` once a move was cut short.
    pub moved: Option<[i32; 6]>,

    pub session: Option<CalibrationSession>,
    pub answers: VecDeque<CalibrationInput>,
}

/// What a start of the program finds.
struct Found {
    settings: Settings,
    calibration: CalibrationData,
    cube: Option<KnownCube>,
    next_run: i64,
    next_reading: i64,
    notice: Option<Problem>,
}

impl Found {
    fn in_store(store: &dyn Store) -> Result<(Self, Snapshot, Tuning), StoreError> {
        let saved = store.load()?;
        let named = saved.settings.as_ref().and_then(settings::named_tips);
        let mut settings = saved.settings.map_or_else(settings::defaults, settings::repair);
        let mut calibration = saved.calibration.unwrap_or_default();
        calibration.tips = calibration.tips.or(named);
        let tips = calibration.fitted();
        let calibration = calibration.sort_by_set(tips);
        if calibration.tips.is_some() && !settings::suits_tips(&settings, tips) {
            settings.values = settings::change_tips(&settings, tips, &calibration).values;
        }
        let snapshot = Snapshot {
            machine: blank_status(tips),
            cube: None,
            orientation: None,
            run: None,
            last_run: saved.last_run,
            reading: None,
            settings: settings.clone(),
            calibration: Calibration {
                steps: calibration.statuses(tips, &BTreeMap::new()),
                active: None,
                slack: calibration.slack_for(tips),
            },
            run_ms: None,
            just_ended: false,
        };
        let tuning = Tuning::new(&settings, &calibration);
        let Saved { cube, next_run, next_reading, notice, .. } = saved;
        Ok((Found { settings, calibration, cube, next_run, next_reading, notice }, snapshot, tuning))
    }
}

impl Machine {
    /// Starts the machine's task. It ends when the last handle is dropped.
    pub fn start(parts: Parts) -> Result<Machine, StoreError> {
        let (found, mut snapshot, tuning) = Found::in_store(&*parts.store)?;
        snapshot.machine.link_up = *parts.link.is_up().borrow();
        let machine = Machine {
            life: Arc::default(),
            shared: Arc::new(Shared::new(snapshot, tuning)),
            link: parts.link,
            cameras: parts.cameras,
            planner: parts.planner,
            reader: parts.reader,
            writer: Writer::start(parts.store.clone()),
            picture_writer: Writer::start(parts.store.clone()),
            store: parts.store,
            clock: parts.clock,
        };
        machine.live(found);
        Ok(machine)
    }

    /// Begins again after [`halt`](Self::halt), from what is stored, like a new start of the program. Everybody who
    /// follows the machine hears of it.
    pub async fn begin_anew(&self) -> Result<(), StoreError> {
        self.flush().await;
        let (found, mut snapshot, tuning) = Found::in_store(&*self.store)?;
        snapshot.machine.link_up = *self.link.is_up().borrow();
        self.shared.begin_anew(snapshot, tuning);
        self.live(found);
        Ok(())
    }

    fn live(&self, saved: Found) {
        let (commands, command_queue) = mpsc::channel(32);
        let (photo_done, photos) = mpsc::unbounded_channel();
        let (dark_done, dark) = mpsc::unbounded_channel();
        let (outbox, sending) = mpsc::unbounded_channel();
        let (refusals, refused) = mpsc::unbounded_channel();
        let (ways, found) = mpsc::unbounded_channel();
        let pico = self.link.events();
        let link_up = self.link.is_up();
        let camera_up = [CameraId::Top, CameraId::Lower].map(|c| self.cameras.is_up(c));
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let alive = Arc::new(Mutex::new(Instant::now()));
        let mut helpers = JoinSet::new();
        helpers.spawn(send_in_order(self.link.clone(), sending));
        helpers.spawn(beat(self.link.clone(), alive.clone()));
        let up = *link_up.borrow();
        let cameras_were_up = [*camera_up[0].borrow(), *camera_up[1].borrow()];
        let watch = Some(self.reader.watch());
        let owner = Owner {
            inputs: Inputs {
                commands: Some(command_queue),
                pico: Some(pico),
                link: Some(link_up.clone()),
                top: Some(camera_up[0].clone()),
                lower: Some(camera_up[1].clone()),
                photos,
                dark,
                hand: None,
                refused,
                found,
                tick,
            },
            shared: self.shared.clone(),
            cameras: self.cameras.clone(),
            planner: self.planner.clone(),
            reader: self.reader.clone(),
            writer: self.writer.clone(),
            picture_writer: self.picture_writer.clone(),
            clock: self.clock.clone(),
            link_up,
            camera_up,
            outbox,
            photo_done,
            dark_done,
            refusals,
            ways,
            alive,
            helpers,
            settings: saved.settings,
            calibration: saved.calibration,
            failures: BTreeMap::new(),
            status: None,
            mismatch: false,
            held: None,
            explained: None,
            greeting: false,
            configured: None,
            cameras_were_up,
            published: None,
            job: None,
            busy: false,
            cameras_taken: false,
            watch_stops: false,
            halt: None,
            closed: false,
            pressed: None,
            loaded: Seen::Unclear,
            memory: Memory::new(saved.cube),
            before: None,
            crooked: false,
            watch,
            opening: 0,
            photo_running: false,
            scene_running: false,
            looked_again: false,
            shown: None,
            just_switched_on: false,
            jammed: false,
            next_photo: Instant::now(),
            movement: Movement::default(),
            cables: Watcher::default(),
            loading_until: None,
            lights_until: None,
            lit_for_run: false,
            lit_until: None,
            lit_since: None,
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
            to_follow: None,
            chase: None,
            loaded_run: None,
            due_since: None,
            early: None,
            hurries: false,
            waiting: None,
            not_moving_since: None,
            jogged: None,
            suspects: None,
            finding_square: None,
            stored: saved.notice,
            self_test: SelfTest::new(),
            seen_tips: TipsSeen::default(),
            last_frames: None,
            moved: None,
            session: None,
            answers: VecDeque::new(),
        };
        let task = tokio::spawn(owner.work(up));
        *lock(&self.life) = Some(Life { commands, task });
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
            if self.motors_are_due() {
                self.try_motors().await;
                self.configure();
                self.publish_machine();
            }
            while let Some(job) = self.job.take() {
                self.perform(job).await;
            }
        }
    }

    async fn perform(&mut self, job: Job) {
        self.busy = true;
        self.halt = None;
        (self.early, self.hurries) = (None, false);
        self.disarm();
        self.publish_machine();
        match job {
            Job::Run { prepared, ask } => self.run(prepared, ask).await,
            Job::Read(reply) => {
                let result = self.read_only().await;
                let _ = reply.send(result);
            }
            Job::PhotoSet(dark, reply) => {
                let result = self.photo_set(dark).await;
                let _ = reply.send(result);
            }
            Job::Calibrate(step) => {
                self.self_test.forget_motors();
                self.guide(step).await;
            }
            Job::Arm(prepared, reply) => {
                let result = self.arm(prepared).await;
                let _ = reply.send(result);
            }
            Job::Begin(waiting, since) => self.begin_waiting(*waiting, since).await,
        }
        self.busy = false;
        self.cameras_taken = false;
        self.lit_for_run = false;
        self.watch_stops = false;
        self.halt = None;
        self.motion = None;
        self.to_follow = None;
        self.progress = None;
        self.configure();
        self.set_lights();
        self.publish_machine();
    }

    /// Keeps a run until somebody begins it.
    pub fn wait_to_begin(&mut self, waiting: Waiting, armed: Armed) {
        self.waiting = Some(Box::new(waiting));
        self.shared.armed.send_replace(Some(armed));
    }

    /// Lets go of a run that waits to be begun. Whatever the Pico has of it stays there, and does nothing.
    pub fn disarm(&mut self) {
        self.waiting = None;
        self.shared.armed.send_if_modified(|armed| armed.take().is_some());
    }

    // Waiting without going deaf.

    /// Handles one input, and says if the job must end.
    pub async fn pump(&mut self) -> Result<(), Halt> {
        let input = self.inputs.next().await;
        self.handle(input);
        self.check_halt()
    }

    /// Whose turns come in from now on, if anybody's.
    pub fn listen_to(&mut self, hand: Option<mpsc::UnboundedReceiver<HandNews>>) {
        self.inputs.hand = hand;
    }

    pub fn check_halt(&mut self) -> Result<(), Halt> {
        if self.gave_way() {
            return Err(Halt::Cancelled);
        }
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

    /// Says what an open run does from this step on. If that comes too late, it's heard of again.
    pub fn post_steps(&self, run: u32, from: u16, steps: &[Step]) {
        let (reply, answer) = oneshot::channel();
        let steps = steps.iter().copied().collect();
        let _ = self.outbox.send((ToPico::Steps { run, from, steps }, Some(reply)));
        let refusals = self.refusals.clone();
        tokio::spawn(async move {
            if let Ok(Err(_)) = answer.await {
                let _ = refusals.send(from);
            }
        });
    }

    /// Asks the solver, and hears of its answer later.
    pub fn find_way(&self, id: u64, from: Cube, to: Cube, options: Options) {
        let (planner, ways) = (self.planner.clone(), self.ways.clone());
        tokio::task::spawn_blocking(move || {
            let plan = planner.plan(&from, &to, &options);
            let _ = ways.send((id, plan.ok().map(|p| p.steps)));
        });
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
        Tuning::new(&self.settings, &self.calibration)
    }

    pub fn tips(&self) -> Tips {
        self.calibration.fitted()
    }

    fn greet(&mut self) {
        self.greeting = true;
        self.configured = None;
        self.post(ToPico::Hello { protocol: PROTOCOL_VERSION });
    }

    /// Tells the Pico about the present settings, if it doesn't know them yet.
    pub fn configure(&mut self) {
        let config = self.tuning().pico_config(self.calibration.reversed);
        let hears = self.is_link_up() && !self.mismatch && !self.greeting && !self.self_test.is_trying();
        if hears && self.configured.as_ref() != Some(&config) {
            self.post(ToPico::Configure(config.clone()));
            self.configured = Some(config);
        }
    }

    pub fn camera_config(&self) -> CameraConfig {
        let tuning = self.tuning();
        let time = |us: u32| (us as f32 * self.calibration.exposure) as u32;
        CameraConfig {
            short_us: time(tuning.short_us),
            long_us: time(tuning.long_us),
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

    /// Sets the lights to what a run, an open lid or the user asks for.
    pub fn set_lights(&mut self) {
        let now = Instant::now();
        let run = self.lit_for_run.then(|| now + LIGHTS_FOR_RUN);
        let loading = self.loading_until.filter(|_| !self.self_test.waits_for_dark());
        let until = run.max(self.lights_until).max(loading);
        self.lit_until = until;
        let ms = until.map_or(0, |t| t.saturating_duration_since(now).as_millis() as u32);
        self.post(ToPico::Lights { ms });
    }

    /// Lights for the whole of a run, so that people can watch it.
    pub fn light_run(&mut self, on: bool) {
        self.lit_for_run = on;
        self.set_lights();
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
            Input::Photo(photo) => self.on_photo(photo),
            Input::Dark(opening, scene) => {
                self.scene_running = false;
                let counts = opening == self.opening && self.loading_until.is_none();
                if let Some(scene) = scene.filter(|_| counts) {
                    self.note_scene(scene);
                }
            }
            Input::Hand(news) => self.on_hand(news),
            Input::Refused(from) => self.on_refused(from),
            Input::Found(id, way) => self.on_found(id, way),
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
            Command::Follow(hand, reply) => {
                let result =
                    self.on_act(Prepared { action: Action::Puppet, aim: Aim::Hand, note: None, timed: None });
                if result.is_ok() {
                    self.to_follow = Some(hand);
                }
                let _ = reply.send(result);
            }
            Command::Arm(prepared, reply) => {
                self.somebody_is_there();
                let refusal =
                    if self.is_occupied() { Some(self.occupied()) } else { self.blocked_for(&prepared) };
                match refusal {
                    Some(p) => drop(reply.send(Err(p))),
                    None => self.job = Some(Job::Arm(prepared, reply)),
                }
            }
            Command::Begin(since, reply) => {
                let ready = !self.is_occupied() && self.blocked().is_none();
                let waiting = self.waiting.take_if(|_| ready);
                let _ = reply.send(if waiting.is_some() { Ok(()) } else { Err(problem::nothing_waits()) });
                if let Some(waiting) = waiting {
                    self.job = Some(Job::Begin(waiting, since));
                }
            }
            Command::EndEarly(early) => self.end_early(early),
            Command::Hold(why, reply) => {
                let taken = self.is_wanted() || self.waiting.is_some();
                if !taken {
                    // A self-test of the motors ends with this, as with anything that somebody wants.
                    self.held = Some((why, Instant::now() + LONGEST_HOLD));
                    self.publish_machine();
                }
                let _ = reply.send(if taken { Err(self.occupied()) } else { Ok(()) });
            }
            Command::Release => {
                self.held = None;
                self.publish_machine();
            }
            Command::Explain(why) => {
                self.explained = why;
                self.publish_machine();
            }
            Command::Stop(reply) => {
                self.pressed = None;
                self.disarm();
                self.self_test.cut_off |= self.self_test.is_trying();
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
                } else if let Some(camera) = self.missing_camera() {
                    Some(problem::camera_missing(camera))
                } else {
                    self.unknown_way()
                };
                match refusal {
                    Some(p) => drop(reply.send(Err(p))),
                    None => self.job = Some(Job::Read(reply)),
                }
            }
            Command::PhotoSet(dark, reply) => {
                let missing = self.missing_camera().map(problem::camera_missing);
                let refusal = if self.is_occupied() {
                    Some(self.occupied())
                } else {
                    (!self.is_link_up()).then(problem::link_down).or(missing)
                };
                match refusal {
                    Some(p) => drop(reply.send(Err(p))),
                    None => self.job = Some(Job::PhotoSet(dark, reply)),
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
            Command::Settings(new, reply) => match settings::edit(&self.settings, new, &self.calibration) {
                Ok(new) if self.busy && self.is_basic_change(&new) => {
                    drop(reply.send(Err(self.occupied())));
                }
                Ok(new) => self.use_settings(new, reply),
                Err(p) => drop(reply.send(Err(p))),
            },
            Command::Set(key, value, reply) => {
                let mut new = self.settings.clone();
                new.values.insert(key.into(), value);
                match settings::edit(&self.settings, new, &self.calibration) {
                    _ if self.is_occupied() => drop(reply.send(Err(self.occupied()))),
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

    fn end_early(&mut self, early: Early) {
        // Only a race ends its solve like this.
        if !self.progress.as_ref().is_some_and(|p| matches!(p.action, Action::SolveIn { .. })) {
            return;
        }
        if early == Early::Hurry && self.hurries {
            return;
        }
        match &self.motion {
            Some(m) if m.accepted => {
                self.early = Some(early);
                self.post(ToPico::EndRun { run: m.pico_run });
            }
            Some(_) => self.early = Some(early),
            None if early == Early::Skip => self.stop_job(Halt::Skipped),
            None => self.early = Some(early),
        }
    }

    /// Whether this changes something that the present job is based on.
    fn is_basic_change(&self, new: &Settings) -> bool {
        let basic = ["load_orientation", "motion.microsteps"];
        basic.iter().any(|key| new.values.get(*key) != self.settings.values.get(*key))
    }

    pub fn is_occupied(&self) -> bool {
        self.busy || self.job.is_some()
    }

    /// Somebody wants something, or the machine changes under a test that nobody has asked for.
    pub fn is_wanted(&self) -> bool {
        self.is_occupied() || self.pressed.is_some() || self.closed || self.held.is_some()
    }

    /// The cameras can measure the tips, and nothing else needs them.
    pub fn is_free_to_look(&self) -> bool {
        let settled = self.is_link_up() && !self.mismatch && self.configured.is_some();
        let free = !self.photo_running && !self.jammed;
        settled && free && self.calibration.can_see() && self.missing_camera().is_none()
    }

    fn occupied(&self) -> Problem {
        if self.session.is_some() { problem::calibrating() } else { problem::busy() }
    }

    /// A choice on the touchscreen or the web page.
    fn on_act(&mut self, prepared: Prepared) -> Result<(), Problem> {
        self.somebody_is_there();
        if self.is_occupied() {
            return Err(self.occupied());
        }
        if self.is_looking() {
            // It goes on as soon as that photo is ready.
            self.pressed = Some((prepared, true));
            return Ok(());
        }
        if let Some(p) = self.blocked_for(&prepared) {
            return Err(p);
        }
        self.job = Some(Job::Run { prepared, ask: true });
        Ok(())
    }

    /// Tells the Pico that somebody asked for motion, which counts like a press of Start.
    pub async fn go(&mut self) -> Result<(), Halt> {
        self.watch_stops = false;
        self.send(ToPico::Go).await?;
        // An older status may still tell of the stop that this has ended. If it stays, there was a new one.
        let since = Instant::now();
        while let Some(SafetyState::Stopped { reason, .. }) = self.status.map(|s| s.safety) {
            if since.elapsed() >= STATUS_LATE {
                return Err(Halt::Stopped(problem::stopped(reason)));
            }
            self.pump().await?;
        }
        self.watch_stops = true;
        Ok(())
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
        let way = self.way();
        let colors: Vec<Face> =
            reading.stickers.iter().filter_map(|s| s.color.map(|c| way.side_of(c))).collect();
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

    /// The settings in use took the place of ones that couldn't be read, and nobody has picked others yet.
    pub fn has_lost_settings(&self) -> bool {
        self.stored.as_ref().is_some_and(|p| p.code == problem::SETTINGS_LOST)
    }

    pub fn use_settings(&mut self, new: Settings, reply: Reply<Settings>) {
        // Somebody has picked new ones.
        self.stored.take_if(|p| p.code == problem::SETTINGS_LOST);
        let answer = new.clone();
        let written = self.adopt_settings(new);
        self.helpers.spawn(async move {
            let saved = written.await.ok().flatten().is_some();
            let _ = reply.send(if saved { Ok(answer) } else { Err(problem::storage()) });
        });
    }

    /// Uses these settings from now on, and says when they have been stored.
    pub fn adopt_settings(&mut self, new: Settings) -> oneshot::Receiver<Option<()>> {
        let changed = settings::changed(&self.settings, &new);
        self.settings = new.clone();
        if !self.busy {
            self.disarm();
        }
        if self.loaded == Seen::SameCaps {
            self.show_way(Some(self.tuning().usual_orientation));
        }
        self.share_tuning();
        self.shared.publish(Event::Settings(new.clone()));
        if !self.busy {
            self.configure();
        }
        self.apply_cameras();
        self.publish_machine();
        let at = (self.clock)();
        self.writer.write(move |store| store.save_settings(&new, at, &changed))
    }

    fn on_restore(&mut self, backup: crate::Backup, reply: Reply<Settings>) {
        if self.is_occupied() {
            let _ = reply.send(Err(self.occupied()));
            return;
        }
        let named = settings::named_tips(&backup.settings);
        let mut settings = Settings { version: self.settings.version, ..settings::repair(backup.settings) };
        // The backup's own calibration says which profiles it may use.
        let then = backup.calibration.tips.or(named).unwrap_or_default();
        let mut calibration = backup.calibration.sort_by_set(then);
        // No backup changes what is on the motors, nor what the Pico has stored.
        let now = self.tips();
        if then != now {
            let profile = settings::last_profile(now, &settings.profiles, &calibration).to_string();
            let used = settings.values.insert("motion.profile".into(), profile.into());
            calibration.set_mut(then).profile = used.and_then(|p| p.as_str().map(String::from));
        }
        calibration.tips = Some(now);
        match settings::edit(&self.settings, settings, &calibration) {
            Ok(new) => {
                self.use_settings(new, reply);
                let CalibrationData { stored_at, fresh_tips, .. } = self.calibration;
                self.calibration = CalibrationData { stored_at, fresh_tips, ..calibration };
                self.doubt_tips();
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

    /// Why nothing can run now, apart from being busy.
    pub fn blocked(&self) -> Option<Problem> {
        if let Some((why, _)) = &self.held {
            return Some(why.clone());
        }
        let Some(status) = self.status.filter(|_| self.is_link_up() && !self.mismatch) else {
            return Some(self.without_pico());
        };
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
            SafetyState::Stopped { needs_lid: true, .. } if self.just_switched_on => {
                // Once the cube is recognized, the lever may stay where it is.
                let looking = self.loaded == Seen::Unclear && self.is_looking();
                let known = self.loaded != Seen::Unclear;
                return Some(if looking { problem::looking() } else { problem::off_briefly(known) });
            }
            SafetyState::Stopped { needs_lid: true, .. } => return Some(problem::needs_lid()),
            _ => {}
        }
        if self.jammed {
            return Some(problem::look_inside());
        }
        if let Some(odd) = self.seen_tips.odd {
            return Some(odd.problem());
        }
        if !self.calibration.can_see() {
            return None;
        }
        if let Some(camera) = self.missing_camera() {
            return Some(problem::camera_missing(camera));
        }
        self.unknown_way()
    }

    /// Why the cube in the machine can't be read, if it isn't known how it lies.
    fn unknown_way(&self) -> Option<Problem> {
        match self.loaded {
            Seen::Cube(_) | Seen::SameCaps => None,
            Seen::Empty => Some(problem::empty(self.tips())),
            Seen::Unclear if self.is_looking() => Some(problem::looking()),
            Seen::Unclear if self.crooked => Some(problem::layers_crooked()),
            Seen::Unclear => Some(self.self_test.light().unwrap_or_else(problem::not_seen)),
        }
    }

    /// The lid is closed, but the last photo isn't ready yet.
    fn is_looking(&self) -> bool {
        let closed = self.status.is_some_and(|s| s.inputs.loop_closed);
        let waiting = !self.looked_again && self.memory.may_be_recognized() && self.expected().is_some();
        closed && self.calibration.can_see() && (self.photo_running || waiting)
    }

    fn notice(&self) -> Option<Problem> {
        if self.finding_square.is_some() {
            return self.finding_square.clone();
        }
        if let Some(found) = self.found() {
            return Some(found);
        }
        if self.loaded == Seen::SameCaps {
            let way = self.tuning().usual_orientation;
            let name = |side| color_name(way.color_at(side));
            return Some(problem::same_caps(name(Face::U), name(Face::F)));
        }
        self.stored.clone()
    }

    /// Which way round the cube is, as far as anybody knows.
    pub fn way(&self) -> Orientation {
        match self.loaded {
            Seen::Cube(way) => way,
            Seen::SameCaps => self.tuning().usual_orientation,
            _ => self.shown.unwrap_or_default(),
        }
    }

    /// Tells everybody which way round the cube is. What was known about a cube that lay otherwise
    /// no longer means anything.
    pub fn show_way(&mut self, way: Option<Orientation>) {
        if self.shown != way {
            self.shown = way;
            self.reading = None;
            self.reading_fresh = false;
            self.corrected = None;
            self.shared.publish(Event::Orientation(way.map(Orientation::to_api)));
            self.set_cube(None);
        }
    }

    /// Why the Pico can't be used.
    fn without_pico(&self) -> Problem {
        let usual = if self.mismatch { problem::firmware_mismatch } else { problem::link_down };
        self.explained.clone().unwrap_or_else(usual)
    }

    fn blocked_for(&self, prepared: &Prepared) -> Option<Problem> {
        if let Some(p) = self.blocked() {
            return Some(p);
        }
        if !self.calibration.may_run(self.tips()) {
            return Some(problem::not_calibrated());
        }
        if !self.calibration.can_see() && !matches!(prepared.aim, Aim::Turns(_)) {
            return Some(problem::cannot_see());
        }
        None
    }

    /// Why this guided step can't be started now.
    fn step_blocked(&self, step: CalibrationStep) -> Option<Problem> {
        if let Some((why, _)) = &self.held {
            return Some(why.clone());
        }
        if let Some(p) = self.calibration.gate(step, self.tips()) {
            return Some(p);
        }
        if !self.is_link_up() || self.mismatch {
            return Some(self.without_pico());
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
            square_known: false,
            may_nudge: false,
        });
        // Copied first. Looking again while one of these is still borrowed can wait forever, if a camera's
        // thread wants to report something in between.
        let [top_camera_up, lower_camera_up] = [0, 1].map(|i| *self.camera_up[i].borrow());
        let new = MachineStatus {
            link_up: self.is_link_up(),
            top_camera_up,
            lower_camera_up,
            inputs: status.inputs,
            safety: status.safety,
            ring: status.ring,
            motors_on: status.motors_on,
            lights_on: status.lights_on,
            square_known: status.square_known,
            tips: self.tips(),
            blocked: if self.busy { Some(self.occupied()) } else { self.blocked() },
            notice: self.notice(),
        };
        // The Pico reports 20 times a second. Voltage ripple isn't news.
        let news = self.published.as_ref().is_none_or(|old| {
            let calm = MachineStatus {
                inputs: PicoInputs { motor_mv: new.inputs.motor_mv, ..old.inputs },
                ..old.clone()
            };
            format!("{calm:?}") != format!("{new:?}")
                || old.inputs.motor_mv.abs_diff(new.inputs.motor_mv) > 250
        });
        if news {
            self.shared.publish(Event::Machine(new.clone()));
            self.published = Some(new);
        }
    }

    fn share_tuning(&self) {
        *lock(&self.shared.tuning) = self.tuning();
    }

    pub fn publish_calibration(&self) {
        self.share_tuning();
        let steps = self.calibration.statuses(self.tips(), &self.failures);
        let slack = self.calibration.slack_for(self.tips());
        let active = self.session.clone();
        self.shared.publish(Event::Calibration(Calibration { steps, active, slack }));
    }

    pub fn save_calibration(&self) {
        self.store_calibration();
        self.publish_calibration();
    }

    /// Without telling anybody, for what the page doesn't show.
    pub fn store_calibration(&self) {
        let (data, at) = (self.calibration.clone(), (self.clock)());
        self.writer.write(move |store| store.save_calibration(&data, at));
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
            self.status = None;
            self.self_test.note_start(false);
            self.suspects = None;
            self.pressed = None;
            // Nobody knows if the lid was opened in the meantime. Only a cube that is remembered can still be
            // recognized.
            self.start_watching();
            self.looked_again = self.memory.is_empty();
            self.note_closed();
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
        self.finish_watching();
        self.publish_machine();
    }

    fn on_pico(&mut self, message: FromPico) {
        match message {
            FromPico::HelloAck { protocol, firmware, square_known, reset } => {
                self.just_switched_on = reset == ResetReason::PowerUp;
                self.self_test.note_greeting();
                // A new program doesn't know what the one before was doing, but the Pico does.
                if square_known && self.suspects.is_none() {
                    self.suspects = Some(BTreeSet::new());
                }
                self.moved = square_known.then_some([0; 6]);
                self.mismatch = protocol != PROTOCOL_VERSION;
                let mut health = lock(&self.shared.health);
                health.firmware = Some(firmware.as_str().into());
                health.firmware_matches = !self.mismatch;
                health.greetings += 1;
                drop(health);
                if std::mem::take(&mut self.greeting) {
                    self.configured = None;
                    self.configure();
                } else {
                    // It restarted, and has forgotten its settings.
                    self.disarm();
                    self.self_test.begin_again();
                    self.greet();
                }
                self.publish_machine();
            }
            FromPico::Status(status) => self.on_status(status),
            FromPico::StartButton(press) => self.on_press(press),
            FromPico::RunStarted { run, at_us } => {
                if let Some(m) = self.motion.as_mut().filter(|m| m.pico_run == run) {
                    (m.started_us, m.started_at) = (at_us, Some(Instant::now()));
                }
            }
            FromPico::StepBegun { run, step, what, .. } => self.on_begun(run, step, what),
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
            FromPico::Nudged { face } => self.self_test.nudged = Some(face),
            FromPico::Log { level, text } => match level {
                LogLevel::Debug => tracing::debug!(target: "pico", "{text}"),
                LogLevel::Info => tracing::info!(target: "pico", "{text}"),
                LogLevel::Warn => tracing::warn!(target: "pico", "{text}"),
                LogLevel::Error => tracing::error!(target: "pico", "{text}"),
            },
            FromPico::Ack { .. } | FromPico::Refused { .. } => {}
        }
    }

    fn on_step(&mut self, run: u32, step: u16, at_us: u64) {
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
        self.show_puppet();
    }

    fn on_status(&mut self, new: Status) {
        let old = self.status.replace(new);
        let closed = new.inputs.loop_closed;
        let was_closed = old.is_some_and(|s| s.inputs.loop_closed);
        self.just_switched_on &= matches!(new.safety, SafetyState::Open | SafetyState::NoPower)
            || new.safety == (SafetyState::Stopped { reason: StopReason::PowerLost, needs_lid: true });
        self.self_test.note_start(new.inputs.start_pressed);
        if new.inputs.start_pressed && !old.is_some_and(|s| s.inputs.start_pressed) {
            self.somebody_is_there();
        }
        if !closed && (was_closed || old.is_none()) {
            let known = matches!(self.loaded, Seen::Cube(_) | Seen::SameCaps) && !self.jammed;
            let before = Before { seen: self.loaded, opened: Instant::now(), there: false };
            self.start_watching();
            self.before = known.then_some(before);
            self.jammed = false;
            self.self_test.forget_motors();
            self.forget_soon();
            self.reading_fresh = false;
            self.corrected = None;
            self.note_opened();
        } else if closed && !was_closed {
            self.erase_if_due(true);
            self.note_closed();
            self.set_lights();
            self.finish_watching();
        }
        if !new.lights_on {
            self.lit_since = None;
        } else if self.lit_since.is_none() {
            self.lit_since = Some(Instant::now());
        }

        if self.waiting.is_some() && !self.busy && self.blocked().is_some() {
            self.disarm();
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
        if !self.busy
            && let Some((prepared, ask)) = self.pressed.take()
        {
            self.start_asked(prepared, ask);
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
            let asks = self.session.as_ref().is_some_and(|s| s.choices.iter().any(|c| c.value == GO));
            if asks && matches!(press, Press::Tap | Press::Hold) {
                self.answers.push_back(CalibrationInput::Choose { value: GO.into() });
            }
            return;
        }
        let action = match press {
            Press::HoldReached => return,
            Press::Stuck => {
                tracing::warn!("Start was held for too long and ignored. The button may be stuck.");
                return;
            }
            Press::Tap => Action::Solve,
            Press::Hold => Action::Scramble { cube: None },
        };
        match actions::prepare(action, &*self.planner, &self.way()) {
            Ok(prepared) => match self.status.map(|s| s.safety) {
                Some(SafetyState::Ready) => self.start_asked(prepared, false),
                // The press may have ended this. The next status says so.
                _ => self.pressed = Some((prepared, false)),
            },
            Err(p) => tracing::error!("{}", p.message),
        }
    }

    fn start_asked(&mut self, prepared: Prepared, ask: bool) {
        if self.is_looking() {
            self.pressed = Some((prepared, ask));
            return;
        }
        let stopped = !ask && self.status.is_none_or(|s| s.safety != SafetyState::Ready);
        if let Some(p) = self.blocked_for(&prepared).or_else(|| stopped.then(problem::needs_lid)) {
            tracing::warn!("A run was asked for, but: {} {}", p.message, p.fix.unwrap_or_default());
            self.post(ToPico::Activity(Activity::Failed));
            return;
        }
        self.job = Some(Job::Run { prepared, ask });
    }

    fn on_tick(&mut self) {
        while self.helpers.try_join_next().is_some() {}
        let now = Instant::now();
        self.held.take_if(|(_, until)| now >= *until);
        let quiet = self.not_moving_since.is_some_and(|t| now - t >= LOST_AFTER);
        if quiet && self.motion.as_ref().is_some_and(|m| m.accepted && !m.finished) {
            self.stop_job(Halt::Failed(problem::went_quiet()));
        }
        let left = self.lit_until.map(|t| t.saturating_duration_since(now));
        if self.lit_for_run && left.is_some_and(|left| left < LIGHTS_FOR_RUN / 2) {
            self.set_lights();
        }
        if self.waiting.as_ref().is_some_and(|w| now >= w.since + LONGEST_WAIT) {
            self.disarm();
        }
        self.erase_if_due(false);
        if self.self_test.dark_is_late() {
            self.set_lights();
        }
        if self.loading_until.is_some_and(|until| now >= until) {
            self.end_loading_lights();
        }
        self.look_in_the_dark();
        if self.loading_until.is_some() && now >= self.next_photo {
            self.take_photo();
        }
        self.publish_machine();
    }

    /// Forgets how the cube lay, and gets ready to watch the next one go in.
    pub fn start_watching(&mut self) {
        self.disarm();
        self.doubt_tips();
        self.loaded = Seen::Unclear;
        (self.before, self.crooked) = (None, false);
        self.opening += 1;
        self.watch = Some(self.reader.watch());
        self.photo_running = false;
        self.looked_again = false;
    }

    /// Takes one more photo after the lid was closed. Only then all six tips are in view, and the ones before may
    /// have left a doubt about the cube.
    fn finish_watching(&mut self) {
        let closed = self.status.is_some_and(|s| s.inputs.loop_closed);
        if !closed || self.photo_running {
            return;
        }
        if self.loaded == Seen::Unclear && !self.looked_again {
            // Without a camera there is another chance when it answers.
            self.looked_again = self.take_photo();
        } else if self.is_unread() {
            self.memory.read_once = self.take_photo();
        }
    }

    /// Looks at the side caps, without holding up anything else. False if that isn't possible now.
    pub fn take_photo(&mut self) -> bool {
        // The user is dragging corners, or a job needs the cameras for itself.
        let dragging = self.session.as_ref().is_some_and(|s| s.step == CalibrationStep::Cameras);
        let free = !self.photo_running && !dragging && !self.cameras_taken && !self.self_test.is_trying();
        if !free || !self.calibration.can_see() || self.missing_camera().is_some() {
            return false;
        }
        let Some(mut watch) = self.watch.take() else { return false };
        self.photo_running = true;
        let now = Instant::now();
        self.next_photo = now + LOADING_PHOTOS;
        let left = self.lit_until.map_or(Duration::ZERO, |t| t.saturating_duration_since(now));
        let ms = left.max(LIGHTS_FOR_PHOTO).as_millis() as u32;
        let steady = self.lit_since.is_some_and(|t| t.elapsed() >= LIGHT_RISE);
        // The first one is compared with a picture without the lights.
        let compare = self.self_test.waits_for_dark() && self.lit_since.is_none();
        let outbox = self.outbox.clone();

        let (cameras, reader, done) = (self.cameras.clone(), self.reader.clone(), self.photo_done.clone());
        let (calibration, opening) = (self.vision(), self.opening);
        let closed = self.status.is_some_and(|s| s.inputs.loop_closed);
        let check_cables = !self.cables.is_settled();
        // How it lies is known already, so this can't change that.
        let known = (closed && self.loaded != Seen::Unclear).then(|| (self.loaded, self.way()));
        let (expected, confidence) = (self.expected().filter(|_| closed), self.tuning().min_confidence);
        self.helpers.spawn(async move {
            let dark = match compare {
                true => cameras.read().await.ok().map(|frames| (reader.glow(&frames), Instant::now())),
                false => None,
            };
            let (reply, lit) = oneshot::channel();
            let _ = outbox.send((ToPico::Lights { ms }, Some(reply)));
            let _ = lit.await;
            if !steady {
                tokio::time::sleep(LIGHT_RISE).await;
            }
            let photo = match cameras.read().await {
                Ok(frames) => {
                    let reader = reader.clone();
                    let look = move || {
                        // What the rest of the picture means depends on the tips.
                        let kinds = kinds_at_square(&*reader, &frames, &calibration);
                        let calibration = with_tips_of(calibration, &kinds);
                        let cables = match check_cables {
                            true => reader.cables(&kinds, &frames, &calibration, !closed),
                            false => Cables::Unknown,
                        };
                        if known.is_none() {
                            watch.add(&frames, &calibration);
                        }
                        let read = known.and_then(|(_, way)| {
                            reader.read(&frames, &calibration, &way, confidence).cube.ok()
                        });
                        let light = Some(Light { dark, lit: reader.glow(&frames) });
                        let compared = expected.map(|e| {
                            let found = reader.recognize(&frames, &calibration, &e.way, &e.cubes, confidence);
                            (e, found)
                        });
                        let seen = Ok(known.map_or_else(|| watch.result(), |(seen, _)| seen));
                        let scene = Some(Scene::of(&frames));
                        Photo { opening, watch, seen, kinds, light, cables, compared, read, scene }
                    };
                    tokio::task::spawn_blocking(look).await.ok()
                }
                Err(e) => {
                    let kinds = [None; 6];
                    Some(Photo {
                        opening,
                        watch,
                        seen: Err(e),
                        kinds,
                        light: None,
                        cables: Cables::Unknown,
                        compared: None,
                        read: None,
                        scene: None,
                    })
                }
            };
            // A crash while looking says nothing about the cube.
            let nothing = || Photo {
                opening,
                watch: reader.watch(),
                seen: Ok(Seen::Unclear),
                kinds: [None; 6],
                light: None,
                cables: Cables::Unknown,
                compared: None,
                read: None,
                scene: None,
            };
            let _ = done.send(photo.unwrap_or_else(nothing));
        });
        true
    }

    /// Goes by how the cube lay before the machine was opened, if the photos don't show that by themselves but do
    /// show that it stayed where it was. Its layers may stand anywhere.
    fn or_as_before(&mut self, seen: Seen, stayed: bool) -> Seen {
        let Some(before) = &mut self.before else { return seen };
        if !before.there {
            before.there = stayed && before.opened.elapsed() <= NOBODY_SO_FAST;
            if !before.there && before.opened.elapsed() > NOBODY_SO_FAST {
                self.before = None;
                return seen;
            }
        }
        if seen == Seen::Unclear && before.there && stayed { before.seen } else { seen }
    }

    /// Takes a picture as it is, only to see if something moves.
    pub fn take_scene(&mut self) {
        let (cameras, done, opening) = (self.cameras.clone(), self.dark_done.clone(), self.opening);
        self.scene_running = true;
        self.helpers.spawn(async move {
            let _ = done.send((opening, cameras.read().await.ok().map(|frames| Scene::of(&frames))));
        });
    }

    fn on_photo(&mut self, photo: Photo) {
        let compared = self.self_test.waits_for_dark();
        if let Some(light) = &photo.light
            && let Some(p) = self.self_test.judge_light(light, self.lit_since)
        {
            tracing::warn!("Self-test: {}", p.message);
        }
        if compared {
            if photo.light.is_some_and(|l| l.dark.is_some()) && self.self_test.light().is_none() {
                tracing::info!("Self-test: the lights and both cameras work.");
            }
            // The lights have waited for this.
            self.set_lights();
        }
        // The lid has been opened again since.
        if photo.opening != self.opening {
            return;
        }
        self.photo_running = false;
        if self.note_cables(photo.cables) {
            self.finish_watching();
            return self.publish_machine();
        }
        let stayed = photo.watch.stayed();
        self.crooked = photo.watch.is_crooked();
        self.watch = Some(photo.watch);
        if let Some(scene) = photo.scene {
            self.note_scene(scene);
        }
        if !self.busy {
            self.note_kinds(&photo.kinds);
        }
        match photo.seen {
            Ok(seen) => {
                let seen = self.or_as_before(seen, stayed);
                self.loaded = seen;
                match seen {
                    Seen::Empty => self.show_way(None),
                    Seen::Cube(_) | Seen::SameCaps => self.show_way(Some(self.way())),
                    Seen::Unclear => {
                        if let Some((expected, same)) = photo.compared {
                            self.looked_again = !self.compared(&expected, same);
                        }
                    }
                }
            }
            Err(e) => tracing::warn!("no loading photo: {e}"),
        }
        if let Some(cube) = photo.read {
            self.remember(cube);
        }
        self.finish_watching();
        if self.status.is_some_and(|s| s.inputs.loop_closed) && !self.photo_running {
            self.set_lights();
        }
        if !self.busy
            && let Some((prepared, ask)) = self.pressed.take()
        {
            self.start_asked(prepared, ask);
        }
        self.publish_machine();
    }

    /// Waits for a loading photo in progress, and takes no more until the job is over.
    pub async fn take_cameras(&mut self) -> Result<(), Halt> {
        self.cameras_taken = true;
        while self.photo_running {
            self.pump().await?;
        }
        Ok(())
    }

    /// Notes that the cube in the machine is known to lie this way.
    pub fn seen_loaded(&mut self, way: Orientation) {
        self.loaded = Seen::Cube(way);
        self.show_way(Some(way));
    }

    pub fn vision(&self) -> twist_vision::Calibration {
        let tuning = self.tuning();
        twist_vision::Calibration {
            exposure_ratio: tuning.long_us as f32 / tuning.short_us.max(1) as f32,
            tips: tuning.tips,
            ..self.calibration.vision.clone()
        }
    }
}

impl From<CameraError> for Halt {
    fn from(e: CameraError) -> Self {
        Halt::Failed(problem::camera_error(&e))
    }
}
