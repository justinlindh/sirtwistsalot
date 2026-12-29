use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering::Relaxed};

use async_trait::async_trait;
use serde_json::{Value, json};
use twist_api::{TimeSource, TimedTurn};

use super::*;
use crate::store::times::NewTime;

/// Answers with whatever a test has put here.
#[derive(Default)]
struct Shop {
    list: Mutex<Option<String>>,
    asked_with: Mutex<Vec<Option<String>>>,
}

#[async_trait]
impl Source for Shop {
    async fn newest(&self, known: Option<&str>) -> anyhow::Result<Option<Fetched>> {
        let mut asked = self.asked_with.lock().unwrap();
        asked.push(known.map(String::from));
        let text = self.list.lock().unwrap().clone().ok_or_else(|| anyhow::anyhow!("no network"))?;
        Ok(Some(Fetched { text, etag: Some(format!("answer {}", asked.len())) }))
    }
}

/// Made up, like every solve in these tests.
fn entry(id: &str, turns: bool) -> Value {
    let mut entry = json!({
        "id": id, "player": "Made-up Molly", "time": "9.86", "event": "3x3",
        "competition": "Kitchen Table Open", "date": "2012-05-05", "scramble": "R U2 F'",
    });
    if turns {
        entry["turns"] = json!("F U2 R' y");
        entry["turns_by"] = json!("Made-up Max");
    }
    entry
}

fn list(updated: &str, solves: &[Value]) -> String {
    json!({"format": 1, "updated": updated, "export": "2020-01-01", "notice": "Made up.", "solves": solves})
        .to_string()
}

struct Place {
    folder: tempfile::TempDir,
    time: Arc<AtomicI64>,
    shop: Arc<Shop>,
}

impl Place {
    fn new() -> Place {
        let folder = tempfile::tempdir().unwrap();
        Place { folder, time: Arc::new(AtomicI64::new(1_000_000)), shop: Arc::default() }
    }

    /// As after a start of a program that came with this list.
    fn open(&self, built_in: &str) -> Arc<Famous> {
        let store = SqliteStore::open(self.folder.path(), "test").unwrap();
        let time = self.time.clone();
        let from = Lists { built_in: built_in.to_string().into(), source: Some(self.shop.clone()) };
        Famous::open(Arc::new(store), Arc::new(move || time.load(Relaxed)), from).unwrap()
    }

    fn offer(&self, list: String) {
        *self.shop.list.lock().unwrap() = Some(list);
    }
}

fn ids(famous: &Famous) -> Vec<String> {
    famous.library().unwrap().solves.into_iter().map(|s| s.id).collect()
}

fn new_ones(famous: &Famous) -> Vec<String> {
    let library = famous.library().unwrap();
    let new: Vec<_> = library.solves.into_iter().filter(|s| s.is_new).map(|s| s.id).collect();
    assert_eq!(library.new as usize, new.len());
    new
}

#[test]
fn the_list_that_came_with_the_program_is_there_without_a_network() {
    let place = Place::new();
    let store = Arc::new(SqliteStore::open(place.folder.path(), "test").unwrap());
    let famous = Famous::open(store, Arc::new(|| 5), Lists::built_in()).unwrap();
    let library = famous.library().unwrap();
    assert_eq!(library.solves.len(), List::read(BUILT_IN).unwrap().solves.len());
    assert!(library.notice.contains("World Cube"));
    assert_eq!(library.new, 0);
    for s in library.solves {
        let one = famous.one(&s.id).unwrap().unwrap();
        assert_eq!(one.summary, s);
        assert_eq!(one.start.is_some(), s.has_scramble);
        assert_eq!(one.turns.is_empty(), s.turns.is_none());
    }
    assert_eq!(famous.one("nobody").unwrap(), None);
}

#[test]
fn a_solve_is_told_with_its_turns() {
    let place = Place::new();
    let famous = place.open(&list("2020-01-01", &[entry("a", true), entry("b", false)]));
    let one = famous.one("a").unwrap().unwrap();
    assert_eq!((one.summary.turns, one.summary.ms), (Some(3), 9860));
    assert_eq!(one.turns_by.as_deref(), Some("Made-up Max"));
    assert_eq!(one.start, Some(twist_famous::check::scrambled("R U2 F'").unwrap().to_string()));
    let turns: Vec<_> = one.turns.iter().map(|t| (t.name.as_str(), t.turns.join(" "))).collect();
    assert_eq!(turns, [("F", "F".into()), ("U2", "U2".into()), ("R'", "R'".into()), ("y", String::new())]);
    assert_eq!(one.turns[3].hold, Orientation { up: twist_api::Face::U, front: twist_api::Face::R });
    let other = famous.one("b").unwrap().unwrap();
    assert_eq!((other.summary.turns, other.summary.has_scramble, other.turns.len()), (None, true, 0));
}

#[tokio::test]
async fn new_ones_are_new_for_a_week() {
    let place = Place::new();
    let famous = place.open(&list("2020-01-01", &[entry("a", false), entry("b", false)]));
    let changed = famous.changed();
    assert!(new_ones(&famous).is_empty());
    place.offer(list("2020-01-02", &[entry("a", true), entry("b", false), entry("c", false)]));
    assert!(famous.look_for_news().await.unwrap());
    assert!(changed.has_changed().unwrap());
    // One has turns now, and one wasn't there before.
    assert_eq!(new_ones(&famous), ["a", "c"]);
    // The same list again is no news.
    assert!(!famous.look_for_news().await.unwrap());

    place.time.fetch_add(WEEK_MS - 1, Relaxed);
    drop(famous);
    let famous = place.open(&list("2020-01-01", &[entry("a", false), entry("b", false)]));
    assert_eq!(new_ones(&famous), ["a", "c"]);
    place.time.fetch_add(1, Relaxed);
    assert!(new_ones(&famous).is_empty());
    // One that goes and comes back isn't new.
    place.offer(list("2020-01-03", &[]));
    famous.look_for_news().await.unwrap();
    assert!(ids(&famous).is_empty());
    place.offer(list("2020-01-04", &[entry("a", true)]));
    famous.look_for_news().await.unwrap();
    assert_eq!((ids(&famous), new_ones(&famous)), (vec!["a".into()], vec![]));
}

#[tokio::test]
async fn whatever_cant_be_used_leaves_the_last_good_list() {
    let place = Place::new();
    let famous = place.open(&list("2020-01-01", &[entry("a", false)]));
    assert!(famous.look_for_news().await.is_err());
    place.offer(list("2020-01-02", &[entry("good", false)]));
    assert!(famous.look_for_news().await.unwrap());
    let mut newer: Value =
        serde_json::from_str(&list("2020-01-09", &[entry("from-the-future", false)])).unwrap();
    newer["format"] = json!(2);
    for bad in [
        newer.to_string(),
        "404: Not Found".into(),
        String::new(),
        list("2020-01-09", &[entry("cut-off", false)])[..200].into(),
        list("2020-01-01", &[entry("older", false)]),
    ] {
        place.offer(bad.clone());
        assert!(!famous.look_for_news().await.unwrap(), "{bad}");
        assert_eq!(ids(&famous), ["good"], "{bad}");
    }
    // Only the good one counts as known.
    assert_eq!(place.shop.asked_with.lock().unwrap().last().unwrap().as_deref(), Some("answer 2"));
    place.offer(list("2020-01-09", &[entry("fine", false), entry("Bad Id", false)]));
    assert!(famous.look_for_news().await.unwrap());
    assert_eq!(ids(&famous), ["fine"]);
}

#[tokio::test]
async fn the_later_list_counts_after_a_restart() {
    let place = Place::new();
    let famous = place.open(&list("2020-01-01", &[entry("first", false)]));
    place.offer(list("2020-01-05", &[entry("fetched", false)]));
    famous.look_for_news().await.unwrap();
    drop(famous);
    for (day, id) in [("2020-01-01", "fetched"), ("2020-01-05", "fetched"), ("2020-01-06", "update")] {
        assert_eq!(ids(&place.open(&list(day, &[entry("update", false)]))), [id], "{day}");
    }
    // Nothing usable at all is no reason to fail.
    assert_eq!(ids(&place.open("nonsense")), ["fetched"]);
}

fn typed(player: &str, ms: u32) -> Typed {
    Typed {
        player: player.into(),
        ms: Some(ms),
        scramble: "R U2 F'".into(),
        turns: "(F U2) // almost\nR’ y".into(),
        turns_by: String::new(),
    }
}

#[test]
fn own_solves_are_added_deleted_and_taken_back() {
    let place = Place::new();
    let famous = place.open(&list("2020-01-01", &[]));
    let id = famous.add(typed(" Made-up\n Mo ", 12_340)).unwrap().unwrap();
    let nameless = famous.add(typed("", 9000)).unwrap().unwrap();
    assert_eq!(ids(&famous), [nameless.clone(), id.clone()]);
    let one = famous.one(&id).unwrap().unwrap();
    assert_eq!((one.summary.player.as_str(), one.summary.source), ("Made-up Mo", SolveSource::Own));
    assert_eq!((one.summary.at, one.summary.turns, one.turns.len()), (Some(1_000_000), Some(3), 4));
    assert_eq!(famous.one(&nameless).unwrap().unwrap().summary.player, "You");

    assert!(famous.keep(&id, false).unwrap());
    assert_eq!((ids(&famous), famous.one(&id).unwrap()), (vec![nameless], None));
    drop(famous);
    let famous = place.open(&list("2020-01-01", &[entry("a", false)]));
    assert!(famous.keep(&id, true).unwrap());
    assert_eq!(famous.one(&id).unwrap().unwrap(), one);
    // Famous ones stay, and so does the best one with a smart cube.
    for other in ["a", "yours-99", "yours-best", "yours-"] {
        assert!(!famous.keep(other, false).unwrap(), "{other}");
    }
}

#[test]
fn a_solve_that_makes_no_sense_isnt_added() {
    let place = Place::new();
    let famous = place.open(&list("2020-01-01", &[]));
    let refused = |typed: Typed| famous.add(typed).unwrap().unwrap_err().message;
    assert_eq!(refused(Typed { ms: None, ..typed("a", 0) }), "That time can't be right.");
    assert_eq!(refused(typed("a", 3_600_001)), "That time can't be right.");
    assert_eq!(refused(typed(&"a".repeat(81), 1000)), "That name is too long.");
    assert_eq!(refused(Typed { turns: "R Q".into(), ..typed("a", 1000) }), "In the turns: Q isn't a turn.");
    assert!(refused(Typed { turns: "R".into(), ..typed("a", 1000) }).starts_with("Not solved:"));
    assert!(ids(&famous).is_empty());
}

#[test]
fn a_backup_adds_what_is_missing() {
    let place = Place::new();
    let famous = place.open(&list("2020-01-01", &[]));
    for (player, ms) in [("a", 1000), ("b", 2000)] {
        famous.add(typed(player, ms)).unwrap().unwrap();
    }
    let mut backup = famous.own().unwrap();
    assert_eq!(backup.iter().map(|o| o.player.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    famous.keep("yours-1", false).unwrap();
    famous.add(typed("c", 3000)).unwrap().unwrap();
    backup.push(OwnSolve { turns: "R".into(), ..backup[0].clone() });
    famous.restore(backup.clone()).unwrap();
    famous.restore(backup).unwrap();
    let mut players: Vec<_> = famous.own().unwrap().into_iter().map(|o| o.player).collect();
    players.sort();
    assert_eq!(players, ["a", "b", "c"]);
}

#[test]
fn the_best_solve_with_a_smart_cube_stands_with_ones_own() {
    let place = Place::new();
    let famous = place.open(&list("2020-01-01", &[]));
    let turn = |(turn, ms): &(&str, u32)| TimedTurn { turn: turn.to_string(), ms: *ms };
    for (at, ms, turns) in [
        (100_000, 8000, [("F", 0), ("U2", 300), ("R", 900)]),
        (200_000, 9000, [("F", 0), ("U2", 300), ("R'", 900)]),
        (300_000, 10_000, [("F", 0), ("U2", 400), ("R'", 950)]),
    ] {
        let turns = turns.iter().map(turn).collect();
        let time =
            famous.store.add_time(&NewTime { turns, ..NewTime::new(TimeSource::SmartCube, at, ms) }).unwrap();
        famous.store.set_scramble(time.id, "R U2 F'");
    }
    // The quickest one doesn't end in a solved cube.
    let best = famous.one(BEST).unwrap().unwrap();
    assert_eq!((best.summary.ms, best.summary.source), (9000, SolveSource::SmartCube));
    assert_eq!(best.turns.iter().map(|t| t.ms).collect::<Vec<_>>(), [Some(0), Some(300), Some(900)]);
    assert_eq!(ids(&famous), [BEST]);
}

#[test]
fn typing_is_answered_in_plain_sentences() {
    let say = |ms, scramble: &str, turns: &str| {
        let check = Typed { ms, scramble: scramble.into(), turns: turns.into(), ..typed("", 0) }.check();
        (check.solved, check.message, check.at, check.in_scramble)
    };
    assert_eq!(say(None, "", ""), (false, "Paste a scramble to begin.".into(), None, true));
    assert_eq!(say(None, "R", ""), (false, "Now the turns.".into(), None, false));
    assert_eq!(say(None, "R Q", ""), (false, "In the scramble: Q isn't a turn.".into(), Some(2), true));
    assert_eq!(say(None, "R", "R'"), (true, "It solves the cube. How long did it take?".into(), None, false));
    assert_eq!(say(Some(500), "R", "R'"), (true, "Solved! 1 turn, 2.0 a second.".into(), None, false));
}

/// Asked about once a day, however often it's switched off and on.
#[tokio::test(start_paused = true)]
async fn asks_about_once_a_day() {
    struct Count(AtomicUsize);
    #[async_trait]
    impl Source for Count {
        async fn newest(&self, _: Option<&str>) -> anyhow::Result<Option<Fetched>> {
            // The third time there is no network.
            if self.0.fetch_add(1, Relaxed) == 2 { anyhow::bail!("no network") } else { Ok(None) }
        }
    }
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open(folder.path(), "test").unwrap());
    let count = Arc::new(Count(AtomicUsize::new(0)));
    let begun = tokio::time::Instant::now();
    let clock: Clock = Arc::new(move || 1_000_000 + begun.elapsed().as_millis() as i64);
    let hours = |n: u64| std::time::Duration::from_secs(n * 3600);
    let start = || {
        let from = Lists { source: Some(count.clone()), ..Lists::built_in() };
        tokio::spawn(updates::follow(Famous::open(store.clone(), clock.clone(), from).unwrap()))
    };
    let first = start();
    tokio::time::sleep(hours(1)).await;
    assert_eq!(count.0.load(Relaxed), 1);
    first.abort();
    for _ in 0..5 {
        let short = start();
        tokio::time::sleep(hours(2)).await;
        short.abort();
    }
    assert_eq!(count.0.load(Relaxed), 1);
    let _long = start();
    tokio::time::sleep(hours(10 * 24)).await;
    let asked = count.0.load(Relaxed);
    assert!((10..=12).contains(&asked), "{asked}");
}

#[tokio::test]
async fn the_mock_has_made_up_solves_and_gets_more() {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open(folder.path(), "test").unwrap());
    let famous = Famous::open(store, Arc::new(|| 1_000_000), mock::lists()).unwrap();
    let real = List::read(BUILT_IN).unwrap().solves.len();
    assert!(famous.shelf().list.left_out.is_empty());
    let made_up = |famous: &Famous| ids(famous).iter().filter(|id| id.starts_with("made-up-")).count();
    let before = made_up(&famous);
    assert_eq!((ids(&famous).len(), new_ones(&famous).len()), (real + before, 0));
    for n in 1..=3 {
        assert!(famous.look_for_news().await.unwrap());
        assert_eq!((made_up(&famous), new_ones(&famous).len()), (before + n, n));
    }
    // Every one of them can be played.
    while famous.look_for_news().await.unwrap() {}
    let library = famous.library().unwrap();
    assert!(library.solves.iter().filter(|s| s.id.starts_with("made-up-")).all(|s| s.turns.is_some()));
}
