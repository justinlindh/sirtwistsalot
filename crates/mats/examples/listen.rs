//! Prints what a real speed mat sends, from a serial port or from a sound input. It only ever reads.

use std::fs::File;
use std::io::{ErrorKind, Read, stdin};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use clap::Parser;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use twist_mats::sound::Listener;
use twist_mats::{Decoder, Found, Frame, Mat, Phase, port};

const WIRING: &str = "\
WITHOUT SOLDERING, THROUGH A SOUND INPUT
  A plain cable from the mat to the computer's line input (blue), or to a microphone input. Speed Stacks
  mats need a 2.5 mm to 3.5 mm one. Choose that input in the sound settings, at medium volume, with noise
  suppression off. A headset socket needs an adapter that splits off the microphone.
      listen --sound
      listen --sound plughw:1,0       (`arecord -l` lists the inputs)

WITH A USB SERIAL ADAPTER
  Tip is the signal, sleeve is ground, ring stays open. The signal is 0 V at rest and about 3 V when
  active, which is upside down for a TTL input.
  - RS-232 adapter with a 9-pin plug: expects it this way round. Tip to pin 2, sleeve to pin 5.
  - FTDI FT232R or FT-X: can turn it round itself. Set `invert_rxd=true` with ftdi_eeprom, or \"Invert RXD\"
    with FT_PROG. Tip to RXD, sleeve to GND. Set it back afterwards, since the chip remembers it.
  - Any other TTL adapter (CP2102, CH340, PL2303): one NPN transistor, such as a BC337.
      tip -- 10 k -- base, base -- 10 k -- ground, sleeve and emitter to GND,
      collector to RXD, and 10 k from there to the adapter's 3.3 V
      listen /dev/ttyUSB0             (your user has to be in the group uucp or dialout)

ON THE RASPBERRY PI 5
  The same transistor, with 3.3 V from pin 1 or 17, and any ground pin.
  First mat: collector to pin 29 (GPIO 5), `dtoverlay=uart2-pi5` in /boot/firmware/config.txt.
      listen /dev/ttyAMA2
  Second mat: collector to pin 21 (GPIO 9), `dtoverlay=uart3-pi5`.
      listen /dev/ttyAMA3";

/// Prints what a speed mat sends, frame by frame. Ctrl-C ends it.
#[derive(Parser)]
#[command(after_help = WIRING)]
struct Options {
    /// The serial port, such as /dev/ttyUSB0
    #[arg(required_unless_present = "sound")]
    port: Option<PathBuf>,
    /// Listen to a sound input instead, by its ALSA name. `-` reads 16-bit mono samples from standard input
    #[arg(long, value_name = "INPUT", num_args = 0..=1, default_missing_value = "default", conflicts_with = "port")]
    sound: Option<String>,
    /// Samples per second of the sound input
    #[arg(long, default_value_t = 48_000, value_parser = clap::value_parser!(u32).range(8000..=192_000))]
    rate: u32,
    /// Print repeated frames as well, and the bytes of each
    #[arg(long)]
    all: bool,
}

enum Heard {
    Bytes(Vec<u8>),
    /// From the sound input, read as it is and upside down, with the loudest sample from 0 to 1.
    Sound([Vec<u8>; 2], f32),
    Note(String),
}

type Heap = Sender<(Instant, Heard)>;

fn read_port(path: &Path, heap: &Heap) {
    let tell = |text: String| heap.send((Instant::now(), Heard::Note(text))).is_ok();
    let mut trouble: Option<ErrorKind> = None;
    loop {
        match port::open(path) {
            Ok(mut port) => {
                trouble = None;
                if !tell(format!("Listening on {}.", path.display())) || !follow_port(&mut port, heap) {
                    return;
                }
                if !tell(format!("{} is gone. Waiting for it to come back.", path.display())) {
                    return;
                }
            }
            Err(e) if trouble != Some(e.kind()) => {
                trouble = Some(e.kind());
                let more = match e.kind() {
                    ErrorKind::PermissionDenied => " Your user has to be in the group that owns it.",
                    _ => "",
                };
                if !tell(format!("{} can't be opened: {e}.{more} Trying again.", path.display())) {
                    return;
                }
            }
            Err(_) => {}
        }
        sleep(Duration::from_secs(1));
    }
}

/// Until the port is gone. False if nobody listens any more.
fn follow_port(port: &mut File, heap: &Heap) -> bool {
    let mut bytes = [0; 256];
    loop {
        let wait = Timespec { tv_sec: 1, tv_nsec: 0 };
        let ready = poll(&mut [PollFd::new(&*port, PollFlags::IN)], Some(&wait));
        if matches!(ready, Ok(0)) {
            continue;
        }
        match port.read(&mut bytes) {
            Ok(0) => return true,
            Ok(n) => {
                if heap.send((Instant::now(), Heard::Bytes(bytes[..n].to_vec()))).is_err() {
                    return false;
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(_) => return true,
        }
    }
}

fn read_sound(input: &str, rate: u32, heap: &Heap) {
    let tell = |text: String| drop(heap.send((Instant::now(), Heard::Note(text))));
    if input == "-" {
        return follow_sound(stdin(), rate, heap);
    }
    let rate_text = rate.to_string();
    let recording = Command::new("arecord")
        .args(["--quiet", "--device", input, "--file-type", "raw", "--format", "S16_LE"])
        .args(["--channels", "1", "--rate", &rate_text])
        .stdout(Stdio::piped())
        .spawn();
    match recording {
        Ok(mut recording) => {
            tell(format!("Listening to the sound input `{input}`."));
            if let Some(samples) = recording.stdout.take() {
                follow_sound(samples, rate, heap);
            }
            let _ = recording.kill();
            let _ = recording.wait();
            tell("The sound input has ended.".into());
        }
        Err(e) => tell(format!("arecord can't be started: {e}. It comes with the package alsa-utils.")),
    }
}

fn follow_sound(mut samples: impl Read, rate: u32, heap: &Heap) {
    let mut listeners = [Listener::new(rate, false), Listener::new(rate, true)];
    let mut held = Vec::new();
    let mut bytes = [0; 2048];
    while let Ok(n @ 1..) = samples.read(&mut bytes) {
        held.extend_from_slice(&bytes[..n]);
        let whole = held.len() / 2 * 2;
        let (mut heard, mut loudest) = ([Vec::new(), Vec::new()], 0.0f32);
        for pair in held[..whole].as_chunks::<2>().0 {
            let sample = f32::from(i16::from_le_bytes(*pair)) / 32_768.0;
            loudest = loudest.max(sample.abs());
            for (listener, heard) in listeners.iter_mut().zip(&mut heard) {
                heard.extend(listener.hear(sample));
            }
        }
        held.drain(..whole);
        if heap.send((Instant::now(), Heard::Sound(heard, loudest))).is_err() {
            return;
        }
    }
}

fn clock(ms: u32, thousandths: bool) -> String {
    let (minutes, seconds, rest) = (ms / 60_000, ms / 1000 % 60, ms % 1000);
    match thousandths {
        true => format!("{minutes}:{seconds:02}.{rest:03}"),
        false => format!("{minutes}:{seconds:02}.{:02}", rest / 10),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}

/// Prints everything, and keeps count.
struct Printer {
    all: bool,
    mat: Mat,
    /// The last frame, when it came, and how many more there were of it.
    last: Option<(Frame, Duration, u32)>,
    strays: Vec<u8>,
    all_strays: usize,
    letters: Vec<u8>,
    frames: u32,
    /// Between frames that followed each other directly.
    gaps: (Duration, u32),
    times: u32,
}

impl Printer {
    fn line(at: Duration, text: &str) {
        println!("{:9.3}  {text}", at.as_secs_f64());
    }

    fn end_repeats(&mut self) {
        if let Some((_, _, more @ 1..)) = &mut self.last
            && !self.all
        {
            println!("{:9}  ... {more} more like it", "");
            *more = 0;
        }
    }

    fn end_strays(&mut self, at: Duration) {
        if !self.strays.is_empty() {
            self.end_repeats();
            Self::line(at, &format!("?  can't be read: {}", hex(&self.strays)));
            self.strays.clear();
        }
    }

    fn stray(&mut self, at: Duration, byte: u8) {
        self.strays.push(byte);
        self.all_strays += 1;
        if self.strays.len() >= 24 {
            self.end_strays(at);
        }
    }

    fn frame(&mut self, at: Duration, frame: Frame) {
        self.end_strays(at);
        self.frames += 1;
        let letter = frame.sign.letter();
        if !self.letters.contains(&letter) {
            self.letters.push(letter);
        }
        if let Some((_, before, _)) = self.last
            && at - before < Duration::from_millis(400)
        {
            self.gaps = (self.gaps.0 + (at - before), self.gaps.1 + 1);
        }
        let time = self.mat.hear(at, frame);
        let state = match self.mat.shown().map(|s| s.phase) {
            Some(Phase::Reset) => "reset",
            Some(Phase::Hands) => "hands on",
            Some(Phase::Ready) => "ready",
            Some(Phase::Running) => "running",
            Some(Phase::Stopped) => "stopped",
            None => "nothing there",
        };
        match &mut self.last {
            Some((last, before, more)) if *last == frame && !self.all => (*before, *more) = (at, *more + 1),
            _ => {
                self.end_repeats();
                self.last = Some((frame, at, 0));
                let shown = clock(frame.ms, frame.thousandths);
                let bytes = if self.all { hex(&frame.bytes()) } else { String::new() };
                let text = format!("'{}'  {shown:<9} {state:<10} {bytes}", letter as char);
                Self::line(at, text.trim_end());
            }
        }
        if let Some(time) = time {
            self.times += 1;
            self.end_repeats();
            println!("\n>>> TIME {}: {}", self.times, clock(time.ms, time.thousandths));
            self.summary();
        }
    }

    fn summary(&self) {
        let letters: Vec<String> = self.letters.iter().map(|l| format!("'{}'", *l as char)).collect();
        let every = (self.gaps.0 / self.gaps.1.max(1)).as_millis();
        println!(
            "    So far: {} frames, one every {every} ms, letters {}, {} bytes that can't be read.\n",
            self.frames,
            letters.join(" "),
            self.all_strays
        );
    }

    /// Nothing came for a moment.
    fn quiet(&mut self, at: Duration) {
        self.end_strays(at);
        let was_there = self.mat.shown().is_some();
        self.mat.pass(at);
        if was_there && self.mat.shown().is_none() {
            self.end_repeats();
            self.last = None;
            Self::line(at, "The mat has gone silent.");
        }
    }
}

fn print(heard: &Receiver<(Instant, Heard)>, all: bool, is_sound: bool) {
    let start = Instant::now();
    let mut printer = Printer {
        all,
        mat: Mat::new(),
        last: None,
        strays: Vec::new(),
        all_strays: 0,
        letters: Vec::new(),
        frames: 0,
        gaps: (Duration::ZERO, 0),
        times: 0,
    };
    // As it is, and upside down. A serial port has no second one.
    let mut decoders = [Decoder::new(), Decoder::new()];
    let mut way_up: Option<usize> = if is_sound { None } else { Some(0) };
    let mut loudest = 0.0f32;
    let mut hint = Duration::from_secs(5);
    loop {
        let (at, bytes) = match heard.recv_timeout(Duration::from_millis(200)) {
            Ok((at, Heard::Bytes(bytes))) => (at, [bytes, Vec::new()]),
            Ok((at, Heard::Sound(bytes, loud))) => {
                loudest = loudest.max(loud);
                (at, bytes)
            }
            Ok((at, Heard::Note(text))) => {
                printer.quiet(at - start);
                println!("{text}");
                continue;
            }
            Err(RecvTimeoutError::Timeout) => (Instant::now(), [Vec::new(), Vec::new()]),
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let at = at.saturating_duration_since(start);
        if bytes.iter().all(|b| b.is_empty()) {
            printer.quiet(at);
        }
        for (way, bytes) in bytes.iter().enumerate() {
            for byte in bytes {
                decoders[way].hear(*byte, |found| match found {
                    Found::Frame(frame) if way_up.is_none_or(|w| w == way) => {
                        if way_up.replace(way).is_none() {
                            println!("Found a mat{}.", if way == 1 { ", upside down" } else { "" });
                        }
                        printer.frame(at, frame);
                    }
                    Found::Stray(byte) if way_up == Some(way) => printer.stray(at, byte),
                    _ => {}
                });
            }
        }
        if printer.frames == 0 && at > hint {
            hint = at + Duration::from_secs(5);
            if is_sound {
                println!("No frames yet. The loudest sound was {:.0} % of the full range.", loudest * 100.0);
                loudest = 0.0;
            } else if printer.all_strays > 0 {
                println!("Bytes come, but no frames. Is the signal upside down? --help shows the wiring.");
            } else {
                println!("Nothing yet. Is the mat switched on?");
            }
        }
    }
    printer.end_repeats();
    if printer.frames > 0 {
        printer.summary();
    }
}

fn main() {
    let options = Options::parse();
    let (heap, heard) = channel();
    let is_sound = options.sound.is_some();
    spawn(move || match (&options.sound, &options.port) {
        (Some(input), _) => read_sound(input, options.rate, &heap),
        (None, Some(path)) => read_port(path, &heap),
        (None, None) => {}
    });
    print(&heard, options.all, is_sound);
}
