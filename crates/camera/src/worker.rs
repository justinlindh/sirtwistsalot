//! The part of a worker that doesn't care where its frames come from.

use std::fs::File;
use std::io;
use std::os::fd::AsFd;
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use crate::pixels::Meter;
pub use crate::pixels::Pixels;
use crate::shots::{Exposure, Picker, Settings, Taken};
use crate::wire::{self, FromWorker, ToWorker, now_ns};

const ALIVE_EVERY: Duration = Duration::from_millis(100);
/// At most about twenty live pictures a second, enough to see a layer turn.
const LIVE_EVERY: Duration = Duration::from_millis(45);

/// Until the program says otherwise.
pub const FIRST: Settings =
    Settings { short_us: 4000, long_us: 32_000, gain: 1.0, white_balance: [1.0; 2], focus: 6.5 };

/// The two ends that a worker is started with: the socket and the shared memory.
pub struct Ends {
    pub socket: UnixStream,
    pub memory: File,
}

impl Ends {
    /// Takes them from the standard input and output. Whatever is printed from here on goes to the log, and not
    /// into a picture.
    pub fn of_this_program() -> io::Result<Self> {
        let socket = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
        let memory = File::from(io::stdout().as_fd().try_clone_to_owned()?);
        rustix::stdio::dup2_stdout(rustix::stdio::stderr())?;
        Ok(Ends { socket, memory })
    }
}

pub struct Worker {
    ends: Ends,
    picker: Picker,
    meter: Meter,
    watched: bool,
    live_at: Option<Instant>,
    alive_at: Option<Instant>,
}

impl Worker {
    pub fn new(ends: Ends) -> Self {
        Worker {
            ends,
            picker: Picker::new(FIRST),
            meter: Meter::new(),
            watched: false,
            live_at: None,
            alive_at: None,
        }
    }

    pub fn say(&mut self, message: &FromWorker) -> io::Result<()> {
        wire::write(&mut self.ends.socket, message, &[])
    }

    pub fn settings(&self) -> &Settings {
        self.picker.settings()
    }

    pub fn hear(&mut self, message: ToWorker) {
        match message {
            ToWorker::Set(settings) => self.picker.set(settings),
            ToWorker::Ask { id, since_ns } => self.picker.ask(id, since_ns),
            ToWorker::Watched(watched) => self.watched = watched,
        }
    }

    /// Must get every frame. Looks at its pixels only if somebody needs them.
    pub fn frame(&mut self, taken: Taken, pixels: Pixels) -> io::Result<()> {
        let came_ns = now_ns();
        let seen = self.picker.look(&taken);
        if let Some((id, exposure)) = seen.and_then(|seen| self.picker.take(&taken, seen)) {
            self.ends.memory.write_all_at(&pixels.packed(), wire::place(id, exposure) as u64)?;
            self.say(&FromWorker::Picture { id, exposure, taken, came_ns, copied_ns: now_ns() })?;
        }
        let now = Instant::now();
        let due = |at: Option<Instant>| at.is_none_or(|at| now >= at);
        if due(self.alive_at) {
            self.alive_at = Some(now + ALIVE_EVERY);
            // While both exposures come by turns, any of them will do.
            self.say(&FromWorker::Alive { latest: taken, good: seen.is_some() })?;
        }
        let best = if self.meter.wants_long() { Exposure::Long } else { Exposure::Short };
        if self.watched && due(self.live_at) && seen == Some(best) {
            self.live_at = Some(now + LIVE_EVERY);
            let settings = self.settings();
            let ratio = settings.long_us as f32 / settings.short_us.max(1) as f32;
            if let Some(jpeg) = self.meter.develop(&pixels, ratio) {
                let live = FromWorker::Live { taken, sharpness: pixels.sharpness() };
                wire::write(&mut self.ends.socket, &live, &jpeg)?;
            }
        }
        Ok(())
    }
}
