//! The cameras as the machine sees them: one worker for each, started again whenever it ends.

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::Context;
use async_trait::async_trait;
use rustix::fs::{MemfdFlags, ftruncate, memfd_create};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{Instant, timeout, timeout_at};
use twist_api::CameraId;
use twist_machine::hardware::{CameraConfig, CameraError, CameraSource, Shutter, Shutters};
use twist_vision::{Picture, ReadingFrames, Shots};

use crate::mount::{self, CAMERAS};
use crate::shots::{Exposure, Settings, Taken};
use crate::wire::{self, FromWorker, HEIGHT, MEMORY, PICTURE, ToWorker, WIDTH, now_ns};
use crate::{tuning, worker};

/// Finding and starting a camera takes about a second.
const STARTS_WITHIN: Duration = Duration::from_secs(8);
/// A camera whose frames stop for this long, besides a few frames, is stuck.
const SILENCE: Duration = Duration::from_secs(1);
/// Besides the frames themselves.
const PATIENCE: Duration = Duration::from_millis(400);
const CHECK_EVERY: Duration = Duration::from_millis(100);
/// How long to wait before trying again: a little longer each time, up to the last.
const PAUSES: [Duration; 4] =
    [Duration::from_millis(300), Duration::from_secs(1), Duration::from_secs(3), Duration::from_secs(10)];

/// Where everything is.
#[derive(Clone, Debug)]
pub struct Setup {
    /// The worker's program.
    pub program: PathBuf,
    /// A folder for what is to be remembered.
    pub folder: PathBuf,
    /// The part of each camera's name that tells its socket.
    pub sockets: [String; 2],
    /// The settings of the image processor that come with the camera library.
    pub tuning: PathBuf,
}

impl Setup {
    /// As on the Pi. In a build that wasn't installed, the worker is beside this program.
    pub fn here(folder: &Path) -> Self {
        let installed = PathBuf::from("/usr/lib/sirtwist/sirtwist-camera");
        let beside = || std::env::current_exe().ok().map(|me| me.with_file_name("sirtwist-camera"));
        let program = if installed.exists() { installed } else { beside().unwrap_or(installed) };
        Setup {
            program,
            folder: folder.into(),
            sockets: mount::SOCKETS.map(String::from),
            tuning: tuning::ORIGINAL.into(),
        }
    }
}

/// When one picture did what, on the system's monotonic clock.
#[derive(Clone, Copy, Debug)]
pub struct Steps {
    pub taken: Taken,
    pub came_ns: u64,
    pub copied_ns: u64,
    pub arrived_ns: u64,
}

/// The way of the pictures of one reading, short and long, for the top and the lower camera.
#[derive(Clone, Copy, Debug)]
pub struct Trace {
    pub asked_ns: u64,
    pub steps: [[Steps; 2]; 2],
    pub done_ns: u64,
}

struct Shot {
    picture: Picture,
    steps: Steps,
}

struct Ask {
    since_ns: u64,
    /// Which way round the cameras were for whoever asked.
    swapped: bool,
    reply: oneshot::Sender<[Shot; 2]>,
}

/// What is remembered over a restart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Remembered {
    swapped: bool,
}

struct Shared {
    setup: Setup,
    config: watch::Sender<CameraConfig>,
    swapped: watch::Sender<bool>,
    /// Since when the workers are being started again because of a swap.
    turning: Mutex<Option<Instant>>,
    /// For the top and the lower camera, like the rest below.
    up: [watch::Sender<bool>; 2],
    previews: [watch::Sender<Option<Arc<[u8]>>>; 2],
    live: Mutex<[Option<Shutter>; 2]>,
    trace: Mutex<Option<Trace>>,
    has_tuning: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Both cameras of the machine. The workers end when this is dropped.
pub struct RealCameras {
    shared: Arc<Shared>,
    /// By socket.
    asks: [mpsc::Sender<Ask>; 2],
    keepers: [AbortHandle; 2],
}

impl Drop for RealCameras {
    fn drop(&mut self) {
        self.keepers.iter().for_each(AbortHandle::abort);
    }
}

impl RealCameras {
    /// Must be called inside a Tokio runtime. Never fails: a camera that isn't there is looked for again and
    /// again.
    pub fn start(setup: Setup) -> Self {
        let remembered = std::fs::read(setup.folder.join(MEMORY_FILE)).ok();
        let Remembered { swapped } =
            remembered.and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
        if let Err(e) = std::fs::create_dir_all(&setup.folder) {
            tracing::warn!("the cameras' folder can't be made: {e}");
        }
        let tuned = tuning::write(&setup.tuning, &setup.folder.join(TUNING_FILE));
        if let Err(e) = &tuned {
            tracing::warn!("The cameras go on with ordinary colors, which are harder to read: {e:#}");
        }
        let first = worker::FIRST;
        let shared = Arc::new(Shared {
            setup,
            config: watch::Sender::new(CameraConfig {
                short_us: first.short_us,
                long_us: first.long_us,
                gain: first.gain,
                white_balance: first.white_balance,
                focus: [first.focus; 2],
            }),
            swapped: watch::Sender::new(swapped),
            turning: Mutex::new(None),
            up: CAMERAS.map(|_| watch::Sender::new(false)),
            previews: CAMERAS.map(|_| watch::Sender::new(None)),
            live: Mutex::new([None; 2]),
            trace: Mutex::new(None),
            has_tuning: tuned.is_ok(),
        });
        let start = |socket: usize| {
            let (asks, asked) = mpsc::channel(4);
            let keeper = tokio::spawn(Keeper::new(shared.clone(), socket, asked).keep()).abort_handle();
            (asks, keeper)
        };
        let [(first, a), (second, b)] = [start(0), start(1)];
        RealCameras { shared, asks: [first, second], keepers: [a, b] }
    }

    /// Where the time of the last reading went.
    pub fn trace(&self) -> Option<Trace> {
        *lock(&self.shared.trace)
    }
}

#[async_trait]
impl CameraSource for RealCameras {
    /// The settings are kept for a camera that isn't there yet.
    async fn configure(&self, config: CameraConfig) -> Result<(), CameraError> {
        self.shared.config.send_if_modified(|now| std::mem::replace(now, config) != config);
        Ok(())
    }

    async fn read(&self) -> Result<ReadingFrames, CameraError> {
        let since_ns = now_ns();
        let swapped = *self.shared.swapped.borrow();
        if let Some(missing) = CAMERAS.into_iter().find(|c| !*self.shared.up[*c as usize].borrow()) {
            return Err(CameraError::Missing(missing));
        }
        let mut within = PATIENCE + self.shared.frames(8);
        if lock(&self.shared.turning).is_some_and(|since| since.elapsed() < STARTS_WITHIN) {
            within += STARTS_WITHIN;
        }
        let until = Instant::now() + within;
        let mut answers = Vec::with_capacity(2);
        for camera in CAMERAS {
            let (reply, answer) = oneshot::channel();
            let asked = self.asks[mount::socket(camera, swapped)].try_send(Ask { since_ns, swapped, reply });
            answers.push((camera, answer, asked.is_ok()));
        }
        let mut both = Vec::with_capacity(2);
        for (camera, answer, asked) in answers {
            if !asked {
                return Err(CameraError::Timeout);
            }
            match timeout_at(until, answer).await {
                Ok(Ok(shots)) => both.push(shots),
                Ok(Err(_)) => return Err(CameraError::Missing(camera)),
                Err(_) => return Err(CameraError::Timeout),
            }
        }
        let [top, lower] = <[[Shot; 2]; 2]>::try_from(both).map_err(|_| CameraError::Timeout)?;
        let steps = [&top, &lower].map(|shots| [shots[0].steps, shots[1].steps]);
        *lock(&self.shared.trace) = Some(Trace { asked_ns: since_ns, steps, done_ns: now_ns() });
        let shots = |[short, long]: [Shot; 2]| Shots { short: short.picture, long: long.picture };
        Ok(ReadingFrames { top: shots(top), lower: shots(lower) })
    }

    fn preview(&self, camera: CameraId) -> watch::Receiver<Option<Arc<[u8]>>> {
        self.shared.previews[camera as usize].subscribe()
    }

    fn is_up(&self, camera: CameraId) -> watch::Receiver<bool> {
        self.shared.up[camera as usize].subscribe()
    }

    fn swap(&self) {
        *lock(&self.shared.turning) = Some(Instant::now());
        self.shared.swapped.send_modify(|swapped| *swapped = !*swapped);
        let swapped = *self.shared.swapped.borrow();
        let text = serde_json::to_vec(&Remembered { swapped }).unwrap_or_default();
        if let Err(e) = replace(&self.shared.setup.folder.join(MEMORY_FILE), &text) {
            tracing::warn!("which camera is where couldn't be stored: {e}");
        }
    }

    fn shutters(&self) -> Shutters {
        let read = self.trace().map(|t| {
            let shutters = t.steps.map(|shots| shots.map(|s| shutter(&s.taken)));
            (shutters, Duration::from_nanos(t.done_ns - t.asked_ns))
        });
        Shutters { live: *lock(&self.shared.live), read }
    }
}

const MEMORY_FILE: &str = "cameras.json";
const TUNING_FILE: &str = "camera-tuning.json";

/// Writes a file so that a power cut leaves the old or the new one.
pub(crate) fn replace(path: &Path, text: &[u8]) -> io::Result<()> {
    let new = path.with_extension("new");
    let mut file = File::create(&new)?;
    file.write_all(text)?;
    file.sync_all()?;
    std::fs::rename(&new, path)?;
    path.parent().map_or(Ok(()), |folder| File::open(folder)?.sync_all())
}

fn shutter(taken: &Taken) -> Shutter {
    Shutter { exposure_us: taken.exposure_us, gain: taken.gain, focus: taken.focus, sharpness: None }
}

impl Shared {
    fn settings(&self, camera: CameraId) -> Settings {
        let config = *self.config.borrow();
        Settings {
            short_us: config.short_us,
            long_us: config.long_us,
            gain: config.gain,
            white_balance: config.white_balance,
            focus: config.focus[camera as usize],
        }
    }

    /// How long so many frames take.
    fn frames(&self, count: u32) -> Duration {
        Duration::from_micros(self.settings(CameraId::Top).frame_us().into()) * count
    }

    /// Whether that's news.
    fn set_up(&self, camera: CameraId, up: bool) -> bool {
        let changed = self.up[camera as usize].send_if_modified(|now| std::mem::replace(now, up) != up);
        if !up {
            self.previews[camera as usize].send_if_modified(|p| p.take().is_some());
            lock(&self.live)[camera as usize] = None;
        }
        if changed {
            let name = name(camera);
            if up {
                tracing::info!("The {name} camera is there.");
            } else {
                tracing::warn!("The {name} camera is gone. Trying again.");
            }
        }
        changed
    }
}

fn name(camera: CameraId) -> &'static str {
    match camera {
        CameraId::Top => "top",
        CameraId::Lower => "lower",
    }
}

/// Says the same thing only once until the camera has worked again.
#[derive(Clone, Default)]
struct Said(Arc<Mutex<HashSet<String>>>);

impl Said {
    fn warn(&self, socket: usize, text: &str) {
        let mut said = lock(&self.0);
        if said.len() < 100 && said.insert(without_time(text).into()) {
            tracing::warn!("Camera socket {socket}: {}", without_time(text));
        }
    }

    fn forget(&self) {
        lock(&self.0).clear();
    }
}

/// Lines of the camera library begin with the time and the number of the process, in brackets.
fn without_time(mut line: &str) -> &str {
    while let Some((_, rest)) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
        line = rest.trim_start();
    }
    line.trim()
}

enum End {
    /// The cameras have changed places.
    Swapped,
    Failed(String),
}

/// Keeps the camera in a socket running for as long as the program does.
struct Keeper {
    shared: Arc<Shared>,
    socket: usize,
    asks: mpsc::Receiver<Ask>,
    /// A question for the next worker.
    waiting: Option<Ask>,
    swapped: watch::Receiver<bool>,
    said: Said,
}

impl Keeper {
    fn new(shared: Arc<Shared>, socket: usize, asks: mpsc::Receiver<Ask>) -> Self {
        let swapped = shared.swapped.subscribe();
        Keeper { shared, socket, asks, waiting: None, swapped, said: Said::default() }
    }

    async fn keep(mut self) {
        let mut failures = 0;
        loop {
            let swapped = *self.swapped.borrow_and_update();
            let mine = |camera: &CameraId| mount::socket(*camera, swapped) == self.socket;
            let camera = CAMERAS.into_iter().find(mine).unwrap_or(CameraId::Top);
            let mut worked = false;
            match self.run(camera, swapped, &mut worked).await {
                Ok(End::Swapped) => continue,
                Ok(End::Failed(why)) => self.said.warn(self.socket, &why),
                Err(e) => self.said.warn(self.socket, &format!("{e:#}")),
            }
            self.waiting = None;
            self.shared.set_up(camera, false);
            failures = if worked { 0 } else { failures + 1 };
            let until = Instant::now() + PAUSES[failures.min(PAUSES.len() - 1)];
            // Whoever asks meanwhile hears at once that it's missing.
            while let Ok(Some(ask)) = timeout_at(until, self.asks.recv()).await {
                drop(ask);
            }
        }
    }

    /// Runs a worker until something goes wrong. `worked` tells whether the camera ever did.
    async fn run(&mut self, camera: CameraId, swapped: bool, worked: &mut bool) -> anyhow::Result<End> {
        let shared = self.shared.clone();
        let memory = File::from(memfd_create("sirtwist-camera", MemfdFlags::CLOEXEC)?);
        ftruncate(&memory, MEMORY as u64)?;
        let (ours, theirs) = std::os::unix::net::UnixStream::pair()?;
        ours.set_nonblocking(true)?;
        let mut child = spawn(&shared, self.socket, camera, theirs.into(), memory.try_clone()?.into())?;
        let (from, to) = UnixStream::from_std(ours)?.into_split();
        let mut running = Running { shared: &shared, camera, swapped, to, memory, open: None, next_id: 0 };
        let end = running.go_on(&mut child, from, self, worked).await;
        // The next one can have the camera only once this one has let go of it.
        let _ = child.start_kill();
        let _ = timeout(SILENCE, child.wait()).await;
        end
    }
}

/// A question that the worker is busy with.
struct Open {
    id: u64,
    ask: Ask,
    since: Instant,
    shots: [Option<Shot>; 2],
}

struct Running<'a> {
    shared: &'a Shared,
    camera: CameraId,
    swapped: bool,
    to: OwnedWriteHalf,
    memory: File,
    open: Option<Open>,
    next_id: u64,
}

impl Running<'_> {
    /// A worker that doesn't listen is stuck.
    async fn tell(&mut self, message: ToWorker) -> anyhow::Result<()> {
        let sent = timeout(SILENCE, wire::later::write(&mut self.to, &message));
        Ok(sent.await.context("the worker is stuck")??)
    }

    async fn ask(&mut self, ask: Ask) -> anyhow::Result<()> {
        let (id, since_ns) = (self.next_id, ask.since_ns);
        self.next_id += 1;
        self.open = Some(Open { id, ask, since: Instant::now(), shots: [None, None] });
        self.tell(ToWorker::Ask { id, since_ns }).await
    }

    fn picture(&mut self, id: u64, exposure: Exposure, steps: Steps) -> io::Result<()> {
        let Some(open) = self.open.as_mut().filter(|o| o.id == id) else { return Ok(()) };
        let mut rgb: Arc<[u8]> = std::iter::repeat_n(0, PICTURE).collect();
        let bytes = Arc::get_mut(&mut rgb).expect("nobody else has it yet");
        self.memory.read_exact_at(bytes, wire::place(id, exposure) as u64)?;
        let steps = Steps { arrived_ns: now_ns(), ..steps };
        let picture = Picture { width: WIDTH as u32, height: HEIGHT as u32, rgb };
        open.shots[exposure as usize] = Some(Shot { picture, steps });
        if open.shots.iter().all(Option::is_some)
            && let Some(Open { ask, shots: [Some(short), Some(long)], .. }) = self.open.take()
        {
            // Whoever asked may have given up.
            let _ = ask.reply.send([short, long]);
        }
        Ok(())
    }
}

impl Running<'_> {
    async fn go_on(
        &mut self,
        child: &mut Child,
        mut from: OwnedReadHalf,
        keeper: &mut Keeper,
        worked: &mut bool,
    ) -> anyhow::Result<End> {
        let (shared, socket, camera) = (self.shared, keeper.socket, self.camera);
        let mut helpers = JoinSet::new();
        let (heard, mut hears) = mpsc::channel(8);
        helpers.spawn(async move {
            while let Ok(message) = wire::later::read::<FromWorker>(&mut from).await {
                if heard.send(message).await.is_err() {
                    return;
                }
            }
        });
        if let Some(log) = child.stderr.take() {
            let said = keeper.said.clone();
            helpers.spawn(async move {
                let mut lines = BufReader::new(log).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    said.warn(socket, &line);
                }
            });
        }

        let mut config = shared.config.subscribe();
        config.borrow_and_update();
        self.tell(ToWorker::Set(shared.settings(camera))).await?;
        if let Some(ask) = keeper.waiting.take() {
            self.ask(ask).await?;
        }
        let mut watched = false;
        let mut silent_until = Instant::now() + STARTS_WITHIN;
        let mut check = tokio::time::interval(CHECK_EVERY);
        loop {
            tokio::select! {
                message = hears.recv() => {
                    let Some((message, attached)) = message else {
                        let ended = timeout(SILENCE, child.wait()).await;
                        let how = ended.ok().and_then(Result::ok).map_or("without a word".into(), |s| s.to_string());
                        return Ok(End::Failed(format!("the worker ended, {how}")));
                    };
                    match message {
                        FromWorker::NoCamera(others) => {
                            let others = if others.is_empty() { "none".into() } else { others.join(", ") };
                            return Ok(End::Failed(format!("no camera found. There are: {others}")));
                        }
                        FromWorker::Started(what) => tracing::info!("Camera socket {socket}: {what}"),
                        FromWorker::Alive { latest, good } => {
                            silent_until = Instant::now() + SILENCE + shared.frames(5);
                            self.alive(&latest);
                            if good {
                                *worked = true;
                                if shared.set_up(camera, true) {
                                    keeper.said.forget();
                                }
                            }
                        }
                        FromWorker::Picture { id, exposure, taken, came_ns, copied_ns } => {
                            self.picture(id, exposure, Steps { taken, came_ns, copied_ns, arrived_ns: 0 })?;
                        }
                        FromWorker::Live { taken, sharpness } => {
                            let live = Shutter { sharpness: Some(sharpness), ..shutter(&taken) };
                            lock(&shared.live)[camera as usize] = Some(live);
                            shared.previews[camera as usize].send_replace(Some(attached.into()));
                        }
                    }
                }
                Some(ask) = keeper.asks.recv() => {
                    if ask.swapped != self.swapped && ask.swapped == *keeper.swapped.borrow() {
                        // For the camera that this one becomes.
                        keeper.waiting = Some(ask);
                        return Ok(End::Swapped);
                    }
                    if ask.swapped == self.swapped {
                        self.ask(ask).await?;
                    }
                }
                _ = config.changed() => {
                    config.borrow_and_update();
                    self.tell(ToWorker::Set(shared.settings(camera))).await?;
                    // Half of the answer may have been taken with the settings from before.
                    if let Some(open) = self.open.take() {
                        self.ask(open.ask).await?;
                    }
                }
                _ = keeper.swapped.changed() => return Ok(End::Swapped),
                _ = check.tick() => {
                    let now = shared.previews[camera as usize].receiver_count() > 0;
                    if std::mem::replace(&mut watched, now) != now {
                        self.tell(ToWorker::Watched(now)).await?;
                    }
                    if Instant::now() > silent_until {
                        return Ok(End::Failed("no pictures come any more".into()));
                    }
                    let longest = SILENCE + PATIENCE + shared.frames(16);
                    if self.open.as_ref().is_some_and(|open| open.since.elapsed() > longest) {
                        return Ok(End::Failed("the camera doesn't take the settings".into()));
                    }
                }
            }
        }
    }

    fn alive(&self, latest: &Taken) {
        let live = &mut lock(&self.shared.live)[self.camera as usize];
        // While somebody watches, the live picture itself says more.
        if live.is_none_or(|l| l.sharpness.is_none()) {
            *live = Some(shutter(latest));
        }
    }
}

fn spawn(
    shared: &Shared,
    socket: usize,
    camera: CameraId,
    theirs: OwnedFd,
    memory: OwnedFd,
) -> anyhow::Result<Child> {
    let setup = &shared.setup;
    let mut command = Command::new(&setup.program);
    command.arg("work").arg("--socket").arg(&setup.sockets[socket]);
    if mount::is_upside_down(camera) {
        command.arg("--upside-down");
    }
    if shared.has_tuning {
        command.env(tuning::VARIABLE, setup.folder.join(TUNING_FILE));
    }
    if std::env::var_os("LIBCAMERA_LOG_LEVELS").is_none() {
        command.env("LIBCAMERA_LOG_LEVELS", "*:WARN");
    }
    command.stdin(Stdio::from(theirs)).stdout(Stdio::from(memory)).stderr(Stdio::piped()).kill_on_drop(true);
    command.spawn().with_context(|| format!("can't start {}", setup.program.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_comes_again_is_recognized() {
        let line = "[12:34:56.789012345] [4242]  WARN RPI pipeline_base.cpp:1 No frames";
        assert_eq!(without_time(line), "WARN RPI pipeline_base.cpp:1 No frames");
        assert_eq!(without_time("plain [x] text"), "plain [x] text");
    }
}
