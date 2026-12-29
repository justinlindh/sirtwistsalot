//! Text for C, and numbers in words. The same forms as on the web page.
use core::fmt::Write;

use heapless::String;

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
