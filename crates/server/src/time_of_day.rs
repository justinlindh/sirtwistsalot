//! The time on the wall, for the touchscreen, which has no clock of its own.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use chrono::{Local, Timelike};
use twist_screen::Clock;

/// The Pi's clock stops without power, and is right only once a network has set it. Until then this looks
/// again after each pause.
const PAUSE: Duration = Duration::from_secs(30);
/// systemd's own service leaves this file once it has set the clock.
const SET: &str = "/run/systemd/timesync/synchronized";
const ZONE: &str = "/etc/localtime";
const ZONES: &str = "/usr/share/zoneinfo";
/// Countries where people mostly count the hours up to twelve.
const TWELVE: [&str; 11] = ["US", "CA", "AU", "NZ", "PH", "IN", "PK", "BD", "EG", "SA", "CO"];

pub struct TimeOfDay {
    known: AtomicBool,
    /// The last zone that was looked up.
    zone: Mutex<Option<(PathBuf, bool)>>,
}

impl TimeOfDay {
    /// `trusted` is for any computer that is sure to know the time, unlike the machine's own.
    pub fn start(trusted: bool) -> std::sync::Arc<Self> {
        let time = std::sync::Arc::new(TimeOfDay { known: trusted.into(), zone: Mutex::default() });
        let looked_after = std::sync::Arc::downgrade(&time);
        std::thread::spawn(move || {
            while let Some(time) = looked_after.upgrade().filter(|t| !t.known.load(Relaxed)) {
                time.known.store(is_set(), Relaxed);
                drop(time);
                std::thread::sleep(PAUSE);
            }
        });
        time
    }

    /// In the time zone of this computer. `None` while its clock may be wrong.
    pub fn now(&self) -> Option<Clock> {
        self.known.load(Relaxed).then(|| {
            let now = Local::now();
            let minute = (now.hour() * 60 + now.minute()) as u16;
            Clock { minute, twelve: self.counts_to_twelve() }
        })
    }

    fn counts_to_twelve(&self) -> bool {
        let Ok(zone) = std::fs::read_link(ZONE) else { return false };
        let mut last = self.zone.lock().unwrap_or_else(|e| e.into_inner());
        match &*last {
            Some((known, twelve)) if *known == zone => *twelve,
            _ => {
                let table = std::fs::read_to_string(Path::new(ZONES).join("zone.tab")).unwrap_or_default();
                let twelve = is_twelve(&zone.to_string_lossy(), &table);
                *last = Some((zone, twelve));
                twelve
            }
        }
    }
}

fn is_set() -> bool {
    Path::new(SET).exists()
        // For any other service that sets clocks.
        || Command::new("timedatectl")
            .args(["show", "--property=NTPSynchronized", "--value"])
            .output()
            .is_ok_and(|o| o.stdout.starts_with(b"yes"))
}

/// `zone` is where the time zone's file lies, and `table` says which country has which zones.
fn is_twelve(zone: &str, table: &str) -> bool {
    let Some((_, name)) = zone.split_once("zoneinfo/") else { return false };
    let country = table
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .find(|line| line.get(2) == Some(&name))
        .map(|line| line[0]);
    // Older names of zones, such as US/Pacific, begin with the country instead.
    let country = country.or_else(|| match name.split_once('/')?.0 {
        "Canada" => Some("CA"),
        "Australia" => Some("AU"),
        first => Some(first),
    });
    country.is_some_and(|c| TWELVE.contains(&c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_are_counted_as_people_there_do() {
        let table = "# comment\nUS\t+340308-1181434\tAmerica/Los_Angeles\tPacific\n\
                     DE\t+5230+01322\tEurope/Berlin\tmost of Germany\nBR\t-2332-04637\tAmerica/Sao_Paulo\n";
        for (zone, expected) in [
            ("/usr/share/zoneinfo/America/Los_Angeles", true),
            ("../usr/share/zoneinfo/US/Pacific", true),
            ("/usr/share/zoneinfo/Europe/Berlin", false),
            ("/usr/share/zoneinfo/America/Sao_Paulo", false),
            ("/usr/share/zoneinfo/Etc/UTC", false),
            ("/somewhere/else", false),
        ] {
            assert_eq!(is_twelve(zone, table), expected, "{zone}");
        }
        assert!(is_twelve("/usr/share/zoneinfo/US/Pacific", ""));
    }

    #[test]
    fn a_time_that_may_be_wrong_is_not_told() {
        let time = TimeOfDay { known: false.into(), zone: Mutex::default() };
        assert_eq!(time.now(), None);
        time.known.store(true, Relaxed);
        assert!(time.now().is_some_and(|c| c.minute < 24 * 60));
    }
}
