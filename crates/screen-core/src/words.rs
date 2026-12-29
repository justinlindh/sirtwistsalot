//! Text for C, and numbers in words. The same forms as on the web page.
use core::fmt::Write;

use heapless::String;
use twist_screen::{Clock, Near};

/// Copies text into a buffer that ends in a zero, and cuts it at a letter if it is too long. Signs that
/// would upset the drawing become spaces.
pub fn copy(into: &mut [u8], text: &str) {
    join(into, &[text]);
}

/// The same with a text in pieces.
pub fn join(into: &mut [u8], pieces: &[&str]) {
    let mut at = 0;
    for c in pieces.iter().flat_map(|p| p.chars()) {
        let c = if c.is_control() { ' ' } else { c };
        // The last byte is for the zero.
        if at + c.len_utf8() >= into.len() {
            break;
        }
        at += c.encode_utf8(&mut into[at..]).len();
    }
    if let Some(rest) = into.get_mut(at..) {
        rest.fill(0);
    }
}

/// Such as `12.34 s` or `2 min 5 s`, with a space that doesn't break. A dash if there is none.
pub fn time(ms: Option<u32>) -> String<24> {
    let mut out = String::new();
    // The longest time is far shorter than the text's room.
    let _ = match ms {
        None => write!(out, "\u{2013}"),
        Some(ms) if ms < 60_000 => {
            let hundredths = (ms + 5) / 10;
            write!(out, "{}.{:02}\u{a0}s", hundredths / 100, hundredths % 100)
        }
        Some(ms) => {
            let s = ms / 1000 + u32::from(ms % 1000 >= 500);
            write!(out, "{}\u{a0}min {}\u{a0}s", s / 60, s % 60)
        }
    };
    out
}

/// Such as `24.31` or `1:02.45`, for a timer. Cut and not rounded, as at competitions.
pub fn digits(ms: u64) -> String<16> {
    let mut out = String::new();
    let (s, hundredths) = (ms / 1000, ms % 1000 / 10);
    // The longest time is far shorter than the text's room.
    let _ = match s / 60 {
        0 => write!(out, "{s}.{hundredths:02}"),
        minutes => write!(out, "{minutes}:{:02}.{hundredths:02}", s % 60),
    };
    out
}

/// The same with only as many digits as are known, such as `~18.4`.
pub fn nearly(ms: u32, near: Near) -> String<17> {
    let digits = digits(ms.into());
    let cut = match near {
        Near::Exact => 0,
        Near::Tenths => 1,
        Near::Seconds => 3,
    };
    let mut out = String::new();
    let sign = if cut > 0 { "~" } else { "" };
    let _ = write!(out, "{sign}{}", &digits[..digits.len() - cut]);
    out
}

/// A person's time, such as `24.31 s` or `1:02.45`. Hundredths count there, however long it took.
pub fn by_hand(ms: Option<u32>) -> String<24> {
    let mut out = String::new();
    let _ = match ms {
        None => write!(out, "\u{2013}"),
        Some(ms) if ms < 60_000 => write!(out, "{}\u{a0}s", digits(ms.into())),
        Some(ms) => write!(out, "{}", digits(ms.into())),
    };
    out
}

/// Such as `Average of 5: 24.31, of 12: 25.02, best: 20.11`, as far as there are any.
pub fn averages(into: &mut [u8], of_5: Option<u32>, of_12: Option<u32>, best: Option<u32>) {
    let mut line = String::<96>::new();
    for (name, ms) in [("Average of 5", of_5), ("of 12", of_12), ("best", best)] {
        let Some(ms) = ms else { continue };
        let _ = match line.is_empty() {
            true if name == "best" => write!(line, "Best: {}", digits(ms.into())),
            true => write!(line, "{name}: {}", digits(ms.into())),
            false => write!(line, ", {name}: {}", digits(ms.into())),
        };
    }
    copy(into, &line);
}

/// Such as `21:49`, or `9:49` where people count up to twelve. Nothing for a time that no day has.
pub fn clock(clock: Clock) -> String<8> {
    let mut out = String::new();
    let (hour, minute) = (clock.minute / 60, clock.minute % 60);
    let hour = match hour {
        24.. => return out,
        _ if clock.twelve => (hour + 11) % 12 + 1,
        _ => hour,
    };
    let _ = write!(out, "{hour}:{minute:02}");
    out
}

/// What to say about a person's time. `machine` is its time for the same scramble.
pub fn verdict(into: &mut [u8], ms: u32, machine: Option<u32>, is_best: bool) {
    if ms < crate::timer::SHORTEST_MS {
        return copy(into, "Too quick to count.");
    }
    let mut how = String::<48>::new();
    if let Some(machine) = machine {
        let tenths = u64::from(ms) * 10 / u64::from(machine.max(1));
        let _ = match tenths {
            _ if ms <= machine => write!(how, "You beat the machine!"),
            ..11 => write!(how, "So close! The machine was just ahead."),
            11..20 => write!(how, "Close! The machine was {}.{} times as fast.", tenths / 10, tenths % 10),
            _ => write!(how, "The machine was {} times as fast.", tenths / 10),
        };
    }
    let best = match (is_best, how.is_empty()) {
        (true, true) => "Your best so far!",
        (true, false) => "Your best so far! ",
        _ => "",
    };
    join(into, &[best, &how]);
}
