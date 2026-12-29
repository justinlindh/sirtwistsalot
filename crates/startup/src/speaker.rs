//! Repeats the note about the present step to the screen.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::fs::{FlockOperation, Mode, OFlags, flock, openat};
use twist_protocol::frame::encode;
use twist_screen::{Progress, Starting, Step, ToScreen, VIEW_EVERY_MS};

use crate::note::{self, Note};
use crate::port;

const EVERY: Duration = Duration::from_millis(VIEW_EVERY_MS as u64);
/// How often it looks for a new note, and for a port that isn't there yet.
const LOOK: Duration = Duration::from_millis(50);
/// The program is started right after the note that it's next, and takes over before it does anything slow.
const PROGRAM_LIMIT: Duration = Duration::from_secs(60);
/// The longest that [`release`] waits.
const PATIENCE: Duration = Duration::from_millis(500);

/// A file in a folder that may move. While the Pi starts, `/run` and `/dev` move to another root, and the old
/// path leads nowhere from then on.
struct Place {
    folder: Option<OwnedFd>,
    path: PathBuf,
}

impl Place {
    fn new(path: &Path) -> Self {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let folder = path.parent().and_then(|f| rustix::fs::open(f, flags, Mode::empty()).ok());
        Place { folder, path: path.into() }
    }

    fn name(&self) -> &Path {
        self.path.file_name().map_or(&self.path, Path::new)
    }

    fn read(&self) -> Option<String> {
        let mut file = match &self.folder {
            Some(folder) => {
                File::from(openat(folder, self.name(), OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty()).ok()?)
            }
            None => File::open(&self.path).ok()?,
        };
        let mut text = String::new();
        file.read_to_string(&mut text).ok()?;
        Some(text)
    }

    fn port(&self) -> Option<File> {
        match &self.folder {
            Some(folder) => port::open_at(folder, self.name()).ok(),
            None => port::open(&self.path).ok(),
        }
    }
}

fn frame(seq: u16, progress: &Progress) -> Vec<u8> {
    encode(seq, &ToScreen::Progress(progress.clone())).map(|f| f.to_vec()).unwrap_or_default()
}

pub struct Speaker {
    note: Place,
    place: Place,
    port: Option<File>,
    words: Progress,
    /// Since when the program has been next.
    program_since: Option<Duration>,
    said_at: Option<Duration>,
    seq: u16,
}

impl Speaker {
    pub fn new(note: &Path, port: &Path) -> Self {
        Speaker {
            note: Place::new(note),
            place: Place::new(port),
            port: None,
            words: Progress::Starting(Starting::card("")),
            program_since: None,
            said_at: None,
            seq: 0,
        }
    }

    /// Does what is due at `now`, on any clock that doesn't go back. False once the program takes over.
    pub fn step(&mut self, now: Duration) -> bool {
        let mut words = match self.note.read().as_deref().and_then(note::read) {
            Some(Note::End) => return false,
            Some(Note::Say(words)) => words,
            None => self.words.clone(),
        };
        if matches!(&words, Progress::Starting(s) if s.program == Step::UnderWay) {
            if now >= *self.program_since.get_or_insert(now) + PROGRAM_LIMIT {
                words = Progress::Starting(Starting::program("").failed(
                    "The program isn't starting.",
                    "Switch off, wait ten seconds and switch on. If that doesn't help, install it again.",
                ));
            }
        } else {
            self.program_since = None;
        }
        let is_due = words != self.words || self.said_at.is_none_or(|at| now >= at + EVERY);
        self.words = words;
        if self.port.is_none() {
            self.port = self.place.port();
        }
        if is_due && let Some(port) = &mut self.port {
            self.seq = self.seq.wrapping_add(1);
            self.said_at = Some(now);
            // What the port has no room for is lost, and said again soon.
            if port.write(&frame(self.seq, &self.words)).is_err_and(|e| e.kind() != ErrorKind::WouldBlock) {
                self.port = None;
            }
        }
        true
    }
}

fn lock_of(note: &Path) -> PathBuf {
    note.with_extension("lock")
}

/// Speaks until the note says that this is the end.
pub fn speak(note: &Path, port: &Path) {
    // Whoever wants to know when the port is free waits for this. The kernel lifts it in any case.
    let lock = File::create(lock_of(note));
    if let Ok(lock) = &lock {
        let _ = flock(lock, FlockOperation::NonBlockingLockExclusive);
    }
    let began = Instant::now();
    let mut speaker = Speaker::new(note, port);
    while speaker.step(began.elapsed()) {
        sleep(LOOK);
    }
    drop(speaker);
}

/// Ends [`speak`], so that the program has the port for itself. Never waits long, since two at the same port
/// would only spoil a few messages.
pub fn release(note: &Path) {
    let _ = std::fs::write(note, "end\n");
    let Ok(lock) = File::open(lock_of(note)) else { return };
    let began = Instant::now();
    while flock(&lock, FlockOperation::NonBlockingLockShared).is_err() && began.elapsed() < PATIENCE {
        sleep(Duration::from_millis(10));
    }
}

/// The last words before the Pi goes down, a few times in case one gets lost.
pub fn last_words(port: &Path, words: &Progress) {
    let Ok(mut port) = port::open(port) else { return };
    for seq in 0..3 {
        let _ = port.write(&frame(seq, words));
        // Also gives the bytes the time to leave.
        sleep(Duration::from_millis(30));
    }
}
