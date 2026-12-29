//! The recent log, for the System page, the live view and bug reports.

use std::collections::VecDeque;
use std::fmt::Write;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::Path;
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use twist_api::LogLine;

use crate::report::log_text;

const KEPT: usize = 2000;
/// The warnings and errors of earlier starts, which the system's own log doesn't keep.
pub const FILE: &str = "log.txt";
/// A longer file makes way for a new one at the next start.
const LONGEST_FILE: u64 = 256 * 1024;
/// Lines written to the file in one start, so that a fault that goes on forever doesn't wear out
/// the memory card.
const MOST_WRITTEN: usize = 200;

#[derive(Clone)]
pub struct Logs {
    lines: Arc<Mutex<VecDeque<LogLine>>>,
    file: Arc<Mutex<Option<Kept>>>,
    live: broadcast::Sender<LogLine>,
}

struct Kept {
    file: File,
    left: usize,
    last: String,
}

impl Kept {
    fn open(folder: &Path) -> std::io::Result<Self> {
        let path = folder.join(FILE);
        if fs::metadata(&path).is_ok_and(|m| m.len() > LONGEST_FILE) {
            fs::rename(&path, folder.join("log-old.txt"))?;
        }
        let mut file = File::options().append(true).create(true).open(path)?;
        file.write_all(b"\n")?;
        Ok(Kept { file, left: MOST_WRITTEN, last: String::new() })
    }

    fn add(&mut self, line: &LogLine) {
        if self.left > 0 && self.last != line.text {
            self.left -= 1;
            self.last.clone_from(&line.text);
            // Nothing sensible can be done about a failure, least of all logging it.
            let _ = self.file.write_all(log_text(std::slice::from_ref(line)).as_bytes());
        }
    }
}

impl Default for Logs {
    fn default() -> Self {
        Logs { lines: Arc::default(), file: Arc::default(), live: broadcast::channel(256).0 }
    }
}

impl Logs {
    /// The oldest first.
    pub fn recent(&self) -> Vec<LogLine> {
        self.lines.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LogLine> {
        self.live.subscribe()
    }

    /// From now on also writes warnings and errors to a file, which outlasts a power cut.
    pub fn keep_in(&self, folder: &Path) {
        match Kept::open(folder) {
            Ok(mut kept) => {
                self.recent().iter().filter(|l| is_trouble(l)).for_each(|l| kept.add(l));
                *self.file.lock().unwrap_or_else(|e| e.into_inner()) = Some(kept);
            }
            Err(e) => tracing::warn!("the log can't be kept: {e}"),
        }
    }

    pub fn add(&self, line: LogLine) {
        if is_trouble(&line)
            && let Some(kept) = &mut *self.file.lock().unwrap_or_else(|e| e.into_inner())
        {
            kept.add(&line);
        }
        let mut lines = self.lines.lock().unwrap_or_else(|e| e.into_inner());
        if lines.len() == KEPT {
            lines.pop_front();
        }
        lines.push_back(line.clone());
        drop(lines);
        // Nobody watching is fine.
        let _ = self.live.send(line);
    }
}

fn is_trouble(line: &LogLine) -> bool {
    matches!(line.level.as_str(), "warn" | "error")
}

/// Collects the message, and any other fields after it.
#[derive(Default)]
struct Text {
    message: String,
    rest: String,
}

impl Visit for Text {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = match field.name() {
            "message" => write!(self.message, "{value:?}"),
            name => write!(self.rest, " {name}={value:?}"),
        };
    }
}

impl<S: Subscriber> Layer<S> for Logs {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let level = match *event.metadata().level() {
            Level::ERROR => "error",
            Level::WARN => "warn",
            Level::INFO => "info",
            Level::DEBUG | Level::TRACE => "debug",
        };
        let mut text = Text::default();
        event.record(&mut text);
        let source = event.metadata().target().split("::").next().unwrap_or_default();
        self.add(LogLine {
            at: twist_machine::wall_clock()(),
            level: level.into(),
            source: source.trim_start_matches("twist_").into(),
            text: text.message + &text.rest,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::prelude::*;

    #[test]
    fn troubles_outlast_a_restart_without_filling_the_card() {
        let folder = tempfile::tempdir().unwrap();
        let line = |level: &str, text: &str| LogLine {
            at: 0,
            level: level.into(),
            source: "server".into(),
            text: text.into(),
        };
        let text = || fs::read_to_string(folder.path().join(FILE)).unwrap();
        let logs = Logs::default();
        logs.add(line("error", "before the folder was known"));
        logs.keep_in(folder.path());
        logs.add(line("info", "nothing special"));
        for _ in 0..5 {
            logs.add(line("warn", "again and again"));
        }
        assert_eq!(text().matches("server:").count(), 2, "{}", text());
        for n in 0..10 * MOST_WRITTEN {
            logs.add(line("warn", &format!("line {n}")));
        }
        assert_eq!(text().matches("server:").count(), MOST_WRITTEN);
        let next = Logs::default();
        next.keep_in(folder.path());
        next.add(line("warn", "the next start"));
        assert!(text().contains("before the folder was known") && text().contains("the next start"));
    }

    #[test]
    fn keeps_the_latest_lines() {
        let logs = Logs::default();
        let mut live = logs.subscribe();
        let _guard = tracing_subscriber::registry().with(logs.clone()).set_default();
        for n in 0..KEPT + 5 {
            tracing::warn!(n, "line");
        }
        let lines = logs.recent();
        assert_eq!((lines.len(), lines[0].text.as_str()), (KEPT, "line n=5"));
        assert_eq!((lines[0].level.as_str(), lines[0].source.as_str()), ("warn", "server"));
        assert!(matches!(live.try_recv(), Err(broadcast::error::TryRecvError::Lagged(_))));
    }
}
