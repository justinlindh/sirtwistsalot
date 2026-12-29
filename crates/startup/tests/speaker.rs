//! Against a pretend serial port, on a clock that the tests move.

use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use tempfile::TempDir;
use twist_protocol::frame::Decoder;
use twist_screen::{Progress, Starting, Step, ToScreen};
use twist_startup::speaker::Speaker;

/// The screen's end of the wire, and the folder that stands for `/run` and `/dev`.
struct Desk {
    folder: TempDir,
    far: File,
    near: PathBuf,
    decoder: Decoder,
    now: Duration,
}

impl Desk {
    fn new() -> Desk {
        let far = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC).unwrap();
        grantpt(&far).unwrap();
        unlockpt(&far).unwrap();
        fcntl_setfl(&far, fcntl_getfl(&far).unwrap() | OFlags::NONBLOCK).unwrap();
        let near = ptsname(&far, Vec::new()).unwrap().into_string().unwrap().into();
        let folder = tempfile::tempdir().unwrap();
        Desk { folder, far: far.into(), near, decoder: Decoder::new(), now: Duration::ZERO }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn plug_in(&self) {
        symlink(&self.near, self.path("port")).unwrap();
    }

    fn note(&self, text: &str) {
        fs::write(self.path("note"), text).unwrap();
    }

    fn speaker(&self) -> Speaker {
        Speaker::new(&self.path("note"), &self.path("port"))
    }

    fn pass(&mut self, speaker: &mut Speaker, ms: u64) {
        for _ in 0..ms / 50 {
            assert!(speaker.step(self.now));
            self.now += Duration::from_millis(50);
        }
    }

    /// Everything that has come since the last time.
    fn heard(&mut self) -> Vec<Progress> {
        let mut bytes = [0; 4096];
        let mut all = Vec::new();
        loop {
            let n = match self.far.read(&mut bytes) {
                Ok(n) => n,
                // Nobody has the near end open, or it has nothing to say.
                Err(e) if e.kind() == ErrorKind::WouldBlock || e.raw_os_error() == Some(5) => return all,
                Err(e) => panic!("{e}"),
            };
            for frame in bytes[..n].iter().filter_map(|b| self.decoder.push::<ToScreen>(*b)) {
                match frame.unwrap().message {
                    ToScreen::Progress(progress) => all.push(progress),
                    other => panic!("{other:?}"),
                }
            }
        }
    }
}

fn card(about: &str) -> Progress {
    Progress::Starting(Starting::card(about))
}

fn program(about: &str) -> Progress {
    Progress::Starting(Starting::program(about))
}

#[test]
fn it_repeats_the_step_every_second_and_says_a_new_one_at_once() {
    let mut desk = Desk::new();
    desk.plug_in();
    let mut speaker = desk.speaker();
    desk.pass(&mut speaker, 3000);
    assert_eq!(desk.heard(), [card(""), card(""), card("")], "a Pi that speaks has a card to look after");
    desk.note("card\nChecking it.\n");
    desk.pass(&mut speaker, 50);
    assert_eq!(desk.heard(), [card("Checking it.")]);
    // Half a note changes nothing.
    desk.note("pro");
    desk.pass(&mut speaker, 1000);
    assert_eq!(desk.heard(), [card("Checking it.")]);
    desk.note("program\n");
    desk.pass(&mut speaker, 50);
    assert_eq!(desk.heard(), [program("")]);
    desk.note("end\n");
    assert!(!speaker.step(desk.now));
    assert_eq!(desk.heard(), []);
}

#[test]
fn the_port_may_come_late_and_go_away() {
    let mut desk = Desk::new();
    let mut speaker = desk.speaker();
    desk.note("program\n");
    desk.pass(&mut speaker, 5000);
    desk.plug_in();
    desk.pass(&mut speaker, 50);
    assert_eq!(desk.heard(), [program("")], "the first word doesn't wait for its turn");

    let (old, new) = (desk.path("port"), Desk::new());
    let mut near = File::options().write(true).open(&desk.near).unwrap();
    fs::remove_file(old).unwrap();
    desk.far = new.far;
    desk.near = new.near;
    // A program that another test is just starting may hold a copy of the port for a moment.
    while near.write(b" ").is_ok() {
        sleep(Duration::from_millis(1));
    }
    desk.pass(&mut speaker, 2000);
    desk.plug_in();
    desk.pass(&mut speaker, 1100);
    assert!(!desk.heard().is_empty());
}

/// The folders move to another root while the Pi starts.
#[test]
fn it_goes_on_after_its_folders_have_moved() {
    let mut desk = Desk::new();
    let (before, after) = (desk.path("before"), desk.path("after"));
    fs::create_dir(&before).unwrap();
    let mut speaker = Speaker::new(&before.join("note"), &before.join("port"));
    desk.pass(&mut speaker, 1000);
    fs::rename(&before, &after).unwrap();
    symlink(&desk.near, after.join("port")).unwrap();
    fs::write(after.join("note"), "program\n").unwrap();
    desk.pass(&mut speaker, 50);
    assert_eq!(desk.heard(), [program("")]);
}

#[test]
fn a_screen_that_reads_nothing_holds_nobody_up() {
    let mut desk = Desk::new();
    desk.plug_in();
    let mut speaker = desk.speaker();
    let began = Instant::now();
    // Far more than the port keeps.
    for i in 0..3000 {
        desk.note(&format!("card\nNumber {i}, with a good number of words.\n"));
        desk.pass(&mut speaker, 50);
    }
    assert!(began.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_program_that_never_comes_is_in_trouble() {
    let mut desk = Desk::new();
    desk.plug_in();
    let mut speaker = desk.speaker();
    desk.note("card\n");
    desk.pass(&mut speaker, 300_000);
    assert!(desk.heard().iter().all(|p| *p == card("")), "a repair may take long");
    desk.note("program\n");
    desk.pass(&mut speaker, 60_000);
    assert!(desk.heard().iter().all(|p| *p == program("")));
    desk.pass(&mut speaker, 1000);
    let heard = desk.heard();
    let Some(Progress::Starting(Starting { program: Step::Trouble, trouble: Some(trouble), .. })) =
        heard.last()
    else {
        panic!("{heard:?}")
    };
    assert_eq!(trouble.message, "The program isn't starting.");
    assert!(trouble.fix.ends_with("install it again."), "it fits");
}

// The program itself

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn command(note: &Path, port: &Path, what: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sirtwist-startup"));
    command.arg("--note").arg(note).arg("--port").arg(port).arg(what);
    command
}

#[test]
fn release_ends_the_one_that_speaks() {
    let mut desk = Desk::new();
    desk.plug_in();
    let (note, port) = (desk.path("note"), desk.path("port"));
    // With nobody there, it returns at once.
    assert!(command(&note, &port, "release").status().unwrap().success());
    fs::remove_file(&note).unwrap();

    let mut speaks = Running(command(&note, &port, "speak").spawn().unwrap());
    let began = Instant::now();
    while desk.heard().is_empty() {
        assert!(began.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(command(&note, &port, "release").status().unwrap().success());
    let began = Instant::now();
    while speaks.0.try_wait().unwrap().is_none() {
        assert!(began.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_last_words_say_what_comes() {
    let mut desk = Desk::new();
    desk.plug_in();
    let (note, port) = (desk.path("note"), desk.path("port"));
    // The far end forgets everything once nobody has the near one open.
    let _open = twist_startup::port::open(&port).unwrap();
    for (what, words) in [
        ("poweroff", Progress::SwitchOff),
        ("halt", Progress::SwitchOff),
        ("reboot", Progress::Restarting),
        ("kexec", Progress::Restarting),
    ] {
        assert!(command(&note, &port, what).status().unwrap().success());
        assert_eq!(desk.heard(), vec![words; 3]);
        assert!(command(&note, &desk.path("nothing"), what).status().unwrap().success());
    }
    assert_eq!(command(&note, &port, "").output().unwrap().status.code(), Some(2));
}
