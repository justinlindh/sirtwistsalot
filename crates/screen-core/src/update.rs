//! Takes a new program from the Pi, piece by piece, and has the board write it to its flash.
//!
//! The Pi sends one message at a time and gets the next expected byte as the answer. So a lost, repeated or
//! misplaced piece never does harm, and an update goes on where it was after a silence.
use crc::{CRC_32_ISO_HDLC, Crc, Digest, Table};

/// The same as `twist_protocol::frame::checksum`, for a program that is never here as a whole.
static CHECK: Crc<u32> = Crc::<u32>::new(&CRC_32_ISO_HDLC);

/// Time for the last answer to leave before the restart.
const RESTART_MS: u64 = 300;
/// A new program that hasn't heard from the Pi by then goes back to the old one.
pub(crate) const TRIAL_MS: u64 = 90_000;
/// Without a piece for this long, the screen doesn't speak of an update.
const PAUSE_MS: u64 = 10_000;

/// What the board does for an update. A function that is missing counts as one that fails. They are called
/// from within the other functions of this library, so they must not call any of those.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ScreenFlash {
    /// Makes room for a program of this many bytes beside the present one, and drops what an earlier update
    /// has left there. False if there is no room.
    pub begin: Option<extern "C" fn(bytes: u32) -> bool>,
    /// Writes the bytes that follow the ones before.
    pub write: Option<extern "C" fn(bytes: *const u8, len: usize) -> bool>,
    /// Reads the whole program back and checks it. If it is good, the next start is with it, on trial.
    pub finish: Option<extern "C" fn() -> bool>,
    pub restart: Option<extern "C" fn()>,
    /// The present program works, and stays.
    pub confirm: Option<extern "C" fn()>,
    /// The present program doesn't work. Restarts with the one before.
    pub go_back: Option<extern "C" fn()>,
}

struct Incoming {
    size: u32,
    crc: u32,
    next: u32,
    sum: Digest<'static, u32, Table<1>>,
    /// Written and checked. Only the restart is missing.
    done: bool,
    /// When the last piece came.
    at: u64,
}

pub struct Updates {
    flash: Option<ScreenFlash>,
    incoming: Option<Incoming>,
    restart_at: Option<u64>,
    trial_ends: Option<u64>,
}

impl Updates {
    pub const fn new() -> Self {
        Updates { flash: None, incoming: None, restart_at: None, trial_ends: None }
    }

    /// From now on updates are possible. `on_trial` if this program was started for the first time after one.
    pub fn allow(&mut self, now: u64, flash: ScreenFlash, on_trial: bool) {
        *self = Updates { flash: Some(flash), ..Updates::new() };
        self.trial_ends = on_trial.then_some(now + TRIAL_MS);
    }

    pub fn begin(&mut self, now: u64, size: u32, crc: u32) -> Result<u32, ()> {
        if let Some(i) = self.incoming.as_mut().filter(|i| (i.size, i.crc) == (size, crc)) {
            i.at = now;
            return Ok(i.next);
        }
        self.incoming = None;
        self.restart_at = None;
        let begin = self.flash.and_then(|f| f.begin).ok_or(())?;
        if size == 0 || !begin(size) {
            return Err(());
        }
        self.incoming = Some(Incoming { size, crc, next: 0, sum: CHECK.digest(), done: false, at: now });
        Ok(0)
    }

    pub fn chunk(&mut self, now: u64, offset: u32, bytes: &[u8]) -> Result<u32, ()> {
        let i = self.incoming.as_mut().ok_or(())?;
        i.at = now;
        if offset != i.next || bytes.is_empty() {
            return Ok(i.next);
        }
        let end = u32::try_from(bytes.len()).ok().and_then(|n| offset.checked_add(n));
        let write = self.flash.and_then(|f| f.write);
        match (end, write) {
            (Some(end), Some(write)) if end <= i.size && write(bytes.as_ptr(), bytes.len()) => {
                i.sum.update(bytes);
                i.next = end;
                Ok(end)
            }
            _ => {
                self.incoming = None;
                Err(())
            }
        }
    }

    pub fn end(&mut self, now: u64) -> Result<u32, ()> {
        let i = self.incoming.as_mut().ok_or(())?;
        i.at = now;
        if i.next == i.size && !i.done {
            let finish = self.flash.and_then(|f| f.finish);
            i.done = i.sum.clone().finalize() == i.crc && finish.is_some_and(|finish| finish());
            if !i.done {
                self.incoming = None;
                return Err(());
            }
            self.restart_at = Some(now + RESTART_MS);
        }
        Ok(i.next)
    }

    /// The Pi has heard this program, and it has heard the Pi.
    pub fn met_the_pi(&mut self) {
        if self.trial_ends.take().is_some()
            && let Some(confirm) = self.flash.and_then(|f| f.confirm)
        {
            confirm();
        }
    }

    /// `busy` puts off a restart, since somebody is watching a run.
    pub fn tick(&mut self, now: u64, busy: bool) {
        if self.trial_ends.is_some_and(|at| now >= at) {
            self.trial_ends = None;
            if let Some(go_back) = self.flash.and_then(|f| f.go_back) {
                go_back();
            }
        }
        if !busy && self.restart_at.is_some_and(|at| now >= at) {
            self.restart_at = None;
            if let Some(restart) = self.flash.and_then(|f| f.restart) {
                restart();
            }
        }
    }

    /// In percent, while one is going on.
    pub fn progress(&self, now: u64) -> Option<u8> {
        let i = self.incoming.as_ref().filter(|i| now.saturating_sub(i.at) < PAUSE_MS)?;
        u8::try_from(u64::from(i.next) * 100 / u64::from(i.size.max(1))).ok()
    }
}
