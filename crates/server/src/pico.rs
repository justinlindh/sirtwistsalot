//! The Pico, at the far end of a serial port.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Notify, broadcast, mpsc, watch};
use tokio::time::{Instant, sleep, timeout_at};
use twist_machine::hardware::{LinkError, MotionLink};
use twist_protocol::frame::{self, Decoder, FrameError};
use twist_protocol::{FromPico, Refusal, ToPico};

use crate::screen::serial::Serial;

/// The Pi's pins 8 and 10.
pub const PATH: &str = "/dev/ttyAMA0";

/// The longest run takes 7 ms on the wire.
const ANSWER: Duration = Duration::from_millis(50);
const TRIES: usize = 3;
/// The Pico speaks 20 times a second. After this long without a word, the link counts as down.
const SILENT: Duration = Duration::from_millis(500);
const LOOK_AGAIN: Duration = Duration::from_millis(500);

/// The link to the real Pico. It lasts for as long as somebody holds this, however often the port goes away.
pub struct SerialPico {
    shared: Arc<Shared>,
}

struct Shared {
    path: PathBuf,
    /// One command at a time.
    sending: tokio::sync::Mutex<()>,
    state: Mutex<State>,
    answered: Notify,
    events: broadcast::Sender<FromPico>,
    up: watch::Sender<bool>,
}

#[derive(Default)]
struct State {
    seq: u16,
    answer: Option<Result<(), Refusal>>,
    /// To the port. `None` without one.
    out: Option<mpsc::UnboundedSender<Vec<u8>>>,
}

impl SerialPico {
    /// Must be called inside a Tokio runtime.
    pub fn start(path: impl Into<PathBuf>) -> Arc<Self> {
        let shared = Arc::new(Shared {
            path: path.into(),
            sending: tokio::sync::Mutex::new(()),
            state: Mutex::default(),
            answered: Notify::new(),
            events: broadcast::channel(1024).0,
            up: watch::channel(false).0,
        });
        tokio::spawn(run(Arc::downgrade(&shared)));
        Arc::new(SerialPico { shared })
    }
}

/// Opens the port again and again, until nobody needs it any more.
async fn run(shared: Weak<Shared>) {
    // Why it couldn't be opened the last time, so that the log says so once.
    let mut trouble = None;
    loop {
        let Some(path) = shared.upgrade().map(|s| s.path.clone()) else { return };
        match Serial::open(&path) {
            Ok(port) => {
                trouble = None;
                let end = talk(&shared, port).await;
                let Some(shared) = shared.upgrade() else { return };
                shared.state().out = None;
                shared.up.send_if_modified(std::mem::take);
                if let Err(e) = end {
                    tracing::warn!("The port to the Pico, {}, is gone: {e}", path.display());
                }
            }
            Err(e) => {
                if trouble.replace(e.kind()) != Some(e.kind()) {
                    tracing::warn!("The port to the Pico, {}, can't be opened: {e}", path.display());
                }
            }
        }
        sleep(LOOK_AGAIN).await;
    }
}

/// Moves bytes both ways until the port fails, or nobody needs it any more.
async fn talk(shared: &Weak<Shared>, port: Serial) -> io::Result<()> {
    let (mut from_pico, mut to_pico) = tokio::io::split(port);
    let (out, mut waiting) = mpsc::unbounded_channel::<Vec<u8>>();
    match shared.upgrade() {
        Some(shared) => shared.state().out = Some(out),
        None => return Ok(()),
    }
    let write = async {
        while let Some(bytes) = waiting.recv().await {
            to_pico.write_all(&bytes).await?;
        }
        Ok(())
    };
    let read = async {
        let mut decoder = Decoder::new();
        let mut bytes = [0; 512];
        let mut heard_at = None::<Instant>;
        loop {
            let silent_at = heard_at.unwrap_or_else(Instant::now) + SILENT;
            let read = timeout_at(silent_at, from_pico.read(&mut bytes)).await;
            let Some(shared) = shared.upgrade() else { return Ok(()) };
            let count = match read {
                Ok(Ok(0)) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(count) => count?,
                Err(_) => 0,
            };
            for byte in &bytes[..count] {
                match decoder.push::<FromPico>(*byte) {
                    Some(Ok(frame)) => {
                        heard_at = Some(Instant::now());
                        shared.hear(frame.message);
                    }
                    // A program of another version speaks as well, and its `HelloAck` says which one it is.
                    Some(Err(FrameError::Unknown)) => heard_at = Some(Instant::now()),
                    Some(Err(FrameError::Damaged | FrameError::TooLong)) | None => {}
                }
            }
            let up = heard_at.is_some_and(|at| at.elapsed() < SILENT);
            shared.up.send_if_modified(|was| std::mem::replace(was, up) != up);
            if !up {
                heard_at = None;
            }
        }
    };
    tokio::select! {
        end = read => end,
        end = write => end,
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn hear(&self, message: FromPico) {
        let (seq, answer) = match message {
            FromPico::Ack { seq } => (seq, Ok(())),
            FromPico::Refused { seq, why } => (seq, Err(why)),
            event => return drop(self.events.send(event)),
        };
        let mut state = self.state();
        if seq == state.seq {
            state.answer = Some(answer);
            self.answered.notify_one();
        }
    }
}

#[async_trait]
impl MotionLink for SerialPico {
    async fn send(&self, command: ToPico) -> Result<(), LinkError> {
        let shared = &self.shared;
        let _one = shared.sending.lock().await;
        let bytes = {
            let mut state = shared.state();
            state.seq = state.seq.wrapping_add(1);
            state.answer = None;
            frame::encode(state.seq, &command).map_err(|_| LinkError::Silent)?.to_vec()
        };
        for _ in 0..TRIES {
            let sent = shared.state().out.as_ref().is_some_and(|out| out.send(bytes.clone()).is_ok());
            if !sent {
                return Err(LinkError::Silent);
            }
            let until = Instant::now() + ANSWER;
            loop {
                match shared.state().answer.take() {
                    Some(Ok(())) => return Ok(()),
                    Some(Err(Refusal::ProtocolMismatch)) => return Err(LinkError::Mismatch),
                    Some(Err(why)) => return Err(LinkError::Refused(why)),
                    None => {}
                }
                // A notice left over from an earlier command only makes this look again.
                if timeout_at(until, shared.answered.notified()).await.is_err() {
                    break;
                }
            }
        }
        Err(LinkError::Silent)
    }

    fn events(&self) -> broadcast::Receiver<FromPico> {
        self.shared.events.subscribe()
    }

    fn is_up(&self) -> watch::Receiver<bool> {
        self.shared.up.subscribe()
    }
}
