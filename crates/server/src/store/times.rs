//! Times of cubes solved by hand. Whatever measures one hands it in through [`SqliteStore::add_time`].

use std::sync::MutexGuard;

use rusqlite::{Connection, OptionalExtension, Row, params};
use twist_api::{Split, Time, TimeSource, TimedTurn};
use twist_machine::store::{Result, StoreError};
use twist_screen::{ByHand, RECENT, Yours};

use super::{SqliteStore, failed, from_json, to_json, trimmed_mean};
use crate::hands::Hands;

const MOST_SPLITS: usize = 8;
/// How many of the latest times may be the same solve, measured by something else.
const LOOK_BACK: i64 = 8;

/// What a source knows of one solve. The session, the scramble and the case are found here.
#[derive(Clone, Debug)]
pub struct NewTime {
    pub source: TimeSource,
    /// When it ended, by this computer's clock.
    pub at: i64,
    pub ms: u32,
    /// For a source that repeats a time until it gets an answer. The same number and time as the last one
    /// from this source are the same solve.
    pub number: Option<u32>,
    pub splits: Vec<Split>,
    pub turns: Vec<TimedTurn>,
    /// What the machine took for the same scramble, if this was a race.
    pub machine_ms: Option<u32>,
}

impl NewTime {
    pub fn new(source: TimeSource, at: i64, ms: u32) -> Self {
        NewTime { source, at, ms, number: None, splits: Vec::new(), turns: Vec::new(), machine_ms: None }
    }

    fn began_at(&self) -> i64 {
        self.at - i64::from(self.ms)
    }
}

fn source_text(source: TimeSource) -> &'static str {
    match source {
        TimeSource::Touchscreen => "touchscreen",
        TimeSource::Mat => "mat",
        TimeSource::SmartCube => "smart_cube",
        TimeSource::Typed => "typed",
    }
}

/// Of two sources for one solve, the time of the higher one counts. `None` never shares a solve.
fn rank(source: TimeSource) -> Option<u8> {
    match source {
        TimeSource::Mat => Some(3),
        TimeSource::Touchscreen => Some(2),
        TimeSource::SmartCube => Some(1),
        TimeSource::Typed => None,
    }
}

/// Nobody solves two cubes at once. The clocks don't start and stop at the same moment, and one may be heard
/// of a little later than the other.
fn overlap(new: &NewTime, old: &Time) -> bool {
    let began = new.began_at().max(old.at - i64::from(old.ms));
    let ended = new.at.min(old.at);
    2 * (ended - began) > i64::from(new.ms.min(old.ms))
}

const TIME: &str =
    "id, at, ms, session, source, scramble, practiced, splits, turns, penalty, player, machine_ms";

fn time(row: &Row) -> rusqlite::Result<Time> {
    let word = |text: String| format!("\"{text}\"");
    let penalty: Option<String> = row.get(9)?;
    Ok(Time {
        id: row.get(0)?,
        at: row.get(1)?,
        ms: row.get(2)?,
        session: row.get(3)?,
        source: from_json(&word(row.get(4)?))?,
        scramble: row.get(5)?,
        case: row.get(6)?,
        splits: from_json(&row.get::<_, String>(7)?)?,
        turns: from_json(&row.get::<_, String>(8)?)?,
        penalty: penalty.map(|p| from_json(&word(p))).transpose()?,
        player: row.get(10)?,
        machine_ms: row.get(11)?,
    })
}

fn find(db: &Connection, id: i64) -> rusqlite::Result<Option<Time>> {
    db.query_row(&format!("SELECT {TIME} FROM times WHERE id = ?1"), [id], time).optional()
}

fn chosen(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'session'", [], |r| r.get(0))
}

/// The number of a time that this one only repeats.
fn repeated(db: &Connection, new: &NewTime) -> rusqlite::Result<Option<i64>> {
    db.query_row(
        "SELECT time FROM last_heard WHERE source = ?1 AND number = ?2 AND ms = ?3",
        params![source_text(new.source), new.number, new.ms],
        |r| r.get(0),
    )
    .optional()
}

/// The same solve, measured by something else.
fn other_half(db: &Connection, new: &NewTime) -> rusqlite::Result<Option<Time>> {
    if rank(new.source).is_none() {
        return Ok(None);
    }
    let mut query = db.prepare_cached(&format!("SELECT {TIME} FROM times ORDER BY id DESC LIMIT ?1"))?;
    for old in query.query_map([LOOK_BACK], time)? {
        let old = old?;
        if old.source != new.source && rank(old.source).is_some() && overlap(new, &old) {
            return Ok(Some(old));
        }
    }
    Ok(None)
}

impl SqliteStore {
    pub fn hands(&self) -> MutexGuard<'_, Hands> {
        self.hands.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The one way in for every time. It's on disk when this returns.
    ///
    /// The same solve from two sources makes one time. The mat's counts if there is one, then the
    /// touchscreen's, and what only the other knows is added to it.
    pub fn add_time(&self, new: &NewTime) -> Result<Time> {
        let mut db = self.db();
        let mut hands = self.hands();
        let change = db.transaction().map_err(failed)?;
        if let Some(id) = repeated(&change, new).map_err(failed)? {
            return find(&change, id).map_err(failed)?.ok_or_else(|| StoreError("a time is missing".into()));
        }
        let half = other_half(&change, new).map_err(failed)?;
        let is_new = half.is_none();
        let mut with_given = false;
        let mut whole = half.unwrap_or_else(|| Time {
            id: 0,
            at: new.at,
            ms: new.ms,
            session: 0,
            source: new.source,
            scramble: None,
            case: None,
            splits: Vec::new(),
            turns: Vec::new(),
            penalty: None,
            player: None,
            machine_ms: None,
        });
        if rank(new.source) > rank(whole.source) {
            (whole.source, whole.at, whole.ms) = (new.source, new.at, new.ms);
        }
        if !new.splits.is_empty() {
            whole.splits = new.splits.iter().take(MOST_SPLITS).cloned().collect();
        }
        if !new.turns.is_empty() {
            whole.turns = new.turns.clone();
        }
        whole.machine_ms = whole.machine_ms.or(new.machine_ms);
        if is_new {
            let is_deleted = |id| {
                change
                    .query_row("SELECT deleted FROM times WHERE id = ?1", [id], |r| r.get(0))
                    .unwrap_or(false)
            };
            if let Some(given) = hands.given(new.began_at(), is_deleted) {
                (whole.scramble, whole.case) = (given.scramble.clone(), given.case.clone());
                with_given = true;
            }
            whole.session = chosen(&change).map_err(failed)?;
        }

        let (splits, turns) = (to_json(&whole.splits)?, to_json(&whole.turns)?);
        let write = || -> rusqlite::Result<i64> {
            let source = source_text(whole.source);
            let id = if is_new {
                change.execute(
                    "INSERT INTO times (session, at, ms, source, scramble, practiced, splits, turns, machine_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        whole.session,
                        whole.at,
                        whole.ms,
                        source,
                        whole.scramble,
                        whole.case,
                        splits,
                        turns,
                        whole.machine_ms
                    ],
                )?;
                change.last_insert_rowid()
            } else {
                change.execute(
                    "UPDATE times SET at = ?2, ms = ?3, source = ?4, splits = ?5, turns = ?6, machine_ms = ?7
                     WHERE id = ?1",
                    params![whole.id, whole.at, whole.ms, source, splits, turns, whole.machine_ms],
                )?;
                whole.id
            };
            if let Some(number) = new.number {
                change.execute(
                    "INSERT OR REPLACE INTO last_heard (source, number, ms, time) VALUES (?1, ?2, ?3, ?4)",
                    params![source_text(new.source), number, new.ms, id],
                )?;
            }
            Ok(id)
        };
        whole.id = write().map_err(failed)?;
        change.commit().map_err(failed)?;
        if is_new {
            hands.timed(whole.id, with_given);
        }
        Ok(whole)
    }

    /// Everything about one time, unless it was deleted.
    pub fn time(&self, id: i64) -> Result<Option<Time>> {
        self.db()
            .query_row(&format!("SELECT {TIME} FROM times WHERE id = ?1 AND deleted = 0"), [id], time)
            .optional()
            .map_err(failed)
    }

    /// Leaves a time out of everything, or takes it back in. False if there is no such time.
    pub fn keep_time(&self, id: i64, keep: bool) -> Result<bool> {
        self.db()
            .execute("UPDATE times SET deleted = ?2 WHERE id = ?1", params![id, !keep])
            .map(|changed| changed > 0)
            .map_err(failed)
    }

    // For the touchscreen.

    /// Returns what the time is called.
    pub fn add_by_hand(&self, number: u16, ms: u32, machine_ms: Option<u32>, at: i64) -> Result<i64> {
        let number = Some(number.into());
        let new = NewTime { number, machine_ms, ..NewTime::new(TimeSource::Touchscreen, at, ms) };
        Ok(self.add_time(&new)?.id)
    }

    pub fn keep_by_hand(&self, id: i64, keep: bool) -> Result<()> {
        self.keep_time(id, keep).map(drop)
    }

    /// Of the chosen session.
    pub fn by_hand(&self) -> Result<Yours> {
        let db = self.db();
        let read = || -> rusqlite::Result<Yours> {
            let session = chosen(&db)?;
            let (solves, best_ms) = db.query_row(
                "SELECT count(*), min(ms) FROM times WHERE deleted = 0 AND practiced IS NULL AND session = ?1",
                [session],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let mut query = db.prepare_cached(
                "SELECT id, ms, machine_ms, practiced IS NULL FROM times
                 WHERE deleted = 0 AND session = ?1 ORDER BY id DESC LIMIT ?2",
            )?;
            let recent = query
                .query_map([session, RECENT as i64], |r| {
                    Ok((ByHand { id: r.get(0)?, ms: r.get(1)?, machine_ms: r.get(2)? }, r.get(3)?))
                })?
                .collect::<rusqlite::Result<Vec<(ByHand, bool)>>>()?;
            let times: Vec<u32> = recent.iter().filter(|(_, counts)| *counts).map(|(s, _)| s.ms).collect();
            let recent = recent.into_iter().map(|(s, _)| s).collect();
            Ok(Yours { solves, best_ms, average_of_5_ms: trimmed_mean(&times, 5), recent })
        };
        read().map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use twist_api::TimeSource::{Mat, SmartCube, Touchscreen, Typed};

    use super::*;
    use crate::hands::Given;

    fn store() -> (tempfile::TempDir, SqliteStore) {
        let folder = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(folder.path(), "test").unwrap();
        (folder, store)
    }

    fn count(store: &SqliteStore) -> i64 {
        store.db().query_row("SELECT count(*) FROM times", [], |r| r.get(0)).unwrap()
    }

    /// A smart cube's view of a solve that a mat measured as 20 s, ending at 100 s.
    fn from_cube() -> NewTime {
        NewTime {
            splits: vec![Split { name: "Cross".into(), ms: 3000, look_ms: Some(900) }],
            turns: vec![TimedTurn { turn: "R'".into(), ms: 0 }],
            ..NewTime::new(SmartCube, 99_600, 19_100)
        }
    }

    #[test]
    fn two_sources_for_one_solve_make_one_time() {
        let mat = NewTime::new(Mat, 100_000, 20_000);
        for order in [[mat.clone(), from_cube()], [from_cube(), mat.clone()]] {
            let (_folder, store) = store();
            let first = store.add_time(&order[0]).unwrap();
            let both = store.add_time(&order[1]).unwrap();
            assert_eq!((both.id, count(&store)), (first.id, 1));
            assert_eq!((both.source, both.at, both.ms), (Mat, 100_000, 20_000));
            assert_eq!((&both.splits, &both.turns), (&from_cube().splits, &from_cube().turns));
            assert_eq!(store.time(both.id).unwrap(), Some(both));
        }
    }

    #[test]
    fn the_touchscreen_counts_before_a_smart_cube() {
        let (_folder, store) = store();
        store.add_time(&NewTime::new(Touchscreen, 100_000, 20_000)).unwrap();
        let both = store.add_time(&from_cube()).unwrap();
        assert_eq!((both.source, both.ms, both.splits.len(), count(&store)), (Touchscreen, 20_000, 1, 1));
    }

    #[test]
    fn solves_after_one_another_stay_apart() {
        let (_folder, store) = store();
        store.add_time(&NewTime::new(Mat, 100_000, 20_000)).unwrap();
        // The next one, even if it's heard of a little late.
        store.add_time(&NewTime::new(SmartCube, 115_000, 15_300)).unwrap();
        // Two mats are two people.
        store.add_time(&NewTime::new(Mat, 100_000, 20_000)).unwrap();
        store.add_time(&NewTime::new(Typed, 100_000, 20_000)).unwrap();
        assert_eq!(count(&store), 4);
    }

    #[test]
    fn a_repeat_is_known_even_after_the_mat_has_changed_the_time() {
        let (_folder, store) = store();
        let id = store.add_by_hand(3, 19_900, None, 100_000).unwrap();
        store.add_time(&NewTime::new(Mat, 100_100, 20_000)).unwrap();
        assert_eq!(store.add_by_hand(3, 19_900, None, 400_000).unwrap(), id);
        assert_eq!(count(&store), 1);
        assert_eq!(store.time(id).unwrap().unwrap().ms, 20_000);
    }

    #[test]
    fn a_time_gets_the_scramble_in_the_hands_once() {
        let (_folder, store) = store();
        let scramble = Some("R U2 F'".to_string());
        store.hands().made(Given { scramble: scramble.clone(), case: Some("PLL T".into()) }, None);
        store.hands().opened(70_000);
        let first = store.add_time(&NewTime::new(Mat, 100_000, 20_000)).unwrap();
        assert_eq!((&first.scramble, first.case.as_deref()), (&scramble, Some("PLL T")));
        // The other half of the same solve doesn't take it away.
        assert_eq!(store.add_time(&from_cube()).unwrap().scramble, scramble);
        // That one was a slip, so the cube is still scrambled.
        store.keep_time(first.id, false).unwrap();
        assert_eq!(store.time(first.id).unwrap(), None);
        assert_eq!(store.add_time(&NewTime::new(Mat, 200_000, 20_000)).unwrap().scramble, scramble);
        assert_eq!(store.add_time(&NewTime::new(Mat, 300_000, 20_000)).unwrap().scramble, None);
    }

    #[test]
    fn times_from_before_there_were_sessions_are_moved_over() {
        let folder = tempfile::tempdir().unwrap();
        let db = Connection::open(folder.path().join("sirtwist.db")).unwrap();
        let position =
            super::super::MIGRATIONS.iter().position(|m| m.contains("DROP TABLE by_hand")).unwrap();
        super::super::MIGRATIONS[..position].iter().for_each(|m| db.execute_batch(m).unwrap());
        db.pragma_update(None, "user_version", position as u32).unwrap();
        db.execute_batch(
            "INSERT INTO by_hand (at, ms, machine_ms, number, deleted) VALUES
             (1000, 30000, NULL, 7, 0), (2000, 29000, 1420, 8, 1), (3000, 28000, 1500, 9, 0)",
        )
        .unwrap();
        drop(db);

        let store = SqliteStore::open(folder.path(), "test").unwrap();
        assert_eq!(store.time(2).unwrap(), None);
        assert!(store.keep_time(2, true).unwrap());
        let times: Vec<_> = (1..=3).map(|id| store.time(id).unwrap().unwrap()).collect();
        let kept: Vec<_> = times.iter().map(|t| (t.at, t.ms, t.machine_ms, t.session, t.source)).collect();
        assert_eq!(
            kept,
            [
                (1000, 30_000, None, 1, Touchscreen),
                (2000, 29_000, Some(1420), 1, Touchscreen),
                (3000, 28_000, Some(1500), 1, Touchscreen)
            ]
        );
        assert_eq!(store.add_by_hand(9, 28_000, None, 9000).unwrap(), 3);
        assert_eq!(store.add_by_hand(10, 28_000, None, 99_000).unwrap(), 4);
    }

    #[test]
    fn times_by_hand_survive_a_restart_and_can_be_left_out() {
        let folder = tempfile::tempdir().unwrap();
        let open = || SqliteStore::open(folder.path(), "test").unwrap();
        assert_eq!(open().by_hand().unwrap(), Yours::default());
        let times = [30_000, 25_000, 24_310, 60_000, 26_000];
        let mut ids = Vec::new();
        for (i, ms) in times.into_iter().enumerate() {
            let machine = (i == 2).then_some(1420);
            ids.push(open().add_by_hand(i as u16, ms, machine, 1).unwrap());
            // The answer got lost, so it comes again.
            assert_eq!(open().add_by_hand(i as u16, ms, None, 2).unwrap(), ids[i]);
        }
        let yours = open().by_hand().unwrap();
        assert_eq!((yours.solves, yours.best_ms, yours.average_of_5_ms), (5, Some(24_310), Some(27_000)));
        assert_eq!(
            yours.recent.iter().map(|s| s.ms).collect::<Vec<_>>(),
            [26_000, 60_000, 24_310, 25_000, 30_000]
        );
        assert_eq!(yours.recent[2].machine_ms, Some(1420));

        open().keep_by_hand(ids[2], false).unwrap();
        let without = open().by_hand().unwrap();
        assert_eq!((without.solves, without.best_ms, without.average_of_5_ms), (4, Some(25_000), None));
        open().keep_by_hand(ids[2], true).unwrap();
        assert_eq!(open().by_hand().unwrap(), yours);
        // The same time once more is another solve.
        open().add_by_hand(5, 26_000, None, 3).unwrap();
        assert_eq!(open().by_hand().unwrap().solves, 6);
        for i in 0..20 {
            open().add_by_hand(100 + i, 40_000, None, 4).unwrap();
        }
        assert_eq!(open().by_hand().unwrap().recent.len(), RECENT);
    }
}
