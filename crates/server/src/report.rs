//! Everything that helps to find a bug, in one file.

use std::io::{Cursor, Write};

use axum::http::header;
use axum::response::{IntoResponse, Response};
use twist_api::LogLine;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::{App, logs};

/// An answer that the browser saves under this name.
pub fn download(name: &str, kind: &'static str, bytes: Vec<u8>) -> Response {
    let headers = [
        (header::CONTENT_TYPE, kind.to_string()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        (header::CACHE_CONTROL, "no-store".into()),
    ];
    (headers, bytes).into_response()
}

const RUNS: u32 = 20;
const RUNS_WITH_PICTURES: usize = 3;

pub fn log_text(lines: &[LogLine]) -> String {
    let moment = |at: i64| chrono::DateTime::from_timestamp_millis(at).unwrap_or_default();
    let line = |l: &LogLine| {
        format!("{} {:5} {}: {}\n", moment(l.at).format("%Y-%m-%dT%H:%M:%S%.3fZ"), l.level, l.source, l.text)
    };
    lines.iter().map(line).collect()
}

/// A zip file. The pictures are compressed already, and the rest is small.
pub fn write(app: &App, extra: &[(&str, String)]) -> anyhow::Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut add = |name: &str, bytes: &[u8]| -> anyhow::Result<()> {
        zip.start_file(name, options)?;
        Ok(zip.write_all(bytes)?)
    };
    for (name, text) in extra {
        add(name, text.as_bytes())?;
    }
    add("state.json", &serde_json::to_vec_pretty(&app.state_of(app.machine.snapshot()))?)?;
    add("log.txt", log_text(&app.logs.recent()).as_bytes())?;
    if let Ok(earlier) = std::fs::read(app.data.join(logs::FILE)) {
        add("earlier-troubles.txt", &earlier)?;
    }
    for (n, run) in app.store.runs(None, None, RUNS)?.runs.iter().enumerate() {
        let Some(detail) = app.store.run(run.id)? else { continue };
        add(&format!("runs/{}.json", run.id), &serde_json::to_vec_pretty(&detail)?)?;
        if n >= RUNS_WITH_PICTURES {
            continue;
        }
        for name in detail.pictures.iter().filter_map(|p| p.rsplit('/').next()) {
            if let Some(bytes) = app.store.picture(run.id, name) {
                add(&format!("runs/{}/{name}", run.id), &bytes)?;
            }
        }
    }
    Ok(zip.finish()?.into_inner())
}
