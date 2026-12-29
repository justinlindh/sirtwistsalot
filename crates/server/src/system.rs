//! The computer that the program runs on: its health, and restarting it.

use std::fmt::Display;
use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use rustix::process::{Signal, getpid, kill_process};
use twist_api::Problem;
use twist_machine::problem::problem;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    Restart,
    Reboot,
    Shutdown,
    Flash,
}

/// Carries out orders for the whole computer.
pub trait Control: Send + Sync {
    /// Blocks until the order has been given.
    fn order(&self, order: Order) -> Result<(), Problem>;
}

/// For any computer that isn't the machine's own. Refuses everything.
pub struct NoControl;

impl Control for NoControl {
    fn order(&self, _: Order) -> Result<(), Problem> {
        Err(problem(
            "mock_only",
            "This is the mock machine, so that button does nothing here.",
            "It works on the real machine.",
        ))
    }
}

/// The program for the Pico that came with this version.
const PICO_PROGRAM: &str = "/usr/lib/sirtwist/pico.elf";
/// Tells OpenOCD which of the Pi's pins the debug wires are on.
const PICO_WIRES: &str = "/usr/lib/sirtwist/pico.cfg";

/// Where the package keeps the programs for the touchscreen.
pub const SCREEN_PROGRAMS: &str = "/usr/lib/sirtwist";

/// Where a browser in the same network finds this computer, if it listens at `at`.
pub fn url(at: SocketAddr) -> String {
    let host = match rustix::system::uname().nodename().to_string_lossy().split('.').next() {
        Some(name) if !at.ip().is_loopback() && !name.is_empty() => format!("{name}.local"),
        _ if at.is_ipv6() => format!("[{}]", at.ip()),
        _ => at.ip().to_string(),
    };
    if at.port() == 80 { format!("http://{host}") } else { format!("http://{host}:{}", at.port()) }
}

/// The Raspberry Pi in the machine.
pub struct PiControl(());

impl PiControl {
    /// `None` on any other computer, so that a developer's own never restarts.
    pub fn here() -> Option<Self> {
        is_raspberry_pi().then_some(PiControl(()))
    }
}

fn is_raspberry_pi() -> bool {
    fs::read_to_string("/proc/device-tree/model").is_ok_and(|m| m.starts_with("Raspberry Pi"))
}

fn failed(what: &str, why: &dyn Display) -> Problem {
    tracing::error!("{what} failed: {why}");
    problem("order_failed", "That didn't work.", "Look at the log on the System page for the reason.")
}

fn run(program: &str, arguments: &[&str]) -> Result<(), Problem> {
    let output = Command::new(program).args(arguments).output().map_err(|e| failed(program, &e))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(failed(program, &String::from_utf8_lossy(&output.stderr)))
    }
}

impl Control for PiControl {
    fn order(&self, order: Order) -> Result<(), Problem> {
        match order {
            // Ends the program tidily, and systemd starts it again. That takes no permission.
            Order::Restart => kill_process(getpid(), Signal::TERM).map_err(|e| failed("ending", &e)),
            Order::Reboot => run("systemctl", &["--no-block", "reboot"]),
            Order::Shutdown => run("systemctl", &["--no-block", "poweroff"]),
            Order::Flash if !Path::new(PICO_PROGRAM).exists() => Err(problem(
                "no_firmware",
                "This version comes without a program for the Pico.",
                "Install the complete package, then try again.",
            )),
            Order::Flash => {
                let program = format!("program {PICO_PROGRAM} verify reset exit");
                run("openocd", &["-f", PICO_WIRES, "-c", &program])
            }
        }
    }
}

/// What can be measured on this computer.
#[derive(Clone, Copy)]
pub struct Vitals {
    started: Instant,
}

impl Vitals {
    pub fn start() -> Self {
        Vitals { started: Instant::now() }
    }

    pub fn uptime_s(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    /// Only of a Pi. Anything else would be misleading.
    pub fn temperature_c(&self) -> Option<f32> {
        let text =
            fs::read_to_string("/sys/class/thermal/thermal_zone0/temp").ok().filter(|_| is_raspberry_pi())?;
        text.trim().parse::<f32>().ok().map(|t| t / 1000.0)
    }

    /// True if the Pi has seen its supply sag, now or since it was started.
    pub fn power_warning(&self) -> bool {
        let text =
            fs::read_to_string("/sys/devices/platform/soc/soc:firmware/get_throttled").unwrap_or_default();
        u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).is_ok_and(|bits| bits & 0x1_0001 != 0)
    }

    pub fn free_bytes(&self, folder: &Path) -> u64 {
        rustix::fs::statvfs(folder).map_or(0, |s| s.f_bavail * s.f_frsize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_is_one_that_a_browser_can_open() {
        assert_eq!(url("127.0.0.1:8080".parse().unwrap()), "http://127.0.0.1:8080");
        assert_eq!(url("[::1]:80".parse().unwrap()), "http://[::1]");
        let all = url("0.0.0.0:80".parse().unwrap());
        assert!(all.starts_with("http://") && all.ends_with(".local"), "{all}");
        assert!(url("0.0.0.0:8080".parse().unwrap()).ends_with(".local:8080"));
    }
}
