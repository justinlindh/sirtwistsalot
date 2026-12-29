//! What the races of a session say about the person. Each race hangs on the time it ended with, so deleting that
//! time undoes the race as well.

use rusqlite::{Connection, OptionalExtension, params};
use twist_machine::store::Result;

use super::averages::{now_and_best, to_ms};
use super::sessions::chosen;
use super::times::counting;
use super::{SqliteStore, failed};
use crate::race::even::{Even, Side, UNKNOWN_MS};

/// How many races the page shows.
const SHOWN: u32 = 10;

/// Where somebody stands in the chosen session.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub session: i64,
    pub even: Even,
    /// The last few races, oldest first.
    pub won: Vec<bool>,
}

pub struct NewRace {
    /// The number of the time that it ended with.
    pub time: i64,
    pub to_beat_ms: u32,
    pub won: bool,
    /// What Even is from now on, for a race at that level.
    pub even_ms: Option<u32>,
}

/// The average of 12, or of 5, or of what there is.
fn usual(times: &[u32]) -> Option<u32> {
    let average = |of| now_and_best(times, of).and_then(|(now, _)| to_ms(now));
    let mean = || {
        let known: Vec<u64> = times.iter().filter_map(|t| to_ms(*t)).map(u64::from).collect();
        (!known.is_empty()).then(|| (known.iter().sum::<u64>() / known.len() as u64) as u32)
    };
    average(12).or_else(|| average(5)).or_else(mean)
}

fn standing(db: &Connection, session: i64) -> rusqlite::Result<Standing> {
    const RACES: &str = "FROM races r JOIN times t ON t.id = r.time WHERE t.session = ?1 AND t.deleted = 0";
    let last = db
        .prepare_cached(&format!(
            "SELECT r.even_ms, t.ms, r.to_beat_ms {RACES} AND r.even_ms IS NOT NULL ORDER BY r.id DESC LIMIT 1"
        ))?
        .query_row([session], |r| Ok((r.get(0)?, Side::of(r.get(1)?, r.get(2)?))))
        .optional()?;
    let mut won = db
        .prepare_cached(&format!("SELECT r.won {RACES} ORDER BY r.id DESC LIMIT ?2"))?
        .query_map(params![session, SHOWN], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<bool>>>()?;
    won.reverse();
    let even = match last {
        Some((ms, side)) => Even { ms, known: true, before: Some(side) },
        None => {
            let usual = usual(&counting(db, session)?);
            Even { ms: usual.unwrap_or(UNKNOWN_MS), known: usual.is_some(), before: None }
        }
    };
    Ok(Standing { session, even, won })
}

impl SqliteStore {
    /// In the chosen session.
    pub fn standing(&self) -> Result<Standing> {
        let db = self.db();
        chosen(&db).and_then(|session| standing(&db, session)).map_err(failed)
    }

    /// In place of an earlier one with the same time.
    pub fn add_race(&self, race: &NewRace) -> Result<()> {
        let add = |db: &mut Connection| -> rusqlite::Result<()> {
            let change = db.transaction()?;
            change.execute("DELETE FROM races WHERE time = ?1", [race.time])?;
            change.execute(
                "INSERT INTO races (time, to_beat_ms, won, even_ms) VALUES (?1, ?2, ?3, ?4)",
                params![race.time, race.to_beat_ms, race.won, race.even_ms],
            )?;
            change.commit()
        };
        add(&mut self.db()).map_err(failed)
    }

    /// A race that waits for the person, as text. It goes on after a restart.
    pub fn keep_race(&self, race: Option<&str>) -> Result<()> {
        let db = self.db();
        let done = match race {
            Some(text) => db.execute("INSERT OR REPLACE INTO meta VALUES ('race', ?1)", [text]),
            None => db.execute("DELETE FROM meta WHERE key = 'race'", []),
        };
        done.map(drop).map_err(failed)
    }

    pub fn kept_race(&self) -> Result<Option<String>> {
        self.db()
            .query_row("SELECT value FROM meta WHERE key = 'race'", [], |r| r.get(0))
            .optional()
            .map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use twist_api::TimeSource;

    use super::*;
    use crate::store::times::NewTime;

    fn store() -> (tempfile::TempDir, SqliteStore) {
        let folder = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(folder.path(), "test").unwrap();
        (folder, store)
    }

    fn time(store: &SqliteStore, n: i64, ms: u32) -> i64 {
        store.add_time(&NewTime::new(TimeSource::Typed, n * 100_000, ms)).unwrap().id
    }

    #[test]
    fn even_begins_with_what_the_session_knows() {
        let (_folder, store) = store();
        let even = |store: &SqliteStore| {
            let even = store.standing().unwrap().even;
            (even.ms, even.known)
        };
        assert_eq!(even(&store), (60_000, false));
        time(&store, 1, 20_000);
        time(&store, 2, 23_000);
        assert_eq!(even(&store), (21_500, true));
        for (n, ms) in [(3, 24_000), (4, 25_000), (5, 90_000)] {
            time(&store, n, ms);
        }
        assert_eq!(even(&store), (24_000, true), "the average of 5");
        for n in 6..13 {
            time(&store, n, 30_000);
        }
        assert_eq!(even(&store), (28_200, true), "the average of 12");
    }

    #[test]
    fn a_deleted_time_undoes_its_race_and_sessions_keep_theirs_apart() {
        let (_folder, store) = store();
        let race = |n, ms, even_ms, won| {
            let time = time(&store, n, ms);
            store.add_race(&NewRace { time, to_beat_ms: 20_000, won, even_ms }).unwrap();
            time
        };
        race(1, 19_000, Some(19_200), true);
        let last = race(2, 40_000, Some(20_000), false);
        race(3, 10_000, None, true);
        let now = store.standing().unwrap();
        assert_eq!(now.even, Even { ms: 20_000, known: true, before: Some(Side::Slower) });
        assert_eq!(now.won, [true, false, true]);
        store.keep_time(last, false).unwrap();
        let now = store.standing().unwrap();
        assert_eq!(now.even, Even { ms: 19_200, known: true, before: Some(Side::Near) });
        assert_eq!(now.won, [true, true]);

        let first = now.session;
        store.new_session(1_000_000).unwrap();
        assert_eq!(store.standing().unwrap().even.ms, 60_000);
        assert!(store.standing().unwrap().won.is_empty());
        store.choose_session(first).unwrap();
        assert_eq!(store.standing().unwrap().even.ms, 19_200);
    }
}
