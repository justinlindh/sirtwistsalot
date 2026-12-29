//! Practice, solving a part, and what was used last.

use twist_api::{PracticeChoice, TimeSource};
use twist_screen::{Again, AgainPage, Left, LeftBy, Mark, Practice, Set, Solved, Stop};

use super::*;
use crate::store::times::NewTime;

impl Screen {
    async fn practice(&mut self, fits: impl Fn(&Practice) -> bool) -> Practice {
        self.find(|m| match m {
            ToScreen::Practice(practice) if fits(&practice) => Some(practice),
            _ => None,
        })
        .await
    }

    async fn left(&mut self, fits: impl Fn(&Left) -> bool) -> Left {
        self.practice(|p| p.left.as_ref().is_some_and(&fits)).await.left.unwrap()
    }

    async fn again(&mut self, name: &str) -> Again {
        self.find(|m| match m {
            ToScreen::Again(Some(again)) if again.name == name => Some(again),
            _ => None,
        })
        .await
    }

    async fn choose(&mut self, choice: Choice) -> Option<Refused> {
        self.ask(FromScreen::Choose(choice)).await
    }
}

fn marked(rows: &[Row], mark: Mark) -> Vec<&str> {
    rows.iter().filter(|r| r.mark == mark).map(|r| r.name.as_str()).collect()
}

#[tokio::test(start_paused = true)]
async fn one_tap_brings_a_case_and_the_time_for_it_comes_back() {
    let b = Bench::ready("R").await;
    crate::hands::follow(b.machine.clone(), b.store.clone());
    b.store.change_practice_choice(|c| c.pll = vec!["Ja".into()]).unwrap();
    let mut s = b.screen().await;
    let before = s.practice(|_| true).await;
    assert_eq!((before.set, before.picked, before.left), (Set::Pll, 1, None));
    assert_eq!(s.choose(Choice::Practice(Set::Pll)).await, None);
    let left = s.left(|_| true).await;
    assert_eq!((left.by, left.case.as_deref(), left.solved), (LeftBy::Set(Set::Pll), Some("Ja"), None));
    // The cross is white unless somebody chose otherwise, so yellow is on top.
    assert_eq!((left.up, left.cube[4], left.cube[22]), (Face::D, Face::D, left.front));
    assert!(left.cube[..9].iter().all(|c| *c == Face::D), "{:?}", left.cube);
    let view = s.mode(Mode::Done).await;
    assert_eq!((view.title.as_str(), view.detail.as_str()), ("Ready to practice", "PLL is on the cube."));

    b.rig.open();
    wait(1000).await;
    let new = |ms| NewTime::new(TimeSource::Mat, b.machine.now() + 60_000, ms);
    b.store.add_time(&new(2840)).unwrap();
    let left = s.left(|l| l.solved.is_some()).await;
    let expected = Solved { ms: 2840, solves: 1, best_ms: Some(2840), average_of_5_ms: None };
    assert_eq!(left.solved, Some(expected));
}

#[tokio::test(start_paused = true)]
async fn another_run_takes_the_case_away() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    s.choose(Choice::Practice(Set::Cross)).await;
    let left = s.left(|_| true).await;
    assert_eq!((left.by, left.case), (LeftBy::Set(Set::Cross), None));
    b.solve(async {}).await;
    s.practice(|p| p.left.is_none()).await;
    // Another connection hears the same.
    drop(s);
    assert_eq!(b.screen().await.practice(|_| true).await.left, None);
}

#[tokio::test(start_paused = true)]
async fn a_part_is_solved_and_the_stage_is_kept() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    assert_eq!(s.choose(Choice::SolveUpTo(Stop::TwoPairs)).await, None);
    let left = s.left(|_| true).await;
    assert_eq!((left.by, left.case), (LeftBy::Stop(Stop::TwoPairs), None));
    assert_eq!(s.mode(Mode::Done).await.title, "Solved up to two pairs");
    assert_eq!(b.store.practice_choice().stage, twist_api::SolveStage::TwoPairs);
    let again = s.again("Solve up to two pairs").await;
    assert_eq!((again.note.as_str(), again.page), ("The rest is yours", AgainPage::Part));
}

#[tokio::test(start_paused = true)]
async fn cases_are_picked_one_by_one_however_quickly() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    let (table, rows) = s.list_like(List::Cases, |t| t.count == 21).await;
    assert_eq!((rows[0].name.as_str(), marked(&rows, Mark::Picked).len()), ("Aa", 0));
    // All with the list from before the first of them.
    for index in [9, 15, 9, 20] {
        let pick = Pick { revision: table.revision, index };
        assert_eq!(s.ask(FromScreen::PickCase(pick)).await, None);
    }
    let (_, rows) = loop {
        let (table, rows) = s.list(List::Cases).await;
        if marked(&rows, Mark::Picked).len() == 2 && table.count == 21 {
            break (table, rows);
        }
    };
    assert_eq!(marked(&rows, Mark::Picked), ["T", "Z"]);
    assert_eq!(b.store.practice_choice().pll, ["T", "Z"]);
    s.ask(FromScreen::ClearCases).await;
    s.practice(|p| p.picked == 0).await;

    // Those of another set are another list, and an entry of the old one picks nothing.
    s.ask(FromScreen::SetPractice(Set::Oll)).await;
    let (oll, _) = s.list_like(List::Cases, |t| t.count == 4).await;
    assert_ne!(oll.about, table.about);
    assert!(s.ask(FromScreen::PickCase(Pick { revision: table.revision, index: 1 })).await.is_some());
    s.ask(FromScreen::SetPractice(Set::Cross)).await;
    s.list_like(List::Cases, |t| t.count == 0).await;
}

#[tokio::test(start_paused = true)]
async fn a_group_is_picked_as_a_whole() {
    let b = Bench::ready("R").await;
    let change = |c: &mut PracticeChoice| (c.set, c.oll) = (twist_api::PracticeSet::Oll, vec!["1".into()]);
    b.store.change_practice_choice(change).unwrap();
    let mut s = b.screen().await;
    let (table, rows) = s.list_like(List::Cases, |t| t.count == 4).await;
    assert_eq!(names(&rows), ["Dot", "Line", "L shape", "Cross"]);
    assert_eq!((rows[0].note.as_str(), marked(&rows, Mark::Partly)), ("1 of 8 cases", vec!["Dot"]));
    let dot = FromScreen::PickCase(Pick { revision: table.revision, index: 0 });
    s.ask(dot.clone()).await;
    assert_eq!(s.practice(|p| p.picked != 1).await.picked, 8);
    s.ask(dot).await;
    s.practice(|p| p.picked == 0).await;
}

#[tokio::test(start_paused = true)]
async fn what_was_used_last_is_offered_again_even_after_a_restart() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    assert!(s.choose(Choice::Again).await.is_some(), "nothing was used yet");
    s.choose(Choice::Next).await;
    assert_eq!(s.again("Timer").await.page, AgainPage::Timer);
    s.mode(Mode::Done).await;
    // From the web page it counts as well, but solving never does.
    let practice = Action::Practice {
        set: twist_api::PracticeSet::Pll,
        cases: vec!["H".into()],
        color: None,
        handover: None,
    };
    b.run(practice, async {}).await;
    assert_eq!(s.again("PLL practice").await.page, AgainPage::Practice);
    b.solve(async {}).await;
    s.collect(6000).await;
    s.again("PLL practice").await;
    let last = b.machine.snapshot().last_run.unwrap().id;
    assert_eq!(s.choose(Choice::Again).await, None);
    s.left(|l| i64::from(l.run) > last).await;

    let store = b.store.clone();
    let other = super::super::again::Last::new(store);
    assert_eq!(other.get(), Some(super::super::again::Used::Practice { set: twist_api::PracticeSet::Pll }));
}

#[tokio::test(start_paused = true)]
async fn a_choice_from_the_web_page_reaches_the_screen() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    s.practice(|p| p.picked == 0).await;
    b.store.change_practice_choice(|c| c.pll = vec!["T".into(), "Y".into()]).unwrap();
    s.practice(|p| p.picked == 2).await;
}
