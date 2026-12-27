//! The recent log, for the System page, the live view and bug reports.

use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use twist_api::LogLine;

const KEPT: usize = 2000;

#[derive(Clone)]
pub struct Logs {
    lines: Arc<Mutex<VecDeque<LogLine>>>,
    live: broadcast::Sender<LogLine>,
}

impl Default for Logs {
    fn default() -> Self {
        Logs { lines: Arc::default(), live: broadcast::channel(256).0 }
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

    pub fn add(&self, line: LogLine) {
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
