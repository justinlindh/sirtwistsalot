//! The computer that the program runs on: its health, and restarting it.

use std::fmt::Display;
use std::fs;
use std::io::Read;
use std::net::SocketAddr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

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

/// How long systemd may take to say how the system is, before it's told to stop.
const BEFORE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum System {
    Runs,
    Stops,
    /// It can't be reached, or doesn't know.
    Silent,
}

/// The Raspberry Pi in the machine.
pub struct PiControl {
    /// The command that talks to systemd. Tests have another one.
    systemctl: &'static [&'static str],
    /// How long it may take to say whether the Pi is going down. The program ends soon after such an order,
    /// and the page has to have its answer by then.
    patience: Duration,
}

impl PiControl {
    /// `None` on any other computer, so that a developer's own never restarts.
    pub fn here() -> Option<Self> {
        let patience = Duration::from_millis(200);
        is_raspberry_pi().then_some(PiControl { systemctl: &["systemctl"], patience })
    }
}

pub fn is_raspberry_pi() -> bool {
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

impl PiControl {
    fn systemctl(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(self.systemctl[0]);
        // Its messages end up in the log, next to English ones.
        command.args(&self.systemctl[1..]).args(arguments).env("LC_ALL", "C");
        command
    }

    /// Lets the Pi restart or shut down.
    fn end(&self, how: &str) -> Result<(), Problem> {
        let before = self.system(BEFORE);
        let output = self.systemctl(&["--no-block", how]).output().map_err(|e| failed("systemctl", &e))?;
        if output.status.success() {
            return Ok(());
        }
        let why = String::from_utf8_lossy(&output.stderr);
        // Going down can be quicker than the answer, and closes the connection that it would come over. That
        // has many names, so what counts is how the system is now. While it stops, it may not answer at all.
        let goes_down = match self.system(self.patience) {
            System::Stops => true,
            System::Silent => before == System::Runs,
            System::Runs => false,
        };
        if goes_down {
            tracing::info!("the Pi went down before systemctl had its answer: {}", why.trim());
            return Ok(());
        }
        Err(failed("systemctl", &why))
    }

    /// What systemd says about the whole system, if it answers in time.
    fn system(&self, patience: Duration) -> System {
        let mut command = self.systemctl(&["is-system-running"]);
        let Ok(mut asked) = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
            return System::Silent;
        };
        let since = Instant::now();
        while matches!(asked.try_wait(), Ok(None)) {
            if since.elapsed() > patience {
                let _ = asked.kill();
                let _ = asked.wait();
                return System::Silent;
            }
            sleep(Duration::from_millis(5));
        }
        let mut state = String::new();
        let _ = asked.stdout.take().map(|mut out| out.read_to_string(&mut state));
        match state.trim() {
            "stopping" => System::Stops,
            "initializing" | "starting" | "running" | "degraded" | "maintenance" => System::Runs,
            _ => System::Silent,
        }
    }
}

impl Control for PiControl {
    fn order(&self, order: Order) -> Result<(), Problem> {
        match order {
            // Ends the program tidily, and systemd starts it again. That takes no permission.
            Order::Restart => kill_process(getpid(), Signal::TERM).map_err(|e| failed("ending", &e)),
            Order::Reboot => self.end("reboot"),
            Order::Shutdown => self.end("poweroff"),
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

    /// Some of what it says when the system stops so quickly that its connection is closed first.
    const CUT_OFF: [&str; 5] = [
        "Call to PowerOff failed: Connection reset by peer",
        "Failed to start poweroff.target: Transport endpoint is not connected",
        "Call to PowerOff failed: Message recipient disconnected from message bus without replying",
        "Failed to start poweroff.target: Refusing activation, D-Bus is shutting down.",
        "Words that nobody has seen yet",
    ];
    const DOWN: [&str; 5] =
        ["echo stopping; exit 1", "echo offline; exit 1", "echo unknown; exit 1", "exit 1", "exec sleep 60"];

    /// A stand-in for `systemctl`. The scripts are for an order, and for how the system is before and after it.
    fn pi(order: &str, before: &str, after: &str) -> (PiControl, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let given = folder.path().join("given").display().to_string();
        let script = format!(
            "case $1 in is-system-running) if [ -e {given} ]; then {after}; else {before}; fi;; \
             *) touch {given}; {order};; esac"
        );
        let command = vec!["sh", "-c", script.leak(), "systemctl"];
        // Long enough for a busy computer, unless no answer is what the test is about.
        let patience = Duration::from_millis(if after.contains("sleep") { 20 } else { 20_000 });
        (PiControl { systemctl: command.leak(), patience }, folder)
    }

    fn failing(why: &str) -> String {
        format!("echo '{why}' >&2; exit 1")
    }

    #[test]
    fn a_pi_that_is_already_going_down_has_obeyed() {
        for why in CUT_OFF {
            for after in DOWN {
                for order in [Order::Shutdown, Order::Reboot] {
                    let (pi, _folder) = pi(&failing(why), "echo running", after);
                    assert!(pi.order(order).is_ok(), "{why}, then {after}");
                }
            }
        }
        // Somebody else was quicker.
        let (pi, _folder) = pi(&failing(CUT_OFF[0]), "echo stopping; exit 1", "echo stopping; exit 1");
        assert!(pi.order(Order::Shutdown).is_ok());
    }

    #[test]
    fn a_real_failure_is_told() {
        let refused = "Call to PowerOff failed: Interactive authentication required.";
        let unreachable = "Failed to connect to bus: No such file or directory";
        for (order, before, after) in [
            (failing(refused), "echo running", "echo running"),
            (failing(refused), "echo degraded; exit 1", "echo degraded; exit 1"),
            ("exit 1".into(), "echo running", "echo running"),
            // The connection was lost, but nothing goes down.
            (failing(CUT_OFF[0]), "echo running", "echo running"),
            (failing(CUT_OFF[2]), "echo running", "echo degraded; exit 1"),
            // Systemd couldn't be reached in the first place, so its silence says nothing.
            (failing(unreachable), "echo offline; exit 1", "echo offline; exit 1"),
            (failing(unreachable), "exit 1", "exit 1"),
        ] {
            let (pi, _folder) = pi(&order, before, after);
            let told = pi.order(Order::Shutdown).unwrap_err();
            assert_eq!(told.code, "order_failed", "{order}, {before}, {after}");
        }
        let missing = PiControl { systemctl: &["/no/such/systemctl"], patience: BEFORE };
        assert_eq!(missing.order(Order::Reboot).unwrap_err().code, "order_failed");
    }

    #[test]
    fn orders_reach_systemd() {
        for (order, how) in [(Order::Shutdown, "poweroff"), (Order::Reboot, "reboot")] {
            let (pi, _folder) = pi(&format!("[ \"$*\" = '--no-block {how}' ]"), "exit 1", "exit 1");
            assert!(pi.order(order).is_ok());
        }
    }

    #[test]
    fn the_address_is_one_that_a_browser_can_open() {
        assert_eq!(url("127.0.0.1:8080".parse().unwrap()), "http://127.0.0.1:8080");
        assert_eq!(url("[::1]:80".parse().unwrap()), "http://[::1]");
        let all = url("0.0.0.0:80".parse().unwrap());
        assert!(all.starts_with("http://") && all.ends_with(".local"), "{all}");
        assert!(url("0.0.0.0:8080".parse().unwrap()).ends_with(".local:8080"));
    }
}
