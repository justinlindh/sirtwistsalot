//! Races against the machine, from the first tap to the result.

use twist_api::TimeSource;
use twist_screen::{AgainPage, Against, Heat, Level, Phase};

use super::*;
use crate::store::times::NewTime;

impl Screen {
    /// The race once it is there, and what the running page has said until then.
    async fn until(&mut self, phase: Phase) -> (Heat, Vec<String>) {
        let mut said = Vec::new();
        for _ in 0..4000 {
            match self.next().await {
                ToScreen::Contest(Contest { now: Some(now), .. }) if now.phase == phase => {
                    return (now, said);
                }
                ToScreen::View(view) => {
                    assert!(!matches!(view.mode, Mode::Done | Mode::Ready) || said.is_empty(), "{view:?}");
                    let detail = view.detail.to_string();
                    if view.mode != Mode::Ready && view.mode != Mode::Done && said.last() != Some(&detail) {
                        said.push(detail);
                    }
                    self.send(FromScreen::Heartbeat).await;
                }
                _ => {}
            }
        }
        panic!("it never gets to {phase:?}, but {said:?}")
    }

    async fn over(&mut self) {
        self.contest(|c| c.now.is_none()).await;
    }

    async fn set(&mut self, level: Level, two_cubes: bool) {
        assert_eq!(self.ask(FromScreen::SetRace { level, two_cubes }).await, None);
        self.contest(|c| (c.level, c.two_cubes) == (level, two_cubes)).await;
    }
}

/// Two turns, since a random scramble of this planner has three. One like the cube inside would be over at once.
async fn machine() -> Mocked {
    let m = Mocked::used("R U2").await;
    crate::hands::follow(m.machine.clone(), m.store.clone());
    m
}

#[tokio::test(start_paused = true)]
async fn one_tap_scrambles_solves_and_scrambles_the_same_way_again() {
    let m = machine().await;
    let mut s = m.screen().await;
    s.set(Level::Full, false).await;
    assert_eq!(s.choose(Choice::Race).await, None);
    let (now, said) = s.until(Phase::Ready).await;
    assert_eq!(
        said,
        ["Race", "The machine goes first", "The same scramble, for you"],
        "it looks like one thing"
    );
    assert_eq!(now.against, Against::Machine(Level::Full));
    let again = s.again("Race the machine").await;
    assert!(again.note.starts_with("Full speed, ") && again.page == AgainPage::Race, "{again:?}");

    s.collect(500).await;
    m.lid(false).await;
    s.send(FromScreen::Clock { running: true, ago_ms: 0, side: None }).await;
    assert!(s.until(Phase::Going).await.0.clock_ms.is_some());
    s.collect(2000).await;
    s.send(FromScreen::Clock { running: false, ago_ms: 0, side: None }).await;
    assert_eq!(s.ask(FromScreen::ByHand { number: 1, ms: 2000, ago_ms: 0, side: None }).await, None);
    let result = s.until(Phase::Done).await.0.result.unwrap();
    assert_eq!((result.ms, result.won), (2000, Some(2000 < now.rival_ms / 10 * 10)));
    let time = m.store.newest_times(1).unwrap().remove(0);
    assert_eq!(time.machine_ms, Some(now.rival_ms));
}

#[tokio::test(start_paused = true)]
async fn the_machines_part_can_be_skipped() {
    let m = machine().await;
    let mut s = m.screen().await;
    // Slow enough to be cut short.
    s.set(Level::Even, false).await;
    s.choose(Choice::Race).await;
    let view = s.view(|v| v.can_skip && v.mode == Mode::Turning && v.steps_done == 1).await;
    assert_eq!(view.title, "Even, 60.0\u{a0}s");
    assert!(view.counting, "it has its own clock");
    let begun = Instant::now();
    s.send(FromScreen::Skip).await;
    let (now, _) = s.until(Phase::Ready).await;
    assert!(begun.elapsed() < Duration::from_secs(20), "{:?}", begun.elapsed());
    assert_eq!(now.rival_ms, 60_000, "that stays the time to beat");
}

#[tokio::test(start_paused = true)]
async fn with_two_cubes_the_machine_starts_with_the_finger() {
    let m = machine().await;
    let mut s = m.screen().await;
    s.set(Level::Even, true).await;
    s.choose(Choice::Race).await;
    s.until(Phase::Swap).await;
    // The scrambled one is still inside.
    assert!(s.choose(Choice::OtherCube).await.unwrap().message.contains("the one for you"));
    s.collect(500).await;
    m.lid(false).await;
    m.hand(MockAction::TakeCube).await;
    s.collect(1500).await;
    m.hand(MockAction::PutCube { scrambled: false, up: Some(Face::U), front: Some(Face::F) }).await;
    s.collect(3000).await;
    m.lid(true).await;
    m.until(|now| now.machine.blocked.is_none()).await;
    assert_eq!(s.choose(Choice::OtherCube).await, None);
    s.until(Phase::Ready).await;

    let begun = Instant::now();
    s.send(FromScreen::Clock { running: true, ago_ms: 0, side: None }).await;
    m.until(|now| now.run.as_ref().is_some_and(|r| r.stage == twist_api::Stage::Turn)).await;
    assert!(begun.elapsed() <= Duration::from_millis(150), "{:?}", begun.elapsed());
    s.collect(5000).await;
    s.send(FromScreen::Clock { running: false, ago_ms: 0, side: None }).await;
    s.ask(FromScreen::ByHand { number: 1, ms: 5000, ago_ms: 0, side: None }).await;
    let result = s.contest(|c| c.now.as_ref().is_some_and(|n| n.result.is_some())).await.now.unwrap().result;
    assert_eq!(result.unwrap().won, Some(true));
}

#[tokio::test(start_paused = true)]
async fn stop_ends_a_race_for_good() {
    let m = machine().await;
    let mut s = m.screen().await;
    s.set(Level::Full, false).await;
    for name in ["Race", "The machine goes first"] {
        s.choose(Choice::Race).await;
        s.view(|v| v.detail == name && v.steps_done == 1).await;
        s.send(FromScreen::Stop).await;
        s.over().await;
        let last = m.machine.snapshot().last_run.unwrap().id;
        s.collect(10_000).await;
        let now = m.machine.snapshot();
        assert_eq!((now.last_run.unwrap().id, now.run.is_none()), (last, true));
        // Makes it ready again.
        m.lid(false).await;
        m.lid(true).await;
        m.until(|now| now.machine.blocked.is_none()).await;
    }
}

#[tokio::test(start_paused = true)]
async fn another_run_ends_a_race_and_so_does_the_time_of_a_mat() {
    let m = machine().await;
    let mut s = m.screen().await;
    s.set(Level::Full, false).await;
    s.choose(Choice::Race).await;
    s.until(Phase::Ready).await;
    m.solve(async {}).await;
    s.over().await;
    s.choose(Choice::Race).await;
    s.until(Phase::Ready).await;
    s.collect(1000).await;
    m.lid(false).await;
    // A minute from now.
    let time = NewTime::new(TimeSource::Mat, m.machine.now() + 60_000, 20_000);
    let time = m.store.add_time(&time).unwrap();
    s.until(Phase::Done).await;
    m.store.keep_time(time.id, false).unwrap();
    s.contest(|c| c.now.as_ref().is_some_and(|n| n.phase == Phase::Ready)).await;
}

#[tokio::test(start_paused = true)]
async fn a_race_that_cannot_start_is_refused_and_the_choice_is_kept() {
    let b = Bench::ready("R").await;
    b.rig.open();
    let mut s = b.screen().await;
    s.set(Level::Hard, true).await;
    assert!(s.choose(Choice::Race).await.unwrap().message.starts_with("The lid"));
    let kept: Option<crate::screen::contest::RaceChoice> = b.store.remembered("race_choice");
    assert!(kept.is_some_and(|k| (k.level, k.two_cubes) == (Level::Hard, true)));
}
