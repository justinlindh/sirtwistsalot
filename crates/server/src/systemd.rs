//! Tells systemd that the program is ready, and from then on that it's still alive.
//!
//! systemd names a socket in the environment of the services that it starts. Anywhere else there
//! is none, and nothing happens here.

use std::env;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{SocketAddr, UnixDatagram};
use std::time::Duration;

use tokio::time::{MissedTickBehavior, interval, timeout};

/// How many signs of life fit into the time after which systemd restarts the program.
const CHANCES: u32 = 3;

struct Systemd {
    socket: UnixDatagram,
    address: SocketAddr,
}

impl Systemd {
    fn at(name: &OsStr) -> io::Result<Self> {
        let address = match name.as_bytes().strip_prefix(b"@") {
            Some(hidden) => SocketAddr::from_abstract_name(hidden)?,
            None => SocketAddr::from_pathname(name)?,
        };
        let socket = UnixDatagram::unbound()?;
        socket.set_nonblocking(true)?;
        Ok(Systemd { socket, address })
    }

    fn tell(&self, message: &str) {
        if let Err(e) = self.socket.send_to_addr(message.as_bytes(), &self.address) {
            tracing::warn!("systemd didn't get {message}: {e}");
        }
    }
}

/// Must be called inside a Tokio runtime. `is_alive` is asked again and again. While it says no,
/// or nothing, systemd hears nothing either and restarts the program.
pub fn ready<F: Future<Output = bool> + Send + 'static>(is_alive: impl Fn() -> F + Send + 'static) {
    let Some(name) = env::var_os("NOTIFY_SOCKET").filter(|n| !n.is_empty()) else { return };
    let systemd = match Systemd::at(&name) {
        Ok(systemd) => systemd,
        Err(e) => return tracing::warn!("systemd can't be reached at {}: {e}", name.display()),
    };
    systemd.tell("READY=1");
    if let Some(limit) = limit(env::var_os("WATCHDOG_USEC"), env::var_os("WATCHDOG_PID")) {
        tokio::spawn(show_life(systemd, limit, is_alive));
    }
}

/// The longest silence that systemd accepts, if it watches this process at all.
fn limit(micros: Option<OsString>, process: Option<OsString>) -> Option<Duration> {
    if process.is_some_and(|p| p.to_str() != Some(&std::process::id().to_string())) {
        return None;
    }
    let micros = micros?.to_str()?.parse().ok().filter(|n| *n > 0)?;
    Some(Duration::from_micros(micros))
}

async fn show_life<F: Future<Output = bool>>(systemd: Systemd, limit: Duration, is_alive: impl Fn() -> F) {
    let mut tick = interval(limit / CHANCES);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        if timeout(limit, is_alive()).await == Ok(true) {
            systemd.tell("WATCHDOG=1");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    use tokio::time::sleep;

    use super::*;

    fn heard(socket: &UnixDatagram) -> Vec<String> {
        let mut buffer = [0; 64];
        std::iter::from_fn(|| {
            socket.recv(&mut buffer).ok().map(|n| String::from_utf8_lossy(&buffer[..n]).into())
        })
        .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn a_stuck_machine_gives_no_sign_of_life() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("notify");
        let socket = UnixDatagram::bind(&path).unwrap();
        socket.set_nonblocking(true).unwrap();

        let stuck = Arc::new(AtomicBool::new(false));
        let machine = stuck.clone();
        let is_alive = move || {
            let machine = machine.clone();
            async move {
                if machine.load(Relaxed) {
                    std::future::pending::<()>().await;
                }
                true
            }
        };
        let systemd = Systemd::at(path.as_os_str()).unwrap();
        tokio::spawn(show_life(systemd, Duration::from_secs(30), is_alive));

        sleep(Duration::from_secs(25)).await;
        assert_eq!(heard(&socket), ["WATCHDOG=1"; 3]);
        stuck.store(true, Relaxed);
        sleep(Duration::from_secs(300)).await;
        assert_eq!(heard(&socket), [""; 0]);
    }

    #[test]
    fn sockets_without_a_file_work_too() {
        let name = format!("sirtwist-test-{}", std::process::id());
        let socket = UnixDatagram::bind_addr(&SocketAddr::from_abstract_name(&name).unwrap()).unwrap();
        socket.set_nonblocking(true).unwrap();
        Systemd::at(OsStr::new(&format!("@{name}"))).unwrap().tell("READY=1");
        assert_eq!(heard(&socket), ["READY=1"]);
    }

    #[test]
    fn only_a_watched_process_has_a_limit() {
        let text = |s: &str| Some(OsString::from(s));
        let own = std::process::id().to_string();
        assert_eq!(limit(text("30000000"), text(&own)), Some(Duration::from_secs(30)));
        assert_eq!(limit(text("30000000"), None), Some(Duration::from_secs(30)));
        assert_eq!(limit(text("30000000"), text("1")), None);
        assert_eq!(limit(text("0"), None), None);
        assert_eq!(limit(None, None), None);
    }
}
