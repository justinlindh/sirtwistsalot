//! The real wire: a serial port of the Pi.

use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::unix::AsyncFd;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::sleep;
use twist_machine::hardware::{ScreenPort, Wire};
use twist_startup::port;

const LOOK_AGAIN: Duration = Duration::from_secs(2);

pub struct SerialPort {
    path: PathBuf,
    /// Why it couldn't be opened the last time, so that the log says so once.
    trouble: Mutex<Option<ErrorKind>>,
}

impl SerialPort {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        SerialPort { path: path.into(), trouble: Mutex::new(None) }
    }
}

#[async_trait]
impl ScreenPort for SerialPort {
    async fn open(&self) -> Box<dyn Wire> {
        loop {
            match Serial::open(&self.path) {
                Ok(serial) => return Box::new(serial),
                Err(e) => {
                    let mut trouble = self.trouble.lock().unwrap_or_else(|e| e.into_inner());
                    if trouble.replace(e.kind()) != Some(e.kind()) {
                        tracing::info!("No touchscreen: {} can't be opened: {e}", self.path.display());
                    }
                }
            }
            sleep(LOOK_AGAIN).await;
        }
    }
}

/// An open port. Reading or writing fails once it's gone.
pub(crate) struct Serial(AsyncFd<File>);

impl Serial {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        let port = port::open(path)?;
        // SAFETY: A `File` keeps its descriptor open and the same until it's dropped, and nothing here
        // replaces it.
        #[allow(unsafe_code)]
        let port = unsafe { AsyncFd::register(port) }?;
        Ok(Serial(port))
    }
}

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

impl AsyncWrite for Serial {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context, bytes: &[u8]) -> Poll<io::Result<usize>> {
        loop {
            let mut ready = ready!(self.0.poll_write_ready(cx))?;
            if let Ok(result) = ready.try_io(|port| Ok(rustix::io::write(port, bytes)?)) {
                return Poll::Ready(result);
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
    use rustix::termios::tcgetattr;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::time::timeout;

    use super::*;

    /// The far end of a pretend serial port, and the path of the near one.
    fn pretend() -> (File, PathBuf) {
        let far = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC).unwrap();
        grantpt(&far).unwrap();
        unlockpt(&far).unwrap();
        let path = ptsname(&far, Vec::new()).unwrap().into_string().unwrap();
        (File::from(far), path.into())
    }

    #[tokio::test]
    async fn every_byte_passes_unchanged_both_ways() {
        use std::io::{Read, Write};
        let (mut far, path) = pretend();
        let mut wire = SerialPort::new(path).open().await;
        // Line ends, Ctrl-C, Ctrl-D, Ctrl-S and the like mean nothing here.
        let all: Vec<u8> = (0..=255).collect();
        wire.write_all(&all).await.unwrap();
        let mut got = [0; 256];
        far.read_exact(&mut got).unwrap();
        assert_eq!(got[..], all);
        far.write_all(&all).unwrap();
        wire.read_exact(&mut got).await.unwrap();
        assert_eq!(got[..], all);
        let settings = tcgetattr(&far).unwrap();
        assert_eq!((settings.input_speed(), settings.output_speed()), (port::BAUD, port::BAUD));
    }

    #[tokio::test]
    async fn the_port_may_go_away_and_come_later() {
        let folder = tempfile::tempdir().unwrap();
        let link = folder.path().join("port");
        let port = SerialPort::new(&link);
        assert!(timeout(Duration::from_millis(50), port.open()).await.is_err());

        let (far, path) = pretend();
        std::os::unix::fs::symlink(path, &link).unwrap();
        let mut wire = timeout(Duration::from_secs(5), port.open()).await.expect("the port is there");
        drop(far);
        let gone = timeout(Duration::from_secs(5), wire.read(&mut [0; 8])).await.expect("this doesn't hang");
        assert!(!matches!(gone, Ok(1..)));
    }
}
