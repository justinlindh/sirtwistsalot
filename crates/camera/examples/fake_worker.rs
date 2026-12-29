//! A worker whose camera is made up, for the tests of the program's side. The name of the socket says how it
//! behaves.
//!
//! Its sensor is like the real one: settings count three frames late, rows are exposed one after the other, and
//! each row collects light only while the lamp is on. The lamp's switch is a file with a line for each change:
//! the time in nanoseconds, and `on` or `off`.

use std::collections::VecDeque;
use std::sync::mpsc;
use std::time::Duration;

use twist_camera::shots::{READOUT_US, Settings, Taken, Turns};
use twist_camera::wire::{self, FromWorker, HEIGHT, ToWorker, WIDTH, now_ns};
use twist_camera::worker::{Ends, FIRST, Pixels, Worker};

fn lamp() -> Vec<(u64, bool)> {
    let file = std::env::var("FAKE_LAMP").ok().and_then(|path| std::fs::read_to_string(path).ok());
    let line = |line: &str| {
        let (at, state) = line.split_once(' ')?;
        Some((at.parse().ok()?, state == "on"))
    };
    file.unwrap_or_default().lines().filter_map(line).collect()
}

/// For how long the lamp was on in a time.
fn lit(lamp: &[(u64, bool)], from: u64, to: u64) -> u64 {
    let ends = lamp.iter().skip(1).map(|(at, _)| *at).chain([u64::MAX]);
    let on = lamp.iter().zip(ends).filter(|((_, on), _)| *on);
    on.map(|((start, _), end)| end.min(to).saturating_sub((*start).max(from))).sum()
}

/// Each row's level is how much of its exposure had light, up to 200. The columns on the left say which exposure
/// it is, and those on the right whether the picture was turned.
fn draw(taken: &Taken, turned: bool, into: &mut [u8]) {
    let lamp = lamp();
    let row_ns = u64::from(READOUT_US) * 1000 / HEIGHT as u64;
    for (y, row) in into.chunks_mut(WIDTH * 3).enumerate() {
        let to = taken.sent_ns + y as u64 * row_ns;
        let from = to - u64::from(taken.exposure_us) * 1000;
        row.fill((200 * lit(&lamp, from, to) / (to - from)) as u8);
        row[..30].fill((taken.exposure_us / 200) as u8);
        row[WIDTH * 3 - 30..].fill(if turned { 255 } else { 0 });
    }
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let socket = args.iter().position(|a| a == "--socket").map(|i| args[i + 1].clone()).unwrap_or_default();
    let turned = args.iter().any(|a| a == "--upside-down");
    let ends = Ends::of_this_program()?;
    // Whatever is printed must not end up in a picture.
    println!("[1:23] [4] WARN made-up trouble");
    let mut socket_in = ends.socket.try_clone()?;
    let mut worker = Worker::new(ends);
    // There only from the second time on.
    let first_time =
        || std::fs::File::create_new(std::env::var("FAKE_LAMP").unwrap_or_default() + &socket).is_ok();
    if socket.contains("none") || (socket.contains("later") && first_time()) {
        return worker.say(&FromWorker::NoCamera(vec!["another".into()]));
    }
    worker.say(&FromWorker::Started("made up".into()))?;

    let (heard, hears) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok((message, _)) = wire::read::<ToWorker>(&mut socket_in) {
            let _ = heard.send(message);
        }
        std::process::exit(0);
    });
    let mut turns = Turns::default();
    let mut asked: VecDeque<Settings> = VecDeque::from([FIRST; 3]);
    let mut exposures: VecDeque<u32> = VecDeque::from([10_000; 3]);
    let mut sent_ns = now_ns();
    let mut bytes = vec![0; WIDTH * HEIGHT * 3];
    for count in 0u64.. {
        hears.try_iter().for_each(|message| worker.hear(message));
        let now = *worker.settings();
        asked.push_back(now);
        exposures.push_back(now.time_us(turns.take()));
        let (settings, exposure_us) = (asked.pop_front().unwrap(), exposures.pop_front().unwrap());
        sent_ns += u64::from(settings.frame_us()) * 1000;
        let done = sent_ns + u64::from(READOUT_US) * 1000 + 3_000_000;
        std::thread::sleep(Duration::from_nanos(done.saturating_sub(now_ns())));
        if socket.contains("stops") && count == 15 {
            std::thread::sleep(Duration::from_secs(1000));
        }
        if socket.contains("ends") && count == 15 {
            std::process::exit(3);
        }
        if socket.contains("loses") && count % 5 == 2 {
            continue;
        }
        let exposure_us = if socket.contains("stubborn") { 7000 } else { exposure_us };
        let taken = Taken { sent_ns, exposure_us, gain: settings.real_gain(), focus: Some(settings.focus) };
        draw(&taken, turned, &mut bytes);
        // A slow computer hands them over late.
        if socket.contains("slow") {
            std::thread::sleep(Duration::from_millis(15));
        }
        worker.frame(taken, Pixels { bytes: &bytes, stride: WIDTH * 3, step: 3 })?;
    }
    Ok(())
}
