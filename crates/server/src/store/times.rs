//! Times of cubes solved by hand. Whatever measures one hands it in through [`SqliteStore::add_time`].

use std::ops::{Deref, DerefMut};
use std::sync::MutexGuard;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::de::DeserializeOwned;
use tokio::sync::watch;
use twist_api::{
    Average, PracticedCase, Split, Time, TimePoint, TimeSource, TimeSummary, TimedTurn, TimesOverview,
};
use twist_machine::store::{Result, StoreError};

use super::averages::{averages, counted, now_and_best, to_ms};
use super::sessions::{chosen, duels, sessions};
use super::{SqliteStore, failed, from_json, to_json};
use crate::hands::{ClockId, Given, Hands};

const MOST_SPLITS: usize = 8;
/// How many of the latest times may be the same solve, measured by something else.
const LOOK_BACK: i64 = 8;

/// Nobody solves a cube faster or slower, so any other time from a clock is a mistake.
pub const BELIEVABLE_MS: std::ops::RangeInclusive<u32> = 1000..=3_600_000;

/// What a source knows of one solve. The session, the scramble and the case are found here.
#[derive(Clone, Debug)]
pub struct NewTime {
    pub source: TimeSource,
    /// When it ended, by this computer's clock.
    pub at: i64,
    pub ms: u32,
    /// See [`Time::unsure_ms`].
    pub unsure_ms: u32,
    /// See [`Time::look_ms`].
    pub look_ms: Option<u32>,
    /// Which clock measured it, so that a duel knows whose it is.
    pub clock: Option<ClockId>,
    /// For a source that repeats a time until it gets an answer. The same number and time as the last one
    /// from this source are the same solve.
    pub number: Option<u32>,
    /// Only for a typed time, which has nothing to do with the cube that left the machine last.
    pub scramble: Option<String>,
    pub splits: Vec<Split>,
    pub turns: Vec<TimedTurn>,
    /// What the machine took for the same scramble, if this was a race.
    pub machine_ms: Option<u32>,
}

impl NewTime {
    pub fn new(source: TimeSource, at: i64, ms: u32) -> Self {
        NewTime {
            source,
            at,
            ms,
            unsure_ms: 0,
            look_ms: None,
            clock: None,
            number: None,
            scramble: None,
            splits: Vec::new(),
            turns: Vec::new(),
            machine_ms: None,
        }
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
        TimeSource::Page => "page",
        TimeSource::Typed => "typed",
    }
}

/// Of two sources for one solve, the time of the higher one counts. `None` never shares a solve.
fn rank(source: TimeSource) -> Option<u8> {
    match source {
        TimeSource::Mat => Some(3),
        TimeSource::Touchscreen | TimeSource::Page => Some(2),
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

/// How many times the graph shows.
const GRAPH: usize = 100;
const AVERAGES: [usize; 4] = [5, 12, 50, 100];

/// Sources and penalties are stored in the words of the API.
fn word<T: DeserializeOwned>(text: String) -> rusqlite::Result<T> {
    from_json(&format!("\"{text}\""))
}

pub(super) const TIME: &str = "id, at, ms, session, source, scramble, practiced, splits, turns, penalty, player, machine_ms, \
     unsure_ms, look_ms";

pub(super) fn time(row: &Row) -> rusqlite::Result<Time> {
    let penalty: Option<String> = row.get(9)?;
    Ok(Time {
        id: row.get(0)?,
        at: row.get(1)?,
        ms: row.get(2)?,
        session: row.get(3)?,
        source: word(row.get(4)?)?,
        scramble: row.get(5)?,
        case: row.get(6)?,
        splits: from_json(&row.get::<_, String>(7)?)?,
        turns: from_json(&row.get::<_, String>(8)?)?,
        penalty: penalty.map(word).transpose()?,
        player: row.get(10)?,
        machine_ms: row.get(11)?,
        unsure_ms: row.get(12)?,
        look_ms: row.get(13)?,
    })
}

fn find(db: &Connection, id: i64) -> rusqlite::Result<Option<Time>> {
    db.query_row(&format!("SELECT {TIME} FROM times WHERE id = ?1"), [id], time).optional()
}

fn is_deleted(db: &Connection, id: i64) -> bool {
    db.query_row("SELECT deleted FROM times WHERE id = ?1", [id], |r| r.get(0)).unwrap_or(false)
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
        if old.player.is_none()
            && old.source != new.source
            && rank(old.source).is_some()
            && overlap(new, &old)
        {
            return Ok(Some(old));
        }
    }
    Ok(None)
}

/// What the times of a session count, oldest first.
pub(super) fn counting(db: &Connection, session: i64) -> rusqlite::Result<Vec<u32>> {
    let mut query = db.prepare_cached(
        "SELECT ms, penalty FROM times WHERE deleted = 0 AND practiced IS NULL AND session = ?1 ORDER BY id",
    )?;
    let count = |r: &Row| {
        let penalty: Option<String> = r.get(1)?;
        Ok(counted(r.get(0)?, penalty.map(word).transpose()?))
    };
    query.query_map([session], count)?.collect()
}

fn practice(db: &Connection) -> rusqlite::Result<Vec<PracticedCase>> {
    let mut query = db.prepare_cached(
        "SELECT practiced, ms, penalty FROM times
         WHERE deleted = 0 AND practiced IS NOT NULL ORDER BY practiced, id",
    )?;
    let mut cases: Vec<(String, Vec<u32>)> = Vec::new();
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        let (case, penalty): (String, Option<String>) = (r.get(0)?, r.get(2)?);
        let time = counted(r.get(1)?, penalty.map(word).transpose()?);
        match cases.last_mut().filter(|(last, _)| *last == case) {
            Some((_, times)) => times.push(time),
            None => cases.push((case, vec![time])),
        }
    }
    let now = |times: &[u32], of| now_and_best(times, of).and_then(|(now, _)| to_ms(now));
    let sum_up = |(case, times): (String, Vec<u32>)| PracticedCase {
        case,
        solves: times.len() as u32,
        best_ms: best(&times),
        average_of_5_ms: now(&times, 5),
        average_of_12_ms: now(&times, 12),
    };
    Ok(cases.into_iter().map(sum_up).collect())
}

fn best(times: &[u32]) -> Option<u32> {
    times.iter().min().and_then(|t| to_ms(*t))
}

const SUMMARY: &str = "SELECT id, at, ms, source, penalty, unsure_ms, player FROM times WHERE deleted = 0";

fn summary(row: &Row) -> rusqlite::Result<TimeSummary> {
    let penalty: Option<String> = row.get(4)?;
    Ok(TimeSummary {
        id: row.get(0)?,
        at: row.get(1)?,
        ms: row.get(2)?,
        source: word(row.get(3)?)?,
        penalty: penalty.map(word).transpose()?,
        unsure_ms: row.get(5)?,
        player: row.get(6)?,
    })
}

/// What somebody may be solving right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InHand {
    pub given: Given,
    /// When they could take it out, in Unix milliseconds.
    pub since: Option<i64>,
}

/// Tells [`SqliteStore::hands_changed`] of any change once it's dropped.
pub struct HandsGuard<'a> {
    hands: MutexGuard<'a, Hands>,
    /// Somebody may have changed something.
    changed: bool,
    told: &'a watch::Sender<()>,
}

impl Deref for HandsGuard<'_> {
    type Target = Hands;

    fn deref(&self) -> &Hands {
        &self.hands
    }
}

impl DerefMut for HandsGuard<'_> {
    fn deref_mut(&mut self) -> &mut Hands {
        self.changed = true;
        &mut self.hands
    }
}

impl Drop for HandsGuard<'_> {
    fn drop(&mut self) {
        if self.changed {
            self.told.send_replace(());
        }
    }
}

impl SqliteStore {
    /// Hears of every change to times and sessions, once it's on disk.
    pub fn times_changed(&self) -> watch::Receiver<u64> {
        self.times_changed.subscribe()
    }

    pub(super) fn tell_times_changed(&self) {
        self.times_changed.send_modify(|n| *n += 1);
    }

    /// The chosen session, with its newest `limit` times.
    pub fn times(&self, limit: u32) -> Result<TimesOverview> {
        let db = self.db();
        let read = || -> rusqlite::Result<TimesOverview> {
            let session = chosen(&db)?;
            let all = counting(&db, session)?;
            let of_12 = averages(&all, 12);
            let mut query = db.prepare_cached(&format!(
                "{SUMMARY} AND practiced IS NULL AND session = ?1 ORDER BY id DESC LIMIT ?2"
            ))?;
            let newest = params![session, limit.max(GRAPH as u32)];
            let mut times = query.query_map(newest, summary)?.collect::<rusqlite::Result<Vec<_>>>()?;
            let first = all.len().saturating_sub(GRAPH);
            let point = |(i, t): (usize, &TimeSummary)| TimePoint {
                id: t.id,
                at: t.at,
                ms: to_ms(all[i]),
                average_of_12_ms: i.checked_sub(11).and_then(|i| to_ms(of_12[i])),
            };
            let latest = &times[..times.len().min(GRAPH)];
            let graph = (first..).zip(latest.iter().rev()).map(point).collect();
            times.truncate(limit as usize);
            let average = |of: usize| {
                let (now, best) = now_and_best(&all, of)?;
                Some(Average { of: of as u32, now_ms: to_ms(now), best_ms: to_ms(best) })
            };
            Ok(TimesOverview {
                session,
                sessions: sessions(&db, session)?,
                solves: all.len() as u32,
                best_ms: best(&all),
                averages: AVERAGES.into_iter().filter_map(average).collect(),
                graph,
                times,
                practice: practice(&db)?,
            })
        };
        read().map_err(failed)
    }

    /// The newest first, from all sessions.
    pub fn times_of_case(&self, case: &str, limit: u32) -> Result<Vec<TimeSummary>> {
        let db = self.db();
        let read = || {
            let sql =
                format!("{SUMMARY} AND practiced IS NOT NULL AND practiced = ?1 ORDER BY id DESC LIMIT ?2");
            db.prepare_cached(&sql)?
                .query_map(params![case, limit], summary)?
                .collect::<rusqlite::Result<_>>()
        };
        read().map_err(failed)
    }

    pub fn hands(&self) -> HandsGuard<'_> {
        let hands = self.hands.lock().unwrap_or_else(|e| e.into_inner());
        HandsGuard { hands, changed: false, told: &self.hands_changed }
    }

    /// Hears whenever something else may be in somebody's hands.
    pub fn hands_changed(&self) -> watch::Receiver<()> {
        self.hands_changed.subscribe()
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
        // In a duel two people solve at once, so only what belongs to the same side can be the same solve.
        let side = hands.pair.as_ref().and_then(|p| Some((p, p.side_of(new.clock?)?)));
        let mut mine = side.map(|(pair, n)| (n, pair.sides[n].clone(), pair.given.scramble.clone()));
        let mut half = None;
        if let Some((_, side, _)) = &mine
            && let Some(id) = side.time
        {
            half = find(&change, id).map_err(failed)?.filter(|old| overlap(new, old));
            if half.is_none() {
                // Another solve, after the one that counts.
                mine = None;
            }
        }
        if mine.is_none() && half.is_none() {
            half = other_half(&change, new).map_err(failed)?;
        }
        let is_new = half.is_none();
        let typed = new.source == TimeSource::Typed;
        let mut with_given = false;
        let mut whole = half.unwrap_or_else(|| Time {
            id: 0,
            at: new.at,
            ms: new.ms,
            unsure_ms: new.unsure_ms,
            look_ms: None,
            session: 0,
            source: new.source,
            scramble: new.scramble.clone(),
            case: None,
            splits: Vec::new(),
            turns: Vec::new(),
            penalty: None,
            player: None,
            machine_ms: None,
        });
        if rank(new.source) > rank(whole.source) {
            (whole.source, whole.at) = (new.source, new.at);
            (whole.ms, whole.unsure_ms) = (new.ms, new.unsure_ms);
        }
        if !new.splits.is_empty() {
            whole.splits = new.splits.iter().take(MOST_SPLITS).cloned().collect();
        }
        if !new.turns.is_empty() {
            whole.turns = new.turns.clone();
        }
        whole.machine_ms = whole.machine_ms.or(new.machine_ms);
        whole.look_ms = whole.look_ms.or(new.look_ms);
        if let (true, Some((_, side, scramble))) = (is_new, &mine) {
            (whole.player, whole.scramble) = (Some(side.player.clone()), scramble.clone());
            whole.session = duels(&change, new.at).map_err(failed)?;
        } else if is_new {
            let given = hands.given(new.began_at(), |id| is_deleted(&change, id));
            let given = given.filter(|_| !typed && hands.pair.is_none());
            if let Some(given) = given {
                (whole.scramble, whole.case) = (given.scramble.clone(), given.case.clone());
                whole.machine_ms = whole.machine_ms.or(given.machine_ms);
                with_given = true;
            }
            whole.session = chosen(&change).map_err(failed)?;
        }

        let (splits, turns) = (to_json(&whole.splits)?, to_json(&whole.turns)?);
        let write = || -> rusqlite::Result<i64> {
            let source = source_text(whole.source);
            let id = if is_new {
                change.execute(
                    "INSERT INTO times (session, at, ms, source, scramble, practiced, splits, turns, machine_ms,
                                        unsure_ms, look_ms, player)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        whole.session,
                        whole.at,
                        whole.ms,
                        source,
                        whole.scramble,
                        whole.case,
                        splits,
                        turns,
                        whole.machine_ms,
                        whole.unsure_ms,
                        whole.look_ms,
                        whole.player
                    ],
                )?;
                change.last_insert_rowid()
            } else {
                change.execute(
                    "UPDATE times SET at = ?2, ms = ?3, source = ?4, splits = ?5, turns = ?6, machine_ms = ?7,
                                      unsure_ms = ?8, look_ms = ?9
                     WHERE id = ?1",
                    params![
                        whole.id,
                        whole.at,
                        whole.ms,
                        source,
                        splits,
                        turns,
                        whole.machine_ms,
                        whole.unsure_ms,
                        whole.look_ms
                    ],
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
        if let Some((n, ..)) = mine {
            if let Some(pair) = &mut hands.pair {
                pair.sides[n].time = Some(whole.id);
            }
        } else if is_new && !typed {
            hands.timed(whole.id, with_given);
        }
        self.tell_times_changed();
        Ok(whole)
    }

    /// Of the cube that came from the machine, if a solve that began then could be about it.
    pub fn in_hand(&self, began_at: i64) -> Option<InHand> {
        let db = self.db();
        let hands = self.hands();
        let given = hands.given(began_at, |id| is_deleted(&db, id))?.clone();
        Some(InHand { given, since: hands.since() })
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
        let sql = "UPDATE times SET deleted = ?2 WHERE id = ?1";
        let changed = self.db().execute(sql, params![id, !keep]).map_err(failed)?;
        self.tell_times_changed();
        Ok(changed > 0)
    }

    /// Of this session, with all that is known of them, and with practice. The newest first.
    pub fn session_times(&self, session: i64, skip: u32, limit: u32) -> Result<Vec<Time>> {
        let db = self.db();
        let read = || {
            let sql = format!(
                "SELECT {TIME} FROM times WHERE deleted = 0 AND session = ?1 ORDER BY id DESC LIMIT ?2 OFFSET ?3"
            );
            let rows = params![session, limit, skip];
            db.prepare_cached(&sql)?.query_map(rows, time)?.collect::<rusqlite::Result<_>>()
        };
        read().map_err(failed)
    }

    /// The number of the time that was kept with what the machine last gave to somebody.
    pub fn time_with_given(&self) -> Option<i64> {
        self.hands().ended_by()
    }

    /// How many of these there are.
    pub fn session_size(&self, session: i64) -> Result<u32> {
        let sql = "SELECT count(*) FROM times WHERE deleted = 0 AND session = ?1";
        self.db().query_row(sql, [session], |r| r.get(0)).map_err(failed)
    }

    /// Of the chosen session, newest first.
    pub fn newest_times(&self, limit: u32) -> Result<Vec<Time>> {
        let session = chosen(&self.db()).map_err(failed)?;
        self.session_times(session, 0, limit)
    }

    /// The time that ended the present race, and whether it still counts.
    pub fn race_time(&self) -> Result<Option<(i64, bool)>> {
        let Some(id) = self.hands().race_ended_by() else { return Ok(None) };
        self.db()
            .query_row("SELECT id, deleted = 0 FROM times WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
            .map_err(failed)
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

    /// As the touchscreen hands them in.
    fn by_hand(store: &SqliteStore, number: u32, ms: u32, at: i64) -> i64 {
        let new = NewTime { number: Some(number), ..NewTime::new(Touchscreen, at, ms) };
        store.add_time(&new).unwrap().id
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
        let id = by_hand(&store, 3, 19_900, 100_000);
        store.add_time(&NewTime::new(Mat, 100_100, 20_000)).unwrap();
        assert_eq!(by_hand(&store, 3, 19_900, 400_000), id);
        assert_eq!(count(&store), 1);
        assert_eq!(store.time(id).unwrap().unwrap().ms, 20_000);
    }

    #[test]
    fn a_time_gets_the_scramble_in_the_hands_once() {
        let (_folder, store) = store();
        let scramble = Some("R U2 F'".to_string());
        store
            .hands()
            .made(Given { scramble: scramble.clone(), case: Some("PLL T".into()), ..Given::default() }, None);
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
        assert_eq!(by_hand(&store, 9, 28_000, 9000), 3);
        assert_eq!(by_hand(&store, 10, 28_000, 99_000), 4);
    }

    fn solve(store: &SqliteStore, ms: u32, case: Option<&str>) -> i64 {
        store.hands().clear();
        if let Some(case) = case {
            store.hands().made(Given { case: Some(case.into()), ..Given::default() }, None);
            store.hands().opened(0);
        }
        store.add_time(&NewTime::new(Mat, 10_000_000, ms)).unwrap().id
    }

    #[test]
    fn a_typed_time_leaves_the_cube_in_the_hands_alone() {
        let (_folder, store) = store();
        store.hands().made(Given { scramble: Some("R".into()), ..Given::default() }, None);
        store.hands().opened(0);
        let typed = NewTime { scramble: Some("F2".into()), ..NewTime::new(Typed, 100_000, 20_000) };
        assert_eq!(store.add_time(&typed).unwrap().scramble.as_deref(), Some("F2"));
        let bare = NewTime { scramble: None, ..typed };
        assert_eq!(store.add_time(&bare).unwrap().scramble, None);
        assert_eq!(
            store.add_time(&NewTime::new(Mat, 200_000, 20_000)).unwrap().scramble.as_deref(),
            Some("R")
        );
    }

    #[test]
    fn an_overview_has_averages_as_soon_as_there_are_enough_times() {
        let (_folder, store) = store();
        let empty = store.times(50).unwrap();
        assert_eq!((empty.solves, empty.best_ms), (0, None));
        assert!(empty.averages.is_empty() && empty.graph.is_empty() && empty.times.is_empty());
        // 18.42 and 25.10 don't count in the first one. The second one is without 18.42 and 30.00.
        for ms in [20_339, 21_900, 18_429, 25_100, 19_710] {
            assert!(store.times(50).unwrap().averages.is_empty());
            solve(&store, ms, None);
        }
        let five = store.times(50).unwrap();
        assert_eq!(five.averages, [Average { of: 5, now_ms: Some(20_650), best_ms: Some(20_650) }]);
        assert_eq!(five.best_ms, Some(18_420));
        solve(&store, 30_000, None);
        // 21.90 + 25.10 + 19.71 = 66.71, and a third of that is 22.2367.
        let six = store.times(2).unwrap();
        assert_eq!(six.averages, [Average { of: 5, now_ms: Some(22_240), best_ms: Some(20_650) }]);
        assert_eq!(six.times.iter().map(|t| t.ms).collect::<Vec<_>>(), [30_000, 19_710]);
        assert_eq!((six.solves, six.graph.len(), six.graph[0].ms), (6, 6, Some(20_330)));
    }

    #[test]
    fn the_graph_shows_the_last_100_with_their_averages() {
        let (_folder, store) = store();
        for n in 1..=105 {
            solve(&store, n * 1000, None);
        }
        let all = store.times(50).unwrap();
        assert_eq!((all.graph.len(), all.graph[0].ms, all.graph[99].ms), (100, Some(6000), Some(105_000)));
        // The first with 12 has 1 to 12 behind it, and 2 to 11 count.
        assert_eq!((all.graph[5].average_of_12_ms, all.graph[6].average_of_12_ms), (None, Some(6500)));
        assert_eq!(all.graph[99].average_of_12_ms, Some(99_500));
        assert_eq!(all.averages.iter().map(|a| a.of).collect::<Vec<_>>(), [5, 12, 50, 100]);
        assert_eq!(all.averages[0].now_ms, Some(103_000));
        assert_eq!(all.averages[0].best_ms, Some(3000));
    }

    #[test]
    fn practice_stays_out_of_the_session_and_is_listed_by_case() {
        let (_folder, store) = store();
        solve(&store, 20_000, None);
        for ms in [3000, 2000, 4000, 9000, 5000] {
            solve(&store, ms, Some("PLL T"));
        }
        let gone = solve(&store, 100, Some("PLL T"));
        solve(&store, 7000, Some("OLL 21"));
        store.keep_time(gone, false).unwrap();
        let all = store.times(50).unwrap();
        assert_eq!((all.solves, all.times.len(), all.graph.len(), all.best_ms), (1, 1, 1, Some(20_000)));
        let case = |case: &str, solves, best_ms, average_of_5_ms| PracticedCase {
            case: case.into(),
            solves,
            best_ms: Some(best_ms),
            average_of_5_ms,
            average_of_12_ms: None,
        };
        assert_eq!(all.practice, [case("OLL 21", 1, 7000, None), case("PLL T", 5, 2000, Some(4000))]);
        let times = store.times_of_case("PLL T", 2).unwrap();
        assert_eq!(times.iter().map(|t| t.ms).collect::<Vec<_>>(), [5000, 9000]);
    }

    /// Run it with `cargo test -p twist-server --lib -- --ignored ten_thousand --nocapture`.
    #[test]
    #[ignore = "depends on how busy the computer is"]
    fn ten_thousand_times_load_quickly() {
        let (_folder, store) = store();
        let turns = to_json(&vec![TimedTurn { turn: "R'".into(), ms: 12_345 }; 60]).unwrap();
        store
            .db()
            .execute(
                "WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10000)
                 INSERT INTO times (session, at, ms, source, turns)
                 SELECT 1, i * 60000, 15000 + i * 7919 % 10000, 'smart_cube', ?1 FROM n",
                [turns],
            )
            .unwrap();
        let begun = std::time::Instant::now();
        let all = store.times(50).unwrap();
        println!("{:?}", begun.elapsed());
        assert_eq!((all.solves, all.averages.len()), (10_000, 4));
        assert!(begun.elapsed().as_millis() < 500);
    }

    #[test]
    fn times_survive_a_restart_and_can_be_left_out() {
        let folder = tempfile::tempdir().unwrap();
        let open = || SqliteStore::open(folder.path(), "test").unwrap();
        let times = [30_000, 25_000, 24_310, 60_000, 26_000];
        let mut ids = Vec::new();
        for (i, ms) in (0..).zip(times) {
            ids.push(by_hand(&open(), i, ms, 1));
            // The answer got lost, so it comes again.
            assert_eq!(by_hand(&open(), i, ms, 2), ids[i as usize]);
        }
        let all = open().times(50).unwrap();
        assert_eq!((all.solves, all.best_ms, all.averages[0].now_ms), (5, Some(24_310), Some(27_000)));
        let newest = open().newest_times(3).unwrap();
        assert_eq!(newest.iter().map(|t| t.ms).collect::<Vec<_>>(), [26_000, 60_000, 24_310]);

        open().keep_time(ids[2], false).unwrap();
        let without = open().times(50).unwrap();
        assert_eq!((without.solves, without.best_ms, without.averages.len()), (4, Some(25_000), 0));
        open().keep_time(ids[2], true).unwrap();
        assert_eq!(open().times(50).unwrap(), all);
        // The same time once more is another solve.
        by_hand(&open(), 5, 26_000, 3);
        assert_eq!(open().times(50).unwrap().solves, 6);
    }

    #[test]
    fn a_mats_time_is_sure_whatever_the_cube_has_lost() {
        let (_folder, store) = store();
        let cube = NewTime { unsure_ms: 200, look_ms: Some(900), ..NewTime::new(SmartCube, 100_000, 20_000) };
        let time = store.add_time(&cube).unwrap();
        assert_eq!((time.unsure_ms, time.look_ms), (200, Some(900)));
        assert_eq!(store.times(1).unwrap().times[0].unsure_ms, 200);
        let time = store.add_time(&NewTime::new(Mat, 100_300, 20_400)).unwrap();
        assert_eq!((time.ms, time.unsure_ms, time.look_ms), (20_400, 0, Some(900)));
        // The other way round, the mat's still counts.
        store.add_time(&NewTime::new(Mat, 200_300, 20_400)).unwrap();
        let time = store.add_time(&NewTime { at: 200_000, ..cube }).unwrap();
        assert_eq!((time.ms, time.unsure_ms, time.look_ms), (20_400, 0, Some(900)));
    }

    #[test]
    fn a_race_ends_with_the_time_of_whatever_measured_it() {
        let (_folder, store) = store();
        store.hands().raced(1420);
        store.hands().made(Given { scramble: Some("R".into()), ..Given::default() }, None);
        store.hands().opened(70_000);
        assert_eq!(store.race_time().unwrap(), None);
        let time = store.add_time(&NewTime::new(Mat, 100_000, 20_000)).unwrap();
        assert_eq!(time.machine_ms, Some(1420));
        assert_eq!(store.race_time().unwrap(), Some((time.id, true)));
        store.keep_time(time.id, false).unwrap();
        assert_eq!(store.race_time().unwrap(), Some((time.id, false)));
        store.hands().clear();
        assert_eq!(store.race_time().unwrap(), None);
    }
}
