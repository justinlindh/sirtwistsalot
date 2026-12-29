//! What the library of famous solves keeps on disk: the newest list, and the solves that people added here.

use std::collections::HashMap;

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use twist_api::Time;
use twist_machine::store::Result;

use super::times::time;
use super::{SqliteStore, checksum, failed, from_json, to_json};

/// The newest list that was fetched, as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    pub text: String,
    /// The server's name for this version of the file.
    pub etag: Option<String>,
}

/// A solve that somebody typed in. It was checked before it got here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnSolve {
    /// When it was added.
    pub at: i64,
    pub player: String,
    pub ms: u32,
    pub scramble: String,
    pub turns: String,
    pub turns_by: Option<String>,
}

/// When a famous solve was first here, or 0 if it was from the beginning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub at: i64,
    pub with_turns: bool,
}

const CHECKED: &str = "famous_checked_at";
/// How many of a smart cube's quickest solves are read, in case one can't be used.
const BEST: u32 = 10;

fn own(row: &Row) -> rusqlite::Result<(i64, OwnSolve)> {
    Ok((row.get(0)?, from_json(&row.get::<_, String>(1)?)?))
}

impl SqliteStore {
    /// `None` if there was none, or if it's damaged.
    pub fn fetched_list(&self) -> Result<Option<Fetched>> {
        let found = self
            .db()
            .query_row("SELECT body, etag, sum FROM famous_list", [], |r| {
                Ok((Fetched { text: r.get(0)?, etag: r.get(1)? }, r.get::<_, u32>(2)?))
            })
            .optional()
            .map_err(failed)?;
        Ok(found.filter(|(list, sum)| checksum(&list.text) == *sum).map(|(list, _)| list))
    }

    pub fn save_fetched_list(&self, list: &Fetched) -> Result<()> {
        self.db()
            .execute(
                "INSERT OR REPLACE INTO famous_list (id, body, sum, etag) VALUES (1, ?1, ?2, ?3)",
                params![list.text, checksum(&list.text), list.etag],
            )
            .map(drop)
            .map_err(failed)
    }

    /// When somebody last answered whether there is a newer list.
    pub fn list_checked_at(&self) -> Result<Option<i64>> {
        self.db()
            .query_row("SELECT CAST(value AS INTEGER) FROM meta WHERE key = ?1", [CHECKED], |r| r.get(0))
            .optional()
            .map_err(failed)
    }

    pub fn save_list_checked_at(&self, at: i64) -> Result<()> {
        self.db()
            .execute("INSERT OR REPLACE INTO meta VALUES (?1, ?2)", params![CHECKED, at.to_string()])
            .map(drop)
            .map_err(failed)
    }

    pub fn seen_solves(&self) -> Result<HashMap<String, Seen>> {
        let db = self.db();
        let read = || {
            db.prepare("SELECT solve, at, with_turns FROM famous_seen")?
                .query_map([], |r| Ok((r.get(0)?, Seen { at: r.get(1)?, with_turns: r.get(2)? })))?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(failed)
    }

    pub fn save_seen_solves(&self, seen: &[(String, Seen)]) -> Result<()> {
        let mut db = self.db();
        let mut write = || {
            let change = db.transaction()?;
            for (solve, seen) in seen {
                change.execute(
                    "INSERT OR REPLACE INTO famous_seen VALUES (?1, ?2, ?3)",
                    params![solve, seen.at, seen.with_turns],
                )?;
            }
            change.commit()
        };
        write().map_err(failed)
    }

    /// Returns its number.
    pub fn add_own_solve(&self, solve: &OwnSolve) -> Result<i64> {
        let body = to_json(solve)?;
        let db = self.db();
        db.execute("INSERT INTO own_solves (at, body) VALUES (?1, ?2)", params![solve.at, body])
            .map_err(failed)?;
        Ok(db.last_insert_rowid())
    }

    /// The newest first, with their numbers.
    pub fn own_solves(&self) -> Result<Vec<(i64, OwnSolve)>> {
        let db = self.db();
        let read = || {
            db.prepare_cached("SELECT id, body FROM own_solves WHERE deleted = 0 ORDER BY id DESC")?
                .query_map([], own)?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(failed)
    }

    pub fn own_solve(&self, id: i64) -> Result<Option<OwnSolve>> {
        self.db()
            .query_row("SELECT id, body FROM own_solves WHERE id = ?1 AND deleted = 0", [id], own)
            .optional()
            .map(|found| found.map(|(_, solve)| solve))
            .map_err(failed)
    }

    /// Leaves one out of everything, or takes it back in. False if there is no such solve.
    pub fn keep_own_solve(&self, id: i64, keep: bool) -> Result<bool> {
        let sql = "UPDATE own_solves SET deleted = ?2 WHERE id = ?1";
        self.db().execute(sql, params![id, !keep]).map(|changed| changed > 0).map_err(failed)
    }

    /// The quickest solves whose scramble and turns are known, from all sessions.
    pub fn best_with_turns(&self) -> Result<Vec<Time>> {
        let db = self.db();
        let read = || {
            let sql = format!(
                "SELECT {} FROM times WHERE deleted = 0 AND player IS NULL AND practiced IS NULL AND penalty IS NULL
                 AND scramble IS NOT NULL AND turns <> '[]' ORDER BY ms, id LIMIT {BEST}",
                super::times::TIME
            );
            db.prepare_cached(&sql)?.query_map([], time)?.collect::<rusqlite::Result<_>>()
        };
        read().map_err(failed)
    }
}

#[cfg(test)]
impl SqliteStore {
    /// As if the cube had come from the machine with this scramble.
    pub fn set_scramble(&self, time: i64, scramble: &str) {
        self.db().execute("UPDATE times SET scramble = ?2 WHERE id = ?1", params![time, scramble]).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use twist_api::{TimeSource, TimedTurn};

    use super::*;
    use crate::store::times::NewTime;

    fn store(folder: &std::path::Path) -> SqliteStore {
        SqliteStore::open(folder, "test").unwrap()
    }

    #[test]
    fn a_damaged_list_counts_as_none() {
        let folder = tempfile::tempdir().unwrap();
        let store = store(folder.path());
        assert_eq!(store.fetched_list().unwrap(), None);
        for etag in [None, Some("\"two\"".to_string())] {
            let list = Fetched { text: "{\"solves\": []}".into(), etag };
            store.save_fetched_list(&list).unwrap();
            assert_eq!(store.fetched_list().unwrap(), Some(list));
        }
        store.db().execute("UPDATE famous_list SET body = replace(body, 'solves', 'wolves')", []).unwrap();
        assert_eq!(store.fetched_list().unwrap(), None);
    }

    #[test]
    fn the_best_one_with_turns_is_found_by_its_index() {
        let folder = tempfile::tempdir().unwrap();
        let store = store(folder.path());
        let add = |at: i64, ms, turns: &[&str], scramble: Option<&str>| {
            let turns = turns.iter().map(|t| TimedTurn { turn: t.to_string(), ms: 0 }).collect();
            store
                .add_time(&NewTime { turns, ..NewTime::new(TimeSource::SmartCube, at * 100_000, ms) })
                .unwrap();
            store
                .db()
                .execute("UPDATE times SET scramble = ?1 WHERE at = ?2", params![scramble, at * 100_000])
                .unwrap();
        };
        add(1, 9000, &["R"], None);
        add(2, 8000, &[], Some("R'"));
        add(3, 20_000, &["R"], Some("R'"));
        add(4, 19_000, &["R"], Some("R'"));
        let best: Vec<u32> = store.best_with_turns().unwrap().iter().map(|t| t.ms).collect();
        assert_eq!(best, [19_000, 20_000]);
        let plan: String = store
            .db()
            .query_row(
                "EXPLAIN QUERY PLAN SELECT id FROM times WHERE deleted = 0 AND player IS NULL AND practiced IS NULL AND penalty IS NULL
                 AND scramble IS NOT NULL AND turns <> '[]' ORDER BY ms, id LIMIT 10",
                [],
                |r| r.get(3),
            )
            .unwrap();
        assert!(plan.contains("times_with_turns"), "{plan}");
    }
}
