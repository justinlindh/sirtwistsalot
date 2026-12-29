//! Tells the touchscreen how the start goes on, before the `sirtwist` program runs.

use std::path::Path;
use std::process::ExitCode;

use twist_screen::Progress;
use twist_startup::{port, speaker};

const NOTE: &str = "/run/sirtwist-startup";

const USAGE: &str = "\
Tells the touchscreen what the Raspberry Pi does while the sirtwist program doesn't run.

Usage: sirtwist-startup [--note FILE] [--port DEVICE] COMMAND

  speak            Repeat the note about the present step, until it says `end`
  release          Write `end` into the note, and wait a moment until the port is free
  poweroff, halt   Say that the machine can be switched off
  reboot, kexec    Say that the Pi restarts

The last four are what systemd passes to programs in /usr/lib/systemd/system-shutdown.";

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let (mut note, mut port) = (NOTE.to_string(), port::PATH.to_string());
    let mut command = String::new();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--note" => note = arguments.next().unwrap_or_default(),
            "--port" => port = arguments.next().unwrap_or_default(),
            _ => command = argument,
        }
    }
    let (note, port) = (Path::new(&note), Path::new(&port));
    match command.as_str() {
        "speak" => speaker::speak(note, port),
        "release" => speaker::release(note),
        "poweroff" | "halt" => speaker::last_words(port, &Progress::SwitchOff),
        "reboot" | "kexec" => speaker::last_words(port, &Progress::Restarting),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
