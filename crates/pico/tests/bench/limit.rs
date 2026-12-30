//! Ends a test program that runs on and on, even if nobody is left who waits for it.

use std::io::Write;
use std::sync::Once;
use std::time::Duration;

/// The whole program gets this long from the first call on.
pub fn minutes(minutes: u64) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(60 * minutes));
            // The test harness would keep what `eprintln!` says to itself.
            let _ =
                writeln!(std::io::stderr(), "These tests took longer than {minutes} minutes and were ended.");
            std::process::exit(101);
        });
    });
}
