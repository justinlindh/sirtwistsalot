//! The mock's Pico at the far end of a pretend serial port, on the real clock.
#![allow(dead_code)]

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rand::{Rng, SeedableRng, rngs::StdRng};
use rustix::fs::{OFlags, fcntl_setfl};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use tokio::time::sleep;
use twist_sim::pico::Board;
use twist_sim::world::SharedWorld;

use crate::limit;

/// The mock's Pico with its cable, for as long as this lives.
pub struct Pico {
    pub world: SharedWorld,
    folder: tempfile::TempDir,
    pub cable: Arc<Cable>,
}

#[derive(Default)]
pub struct Cable {
    far: Mutex<Option<File>>,
    /// The port stays, as on the Pi, but nothing comes through.
    pub cut: AtomicBool,
    /// One byte in so many is damaged. Zero for none.
    pub noise: AtomicU32,
    /// The Pico restarts with this program, or none.
    pub restart: Mutex<Option<Option<String>>>,
    over: AtomicBool,
}

impl Drop for Pico {
    fn drop(&mut self) {
        self.cable.over.store(true, Relaxed);
    }
}

impl Pico {
    pub fn new() -> Self {
        limit::minutes(10);
        let world = SharedWorld::default();
        let cable = Arc::new(Cable::default());
        let (its_world, its_cable) = (world.clone(), cable.clone());
        std::thread::spawn(move || run(Board::new(its_world), &its_cable));
        let pico = Pico { world, folder: tempfile::tempdir().unwrap(), cable };
        pico.plug_in();
        pico
    }

    pub fn path(&self) -> PathBuf {
        self.folder.path().join("port")
    }

    /// A new port under the same name.
    pub fn plug_in(&self) {
        let far = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC).unwrap();
        grantpt(&far).unwrap();
        unlockpt(&far).unwrap();
        fcntl_setfl(&far, OFlags::NONBLOCK).unwrap();
        let near = ptsname(&far, Vec::new()).unwrap().into_string().unwrap();
        std::os::unix::fs::symlink(near, self.path()).unwrap();
        *self.cable.far.lock().unwrap() = Some(File::from(far));
    }

    /// The port is gone, as with a USB adapter.
    pub fn pull_out(&self) {
        std::fs::remove_file(self.path()).unwrap();
        *self.cable.far.lock().unwrap() = None;
    }

    pub fn lid(&self, closed: bool) {
        let mut world = self.world.lock();
        world.lid_closed = closed;
        world.lever_closed = closed;
    }
}

/// The Pico goes on whether or not anybody listens.
fn run(mut board: Board, cable: &Cable) {
    let mut rng = StdRng::seed_from_u64(1);
    let mut then = std::time::Instant::now();
    while !cable.over.load(Relaxed) {
        std::thread::sleep(Duration::from_millis(1));
        let now = std::time::Instant::now();
        // A computer that is too busy slows the machine down.
        board.advance((now - then).as_micros().min(20_000) as u64);
        then = now;
        if let Some(program) = cable.restart.lock().unwrap().take() {
            board.restart(program);
        }
        let mut sent = board.take_sent();
        let mut far = cable.far.lock().unwrap();
        let Some(far) = far.as_mut() else { continue };
        let mut bytes = [0; 4096];
        let count = match far.read(&mut bytes) {
            Ok(count) => count,
            // Nothing there, or nobody at the other end yet.
            Err(e) if e.kind() == ErrorKind::WouldBlock || e.raw_os_error() == Some(5) => 0,
            Err(e) => panic!("{e}"),
        };
        let noise = cable.noise.load(Relaxed);
        for byte in bytes[..count].iter_mut().chain(&mut sent) {
            if noise > 0 && rng.random_ratio(1, noise) {
                *byte = rng.random();
            }
        }
        if !cable.cut.load(Relaxed) {
            board.receive(&bytes[..count]);
            // What doesn't fit is lost, as on a wire.
            let _ = far.write(&sent);
        }
    }
}

pub async fn ms(ms: u64) {
    sleep(Duration::from_millis(ms)).await;
}
