//! Turns messages between JSON and the bytes of the wire, for tests in other languages that play the Pi.
//!
//! Each line of input is a message to the screen as JSON, or `<` and bytes from the screen in hex. Each line
//! of output is `>` and a frame in hex, or a message from the screen as `{"seq": …, "message": …}`.
use std::io::{BufRead, Write, stdin, stdout};

use serde_json::json;
use twist_protocol::frame::{Decoder, encode};
use twist_screen::{FromScreen, ToScreen};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut decoder = Decoder::new();
    let mut seq = 0u16;
    for line in stdin().lock().lines() {
        let line = line?;
        let mut out = stdout().lock();
        if let Some(hex) = line.strip_prefix('<') {
            for pair in hex.as_bytes().chunks(2) {
                let byte = u8::from_str_radix(std::str::from_utf8(pair)?, 16)?;
                match decoder.push::<FromScreen>(byte) {
                    Some(Ok(f)) => writeln!(out, "{}", json!({ "seq": f.seq, "message": f.message }))?,
                    Some(Err(e)) => writeln!(out, "{}", json!({ "error": format!("{e:?}") }))?,
                    None => {}
                }
            }
        } else {
            let message: ToScreen = serde_json::from_str(&line)?;
            seq = seq.wrapping_add(1);
            let frame = encode(seq, &message).map_err(|e| format!("{e:?}"))?;
            writeln!(out, ">{}", frame.iter().map(|b| format!("{b:02x}")).collect::<String>())?;
        }
        out.flush()?;
    }
    Ok(())
}
