//! The speed mat in the mock panel. It sends the bytes of a real one, as slowly.

use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use async_trait::async_trait;
use rand::Rng;
use tokio::io::{AsyncRead, AsyncWriteExt, DuplexStream, duplex};
use tokio::time::{Instant, MissedTickBehavior, interval, sleep};
use twist_api::{MockMatAction, MockMatKind};
use twist_machine::hardware::MatPort;
use twist_mats::pretend::{BYTE, EVERY, Kind, Pretend};

/// How many frames a noisy wire damages.
const DAMAGED: f64 = 0.2;
/// And how many in a row at most. After too many, nobody could tell what the mat did meanwhile.
const IN_A_ROW: u32 = 3;
/// What a serial port keeps for a program that doesn't read at once.
const BUFFER: usize = 4096;

pub struct MockMat {
    start: Instant,
    state: Mutex<State>,
    me: Weak<MockMat>,
}

struct State {
    mat: Pretend,
    plugged: bool,
    noisy: bool,
    /// How many frames in a row were damaged until now.
    damaged: u32,
}

fn kind(kind: MockMatKind) -> Kind {
    match kind {
        MockMatKind::Full => Kind::Full,
        MockMatKind::StartStop => Kind::StartStop,
        MockMatKind::TimeOnly => Kind::TimeOnly,
    }
}

impl MockMat {
    /// Not plugged in yet.
    pub fn new() -> Arc<Self> {
        let state =
            State { mat: Pretend::new(Kind::StartStop, true), plugged: false, noisy: false, damaged: 0 };
        Arc::new_cyclic(|me| MockMat { start: Instant::now(), state: Mutex::new(state), me: me.clone() })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now(&self) -> Duration {
        self.start.elapsed()
    }

    pub fn act(&self, action: &MockMatAction) {
        let (mut state, now) = (self.state(), self.now());
        match action {
            MockMatAction::Plug { plugged } => state.plugged = *plugged,
            MockMatAction::Touch { hands } => state.mat.touch(now, *hands),
            MockMatAction::Reset => state.mat.reset(now),
            MockMatAction::Swap { to, thousandths } => state.mat = Pretend::new(kind(*to), *thousandths),
            MockMatAction::Noise { on } => state.noisy = *on,
        }
    }

    pub fn look(&self) -> twist_api::MockMat {
        let (state, now) = (self.state(), self.now());
        twist_api::MockMat {
            plugged: state.plugged,
            kind: match state.mat.kind {
                Kind::Full => MockMatKind::Full,
                Kind::StartStop => MockMatKind::StartStop,
                Kind::TimeOnly => MockMatKind::TimeOnly,
            },
            thousandths: state.mat.thousandths,
            noisy: state.noisy,
            hands: state.mat.hands(),
            ready: state.mat.is_ready(now),
            running: state.mat.is_running(),
            ms: state.mat.ms(now),
        }
    }

    /// The next frame, if it's plugged in.
    fn frame(&self) -> Option<Vec<u8>> {
        let state = self.state();
        state.plugged.then(|| state.mat.frame(self.now()).bytes())
    }

    /// What arrives of a frame that has been on the wire until now.
    fn arrives(&self, mut bytes: Vec<u8>) -> Vec<u8> {
        let mut state = self.state();
        let rng = &mut rand::rng();
        if !state.plugged {
            bytes.truncate(rng.random_range(0..bytes.len()));
        }
        let damage = state.noisy && state.damaged < IN_A_ROW && rng.random_bool(DAMAGED);
        state.damaged = if damage { state.damaged + 1 } else { 0 };
        if damage && !bytes.is_empty() {
            let at = rng.random_range(0..bytes.len());
            match rng.random_range(0..3) {
                0 => drop(bytes.remove(at)),
                1 => bytes.insert(at, rng.random()),
                _ => bytes[at] ^= 1 << rng.random_range(0..8),
            }
        }
        bytes
    }
}

#[async_trait]
impl MatPort for MockMat {
    async fn open(&self) -> Box<dyn AsyncRead + Send + Unpin> {
        let (near, far) = duplex(BUFFER);
        tokio::spawn(talk(self.me.clone(), far));
        Box::new(near)
    }
}

/// Until nobody holds the other end.
async fn talk(mat: Weak<MockMat>, mut wire: DuplexStream) {
    let mut beat = interval(EVERY);
    beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        beat.tick().await;
        let Some(frame) = mat.upgrade().map(|m| m.frame()) else { return };
        let Some(bytes) = frame else { continue };
        sleep(BYTE * bytes.len() as u32).await;
        let Some(bytes) = mat.upgrade().map(|m| m.arrives(bytes)) else { return };
        if wire.write_all(&bytes).await.is_err() {
            return;
        }
    }
}
