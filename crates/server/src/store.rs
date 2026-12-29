//! Everything on disk: a SQLite database for facts, and a folder of pictures for each run.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use twist_api::{
    Action, Outcome, PracticeChoice, Problem, Reading, RunDetail, RunPage, RunSummary, Settings,
    SettingsVersion, StageTimes, Statistics,
};
use twist_machine::calibration::CalibrationData;
use twist_machine::memory::KnownCube;
use twist_machine::store::{Result, Saved, Store, StoreError};
use twist_machine::{Backup, problem, settings};
use twist_vision::ReadingFrames;

use crate::hands::Hands;
use crate::pictures::{Kind, jpeg};

pub(crate) mod averages;
pub mod cubes;
pub mod famous;
pub mod races;
pub mod sessions;
pub mod times;

use famous::OwnSolve;

/// Each entry brings the database from its position to the next version. Only ever add to the end.
const MIGRATIONS: &[&str] = &[
    "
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
",
    "
    ALTER TABLE settings ADD COLUMN sum INTEGER;
    ALTER TABLE calibration ADD COLUMN sum INTEGER;
",
    "
    CREATE TABLE by_hand (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        at INTEGER NOT NULL,
        ms INTEGER NOT NULL,
        machine_ms INTEGER,
        number INTEGER NOT NULL,
        deleted INTEGER NOT NULL DEFAULT 0
    ) STRICT;
",
    "
    CREATE TABLE sessions (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        renamed INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL,
        deleted INTEGER NOT NULL DEFAULT 0
    ) STRICT;
    INSERT INTO sessions (id, name, created_at) SELECT 1, 'First times', coalesce(min(at), 0) FROM by_hand;
    INSERT INTO meta VALUES ('session', '1');
    CREATE TABLE times (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        session INTEGER NOT NULL REFERENCES sessions (id),
        at INTEGER NOT NULL,
        ms INTEGER NOT NULL,
        source TEXT NOT NULL,
        scramble TEXT,
        practiced TEXT,
        splits TEXT NOT NULL DEFAULT '[]',
        turns TEXT NOT NULL DEFAULT '[]',
        penalty TEXT,
        player TEXT,
        machine_ms INTEGER,
        deleted INTEGER NOT NULL DEFAULT 0
    ) STRICT;
    -- These hold all that averages need, so that a long session is read quickly.
    CREATE INDEX times_that_count ON times (session, id, ms, penalty) WHERE deleted = 0 AND practiced IS NULL;
    CREATE INDEX times_of_practice ON times (practiced, id, ms, penalty) WHERE deleted = 0 AND practiced IS NOT NULL;
    -- The last one from each source that repeats itself until it gets an answer.
    CREATE TABLE last_heard (
        source TEXT PRIMARY KEY,
        number INTEGER NOT NULL,
        ms INTEGER NOT NULL,
        time INTEGER NOT NULL REFERENCES times (id)
    ) STRICT;
    INSERT INTO times (id, session, at, ms, source, machine_ms, deleted)
        SELECT id, 1, at, ms, 'touchscreen', machine_ms, deleted FROM by_hand;
    INSERT INTO last_heard SELECT 'touchscreen', number, ms, id FROM by_hand ORDER BY id DESC LIMIT 1;
    DROP TABLE by_hand;
",
    "
    -- The newest list of famous solves that was fetched, as it came.
    CREATE TABLE famous_list (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        body TEXT NOT NULL,
        sum INTEGER NOT NULL,
        etag TEXT
    ) STRICT;
    -- When each famous solve was first here, or 0 if it was from the beginning.
    CREATE TABLE famous_seen (
        solve TEXT PRIMARY KEY,
        at INTEGER NOT NULL,
        with_turns INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE own_solves (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        at INTEGER NOT NULL,
        body TEXT NOT NULL,
        deleted INTEGER NOT NULL DEFAULT 0
    ) STRICT;
    -- For the best solve with a smart cube.
    CREATE INDEX times_with_turns ON times (ms)
        WHERE deleted = 0 AND practiced IS NULL AND penalty IS NULL AND scramble IS NOT NULL AND turns <> '[]';
",
    "
    CREATE TABLE races (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        time INTEGER NOT NULL REFERENCES times (id),
        to_beat_ms INTEGER NOT NULL,
        won INTEGER NOT NULL,
        -- What Even is from then on. Races at other levels have none.
        even_ms INTEGER
    ) STRICT;
    CREATE INDEX races_by_time ON races (time);
",
    "
    -- By how much a time may be wrong, and how long somebody looked before the first turn.
    ALTER TABLE times ADD COLUMN unsure_ms INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE times ADD COLUMN look_ms INTEGER;
",
];

/// Tells an entry that was damaged on the memory card from a whole one.
fn checksum(text: &str) -> u32 {
    const CRC: crc::Crc<u32> = crc::Crc::<u32>::new(&crc::CRC_32_ISO_HDLC);
    CRC.checksum(text.as_bytes())
}

/// What a stored text says, if it's whole. Entries from before there were checksums have none.
fn whole<T: DeserializeOwned>(text: &str, sum: Option<u32>) -> Option<T> {
    if sum.is_some_and(|s| s != checksum(text)) {
        return None;
    }
    serde_json::from_str(text).ok()
}

const SUMMARY: &str = "id, started_at, action, outcome, turns, times, profile, problem, part_of";
const DATABASE: &str = "sirtwist.db";
/// The settings and calibration once more, in case the database is damaged. The first line is a
/// checksum of the rest, which is a backup.
const COPY: &str = "settings-copy";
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
        Action::SolveIn { .. } => "solve_in",
        Action::Repeat { .. } => "repeat",
        Action::Puppet => "puppet",
        Action::Practice { .. } => "practice",
        Action::SolveUpTo { .. } => "solve_up_to",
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

/// Settings and calibration as a file. Those of a mock would tell a real machine that it's
/// calibrated, so it says which one it is.
#[derive(Serialize, Deserialize)]
pub struct BackupFile {
    pub machine: String,
    #[serde(flatten)]
    pub backup: Backup,
    /// Solves that somebody added to the library here. The copy next to the database has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_solves: Vec<OwnSolve>,
}

/// Writes a file so that a power cut leaves the old or the new one, but never a part of it. It's
/// certain to be there only after a [`sync`] of the folder.
fn replace(folder: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let unfinished = folder.join(format!("{name}{UNFINISHED}"));
    let mut file = fs::File::create(&unfinished)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(unfinished, folder.join(name))
}

const UNFINISHED: &str = ".part";

/// Makes sure that the names in a folder survive a power cut.
fn sync(folder: &Path) -> std::io::Result<()> {
    fs::File::open(folder)?.sync_all()
}

/// Opens the database and brings it to the present version.
fn open_database(folder: &Path) -> anyhow::Result<Connection> {
    let mut db = Connection::open(folder.join(DATABASE))?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "FULL")?;
    db.pragma_update(None, "foreign_keys", "ON")?;
    let state: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if state != "ok" {
        return Err(Damaged(state).into());
    }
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
    Ok(db)
}

#[derive(Debug, thiserror::Error)]
#[error("the database is damaged: {0}")]
struct Damaged(String);

/// Whether the content of the database is at fault, and not the program or the folder.
fn is_damage(error: &anyhow::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase, SystemIoFailure};
    let code = error.downcast_ref::<rusqlite::Error>().and_then(|e| e.sqlite_error_code());
    error.is::<Damaged>() || matches!(code, Some(DatabaseCorrupt | NotADatabase | SystemIoFailure))
}

/// Moves a damaged database out of the way, in place of an earlier one.
fn set_aside(folder: &Path) -> std::io::Result<()> {
    for ending in ["", "-wal", "-shm"] {
        let to = folder.join(format!("damaged.db{ending}"));
        let _ = fs::remove_file(&to);
        match fs::rename(folder.join(format!("{DATABASE}{ending}")), to) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    sync(folder)
}

pub struct SqliteStore {
    db: Mutex<Connection>,
    mode: String,
    folder: PathBuf,
    pictures: PathBuf,
    notice: Option<Problem>,
    hands: Mutex<Hands>,
    hands_changed: watch::Sender<()>,
    /// Counts the changes to times and sessions.
    times_changed: watch::Sender<u64>,
    practice_changed: watch::Sender<u64>,
}

const PRACTICE: &str = "practice";

fn remembered<T: DeserializeOwned>(db: &Connection, key: &str) -> Option<T> {
    let found = db.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get::<_, String>(0));
    found.ok().and_then(|text| serde_json::from_str(&text).ok())
}

fn remember<T: Serialize>(db: &Connection, key: &str, value: &T) -> Result<()> {
    let values = params![key, to_json(value)?];
    db.execute("INSERT OR REPLACE INTO meta VALUES (?1, ?2)", values).map(drop).map_err(failed)
}

impl SqliteStore {
    /// Opens the data folder, or creates it. `mode` says which halves of the machine are real.
    /// Data from a mock would tell a real machine that it's calibrated, so the two never mix.
    /// A damaged database doesn't stop the machine. It starts a new one, with the settings and
    /// calibration from their copy.
    pub fn open(folder: &Path, mode: &str) -> anyhow::Result<Self> {
        let pictures = folder.join("pictures");
        fs::create_dir_all(&pictures)?;
        let mut damaged = false;
        let db = match open_database(folder) {
            Err(e) if is_damage(&e) => {
                tracing::error!("{e}. Starting a new one");
                set_aside(folder)?;
                damaged = true;
                open_database(folder)?
            }
            opened => opened?,
        };

        db.execute("INSERT OR IGNORE INTO meta VALUES ('mode', ?1)", [mode])?;
        let made_for: String = db.query_row("SELECT value FROM meta WHERE key = 'mode'", [], |r| r.get(0))?;
        if made_for != mode {
            anyhow::bail!(
                "the data in {} belongs to a machine with {made_for}, and this one has {mode}. \
                 Choose another folder with --data",
                folder.display()
            );
        }

        let mut store = SqliteStore {
            db: Mutex::new(db),
            mode: made_for,
            folder: folder.into(),
            pictures,
            notice: None,
            hands: Mutex::default(),
            hands_changed: watch::Sender::default(),
            times_changed: watch::Sender::new(0),
            practice_changed: watch::Sender::new(0),
        };
        store.begin_anew()?;
        let restored = store.restore_copy()?;
        store.notice = (damaged || restored).then(|| problem::data_lost(restored));
        store.clean_up();
        Ok(store)
    }

    /// What every start of the machine finds: no run goes on, and nobody has been given anything.
    pub fn begin_anew(&self) -> anyhow::Result<()> {
        *self.hands() = Hands::default();
        self.db().execute(
            "UPDATE runs SET outcome = 'failed', problem = ?1 WHERE outcome IS NULL",
            [serde_json::to_string(&problem::interrupted())?],
        )?;
        Ok(())
    }

    /// Puts the copied settings and calibration into a database that has none.
    fn restore_copy(&self) -> anyhow::Result<bool> {
        let saved = self.load()?;
        if saved.calibration.is_some() {
            return Ok(false);
        }
        let Some(copy) = self.copy() else { return Ok(false) };
        let at = twist_machine::wall_clock()();
        // The calibration comes last, since a copy is only put back where neither is stored.
        self.insert_settings(&copy.settings, at, &[])?;
        self.insert_calibration(&copy.calibration, at)?;
        tracing::warn!("the settings and calibration came back from their copy");
        Ok(true)
    }

    /// The copy, if it's whole and belongs to this machine.
    fn copy(&self) -> Option<Backup> {
        let text = fs::read_to_string(self.folder.join(COPY)).ok()?;
        let (sum, text) = text.split_once('\n')?;
        let copy: Option<BackupFile> = whole(text, Some(sum.parse().ok()?));
        if copy.is_none() {
            tracing::error!("the copy of the settings is damaged");
        }
        copy.filter(|c| c.machine == self.mode).map(|c| c.backup)
    }

    fn lost(&self) -> Result<Option<Problem>> {
        self.choices(&self.db()).map(|(_, _, notice)| notice).map_err(failed)
    }

    /// Settings, calibration, and what the user should know about them. Whatever can't be read
    /// comes from the copy, or counts as lost.
    fn choices(
        &self,
        db: &Connection,
    ) -> rusqlite::Result<(Option<Settings>, Option<CalibrationData>, Option<Problem>)> {
        let mut query = db.prepare("SELECT version, body, sum FROM settings ORDER BY version DESC")?;
        let entries = query
            .query_map([], |r| Ok((r.get(0)?, whole(&r.get::<_, String>(1)?, r.get(2)?))))?
            .collect::<rusqlite::Result<Vec<(i64, Option<Settings>)>>>()?;
        let calibration = db
            .query_row("SELECT body, sum FROM calibration", [], |r| {
                Ok(whole::<CalibrationData>(&r.get::<_, String>(0)?, r.get(1)?))
            })
            .optional()?;
        let damaged = entries.first().is_some_and(|(_, s)| s.is_none()) || calibration == Some(None);
        let copy = if damaged { self.copy() } else { None };

        let mut notice = None;
        let newest = entries.first().map(|(version, _)| *version);
        let settings = match entries.into_iter().find_map(|(v, s)| Some((v, s?))) {
            Some((version, settings)) if Some(version) == newest => Some(settings),
            earlier => newest.map(|version| {
                let copied = copy.as_ref().map(|c| &c.settings).filter(|s| s.version >= version);
                if let Some(settings) = copied {
                    return settings.clone();
                }
                tracing::error!("the newest settings are damaged");
                notice = Some(problem::settings_lost());
                let earlier = earlier.map_or_else(settings::defaults, |(_, settings)| settings);
                Settings { version, ..settings::after_a_loss(earlier) }
            }),
        };
        let calibration = match calibration {
            Some(None) => {
                let copied = copy.map(|c| c.calibration);
                if copied.is_none() {
                    tracing::error!("the calibration is damaged");
                    notice = Some(problem::calibration_lost());
                }
                copied
            }
            entry => entry.flatten(),
        };
        Ok((settings, calibration, notice))
    }

    /// A failure costs nothing now, since the database has it all.
    fn renew_copy(&self) {
        let write = || -> anyhow::Result<()> {
            let saved = self.load()?;
            // What was made up for something lost must not take the place of a real copy.
            let (None, Some(calibration)) = (self.lost()?, saved.calibration) else { return Ok(()) };
            let backup = Backup { settings: saved.settings.unwrap_or_else(settings::defaults), calibration };
            let file = BackupFile { machine: self.mode.clone(), backup, own_solves: Vec::new() };
            let text = serde_json::to_string_pretty(&file)?;
            replace(&self.folder, COPY, format!("{}\n{text}", checksum(&text)).as_bytes())?;
            Ok(sync(&self.folder)?)
        };
        if let Err(e) = write() {
            tracing::error!("copying the settings failed: {e}");
        }
    }

    /// Deletes what a power cut left of an unfinished picture. Only the latest run can have one.
    fn clean_up(&self) {
        let latest = self.runs_with_pictures().unwrap_or_default().into_iter().max();
        let Some(folder) = latest.map(|run| self.pictures.join(run.to_string())) else { return };
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().ends_with(UNFINISHED) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// The latest time that's stored anywhere, in Unix milliseconds.
    pub fn latest_time(&self) -> Result<Option<i64>> {
        self.db()
            .query_row(
                "SELECT max(at) FROM (
                     SELECT max(started_at + coalesce(total_ms, 0)) AS at FROM runs
                     UNION ALL SELECT max(saved_at) FROM settings
                     UNION ALL SELECT max(saved_at) FROM calibration
                     UNION ALL SELECT max(at) FROM readings
                     UNION ALL SELECT at FROM (SELECT at FROM times ORDER BY id DESC LIMIT 1))",
                [],
                |r| r.get(0),
            )
            .map_err(failed)
    }

    /// Replaces what the user is told about the stored data.
    pub fn with_notice(mut self, notice: Option<Problem>) -> Self {
        self.notice = notice.or(self.notice);
        self
    }

    /// Which halves of the machine this data comes from.
    pub fn mode(&self) -> &str {
        &self.mode
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Something small that outlasts a restart. Damage only loses it.
    pub fn remembered<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        remembered(&self.db(), key)
    }

    pub fn remember<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        remember(&self.db(), key, value)
    }

    /// What was chosen last to practice, on whichever screen.
    pub fn practice_choice(&self) -> PracticeChoice {
        self.remembered(PRACTICE).unwrap_or_default()
    }

    /// Answers with the choice as it is now.
    pub fn change_practice_choice(&self, change: impl FnOnce(&mut PracticeChoice)) -> Result<PracticeChoice> {
        let db = self.db();
        let old: PracticeChoice = remembered(&db, PRACTICE).unwrap_or_default();
        let mut new = old.clone();
        change(&mut new);
        if new != old {
            remember(&db, PRACTICE, &new)?;
            self.practice_changed.send_modify(|n| *n += 1);
        }
        Ok(new)
    }

    /// Hears of every change to that choice, once it's on disk.
    pub fn practice_changed(&self) -> watch::Receiver<u64> {
        self.practice_changed.subscribe()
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

    /// How many runs there were, and how many turns in all of them.
    pub fn work(&self) -> Result<(u32, u32)> {
        self.db()
            .query_row(
                // An endurance run is made of others, and has their turns.
                "SELECT count(*) FILTER (WHERE kind != 'endurance'),
                        coalesce(sum(turns) FILTER (WHERE kind != 'endurance'), 0)
                 FROM runs WHERE outcome IS NOT NULL",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(failed)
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

    fn insert_settings(&self, settings: &Settings, at: i64, changed: &[String]) -> Result<()> {
        let body = to_json(settings)?;
        self.db()
            .execute(
                "INSERT INTO settings (version, saved_at, changed, body, sum) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![settings.version, at, to_json(&changed)?, body, checksum(&body)],
            )
            .map(drop)
            .map_err(failed)
    }

    fn insert_calibration(&self, calibration: &CalibrationData, at: i64) -> Result<()> {
        let body = to_json(calibration)?;
        self.db()
            .execute(
                "INSERT INTO calibration (id, saved_at, body, sum) VALUES (1, ?1, ?2, ?3)
                 ON CONFLICT (id) DO UPDATE
                 SET saved_at = excluded.saved_at, body = excluded.body, sum = excluded.sum",
                params![at, body, checksum(&body)],
            )
            .map(drop)
            .map_err(failed)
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
            let next = |table: &str| {
                db.query_row(&format!("SELECT coalesce(max(id), 0) + 1 FROM {table}"), [], |r| r.get(0))
            };
            let (settings, calibration, notice) = self.choices(&db)?;
            // Without it somebody opens the lid once, so damage is no reason to fail.
            let cube = db
                .query_row("SELECT value FROM meta WHERE key = 'cube'", [], |r| r.get::<_, String>(0))
                .optional()?;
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
                settings,
                calibration,
                last_run,
                cube: cube.and_then(|c| serde_json::from_str(&c).ok()),
                next_run: next("runs")?,
                next_reading: next("readings")?,
                notice: self.notice.clone().or(notice),
            })
        };
        read().map_err(failed)
    }

    fn save_settings(&self, settings: &Settings, at: i64, changed: &[String]) -> Result<()> {
        self.insert_settings(settings, at, changed)?;
        self.renew_copy();
        Ok(())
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
        self.insert_calibration(calibration, at)?;
        self.renew_copy();
        Ok(())
    }

    fn save_cube(&self, cube: Option<&KnownCube>) -> Result<()> {
        if let Some(known) = cube {
            self.hands().seen(&known.cube);
        }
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
                "UPDATE runs SET outcome = ?2, turns = ?3, times = ?4, total_ms = ?5, problem = ?6, detail = ?7,
                     action = ?8
                 WHERE id = ?1",
                params![
                    s.id,
                    outcome_text(s.outcome),
                    s.turns,
                    to_json(&s.times)?,
                    s.times.total_ms,
                    problem,
                    to_json(run)?,
                    // Only now is it known what the run has left.
                    to_json(&s.action)?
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
                replace(&folder, &name, &bytes).map_err(failed)?;
            }
        }
        sync(&folder).and_then(|()| sync(&self.pictures)).map_err(failed)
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
    use twist_api::{Face, Tips};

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

    fn with_settings(folder: &Path) -> Settings {
        let store = SqliteStore::open(folder, "test").unwrap();
        let mut settings = settings::defaults();
        settings.values.insert("run.keep".into(), 77.into());
        store.save_calibration(&CalibrationData::default(), 5).unwrap();
        store.save_settings(&settings, 6, &[]).unwrap();
        settings
    }

    #[test]
    fn a_damaged_database_costs_the_history_but_not_the_settings() {
        // The first page says what kind of file it is, and the second holds a table.
        for at in [0, 4096] {
            let folder = tempfile::tempdir().unwrap();
            let settings = with_settings(folder.path());
            let path = folder.path().join(DATABASE);
            let mut bytes = fs::read(&path).unwrap();
            bytes[at..at + 3000].fill(0x55);
            fs::write(&path, bytes).unwrap();

            let saved = SqliteStore::open(folder.path(), "test").unwrap().load().unwrap();
            assert_eq!(saved.settings.unwrap().values, settings.values);
            assert!(saved.calibration.is_some());
            assert_eq!(saved.notice.unwrap().message, problem::data_lost(true).message);
            // The next start has nothing to say.
            let saved = SqliteStore::open(folder.path(), "test").unwrap().load().unwrap();
            assert!(saved.settings.is_some() && saved.notice.is_none());
        }
    }

    /// Without that, a damaged card would cost another search for square and the speed of the other tips.
    #[test]
    fn what_is_known_about_the_tips_comes_back_from_the_copy() {
        let folder = tempfile::tempdir().unwrap();
        let mut known = CalibrationData {
            tips: Some(Tips::Corner),
            stored_at: [1.5, -2.0, 0.25, 0.0, 3.0, -0.5],
            fresh_tips: true,
            ..CalibrationData::default()
        };
        known.sets.claw.square_at = Some([0.5; 6]);
        known.sets.claw.profile = Some("Fast".into());
        known.sets.corner.square_at = Some(known.stored_at);
        with_settings(folder.path());
        SqliteStore::open(folder.path(), "test").unwrap().save_calibration(&known, 7).unwrap();
        fs::write(folder.path().join(DATABASE), "no database, but long enough to look like one".repeat(9))
            .unwrap();
        let saved = SqliteStore::open(folder.path(), "test").unwrap().load().unwrap();
        assert_eq!(saved.calibration.unwrap(), known);
    }

    #[test]
    fn a_damaged_copy_or_one_of_another_machine_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        with_settings(folder.path());
        for (copy, mode) in [(None, "real motors"), (Some("{\"machine\": \"te"), "test")] {
            fs::write(folder.path().join(DATABASE), "nothing like a database, and long enough".repeat(9))
                .unwrap();
            copy.inspect(|c| fs::write(folder.path().join(COPY), c).unwrap());
            let saved = SqliteStore::open(folder.path(), mode).unwrap().load().unwrap();
            assert!(saved.calibration.is_none());
            assert_eq!(saved.notice.unwrap().message, problem::data_lost(false).message);
        }
    }

    /// Damages the newest entry of a table, as a bad place on the memory card would.
    fn damage(folder: &Path, table: &str) {
        let db = Connection::open(folder.join(DATABASE)).unwrap();
        // Still well-formed, so only the checksum can tell.
        let sql = format!("UPDATE {table} SET body = replace(body, '4', '5') WHERE saved_at = 6");
        assert_eq!(db.execute(&sql, []).unwrap(), 1);
    }

    fn at_full_speed(folder: &Path) {
        let store = SqliteStore::open(folder, "test").unwrap();
        for (version, at) in [(1, 5), (2, 6)] {
            let mut settings = settings::defaults();
            settings.version = version;
            settings.values.insert("motion.profile".into(), "Full".into());
            settings.values.insert("run.keep".into(), 74.into());
            store.save_settings(&settings, at, &[]).unwrap();
        }
        store.save_calibration(&CalibrationData::default(), 6).unwrap();
    }

    #[test]
    fn settings_that_cant_be_read_mean_the_slowest_speed() {
        let folder = tempfile::tempdir().unwrap();
        at_full_speed(folder.path());
        damage(folder.path(), "settings");
        fs::remove_file(folder.path().join(COPY)).unwrap();
        for _ in 0..2 {
            let saved = SqliteStore::open(folder.path(), "test").unwrap().load().unwrap();
            let settings = saved.settings.unwrap();
            // An earlier version says Full, but the lost one may have said otherwise.
            assert_eq!(settings.values["motion.profile"], settings::FIRST_RUN);
            assert_eq!((settings.version, &settings.values["run.keep"]), (2, &74.into()));
            let notice = saved.notice.unwrap();
            assert_eq!(notice.code, "settings_lost");
            assert!(notice.fix.unwrap().contains("Pick a speed"));
        }
    }

    #[test]
    fn a_whole_copy_makes_up_for_a_damaged_entry() {
        let folder = tempfile::tempdir().unwrap();
        at_full_speed(folder.path());
        damage(folder.path(), "settings");
        damage(folder.path(), "calibration");
        let saved = SqliteStore::open(folder.path(), "test").unwrap().load().unwrap();
        let settings = saved.settings.unwrap();
        let of = |key: &str| settings.values[key].clone();
        assert_eq!((of("motion.profile"), of("run.keep")), ("Full".into(), 74.into()));
        assert!(saved.calibration.is_some() && saved.notice.is_none());
    }

    #[test]
    fn a_damaged_calibration_is_never_used() {
        let folder = tempfile::tempdir().unwrap();
        at_full_speed(folder.path());
        damage(folder.path(), "calibration");
        let copy = folder.path().join(COPY);
        fs::write(&copy, fs::read_to_string(&copy).unwrap().replace('8', "9")).unwrap();
        let saved = SqliteStore::open(folder.path(), "test").unwrap().load().unwrap();
        assert!(saved.calibration.is_none());
        assert_eq!(saved.notice.unwrap().code, "calibration_lost");
    }

    #[test]
    fn unfinished_pictures_are_deleted() {
        let folder = tempfile::tempdir().unwrap();
        let run = folder.path().join("pictures/3");
        fs::create_dir_all(&run).unwrap();
        fs::write(run.join("1-top-long.jpg"), "whole").unwrap();
        fs::write(run.join("1-top-short.jpg.part"), "ha").unwrap();
        let store = SqliteStore::open(folder.path(), "test").unwrap();
        assert_eq!(store.picture_names(3), ["1-top-long.jpg"]);
        assert_eq!(fs::read_dir(run).unwrap().count(), 1);
    }

    #[test]
    fn the_latest_time_comes_from_anything_stored() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(SqliteStore::open(folder.path(), "test").unwrap().latest_time().unwrap(), None);
        with_settings(folder.path());
        assert_eq!(SqliteStore::open(folder.path(), "test").unwrap().latest_time().unwrap(), Some(6));
    }

    #[test]
    fn the_cube_is_kept_and_forgotten() {
        let folder = tempfile::tempdir().unwrap();
        let cube =
            KnownCube { cube: "U".into(), up: Face::D, front: Face::R, same_caps: false, run: Vec::new() };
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
