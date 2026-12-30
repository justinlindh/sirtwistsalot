//! What the rest of the program sees of the machine: a handle that sends commands to the one
//! task that owns it, and a picture of its state that is always complete.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use twist_api::{
    Action, Calibration, CalibrationInput, CalibrationStep, CameraId, Event, MachineStatus, Outcome, Pattern,
    Plan, Problem, Reading, RunProgress, RunSummary, SafetyState, SettingDef, Settings, StickerCorrection,
};
use twist_protocol::ToPico;
use twist_types::{Inputs, Ring, Tips};
use twist_vision::ReadingFrames;

use crate::actions;
use crate::bench::PhotoSet;
use crate::brains::{Planner, Reader};
use crate::calibration::CalibrationData;
use crate::hardware::{CameraSource, MotionLink, Shutters};
use crate::orientation::Orientation;
use crate::problem;
use crate::puppet::Hand;
use crate::run::{Armed, Early};
use crate::settings::{self, Tuning};
use crate::store::Store;
use crate::writer::Writer;

/// Everything the machine is made of.
pub struct Parts {
    pub link: Arc<dyn MotionLink>,
    pub cameras: Arc<dyn CameraSource>,
    pub planner: Arc<dyn Planner>,
    pub reader: Arc<dyn Reader>,
    pub store: Arc<dyn Store>,
    /// The time of day, in Unix milliseconds.
    pub clock: Clock,
}

pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// The clock of this computer.
pub fn wall_clock() -> Clock {
    Arc::new(|| chrono::Utc::now().timestamp_millis())
}

/// The state of the machine at one moment.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub machine: MachineStatus,
    pub cube: Option<String>,
    pub orientation: Option<twist_api::Orientation>,
    pub run: Option<RunProgress>,
    pub last_run: Option<RunSummary>,
    pub reading: Option<Reading>,
    pub settings: Settings,
    pub calibration: Calibration,
    /// How long the present run has been going on.
    pub run_ms: Option<u32>,
    /// The last run ended since the lid was closed, so its result is what is in the machine.
    pub just_ended: bool,
}

/// Numbers for the System page.
#[derive(Clone, Debug, Default)]
pub struct Health {
    pub firmware: Option<String>,
    pub firmware_matches: bool,
    /// How often the Pico has said which program it runs.
    pub greetings: u32,
    pub link_errors: u32,
    pub camera_restarts: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Backup {
    pub settings: Settings,
    pub calibration: CalibrationData,
}

pub(crate) enum Command {
    Act(actions::Prepared, Reply<()>),
    /// Get everything ready for this, and wait.
    Arm(actions::Prepared, Reply<Armed>),
    /// Begin what was made ready, as if since that moment.
    Begin(Instant, Reply<()>),
    EndEarly(Early),
    Follow(Hand, Reply<()>),
    Stop(oneshot::Sender<()>),
    Read(Reply<Reading>),
    /// Pictures for people, also without the lights.
    PhotoSet(bool, Reply<PhotoSet>),
    Correct(Vec<StickerCorrection>, Reply<Reading>),
    Lights(Duration, Reply<()>),
    Settings(Settings, Reply<Settings>),
    /// One setting, only while nothing is going on.
    Set(&'static str, Value, Reply<Settings>),
    Restore(Box<Backup>, Reply<Settings>),
    Backup(oneshot::Sender<Backup>),
    Calibrate(CalibrationStep, Reply<()>),
    CalibrationInput(CalibrationStep, CalibrationInput, Reply<()>),
    /// Begin nothing any more, for this reason.
    Hold(Problem, Reply<()>),
    Release,
    /// What is known about a Pico that can't be used.
    Explain(Option<Problem>),
}

pub(crate) type Reply<T> = oneshot::Sender<Result<T, Problem>>;

pub(crate) struct Shared {
    inner: Mutex<Inner>,
    pub health: Mutex<Health>,
    /// The pictures of the last reading.
    pub frames: Mutex<Option<Arc<ReadingFrames>>>,
    /// The settings in use, together with what was calibrated.
    pub tuning: Mutex<Tuning>,
    /// What waits to be begun.
    pub armed: watch::Sender<Option<Armed>>,
    /// Why the machine's part of the program isn't running.
    halted: Mutex<Option<Problem>>,
    /// How often it began anew.
    restarts: AtomicU32,
}

/// The machine's own task, while it runs.
pub(crate) struct Life {
    pub commands: mpsc::Sender<Command>,
    pub task: JoinHandle<()>,
}

struct Inner {
    snapshot: Snapshot,
    /// When the run with this number was first heard of.
    run_began: Option<(i64, Instant)>,
    events: broadcast::Sender<Event>,
}

/// A panic elsewhere doesn't make plain data unusable.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn new(snapshot: Snapshot, tuning: Tuning) -> Self {
        let (events, _) = broadcast::channel(1024);
        Shared {
            inner: Mutex::new(Inner { snapshot, run_began: None, events }),
            health: Mutex::default(),
            frames: Mutex::default(),
            tuning: Mutex::new(tuning),
            armed: watch::Sender::new(None),
            halted: Mutex::default(),
            restarts: AtomicU32::new(0),
        }
    }

    /// Nothing is known any more, and nothing goes on.
    fn go_blank(&self, why: Problem, now: i64) {
        *lock(&self.halted) = Some(why.clone());
        let Snapshot { machine, run, run_ms, .. } = self.snapshot();
        self.armed.send_if_modified(|armed| armed.take().is_some());
        *lock(&self.frames) = None;
        if let Some(run) = run {
            self.publish(Event::RunEnded(RunSummary {
                id: run.id,
                started_at: now - i64::from(run_ms.unwrap_or(0)),
                action: run.action,
                outcome: Outcome::Failed,
                turns: 0,
                times: run.times,
                profile: String::new(),
                problem: Some(problem::interrupted()),
                part_of: None,
            }));
        }
        self.publish(Event::Orientation(None));
        self.publish(Event::Cube(None));
        self.publish(Event::Machine(MachineStatus { blocked: Some(why), ..blank_status(machine.tips) }));
    }

    /// Everything as it is after a start.
    pub fn begin_anew(&self, new: Snapshot, tuning: Tuning) {
        *lock(&self.halted) = None;
        self.restarts.fetch_add(1, Ordering::Relaxed);
        *lock(&self.health) = Health::default();
        *lock(&self.tuning) = tuning;
        lock(&self.inner).snapshot.last_run = new.last_run;
        self.publish(Event::Settings(new.settings));
        self.publish(Event::Calibration(new.calibration));
        self.publish(Event::Machine(new.machine));
    }

    /// Updates the snapshot and tells everybody, as one step. Whoever subscribes sees each
    /// change exactly once, in the snapshot or as an event.
    pub fn publish(&self, event: Event) {
        let inner = &mut *lock(&self.inner);
        let snapshot = &mut inner.snapshot;
        match event.clone() {
            Event::Machine(m) => {
                snapshot.just_ended &= m.inputs.loop_closed;
                snapshot.machine = m;
            }
            Event::Run(run) => {
                if inner.run_began.is_none_or(|(id, _)| id != run.id) {
                    inner.run_began = Some((run.id, Instant::now()));
                }
                snapshot.just_ended = false;
                snapshot.run = Some(run);
            }
            Event::StepDone { step, cube, .. } => {
                snapshot.cube = (!cube.is_empty()).then_some(cube);
                if let Some(run) = &mut snapshot.run {
                    run.steps_done = step;
                }
            }
            Event::RunEnded(summary) => {
                snapshot.run = None;
                snapshot.just_ended = snapshot.machine.inputs.loop_closed;
                snapshot.last_run = Some(summary);
            }
            Event::Cube(cube) => snapshot.cube = cube,
            Event::Orientation(orientation) => {
                snapshot.orientation = orientation;
                snapshot.reading = None;
            }
            Event::Reading(reading) => snapshot.reading = Some(reading),
            Event::Settings(settings) => snapshot.settings = settings,
            Event::Calibration(calibration) => snapshot.calibration = calibration,
            // Not from the machine.
            Event::State(_)
            | Event::Mats(_)
            | Event::SmartCubes(_)
            | Event::SmartClocks(_)
            | Event::Duel(_)
            | Event::SmartTurn { .. }
            | Event::SmartHeld { .. }
            | Event::Mock(_)
            | Event::Log(_)
            | Event::TimesChanged
            | Event::FamousChanged
            | Event::Race(_)
            | Event::PracticeChanged => {}
        }
        // Nobody listening is fine.
        let _ = inner.events.send(event);
    }

    pub fn snapshot(&self) -> Snapshot {
        lock(&self.inner).snapshot()
    }
}

impl Inner {
    fn snapshot(&self) -> Snapshot {
        let mut s = self.snapshot.clone();
        let began = self.run_began.filter(|(id, _)| s.run.as_ref().is_some_and(|r| r.id == *id));
        s.run_ms = began.map(|(_, at)| at.elapsed().as_millis() as u32);
        s
    }
}

/// Before the Pico has said anything.
pub(crate) fn blank_status(tips: Tips) -> MachineStatus {
    MachineStatus {
        link_up: false,
        top_camera_up: false,
        lower_camera_up: false,
        inputs: Inputs::default(),
        safety: SafetyState::Open,
        ring: Ring::Dark,
        motors_on: false,
        lights_on: false,
        square_known: false,
        tips,
        blocked: Some(problem::starting()),
        notice: None,
    }
}

#[derive(Clone)]
pub struct Machine {
    /// `None` while its part of the program doesn't run.
    pub(crate) life: Arc<Mutex<Option<Life>>>,
    pub(crate) shared: Arc<Shared>,
    pub(crate) link: Arc<dyn MotionLink>,
    pub(crate) cameras: Arc<dyn CameraSource>,
    pub(crate) planner: Arc<dyn Planner>,
    pub(crate) reader: Arc<dyn Reader>,
    pub(crate) store: Arc<dyn Store>,
    pub(crate) writer: Writer,
    pub(crate) picture_writer: Writer,
    pub(crate) clock: Clock,
}

impl Machine {
    pub fn snapshot(&self) -> Snapshot {
        self.shared.snapshot()
    }

    /// The state now, and every change from now on.
    pub fn subscribe(&self) -> (Snapshot, broadcast::Receiver<Event>) {
        let inner = lock(&self.shared.inner);
        (inner.snapshot(), inner.events.subscribe())
    }

    /// How often the machine began anew. What somebody remembers of it from before means nothing any more.
    pub fn restarts(&self) -> u32 {
        self.shared.restarts.load(Ordering::Relaxed)
    }

    pub fn health(&self) -> Health {
        lock(&self.shared.health).clone()
    }

    /// Hands a command to the machine's own task.
    async fn tell(&self, command: Command) -> Result<(), Problem> {
        let commands = lock(&self.life).as_ref().map(|life| life.commands.clone());
        let sent = match commands {
            Some(commands) => commands.send(command).await.is_ok(),
            None => false,
        };
        if sent { Ok(()) } else { Err(self.gone()) }
    }

    /// Why nobody answers.
    fn gone(&self) -> Problem {
        lock(&self.shared.halted).clone().unwrap_or_else(problem::internal)
    }

    async fn ask<T>(&self, command: impl FnOnce(Reply<T>) -> Command) -> Result<T, Problem> {
        let (reply, answer) = oneshot::channel();
        self.tell(command(reply)).await?;
        answer.await.map_err(|_| self.gone())?
    }

    /// Ends the machine's part of the program here and now, as when the power goes: nothing that it was doing is
    /// finished, tidied up or stored. The handle stays good, and until [`begin_anew`](Self::begin_anew) it answers
    /// everything with `why`.
    pub async fn halt(&self, why: Problem) {
        let life = lock(&self.life).take();
        if let Some(life) = life {
            life.task.abort();
            // Not before the last of it is gone, or it might still say something.
            let _ = life.task.await;
        }
        self.shared.go_blank(why, self.now());
    }

    /// Keeps everything from beginning, and tells everybody why. Refused while something goes on or waits.
    ///
    /// It ends with [`release`](Self::release), or by itself after two minutes.
    pub async fn hold(&self, why: Problem) -> Result<(), Problem> {
        self.ask(|reply| Command::Hold(why, reply)).await
    }

    pub async fn release(&self) {
        let _ = self.tell(Command::Release).await;
    }

    /// Says why the Pico can't be used, better than "it doesn't answer". Counts only as long as it can't.
    pub async fn explain_pico(&self, why: Option<Problem>) {
        let _ = self.tell(Command::Explain(why)).await;
    }

    /// Which way round the cube is, or the usual way while that's unknown.
    fn way(&self) -> Orientation {
        self.shared.snapshot().orientation.and_then(Orientation::from_api).unwrap_or_default()
    }

    /// Starts a run.
    pub async fn act(&self, action: Action) -> Result<(), Problem> {
        let prepared = actions::prepare(action, &*self.planner, &self.way())?;
        self.ask(|reply| Command::Act(prepared, reply)).await
    }

    /// Reads the cube, finds the turns and hands them to the Pico, so that [`begin`](Self::begin) starts them at
    /// once. Whoever calls this must have been asked to, like for [`act`](Self::act).
    ///
    /// Only for a solve in a given time. The wait ends with anything else that happens: another run, a stop, an
    /// opened lid, new settings, or ten minutes. [`armed`](Self::armed) tells.
    pub async fn arm(&self, action: Action) -> Result<Armed, Problem> {
        let prepared = actions::prepare(action, &*self.planner, &self.way())?;
        self.ask(|reply| Command::Arm(prepared, reply)).await
    }

    /// Follows a cube in somebody's hand, turn by turn, until half a minute without a turn, or until anything
    /// stops the machine. Whoever calls this must have been asked to, like for [`act`](Self::act).
    pub async fn follow(&self, hand: Hand) -> Result<(), Problem> {
        self.ask(|reply| Command::Follow(hand, reply)).await
    }

    /// What waits to be begun.
    pub fn armed(&self) -> watch::Receiver<Option<Armed>> {
        self.shared.armed.subscribe()
    }

    /// Begins it. Its time counts from `since`, such as when a person's clock started, which may have been a moment
    /// ago. If there are pauses, the machine catches up in them.
    pub async fn begin(&self, since: Instant) -> Result<(), Problem> {
        self.ask(|reply| Command::Begin(since, reply)).await
    }

    /// Ends the turning of the present run after the turn under way, or lets it hurry.
    pub async fn end_early(&self, early: Early) {
        let _ = self.tell(Command::EndEarly(early)).await;
    }

    /// About how long a scrambled cube takes as fast as the machine goes, from the first turn to the end of the
    /// last.
    pub fn full_speed(&self) -> Duration {
        actions::usual_solve(&lock(&self.shared.tuning))
    }

    /// Plans the action from the last known cube, without moving.
    pub async fn preview(&self, action: Action) -> Result<Plan, Problem> {
        let (tuning, way) = (lock(&self.shared.tuning).clone(), self.way());
        let prepared = actions::prepare(action, &*self.planner, &way)?;
        let cube = self.shared.snapshot().cube.and_then(|c| c.parse().ok());
        let planner = self.planner.clone();
        tokio::task::spawn_blocking(move || actions::preview(prepared, cube, &way, &*planner, &tuning))
            .await
            .map_err(|_| problem::internal())?
    }

    /// Where the typed turns stop making sense, in characters from the start.
    pub fn mistake(&self, text: &str) -> Option<usize> {
        self.planner.parse(text).err().map(|e| e.at)
    }

    pub fn patterns(&self) -> Vec<Pattern> {
        let to_api = |p: twist_cube::patterns::Pattern| Pattern {
            id: p.id.into(),
            name: p.name.into(),
            cube: p.cube.to_string(),
        };
        self.planner.patterns().into_iter().map(to_api).collect()
    }

    /// Goes to the Pico at once, without waiting for the machine's own task.
    pub async fn stop(&self) {
        let (done, stopped) = oneshot::channel();
        let (sent, _) = tokio::join!(self.link.send(ToPico::Stop), self.tell(Command::Stop(done)));
        if let Err(e) = sent {
            tracing::warn!("Stop wasn't confirmed: {e}");
        }
        let _ = stopped.await;
    }

    /// Reads the cube without moving anything.
    pub async fn read(&self) -> Result<Reading, Problem> {
        self.ask(Command::Read).await
    }

    /// Pictures with the lights on, whatever is calibrated so far, and also without them if `dark`.
    pub async fn photo_set(&self, dark: bool) -> Result<PhotoSet, Problem> {
        self.ask(|reply| Command::PhotoSet(dark, reply)).await
    }

    /// How the cameras take their pictures.
    pub fn shutters(&self) -> Shutters {
        self.cameras.shutters()
    }

    pub async fn correct(&self, stickers: Vec<StickerCorrection>) -> Result<Reading, Problem> {
        self.ask(|reply| Command::Correct(stickers, reply)).await
    }

    pub async fn lights(&self, time: Duration) -> Result<(), Problem> {
        self.ask(|reply| Command::Lights(time, reply)).await
    }

    pub fn schema(&self) -> Vec<SettingDef> {
        let Snapshot { settings, machine, .. } = self.snapshot();
        settings::schema(&settings.profiles, machine.tips)
    }

    pub async fn save_settings(&self, new: Settings) -> Result<Settings, Problem> {
        self.ask(|reply| Command::Settings(new, reply)).await
    }

    /// Changes one setting. Refused while anything is going on.
    pub async fn set(&self, key: &'static str, value: Value) -> Result<Settings, Problem> {
        self.ask(|reply| Command::Set(key, value, reply)).await
    }

    /// Brings back earlier settings, as a new version.
    pub async fn restore_settings(&self, version: i64) -> Result<Settings, Problem> {
        let store = self.store.clone();
        let old = tokio::task::spawn_blocking(move || store.settings_version(version))
            .await
            .map_err(|_| problem::internal())?
            .map_err(|e| {
                tracing::error!("reading settings failed: {e}");
                problem::storage()
            })?
            .ok_or_else(|| {
                problem::problem("not_found", "There is no such version of the settings.", "Reload the page.")
            })?;
        let Snapshot { settings, machine, .. } = self.snapshot();
        let mut old = Settings { version: settings.version, ..settings::repair(old) };
        if !settings::suits_tips(&old, machine.tips) {
            // It was the speed of the other tips. These keep theirs.
            settings::take_profile(&mut old, &settings);
        }
        self.save_settings(old).await
    }

    pub async fn calibrate(&self, step: CalibrationStep) -> Result<(), Problem> {
        self.ask(|reply| Command::Calibrate(step, reply)).await
    }

    pub async fn calibration_input(
        &self,
        step: CalibrationStep,
        input: CalibrationInput,
    ) -> Result<(), Problem> {
        self.ask(|reply| Command::CalibrationInput(step, input, reply)).await
    }

    pub async fn backup(&self) -> Result<Backup, Problem> {
        let (reply, answer) = oneshot::channel();
        self.tell(Command::Backup(reply)).await?;
        answer.await.map_err(|_| self.gone())
    }

    pub async fn restore(&self, backup: Backup) -> Result<Settings, Problem> {
        self.ask(|reply| Command::Restore(Box::new(backup), reply)).await
    }

    /// The pictures of the last reading.
    pub fn frames(&self) -> Option<Arc<ReadingFrames>> {
        lock(&self.shared.frames).clone()
    }

    pub fn camera(&self, camera: CameraId) -> tokio::sync::watch::Receiver<Option<Arc<[u8]>>> {
        self.cameras.preview(camera)
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    /// Returns when everything decided so far is on disk.
    pub async fn flush(&self) {
        self.picture_writer.flush().await;
        self.writer.flush().await;
    }
}
