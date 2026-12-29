//! Races, times by hand, and what the screen hears of the machine's health.

use twist_api::TimeSource;

use super::*;
use crate::store::times::NewTime;

impl Screen {
    async fn yours(&mut self, fits: impl Fn(&Yours) -> bool) -> Yours {
        self.find(|m| match m {
            ToScreen::Yours(yours) if fits(&yours) => Some(yours),
            _ => None,
        })
        .await
    }

    async fn health(&mut self, fits: impl Fn(&Health) -> bool) -> Health {
        self.find(|m| match m {
            ToScreen::Health(health) if fits(&health) => Some(health),
            _ => None,
        })
        .await
    }

    /// The sessions, once there are this many.
    async fn sessions(&mut self, many: u16) -> (Table, Vec<Row>) {
        self.list_like(List::Sessions, |t| t.count == many).await
    }

    async fn pick(&mut self, table: Table, index: u16) -> Option<Refused> {
        self.ask(FromScreen::SetSession(Pick { revision: table.revision, index })).await
    }

    async fn find<T>(&mut self, pick: impl Fn(ToScreen) -> Option<T>) -> T {
        for _ in 0..2000 {
            if let Some(found) = pick(self.next().await) {
                return found;
            }
            self.send(FromScreen::Heartbeat).await;
        }
        panic!("nothing like that comes")
    }
}

fn cube(m: &Mocked) -> String {
    m.panel.state().borrow().cube.clone().unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_race_scrambles_solves_and_scrambles_the_same_way_again() {
    // Two turns, since a random scramble of this planner has three. One like the cube inside would be over at once.
    let m = Mocked::used("R U2").await;
    let mut s = m.screen().await;
    let before = m.machine.snapshot().last_run.unwrap().id;
    assert_eq!(s.ask(FromScreen::Choose(Choice::Race)).await, None);
    let mut details = Vec::new();
    let mut modes = BTreeSet::new();
    let yours = loop {
        let view = s.view(|_| true).await;
        s.send(FromScreen::Heartbeat).await;
        match view.race {
            Some(Race::Machine) => {
                modes.insert(format!("{:?}", view.mode));
                let detail = view.detail.to_string();
                if details.last() != Some(&detail) {
                    details.push(detail);
                }
            }
            Some(Race::Yours { machine_ms }) => break (machine_ms, view),
            None => {}
        }
    };
    let expected = ["Race: the scramble", "Race: the machine's turn", "Race: the same scramble for you"];
    assert_eq!(details, expected);
    assert!(!modes.contains("Done") && !modes.contains("Ready"), "it looks like one thing: {modes:?}");
    assert_eq!(yours.1.mode, Mode::Done);

    m.machine.flush().await;
    let run = |id| m.store.run(before + id).unwrap().unwrap();
    let [first, solve, again] = [1, 2, 3].map(run);
    assert_eq!(solve.summary.times.total_ms, Some(yours.0));
    assert_eq!((&first.goal, &solve.start), (&solve.start, &again.goal));
    assert_eq!(solve.goal, Some(Cube::solved().to_string()));
    assert!(!m.is_solved().await);

    // The person takes the cube out, solves it, and the time is compared with the machine's.
    m.lid(false).await;
    s.mode(Mode::Blocked).await;
    let time = FromScreen::ByHand { number: 1, ms: 24_310, ago_ms: 0 };
    assert_eq!(s.ask(time.clone()).await, None);
    let kept = s.yours(|y| y.solves == 1).await.newest.unwrap();
    assert_eq!((kept.ms, kept.machine_ms), (24_310, Some(yours.0)));
    assert_eq!(s.view(|_| true).await.race, None);
    // A repeat is the same time, and one that was deleted may be tried again.
    assert_eq!(s.ask(time).await, None);
    assert_eq!(s.yours(|_| true).await.solves, 1);
    assert_eq!(s.ask(FromScreen::Keep { id: kept.id, keep: false }).await, None);
    assert_eq!(s.yours(|y| y.solves == 0).await.newest, None);
    assert_eq!(s.view(|v| v.race.is_some()).await.race, Some(Race::Yours { machine_ms: yours.0 }));
    assert_eq!(s.ask(FromScreen::Keep { id: kept.id, keep: true }).await, None);
    s.view(|v| v.race.is_none()).await;
    assert_eq!(s.yours(|y| y.solves == 1).await.newest, Some(kept));
}

#[tokio::test(start_paused = true)]
async fn stop_ends_a_race_for_good() {
    let m = Mocked::used("R U2 F'").await;
    for round in ["Race: the scramble", "Race: the machine's turn"] {
        let mut s = m.screen().await;
        s.ask(FromScreen::Choose(Choice::Race)).await;
        s.view(|v| v.detail == round && v.steps_done == 1).await;
        s.send(FromScreen::Stop).await;
        s.view(|v| v.race.is_none()).await;
        let last = m.machine.snapshot().last_run.unwrap().id;
        s.collect(10_000).await;
        let now = m.machine.snapshot();
        assert_eq!((now.last_run.unwrap().id, now.run.is_none()), (last, true));
        assert_eq!(cube(&m).len(), 54);
        // Makes it ready again.
        m.lid(false).await;
        m.lid(true).await;
        m.until(|now| now.machine.blocked.is_none()).await;
    }
}

#[tokio::test(start_paused = true)]
async fn stop_between_two_runs_of_a_race_ends_it_as_well() {
    let m = Mocked::used("R U2 F'").await;
    let mut s = m.screen().await;
    let mut events = m.machine.subscribe().1;
    s.ask(FromScreen::Choose(Choice::Race)).await;
    let mut run = None;
    while run.is_none() {
        if let Event::RunEnded(ended) = events.recv().await.unwrap() {
            run = Some(ended.id);
        }
    }
    s.send(FromScreen::Stop).await;
    s.collect(10_000).await;
    let now = m.machine.snapshot();
    assert!(now.run.is_none() && now.last_run.as_ref().unwrap().id <= run.unwrap() + 1, "{now:?}");
}

#[tokio::test(start_paused = true)]
async fn another_run_ends_a_race() {
    let m = Mocked::used("R U2 F'").await;
    let mut s = m.screen().await;
    s.ask(FromScreen::Choose(Choice::Race)).await;
    s.view(|v| matches!(v.race, Some(Race::Yours { .. }))).await;
    m.solve(async {}).await;
    assert_eq!(s.view(|v| v.mode == Mode::Done && v.race.is_none()).await.title, "Solved");
    // Without a race the time stands alone.
    s.ask(FromScreen::ByHand { number: 1, ms: 30_000, ago_ms: 0 }).await;
    assert_eq!(s.yours(|y| y.solves == 1).await.newest.unwrap().machine_ms, None);
    // And a second race works like the first.
    s.ask(FromScreen::Choose(Choice::Race)).await;
    s.view(|v| matches!(v.race, Some(Race::Yours { .. }))).await;
}

#[tokio::test(start_paused = true)]
async fn a_race_that_cannot_start_is_refused() {
    let b = Bench::ready("R").await;
    b.rig.open();
    let mut s = b.screen().await;
    assert!(s.ask(FromScreen::Choose(Choice::Race)).await.unwrap().message.starts_with("The lid"));
    assert_eq!(s.view(|_| true).await.race, None);
}

#[tokio::test(start_paused = true)]
async fn times_by_hand_come_again_and_impossible_ones_are_refused() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    for ms in [0, 999, 3_600_001, u32::MAX] {
        assert!(s.ask(FromScreen::ByHand { number: 1, ms, ago_ms: 0 }).await.is_some());
    }
    s.ask(FromScreen::ByHand { number: 2, ms: 20_000, ago_ms: 5000 }).await;
    s.yours(|y| y.solves == 1).await;
    let ended = b.store.newest_times(1).unwrap()[0].at;
    assert_eq!(b.machine.now() - ended, 5000, "it counts from the end of the solve");
    let all = s.collect(12_000).await;
    let repeats = all.iter().filter(|(_, m)| matches!(m, ToScreen::Yours(y) if y.best_ms == Some(20_000)));
    assert!((2..=3).contains(&repeats.count()));
    // There is no such time, which does no harm.
    assert_eq!(s.ask(FromScreen::Keep { id: 99, keep: false }).await, None);
    // Another connection hears of it at once.
    drop(s);
    let mut s = b.screen().await;
    assert_eq!(s.yours(|_| true).await.solves, 1);
}

/// A time that something else has measured, a minute from now.
fn from_mat(store: &SqliteStore, machine: &Machine, ms: u32) -> twist_api::Time {
    store.add_time(&NewTime::new(TimeSource::Mat, machine.now() + 60_000, ms)).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_mat_can_end_a_race_and_the_web_page_can_open_it_again() {
    let m = Mocked::used("R U2 F'").await;
    crate::hands::follow(m.machine.clone(), m.store.clone());
    let mut s = m.screen().await;
    s.ask(FromScreen::Choose(Choice::Race)).await;
    let view = s.view(|v| matches!(v.race, Some(Race::Yours { .. }))).await;
    let Some(Race::Yours { machine_ms }) = view.race else { unreachable!() };
    s.collect(1000).await;
    m.lid(false).await;
    let time = from_mat(&m.store, &m.machine, 20_000);
    assert_eq!(time.machine_ms, Some(machine_ms));
    s.view(|v| v.race.is_none()).await;
    assert_eq!(s.yours(|y| y.solves == 1).await.newest.unwrap().machine_ms, Some(machine_ms));
    m.store.keep_time(time.id, false).unwrap();
    s.view(|v| v.race == view.race).await;
}

#[tokio::test(start_paused = true)]
async fn times_and_sessions_from_elsewhere_reach_the_screen() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    s.yours(|_| true).await;
    let splits = vec![twist_api::Split { name: "Cross".into(), ms: 2500, look_ms: Some(900) }];
    let new = NewTime { splits, ..NewTime::new(TimeSource::SmartCube, 100_000, 20_000) };
    let id = b.store.add_time(&new).unwrap().id;
    s.yours(|y| y.solves == 1).await;
    let splits = s
        .find(|m| match m {
            ToScreen::Splits(splits) => Some(splits),
            _ => None,
        })
        .await;
    assert_eq!((i64::from(splits.id), splits.parts[0].name.as_str()), (id, "Cross"));

    let (table, rows) = s.sessions(1).await;
    assert_eq!((names(&rows), rows[0].note.as_str(), table.chosen), (vec!["First times"], "1 time", Some(0)));
    assert_eq!(s.ask(FromScreen::NewSession).await, None);
    let new = s.yours(|y| y.solves == 0 && y.newest.is_none()).await;
    let (table, rows) = s.sessions(2).await;
    assert_eq!((rows[0].name.as_str(), rows[1].name.as_str()), (new.name.as_str(), "First times"));
    assert_eq!((rows[0].note.as_str(), table.chosen), ("0 times", Some(0)));
    assert_eq!(s.pick(table, 1).await, None);
    assert_eq!(s.yours(|y| y.solves == 1).await.session, 1);
    // An empty one that nobody named is gone. An entry of the old list picks nothing.
    s.sessions(1).await;
    assert!(s.pick(table, 0).await.is_some());

    b.store.rename_session(1, "One-handed, with a name that is far too long for the screen").unwrap();
    assert_eq!(names(&s.sessions(1).await.1), ["One-handed, with a name that is far too long..."]);
}

#[tokio::test(start_paused = true)]
async fn the_times_come_in_pieces_and_say_where_they_are_from() {
    let b = Bench::ready("R").await;
    for n in 0..30 {
        b.store.add_time(&NewTime::new(TimeSource::Mat, n * 100_000, 20_000 + n as u32)).unwrap();
    }
    let raced = NewTime { machine_ms: Some(1423), ..NewTime::new(TimeSource::SmartCube, 9_000_000, 9000) };
    b.store.add_time(&raced).unwrap();
    let mut s = b.screen().await;
    let (table, rows) = s.list(List::Times).await;
    assert_eq!((table.count, rows.len()), (31, 31));
    let first = &rows[0];
    let words = (first.ms, first.name.as_str(), first.note.as_str());
    assert_eq!(words, (Some(9000), "Smart cube", "The machine: 1.42"));
    assert_eq!((rows[1].ms, rows[1].name.as_str(), rows[1].note.as_str()), (Some(20_029), "Mat", ""));
    assert_eq!(rows[30].ms, Some(20_000));

    // One less makes a new list, and what was asked of the old one gets that as an answer.
    assert_eq!(s.ask(FromScreen::Keep { id: rows[2].id, keep: false }).await, None);
    let (newer, _) = s.list_like(List::Times, |t| t.count == 30).await;
    assert_ne!(newer.revision, table.revision);
    assert_eq!(s.rows(table, 0).await, None);
    // Places that no list has are no trouble.
    assert_eq!(s.rows(newer, 5000).await, Some(vec![]));

    // Those of another session are another list.
    s.ask(FromScreen::NewSession).await;
    let (other, _) = s.list_like(List::Times, |t| t.count == 0).await;
    assert_ne!(other.about, newer.about);
}

/// A finger that flicks through a long list asks for many rows, but a flood can't keep the Pi busy.
#[tokio::test(start_paused = true)]
async fn quick_scrolling_is_answered_and_a_flood_is_not() {
    let b = Bench::ready("R").await;
    b.store.add_time(&NewTime::new(TimeSource::Mat, 0, 20_000)).unwrap();
    let mut s = b.screen().await;
    let (table, _) = s.list(List::Times).await;
    let want = FromScreen::Want { list: table.list, revision: table.revision, from: 0 };
    let count = |all: &[(Instant, ToScreen)]| {
        all.iter().filter(|(_, m)| matches!(m, ToScreen::Rows(r) if r.list == List::Times)).count()
    };
    wait(2000).await;
    for _ in 0..30 {
        s.send(want.clone()).await;
    }
    assert_eq!(count(&s.collect(1000).await), 30);
    for _ in 0..1000 {
        s.send(want.clone()).await;
    }
    let answered = count(&s.collect(1000).await);
    assert!((40..100).contains(&answered), "{answered}");
    assert_eq!(s.ask(FromScreen::NewSession).await, None, "taps still count");
}

#[tokio::test(start_paused = true)]
async fn however_quickly_times_come_the_screen_ends_up_with_all_of_them() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    for round in 1..=10 {
        let store = b.store.clone();
        let add =
            move || (0..8).for_each(|n| drop(store.add_time(&NewTime::new(TimeSource::Mat, n, 20_000))));
        tokio::task::spawn_blocking(add);
        s.yours(|y| y.solves == round * 8).await;
    }
}

#[tokio::test(start_paused = true)]
async fn mats_and_cubes_are_told_at_once_and_repeated() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    let gadgets = |m| if let ToScreen::Gadgets(gadgets) = m { Some(gadgets) } else { None };
    assert_eq!(s.find(gadgets).await, Gadgets::default());
    let new = Gadgets { mats: [twist_screen::Mat::There, twist_screen::Mat::Absent], ..Gadgets::default() };
    b.gadgets.send_replace(new.clone());
    let asked = Instant::now();
    assert_eq!(s.find(gadgets).await, new);
    assert!(asked.elapsed() < Duration::from_millis(500), "{:?}", asked.elapsed());
    let all = s.collect(12_000).await;
    let repeats = all.iter().filter(|(_, m)| matches!(m, ToScreen::Gadgets(g) if *g == new)).count();
    assert!((2..=3).contains(&repeats), "{repeats}");
}

#[tokio::test(start_paused = true)]
async fn with_many_sessions_the_chosen_one_can_still_be_seen() {
    let b = Bench::ready("R").await;
    for n in 0..60 {
        let id = b.store.new_session(1).unwrap();
        b.store.rename_session(id, &format!("Number {n}")).unwrap();
        from_mat(&b.store, &b.machine, 20_000);
    }
    b.store.choose_session(1).unwrap();
    let mut s = b.screen().await;
    let (table, rows) = s.list(List::Sessions).await;
    let chosen = usize::from(table.chosen.unwrap());
    assert_eq!((rows.len(), chosen), (60, 59));
    assert_eq!((rows[0].name.as_str(), rows[chosen].name.as_str()), ("Number 59", "Number 0"));
}

#[tokio::test(start_paused = true)]
async fn the_screen_hears_how_the_machine_is() {
    let m = Mocked::used("R U2 F'").await;
    let mut s = m.screen().await;
    assert_eq!(s.view(|_| true).await.clock, Some(Clock { minute: 1309, twelve: true }));
    let health = s.health(|h| h.runs == 2).await;
    assert_eq!(
        (health.controller, health.top_camera, health.lower_camera),
        (Controller::Answers, true, true)
    );
    assert!(health.loop_closed && (23_000..25_000).contains(&health.motor_mv), "{health:?}");
    assert_eq!((health.turns, health.version.as_str()), (3, "1.2.3"));
    assert!(health.free_mb > 0);
    m.lid(false).await;
    let asked = Instant::now();
    s.health(|h| !h.loop_closed).await;
    assert!(asked.elapsed() < Duration::from_millis(1500), "{:?}", asked.elapsed());
    // The motors' power fades slowly.
    s.collect(60_000).await;
    let quiet = s.collect(20_000).await;
    let count = quiet.iter().filter(|(_, m)| matches!(m, ToScreen::Health(_))).count();
    assert!((3..=8).contains(&count), "{count} in twenty quiet seconds");
}
