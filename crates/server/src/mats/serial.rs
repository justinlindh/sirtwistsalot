//! The real wire: a serial port of the Pi, or of a USB adapter.

use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::unix::AsyncFd;
use tokio::io::{AsyncRead, Interest, ReadBuf};
use tokio::time::sleep;
use twist_machine::hardware::MatPort;
use twist_mats::port;

const LOOK_AGAIN: Duration = Duration::from_secs(2);

pub struct SerialMat {
    path: PathBuf,
    /// Why it couldn't be opened the last time, so that the log says so once.
    trouble: Mutex<Option<ErrorKind>>,
}

impl SerialMat {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        SerialMat { path: path.into(), trouble: Mutex::new(None) }
    }

    fn try_open(&self) -> io::Result<Serial> {
        let port = port::open(&self.path)?;
        // SAFETY: A `File` keeps its descriptor open and the same until it's dropped, and nothing here
        // replaces it.
        #[allow(unsafe_code)]
        let port = unsafe { AsyncFd::register_with_interest(port, Interest::READABLE) }?;
        Ok(Serial(port))
    }
}

#[async_trait]
impl MatPort for SerialMat {
    async fn open(&self) -> Box<dyn AsyncRead + Send + Unpin> {
        loop {
            let opened = self.try_open();
            let why = opened.as_ref().err().map(|e| (e.kind(), e.to_string()));
            let before = {
                let mut trouble = self.trouble.lock().unwrap_or_else(|e| e.into_inner());
                std::mem::replace(&mut *trouble, why.as_ref().map(|w| w.0))
            };
            match (opened, why) {
                (Ok(serial), _) => return Box::new(serial),
                (_, Some((kind, why))) if before != Some(kind) => {
                    tracing::info!("No speed mat: {} can't be opened: {why}", self.path.display());
                }
                _ => {}
            }
            sleep(LOOK_AGAIN).await;
        }
    }
}

struct Serial(AsyncFd<File>);

impl AsyncRead for Serial {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context, buf: &mut ReadBuf) -> Poll<io::Result<()>> {
        loop {
            let mut ready = ready!(self.0.poll_read_ready(cx))?;
            let read = |port: &AsyncFd<File>| Ok(rustix::io::read(port, buf.initialize_unfilled())?);
            if let Ok(result) = ready.try_io(read) {
                return Poll::Ready(result.map(|n| buf.advance(n)));
            }
        }
    }
}
