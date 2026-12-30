//! OpenOCD, which writes the Pico's program over its debug wires, and the wire to its RUN pin.

use std::fs;
use std::io::{self, BufRead, BufReader, ErrorKind};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use gpiocdev::line::{Bias, Drive, Value};

/// What came of writing the program. All of these take the Pico out of its reset again, if they can.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    /// It has the program now, and it was compared.
    Done,
    /// It had this program already.
    Already,
    /// The debug wires reach no Pico. Nothing was written.
    Unreachable,
    /// The Pico was reached, but doesn't have the whole program now.
    Failed,
    /// OpenOCD isn't installed.
    NoTool,
}

/// Ways to the Pico besides its serial line. All of them block.
pub trait Tools: Send + Sync {
    /// The version of the program that `write` writes. `None` without one.
    fn version(&self) -> Option<String>;

    /// Restarts the Pico over its RUN pin.
    fn reset(&self) -> Result<(), String>;

    /// Compares the program, and writes it if it differs. Calls `begins` as soon as the old one is lost.
    fn write(&self, begins: &(dyn Fn() + Sync)) -> Written;
}

/// The Pi's pin 16. A resistor pulls the Pico's RUN up, so nothing here may ever drive it high.
const RUN: u32 = 23;
/// The chip that has the pins of the Pi's header.
const HEADER: &str = "pinctrl-rp1";
const PULSE: Duration = Duration::from_millis(20);
/// Writing everything takes a few seconds.
const LONGEST: Duration = Duration::from_secs(60);

/// The real ones.
pub struct OpenOcd {
    /// The command, with whatever comes before the options.
    pub command: Vec<String>,
    /// With the program in two parts, its version, and `pico.cfg`, which knows the wires.
    pub folder: PathBuf,
}

impl OpenOcd {
    pub fn here() -> Self {
        OpenOcd { command: vec!["openocd".into()], folder: "/usr/lib/sirtwist".into() }
    }
}

impl Tools for OpenOcd {
    fn version(&self) -> Option<String> {
        let has = |name| self.folder.join(name).exists();
        let version = fs::read_to_string(self.folder.join("pico.version")).ok()?.trim().to_owned();
        (!version.is_empty() && has("pico-start.bin") && has("pico-rest.bin")).then_some(version)
    }

    fn reset(&self) -> Result<(), String> {
        pull_run().map_err(|e| e.to_string())
    }

    fn write(&self, begins: &(dyn Fn() + Sync)) -> Written {
        let mut command = Command::new(&self.command[0]);
        command.args(&self.command[1..]);
        command.arg("-f").arg(self.folder.join("pico.cfg"));
        command.arg("-c").arg(format!("flash_pico {}", self.folder.display()));
        let (ended_well, said) = match run(command, begins) {
            Ok(ended) => ended,
            Err(e) if e.kind() == ErrorKind::NotFound => return Written::NoTool,
            Err(e) => (false, e.to_string()),
        };
        let has = |what: &str| said.lines().any(|line| line.starts_with(&format!("pico: {what}")));
        let result = match () {
            () if ended_well && has("written") => Written::Done,
            () if ended_well && has("right already") => Written::Already,
            () if has("reached") => Written::Failed,
            () => Written::Unreachable,
        };
        if matches!(result, Written::Failed | Written::Unreachable) {
            let lines: Vec<&str> = said.lines().collect();
            tracing::debug!("OpenOCD: {}", lines[lines.len().saturating_sub(12)..].join(" | "));
        }
        result
    }
}

/// Whether it ended well within its time, and all it said.
fn run(mut command: Command, begins: &(dyn Fn() + Sync)) -> io::Result<(bool, String)> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
    let said = child.stderr.take();
    thread::scope(|scope| {
        // It says more than fits into a pipe that nobody empties.
        let reader = scope.spawn(move || {
            let mut text = String::new();
            let mut lines = said.map(|said| BufReader::new(said).split(b'\n'));
            while let Some(Ok(line)) = lines.as_mut().and_then(Iterator::next) {
                let line = String::from_utf8_lossy(&line);
                if line.starts_with("pico: writing") {
                    begins();
                }
                text.push_str(&line);
                text.push('\n');
            }
            text
        });
        let since = Instant::now();
        let ended = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if since.elapsed() <= LONGEST => thread::sleep(Duration::from_millis(20)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        Ok((ended, reader.join().unwrap_or_default()))
    })
}

/// Low for a moment. Before and after that the pin only listens, also when the program ends in between: then the
/// Pico waits in its reset until this comes round again.
fn pull_run() -> anyhow::Result<()> {
    let chip = gpiocdev::chip::chips()?
        .into_iter()
        .find(|path| {
            let info = gpiocdev::chip::Chip::from_path(path).and_then(|chip| chip.info());
            info.is_ok_and(|info| info.label == HEADER)
        })
        .ok_or_else(|| anyhow::anyhow!("this computer has no pins of a Raspberry Pi 5"))?;
    let pin = gpiocdev::Request::builder()
        .on_chip(chip)
        .with_consumer("sirtwist")
        .with_line(RUN)
        .as_input()
        .with_bias(Bias::Disabled)
        .request()?;
    let listening = pin.config();
    let mut low = pin.config();
    low.as_output(Value::Inactive).with_drive(Drive::OpenDrain);
    pin.reconfigure(&low)?;
    thread::sleep(PULSE);
    // A pin that is given back keeps what it was last told.
    pin.reconfigure(&listening)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// A folder like the package's, and a pretend OpenOCD that does this.
    fn openocd(script: &str) -> (OpenOcd, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        for (name, text) in
            [("pico.version", "g1\n"), ("pico-start.bin", "1"), ("pico-rest.bin", "2"), ("openocd", script)]
        {
            fs::write(folder.path().join(name), text).unwrap();
        }
        let command = vec!["sh".into(), folder.path().join("openocd").display().to_string()];
        (OpenOcd { command, folder: folder.path().into() }, folder)
    }

    #[test]
    fn what_openocd_says_decides() {
        for (script, result) in [
            ("echo 'pico: reached\npico: writing\npico: written' >&2", Written::Done),
            ("echo 'pico: reached\npico: right already' >&2", Written::Already),
            ("echo 'pico: reached\npico: writing\npico: failed, broken' >&2; exit 1", Written::Failed),
            // It died before the end.
            ("echo 'pico: reached\npico: writing\npico: written' >&2; exit 1", Written::Failed),
            ("echo 'Error connecting DP: cannot read IDR' >&2; exit 1", Written::Unreachable),
            ("exit 1", Written::Unreachable),
            // Far more than a pipe holds.
            ("yes 'Info : word' | head -n 20000 >&2; echo 'pico: written' >&2", Written::Done),
        ] {
            assert_eq!(openocd(script).0.write(&|| ()), result, "{script}");
        }
        let missing = OpenOcd { command: vec!["/no/such/openocd".into()], folder: "/".into() };
        assert_eq!(missing.write(&|| ()), Written::NoTool);
    }

    #[test]
    fn it_is_told_where_the_program_is() {
        let (tools, folder) = openocd("echo \"$@\" > \"$(dirname \"$0\")/told\"");
        tools.write(&|| ());
        let folder = folder.path().display();
        let told = fs::read_to_string(Path::new(&folder.to_string()).join("told")).unwrap();
        assert_eq!(told, format!("-f {folder}/pico.cfg -c flash_pico {folder}\n"));
    }

    #[test]
    fn a_package_without_the_whole_program_has_none() {
        let (tools, folder) = openocd("");
        assert_eq!(tools.version().as_deref(), Some("g1"));
        fs::remove_file(folder.path().join("pico-rest.bin")).unwrap();
        assert_eq!(tools.version(), None);
    }
}
