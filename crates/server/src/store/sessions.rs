//! Sessions of times. One is chosen, and new times go there.

use chrono::{Local, TimeZone};
use rusqlite::{Connection, OptionalExtension, params};
use twist_api::Session;
use twist_machine::store::Result;

use super::{SqliteStore, failed};

/// In letters.
pub const LONGEST_NAME: usize = 60;

pub(super) fn chosen(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'session'", [], |r| r.get(0))
}

fn choose(db: &Connection, id: i64) -> rusqlite::Result<()> {
    db.execute("UPDATE meta SET value = CAST(?1 AS TEXT) WHERE key = 'session'", [id]).map(drop)
}

/// Those with times, those with a name of their own, and the chosen one.
pub(super) fn sessions(db: &Connection, chosen: i64) -> rusqlite::Result<Vec<Session>> {
    let mut query = db.prepare_cached(
        "SELECT s.id, s.name, coalesce(t.solves, 0) FROM sessions s
         LEFT JOIN (
             SELECT session, count(*) AS solves, max(id) AS last FROM times
             WHERE deleted = 0 AND practiced IS NULL GROUP BY session
         ) t ON t.session = s.id
         WHERE s.deleted = 0 AND (t.solves > 0 OR s.renamed = 1 OR s.id = ?1)
         ORDER BY t.last DESC NULLS FIRST, s.id DESC",
    )?;
    query
        .query_map([chosen], |r| Ok(Session { id: r.get(0)?, name: r.get(1)?, solves: r.get(2)? }))?
        .collect()
}

/// Such as `28 Dec`, or `28 Dec, 2` for the second one of a day.
fn name_for(db: &Connection, at: i64, but: Option<i64>) -> rusqlite::Result<String> {
    let day = Local.timestamp_millis_opt(at).single().unwrap_or_default().format("%-d %b").to_string();
    let mut taken = db.prepare("SELECT 1 FROM sessions WHERE name = ?1 AND deleted = 0 AND id IS NOT ?2")?;
    let mut name = day.clone();
    let mut n = 1;
    while taken.exists(params![name, but])? {
        n += 1;
        name = format!("{day}, {n}");
    }
    Ok(name)
}

/// The session that holds the times of duels, apart from anybody's own. A new one if it was deleted.
pub(super) fn duels(db: &Connection, at: i64) -> rusqlite::Result<i64> {
    let sql = "SELECT s.id FROM meta m JOIN sessions s ON s.id = CAST(m.value AS INTEGER)
               WHERE m.key = 'duels' AND s.deleted = 0";
    if let Some(id) = db.query_row(sql, [], |r| r.get(0)).optional()? {
        return Ok(id);
    }
    db.execute("INSERT INTO sessions (name, renamed, created_at) VALUES ('Duels', 1, ?1)", [at])?;
    let id = db.last_insert_rowid();
    db.execute("INSERT OR REPLACE INTO meta VALUES ('duels', CAST(?1 AS TEXT))", [id])?;
    Ok(id)
}

/// The chosen session, if nothing was ever done with it.
fn unused(db: &Connection) -> rusqlite::Result<Option<i64>> {
    db.query_row(
        "SELECT id FROM sessions WHERE id = ?1 AND renamed = 0 AND deleted = 0
         AND NOT EXISTS (SELECT 1 FROM times WHERE session = ?1)",
        [chosen(db)?],
        |r| r.get(0),
    )
    .optional()
}

/// Makes a new session, or takes the chosen one for it if that is unused, and chooses it.
fn begin(db: &Connection, at: i64) -> rusqlite::Result<i64> {
    let unused = unused(db)?;
    let name = name_for(db, at, unused)?;
    let id = if let Some(id) = unused {
        db.execute("UPDATE sessions SET name = ?2, created_at = ?3 WHERE id = ?1", params![id, name, at])?;
        id
    } else {
        db.execute("INSERT INTO sessions (name, created_at) VALUES (?1, ?2)", params![name, at])?;
        db.last_insert_rowid()
    };
    choose(db, id)?;
    Ok(id)
}

impl SqliteStore {
    /// Makes a new session, named by its date, and chooses it. If the chosen one is still unused, that becomes
    /// the new one.
    pub fn new_session(&self, at: i64) -> Result<i64> {
        let make = |db: &mut Connection| -> rusqlite::Result<i64> {
            let change = db.transaction()?;
            let id = begin(&change, at)?;
            change.commit()?;
            Ok(id)
        };
        let id = make(&mut self.db()).map_err(failed)?;
        self.tell_times_changed();
        Ok(id)
    }

    /// False if there is no such session.
    pub fn choose_session(&self, id: i64) -> Result<bool> {
        let pick = |db: &Connection| -> rusqlite::Result<bool> {
            let there = db.prepare("SELECT 1 FROM sessions WHERE id = ?1 AND deleted = 0")?.exists([id])?;
            if there {
                choose(db, id)?;
            }
            Ok(there)
        };
        let there = pick(&self.db()).map_err(failed)?;
        self.tell_times_changed();
        Ok(there)
    }

    /// False if there is no such session.
    pub fn rename_session(&self, id: i64, name: &str) -> Result<bool> {
        let sql = "UPDATE sessions SET name = ?2, renamed = 1 WHERE id = ?1";
        let changed = self.db().execute(sql, params![id, name]).map_err(failed)?;
        self.tell_times_changed();
        Ok(changed > 0)
    }

    /// Leaves out a session with all its times, but not the practice that was done meanwhile. If it was the
    /// chosen one, the one used last before it takes over, or a new one. False if there is no such session.
    pub fn delete_session(&self, id: i64, at: i64) -> Result<bool> {
        let delete = |db: &mut Connection| -> rusqlite::Result<bool> {
            let change = db.transaction()?;
            let there =
                change.execute("UPDATE sessions SET deleted = 1 WHERE id = ?1 AND deleted = 0", [id])?;
            if chosen(&change)? == id {
                match sessions(&change, id)?.first() {
                    Some(next) => choose(&change, next.id)?,
                    None => drop(begin(&change, at)?),
                }
            }
            change.commit()?;
            Ok(there > 0)
        };
        let there = delete(&mut self.db()).map_err(failed)?;
        self.tell_times_changed();
        Ok(there)
    }

    /// Takes a deleted session back in, and chooses it. False if there is no such session.
    pub fn restore_session(&self, id: i64) -> Result<bool> {
        let changed =
            self.db().execute("UPDATE sessions SET deleted = 0 WHERE id = ?1", [id]).map_err(failed)?;
        Ok(changed > 0 && self.choose_session(id)?)
    }
}

#[cfg(test)]
mod tests {
    use twist_api::TimeSource;

    use super::*;
    use crate::store::times::NewTime;

    fn names(store: &SqliteStore) -> Vec<(String, u32)> {
        store.times(0).unwrap().sessions.into_iter().map(|s| (s.name, s.solves)).collect()
    }

    fn solve(store: &SqliteStore, at: i64) -> i64 {
        store.add_time(&NewTime::new(TimeSource::Mat, at, 20_000)).unwrap().id
    }

    #[test]
    fn sessions_are_named_by_date_and_only_kept_if_used() {
        let folder = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(folder.path(), "test").unwrap();
        let noon = |day| Local.with_ymd_and_hms(2030, 3, day, 12, 0, 0).unwrap().timestamp_millis();
        assert_eq!(names(&store), [("First times".into(), 0)]);
        // Nothing was in the first one yet.
        let one = store.new_session(noon(7)).unwrap();
        assert_eq!(store.new_session(noon(8)).unwrap(), one);
        assert_eq!(names(&store), [("8 Mar".into(), 0)]);
        solve(&store, 100_000);

        let two = store.new_session(noon(8)).unwrap();
        assert_eq!(names(&store), [("8 Mar, 2".into(), 0), ("8 Mar".into(), 1)]);
        assert!(store.choose_session(one).unwrap());
        assert_eq!(names(&store), [("8 Mar".into(), 1)]);

        // One with a name is wanted, even while it's empty.
        assert!(store.rename_session(two, "One-handed").unwrap());
        assert_eq!(names(&store), [("One-handed".into(), 0), ("8 Mar".into(), 1)]);
        assert!(!store.choose_session(99).unwrap());
        assert!(!store.rename_session(99, "Nothing").unwrap());

        // The one used last comes first, whatever is chosen.
        store.choose_session(two).unwrap();
        solve(&store, 200_000);
        store.choose_session(one).unwrap();
        assert_eq!(names(&store), [("One-handed".into(), 1), ("8 Mar".into(), 1)]);
        assert_eq!(store.times(0).unwrap().session, one);
    }

    #[test]
    fn a_deleted_session_comes_back_with_all_its_times() {
        let folder = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(folder.path(), "test").unwrap();
        solve(&store, 100_000);
        let two = store.new_session(1).unwrap();
        store.rename_session(two, "One-handed").unwrap();
        solve(&store, 200_000);
        solve(&store, 300_000);
        let before = store.times(50).unwrap();

        assert!(store.delete_session(two, 1).unwrap());
        assert!(!store.delete_session(two, 1).unwrap());
        assert!(!store.choose_session(two).unwrap());
        assert_eq!((names(&store), store.times(0).unwrap().session), (vec![("First times".into(), 1)], 1));
        assert!(store.restore_session(two).unwrap());
        assert_eq!(store.times(50).unwrap(), before);
        // One that isn't chosen goes without changing what is.
        store.delete_session(1, 1).unwrap();
        assert_eq!((names(&store).len(), store.times(0).unwrap().session), (1, two));
    }

    #[test]
    fn there_is_always_a_session() {
        let folder = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(folder.path(), "test").unwrap();
        let noon = Local.with_ymd_and_hms(2030, 3, 7, 12, 0, 0).unwrap().timestamp_millis();
        solve(&store, 100_000);
        store.delete_session(1, noon).unwrap();
        assert_eq!(names(&store), [("7 Mar".into(), 0)]);
        // Even if it's empty.
        store.delete_session(2, noon).unwrap();
        assert_eq!(names(&store), [("7 Mar".into(), 0)]);
        // The one made in between goes with the undo.
        store.restore_session(1).unwrap();
        assert_eq!(names(&store), [("First times".into(), 1)]);
    }

    #[test]
    fn deleting_all_times_loses_no_session_that_can_be_undone() {
        let folder = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(folder.path(), "test").unwrap();
        let id = solve(&store, 100_000);
        store.keep_time(id, false).unwrap();
        store.new_session(1).unwrap();
        store.keep_time(id, true).unwrap();
        assert_eq!(names(&store).len(), 2);
    }
}
