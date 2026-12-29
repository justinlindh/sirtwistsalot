//! Everything on disk: a SQLite database for facts, and a folder of pictures for each run.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use twist_api::{
    Action, Outcome, Problem, Reading, RunDetail, RunPage, RunSummary, Settings, SettingsVersion, StageTimes,
    Statistics,
};
use twist_machine::calibration::CalibrationData;
use twist_machine::memory::KnownCube;
use twist_machine::store::{Result, Saved, Store, StoreError};
use twist_vision::ReadingFrames;

use crate::pictures::{Kind, jpeg};

/// Each entry brings the database from its position to the next version. Only ever add to the end.
const MIGRATIONS: &[&str] = &["
    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
    CREATE TABLE settings (
        version INTEGER PRIMARY KEY,
        saved_at INTEGER NOT NULL,
        changed TEXT NOT NULL,
        body TEXT NOT NULL
    ) STRICT;
    CREATE TABLE calibration (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        saved_at INTEGER NOT NULL,
        body TEXT NOT NULL
    ) STRICT;
    CREATE TABLE runs (
        id INTEGER PRIMARY KEY,
        started_at INTEGER NOT NULL,
        kind TEXT NOT NULL,
        action TEXT NOT NULL,
        outcome TEXT,
        turns INTEGER NOT NULL DEFAULT 0,
        times TEXT NOT NULL,
        total_ms INTEGER,
        profile TEXT NOT NULL,
        problem TEXT,
        part_of INTEGER,
        detail TEXT
    ) STRICT;
    CREATE INDEX runs_by_outcome ON runs (outcome, id);
    CREATE INDEX runs_by_kind ON runs (kind, id);
    CREATE TABLE readings (
        id INTEGER PRIMARY KEY,
        run INTEGER,
        at INTEGER NOT NULL,
        body TEXT NOT NULL
    ) STRICT;
    CREATE INDEX readings_by_run ON readings (run, id);
"];

const SUMMARY: &str = "id, started_at, action, outcome, turns, times, profile, problem, part_of";
/// Readings outside of runs are only of passing interest.
const LOOSE_READINGS: i64 = 100;

fn failed(e: impl std::fmt::Display) -> StoreError {
    StoreError(e.to_string())
}

fn to_json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(failed)
}

fn from_json<T: DeserializeOwned>(text: &str) -> rusqlite::Result<T> {
    serde_json::from_str(text)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))
}

fn outcome_text(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Done => "done",
        Outcome::Wrong => "wrong",
        Outcome::Stopped => "stopped",
        Outcome::Failed => "failed",
    }
}

fn kind(action: &Action) -> &'static str {
    match action {
        Action::Solve => "solve",
        Action::Scramble { .. } => "scramble",
        Action::SetScramble { .. } => "set_scramble",
        Action::SetState { .. } => "set_state",
        Action::Pattern { .. } => "pattern",
        Action::Turns { .. } => "turns",
        Action::Endurance { .. } => "endurance",
    }
}

fn summary(row: &Row) -> rusqlite::Result<RunSummary> {
    let text = |i| row.get::<_, String>(i);
    let outcome: Option<String> = row.get(3)?;
    let problem: Option<String> = row.get(7)?;
    Ok(RunSummary {
        id: row.get(0)?,
        started_at: row.get(1)?,
        action: from_json(&text(2)?)?,
        outcome: match outcome {
            Some(o) => from_json(&format!("\"{o}\""))?,
            None => Outcome::Failed,
        },
        turns: row.get(4)?,
        times: from_json(&text(5)?)?,
        profile: text(6)?,
        problem: problem.map(|p| from_json(&p)).transpose()?,
        part_of: row.get(8)?,
    })
}

pub struct SqliteStore {
    db: Mutex<Connection>,
    mode: String,
    pictures: PathBuf,
}

impl SqliteStore {
    /// Opens the data folder, or creates it. `mode` says which halves of the machine are real.
    /// Data from a mock would tell a real machine that it's calibrated, so the two never mix.
    pub fn open(folder: &Path, mode: &str) -> anyhow::Result<Self> {
        let pictures = folder.join("pictures");
        fs::create_dir_all(&pictures)?;
        let mut db = Connection::open(folder.join("sirtwist.db"))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "FULL")?;
        db.pragma_update(None, "foreign_keys", "ON")?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;

        let version = db.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? as usize;
        if version > MIGRATIONS.len() {
            anyhow::bail!("the data in {} was written by a newer version of this program", folder.display());
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let change = db.transaction()?;
            change.execute_batch(sql)?;
            change.pragma_update(None, "user_version", i as u32 + 1)?;
            change.commit()?;
        }

        db.execute("INSERT OR IGNORE INTO meta VALUES ('mode', ?1)", [mode])?;
        let made_for: String = db.query_row("SELECT value FROM meta WHERE key = 'mode'", [], |r| r.get(0))?;
        if made_for != mode {
            anyhow::bail!(
                "the data in {} belongs to a machine with {made_for}, and this one has {mode}. \
                 Choose another folder with --data",
                folder.display()
            );
        }

        let cut = Problem {
            code: "interrupted".into(),
            message: "The program stopped in the middle of this run, for example because the power went."
                .into(),
            fix: None,
        };
        db.execute(
            "UPDATE runs SET outcome = 'failed', problem = ?1 WHERE outcome IS NULL",
            [serde_json::to_string(&cut)?],
        )?;
        Ok(SqliteStore { db: Mutex::new(db), mode: made_for, pictures })
    }

    /// Which halves of the machine this data comes from.
    pub fn mode(&self) -> &str {
        &self.mode
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Newest first. `before` is the number of the last run already known.
    pub fn runs(&self, before: Option<i64>, outcome: Option<Outcome>, limit: u32) -> Result<RunPage> {
        let sql = format!(
            "SELECT {SUMMARY} FROM runs WHERE outcome IS NOT NULL AND id < ?1 AND (?2 IS NULL OR outcome = ?2)
             ORDER BY id DESC LIMIT ?3"
        );
        let db = self.db();
        let mut query = db.prepare_cached(&sql).map_err(failed)?;
        // One more than asked for shows if there's another page.
        let values = params![before.unwrap_or(i64::MAX), outcome.map(outcome_text), i64::from(limit) + 1];
        let rows = query.query_map(values, summary).map_err(failed)?;
        let mut runs = rows.collect::<rusqlite::Result<Vec<_>>>().map_err(failed)?;
        let more = runs.len() > limit as usize;
        runs.truncate(limit as usize);
        let next = runs.last().filter(|_| more).map(|r| r.id);
        Ok(RunPage { runs, next })
    }

    pub fn run(&self, id: i64) -> Result<Option<RunDetail>> {
        let stored = self
            .db()
            .query_row(
                &format!("SELECT {SUMMARY}, detail FROM runs WHERE id = ?1 AND outcome IS NOT NULL"),
                [id],
                |row| Ok((summary(row)?, row.get::<_, Option<String>>(9)?)),
            )
            .optional()
            .map_err(failed)?;
        let Some((summary, detail)) = stored else { return Ok(None) };
        let mut detail = match detail {
            Some(text) => serde_json::from_str(&text).map_err(failed)?,
            None => RunDetail {
                summary: summary.clone(),
                orientation: None,
                start: None,
                goal: None,
                steps: Vec::new(),
                step_ms: Vec::new(),
                reading: None,
                pictures: Vec::new(),
                settings: Default::default(),
                log: Vec::new(),
            },
        };
        detail.summary = summary;
        detail.pictures = self
            .picture_names(id)
            .into_iter()
            .map(|name| format!("/api/runs/{id}/pictures/{name}"))
            .collect();
        Ok(Some(detail))
    }

    fn picture_names(&self, run: i64) -> Vec<String> {
        let entries = fs::read_dir(self.pictures.join(run.to_string()));
        let mut names: Vec<String> = entries
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".jpg"))
            .collect();
        // By the number of the reading, then by name.
        names.sort_by_key(|n| (n.split('-').next().and_then(|id| id.parse::<i64>().ok()), n.clone()));
        names
    }

    /// `None` for anything that isn't a picture of this run.
    pub fn picture(&self, run: i64, name: &str) -> Option<Vec<u8>> {
        let known = self.picture_names(run).into_iter().find(|n| n == name)?;
        fs::read(self.pictures.join(run.to_string()).join(known)).ok()
    }

    /// Both exposures of one camera from the last reading in any run that still has them.
    pub fn last_pictures(&self, camera: &str) -> Option<(Vec<u8>, Vec<u8>)> {
        let mut runs = self.runs_with_pictures().ok()?;
        runs.sort_unstable_by(|a, b| b.cmp(a));
        runs.into_iter().find_map(|run| {
            let names = self.picture_names(run);
            let ending = format!("-{camera}-long.jpg");
            // The readings are in order, so the last one comes last.
            names.iter().rev().filter_map(|n| n.strip_suffix(&ending)).find_map(|reading| {
                let of = |kind| self.picture(run, &format!("{reading}-{camera}-{kind}.jpg"));
                Some((of("short")?, of("long")?))
            })
        })
    }

    fn runs_with_pictures(&self) -> std::io::Result<Vec<i64>> {
        let entries = fs::read_dir(&self.pictures)?.flatten();
        Ok(entries.filter_map(|e| e.file_name().to_str().and_then(|n| n.parse().ok())).collect())
    }

    pub fn statistics(&self) -> Result<Statistics> {
        let db = self.db();
        let read = || -> rusqlite::Result<Statistics> {
            let (solves, good, best, mean) = db.query_row(
                "SELECT count(*), count(*) FILTER (WHERE outcome = 'done'),
                        min(total_ms) FILTER (WHERE outcome = 'done' AND turns > 0),
                        avg(total_ms) FILTER (WHERE outcome = 'done' AND turns > 0)
                 FROM runs WHERE kind = 'solve' AND outcome IS NOT NULL",
                [],
                |r| Ok((r.get::<_, u32>(0)?, r.get::<_, u32>(1)?, r.get(2)?, r.get::<_, Option<f64>>(3)?)),
            )?;
            let mut query = db.prepare(
                "SELECT total_ms FROM runs WHERE kind = 'solve' AND outcome = 'done' AND turns > 0
                 AND total_ms IS NOT NULL ORDER BY id DESC LIMIT 12",
            )?;
            let latest = query.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<u32>>>()?;
            Ok(Statistics {
                solves,
                success_rate: (solves > 0).then(|| good as f32 / solves as f32),
                best_ms: best,
                mean_ms: mean.map(|m| m.round() as u32),
                average_of_5_ms: trimmed_mean(&latest, 5),
                average_of_12_ms: trimmed_mean(&latest, 12),
            })
        };
        read().map_err(failed)
    }

    pub fn settings_versions(&self) -> Result<Vec<SettingsVersion>> {
        let db = self.db();
        let read = || -> rusqlite::Result<Vec<_>> {
            let mut query = db
                .prepare("SELECT version, saved_at, changed FROM settings ORDER BY version DESC LIMIT 200")?;
            let rows = query.query_map([], |r| {
                Ok(SettingsVersion {
                    version: r.get(0)?,
                    saved_at: r.get(1)?,
                    changed: from_json(&r.get::<_, String>(2)?)?,
                })
            })?;
            rows.collect()
        };
        read().map_err(failed)
    }

    fn write_picture(&self, folder: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        let unfinished = folder.join(format!("{name}.part"));
        let mut file = fs::File::create(&unfinished)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(unfinished, folder.join(name))
    }
}

/// Without the best and the worst.
fn trimmed_mean(latest: &[u32], count: usize) -> Option<u32> {
    let mut times = latest.get(..count)?.to_vec();
    times.sort_unstable();
    let middle = &times[1..count - 1];
    Some((middle.iter().map(|t| u64::from(*t)).sum::<u64>() / middle.len() as u64) as u32)
}

impl Store for SqliteStore {
    fn load(&self) -> Result<Saved> {
        let db = self.db();
        let read = || -> rusqlite::Result<Saved> {
            let text = |sql: &str| db.query_row(sql, [], |r| r.get::<_, String>(0)).optional();
            let next = |table: &str| {
                db.query_row(&format!("SELECT coalesce(max(id), 0) + 1 FROM {table}"), [], |r| r.get(0))
            };
            let settings = text("SELECT body FROM settings ORDER BY version DESC LIMIT 1")?;
            let calibration = text("SELECT body FROM calibration")?;
            // Without it somebody opens the lid once, so damage is no reason to fail.
            let cube = text("SELECT value FROM meta WHERE key = 'cube'")?;
            let last_run = db
                .query_row(
                    &format!(
                        "SELECT {SUMMARY} FROM runs WHERE outcome IS NOT NULL AND part_of IS NULL ORDER BY id DESC LIMIT 1"
                    ),
                    [],
                    summary,
                )
                .optional()?;
            Ok(Saved {
                settings: settings.map(|s| from_json(&s)).transpose()?,
                calibration: calibration.map(|s| from_json(&s)).transpose()?,
                last_run,
                cube: cube.and_then(|c| serde_json::from_str(&c).ok()),
                next_run: next("runs")?,
                next_reading: next("readings")?,
            })
        };
        read().map_err(failed)
    }

    fn save_settings(&self, settings: &Settings, at: i64, changed: &[String]) -> Result<()> {
        self.db()
            .execute(
                "INSERT INTO settings (version, saved_at, changed, body) VALUES (?1, ?2, ?3, ?4)",
                params![settings.version, at, to_json(&changed)?, to_json(settings)?],
            )
            .map(drop)
            .map_err(failed)
    }

    fn settings_version(&self, version: i64) -> Result<Option<Settings>> {
        self.db()
            .query_row("SELECT body FROM settings WHERE version = ?1", [version], |r| {
                from_json(&r.get::<_, String>(0)?)
            })
            .optional()
            .map_err(failed)
    }

    fn save_calibration(&self, calibration: &CalibrationData, at: i64) -> Result<()> {
        self.db()
            .execute(
                "INSERT INTO calibration (id, saved_at, body) VALUES (1, ?1, ?2)
                 ON CONFLICT (id) DO UPDATE SET saved_at = excluded.saved_at, body = excluded.body",
                params![at, to_json(calibration)?],
            )
            .map(drop)
            .map_err(failed)
    }

    fn save_cube(&self, cube: Option<&KnownCube>) -> Result<()> {
        let db = self.db();
        match cube {
            Some(cube) => db.execute("INSERT OR REPLACE INTO meta VALUES ('cube', ?1)", [to_json(cube)?]),
            None => db.execute("DELETE FROM meta WHERE key = 'cube'", []),
        }
        .map(drop)
        .map_err(failed)
    }

    fn begin_run(&self, run: &RunDetail) -> Result<()> {
        let s = &run.summary;
        self.db()
            .execute(
                "INSERT INTO runs (id, started_at, kind, action, times, profile, part_of)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    s.id,
                    s.started_at,
                    kind(&s.action),
                    to_json(&s.action)?,
                    to_json(&StageTimes::default())?,
                    s.profile,
                    s.part_of
                ],
            )
            .map(drop)
            .map_err(failed)
    }

    fn finish_run(&self, run: &RunDetail) -> Result<()> {
        let s = &run.summary;
        let problem = s.problem.as_ref().map(to_json).transpose()?;
        self.db()
            .execute(
                "UPDATE runs SET outcome = ?2, turns = ?3, times = ?4, total_ms = ?5, problem = ?6, detail = ?7
                 WHERE id = ?1",
                params![
                    s.id,
                    outcome_text(s.outcome),
                    s.turns,
                    to_json(&s.times)?,
                    s.times.total_ms,
                    problem,
                    to_json(run)?
                ],
            )
            .map(drop)
            .map_err(failed)
    }

    fn save_reading(&self, run: Option<i64>, reading: &Reading) -> Result<()> {
        let db = self.db();
        db.execute(
            "INSERT INTO readings (id, run, at, body) VALUES (?1, ?2, ?3, ?4)",
            params![reading.id, run, reading.at, to_json(reading)?],
        )
        .map_err(failed)?;
        if run.is_none() {
            db.execute(
                "DELETE FROM readings WHERE run IS NULL AND id NOT IN
                 (SELECT id FROM readings WHERE run IS NULL ORDER BY id DESC LIMIT ?1)",
                [LOOSE_READINGS],
            )
            .map_err(failed)?;
        }
        Ok(())
    }

    fn update_reading(&self, reading: &Reading) -> Result<()> {
        self.db()
            .execute("UPDATE readings SET body = ?2 WHERE id = ?1", params![reading.id, to_json(reading)?])
            .map(drop)
            .map_err(failed)
    }

    fn save_pictures(&self, run: i64, reading: i64, frames: &ReadingFrames) -> Result<()> {
        let folder = self.pictures.join(run.to_string());
        fs::create_dir_all(&folder).map_err(failed)?;
        for (camera, shots) in [("top", &frames.top), ("lower", &frames.lower)] {
            for kind in [Kind::Short, Kind::Long] {
                let bytes = jpeg(shots, kind).map_err(failed)?;
                let name = format!("{reading}-{camera}-{}.jpg", kind.name());
                self.write_picture(&folder, &name, &bytes).map_err(failed)?;
            }
        }
        Ok(())
    }

    fn prune_pictures(&self, keep: u32) -> Result<()> {
        let mut runs = self.runs_with_pictures().map_err(failed)?;
        runs.sort_unstable_by(|a, b| b.cmp(a));
        for run in runs.into_iter().skip(keep as usize) {
            fs::remove_dir_all(self.pictures.join(run.to_string())).map_err(failed)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twist_api::Face;

    #[test]
    fn averages_leave_out_the_best_and_the_worst() {
        assert_eq!(trimmed_mean(&[10, 20, 30, 40, 1000], 5), Some(30));
        assert_eq!(trimmed_mean(&[10, 20, 30, 40], 5), None);
    }

    #[test]
    fn data_of_a_mock_is_not_used_for_a_real_machine() {
        let folder = tempfile::tempdir().unwrap();
        drop(SqliteStore::open(folder.path(), "mock motors and mock cameras").unwrap());
        drop(SqliteStore::open(folder.path(), "mock motors and mock cameras").unwrap());
        let e = SqliteStore::open(folder.path(), "real motors and real cameras").err().unwrap();
        assert!(e.to_string().contains("--data"));
    }

    #[test]
    fn the_cube_is_kept_and_forgotten() {
        let folder = tempfile::tempdir().unwrap();
        let cube = KnownCube { cube: "U".into(), up: Face::D, front: Face::R, same_caps: false };
        let open = || SqliteStore::open(folder.path(), "test").unwrap();
        assert_eq!(open().load().unwrap().cube, None);
        open().save_cube(Some(&cube)).unwrap();
        assert_eq!(open().load().unwrap().cube, Some(cube));
        open().db().execute("UPDATE meta SET value = '{' WHERE key = 'cube'", []).unwrap();
        assert_eq!(open().load().unwrap().cube, None);
        open().save_cube(None).unwrap();
        assert_eq!(open().load().unwrap().cube, None);
    }

    #[test]
    fn the_database_survives_power_cuts_as_far_as_sqlite_can() {
        let folder = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(folder.path(), "test").unwrap();
        let db = store.db();
        let mode: String = db.pragma_query_value(None, "journal_mode", |r| r.get(0)).unwrap();
        let sync: i64 = db.pragma_query_value(None, "synchronous", |r| r.get(0)).unwrap();
        assert_eq!((mode.as_str(), sync), ("wal", 2));
    }
}
