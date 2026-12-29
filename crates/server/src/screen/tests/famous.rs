//! The library, showing a solve of it, and beating one.

use std::path::Path;
use std::sync::LazyLock;

use twist_api::TimeSource;
use twist_screen::{AgainPage, Contest, Famous as Library, How, Phase, Shown, Solve, Tag, Way};

use super::*;
use crate::store::times::NewTime;

/// Finds the way to any cube. Its tables are large, so all tests share those that the simulator's have.
static PLANNER: LazyLock<Arc<dyn Planner>> = LazyLock::new(|| {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    std::fs::create_dir_all(&folder).unwrap();
    Arc::new(RealPlanner::load(&folder).unwrap())
});

/// With a cube inside, a turn from solved.
async fn ready() -> Mocked {
    let planner = tokio::task::spawn_blocking(|| PLANNER.clone()).await.unwrap();
    Mocked::with(planner, "R").await
}

impl Screen {
    async fn library(&mut self, fits: impl Fn(&Library) -> bool) -> Library {
        self.find(|m| match m {
            ToScreen::Famous(library) if fits(&library) => Some(library),
            _ => None,
        })
        .await
    }

    /// The first solve of this player, chosen by taps.
    async fn choose_with_turns(&mut self) -> Solve {
        self.ask(FromScreen::LookBy(Way::Players)).await;
        self.library(|l| l.way == Way::Players).await;
        loop {
            self.ask(FromScreen::PickAny).await;
            let library = self.library(|l| l.solve.is_some()).await;
            if let Some(solve) = library.solve.filter(|s| s.turns.is_some()) {
                return solve;
            }
        }
    }

    async fn shown(&mut self) -> Shown {
        self.find(|m| if let ToScreen::Shown(shown) = m { shown } else { None }).await
    }

    async fn contest(&mut self, fits: impl Fn(&Contest) -> bool) -> Contest {
        self.find(|m| match m {
            ToScreen::Contest(contest) if fits(&contest) => Some(contest),
            _ => None,
        })
        .await
    }
}

#[tokio::test(start_paused = true)]
async fn the_library_opens_at_the_newest_record_and_follows_the_taps() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    let first = s.library(|_| true).await;
    let solve = first.solve.unwrap();
    assert_eq!((first.way, first.can_surprise), (Way::Records, true));
    let (table, rows) = s.list_like(List::Solves, |t| t.count > 5).await;
    assert_eq!((table.chosen, rows[0].id, rows[0].ms), (Some(0), solve.number, Some(solve.ms)));
    assert!(rows.windows(2).all(|r| r[0].note >= r[1].note), "the newest year first");
    assert!(rows.iter().any(|r| matches!(r.tag, Some(Tag::FirstUnder(_)))));
    let notice = s.find(|m| if let ToScreen::Notice(n) = m { Some(n) } else { None }).await;
    let library = b.famous.library().unwrap();
    assert_eq!(notice.as_str(), library.notice, "it has to fit as a whole");

    assert_eq!(s.ask(FromScreen::LookBy(Way::Years)).await, None);
    let (years, groups) = s.list_like(List::Groups, |t| t.count > 3).await;
    assert_eq!(s.library(|l| l.way == Way::Years).await.solve.unwrap().number, solve.number);
    let last = years.count - 1;
    assert_eq!(s.ask(FromScreen::PickGroup(Pick { revision: years.revision, index: last })).await, None);
    let (_, solves) = s.list_like(List::Solves, |t| t.about != table.about).await;
    assert!(solves.iter().all(|r| r.note == groups[usize::from(last)].name), "{solves:?}");

    assert_eq!(s.ask(FromScreen::LookBy(Way::Yours)).await, None);
    assert_eq!(s.library(|l| l.way == Way::Yours).await.solve, None, "nobody has solved anything here");
}

#[tokio::test(start_paused = true)]
async fn a_solve_is_shown_with_its_own_clock_and_the_page_after_it() {
    let m = ready().await;
    let mut s = m.screen().await;
    let solve = s.choose_with_turns().await;
    assert!(!solve.by.is_empty() && solve.cube.is_some());
    assert_eq!(s.choose(Choice::Play(How::Watch, solve.number)).await, None);
    let mut seen = Vec::new();
    let done = loop {
        let view = s.view(|_| true).await;
        s.send(FromScreen::Heartbeat).await;
        if view.mode == Mode::Done {
            break view;
        }
        if !view.word.is_empty() && seen.last() != Some(&view.word.to_string()) {
            seen.push(view.word.to_string());
        }
        if view.counting {
            assert_eq!(u16::from(view.steps), solve.turns.unwrap(), "the person's own turns count");
            assert!(view.aside.ends_with(solve.by.as_str()), "whoever worked them out is named");
        }
    };
    assert_eq!(seen, ["3", "2", "1"]);
    drop(done);
    let shown = s.shown().await;
    assert_eq!((shown.number, shown.how, shown.ms), (solve.number, How::Watch, solve.ms));
    assert_eq!((shown.by.as_str(), shown.surprise), (solve.by.as_str(), false));
    assert_eq!(s.again(&solve.who).await.page, AgainPage::Shown);

    // The next run takes the page away.
    s.choose(Choice::Play(How::Own, solve.number)).await;
    let own = loop {
        let shown = s.shown().await;
        s.send(FromScreen::Heartbeat).await;
        if shown.how == How::Own {
            break shown;
        }
    };
    assert!(own.own.is_some_and(|(turns, ms)| turns > 0 && ms > 0), "{own:?}");
    assert_eq!(
        s.again(&solve.who).await.note,
        "Watch it",
        "the machine's way isn't what somebody wants again"
    );
}

#[tokio::test(start_paused = true)]
async fn slow_motion_names_every_turn() {
    let m = ready().await;
    let mut s = m.screen().await;
    let solve = s.choose_with_turns().await;
    s.choose(Choice::Play(How::Slow, solve.number)).await;
    let view = s.view(|v| v.mode == Mode::Turning && v.steps_done == 2 && !v.word.is_empty()).await;
    assert_eq!(view.title, "A quarter of the speed");
    assert!(view.aside.starts_with("Motor"), "{view:?}");
}

#[tokio::test(start_paused = true)]
async fn a_solve_is_beaten_by_whatever_measures_the_time() {
    let m = ready().await;
    crate::hands::follow(m.machine.clone(), m.store.clone());
    let mut s = m.screen().await;
    let solve = s.library(|l| l.solve.is_some()).await.solve.unwrap();
    assert_eq!(s.choose(Choice::Beat(solve.number)).await, None);
    let ready = s.contest(|c| c.now.as_ref().is_some_and(|n| n.phase == Phase::Ready)).await;
    assert_eq!(ready.now.unwrap().rival_ms, solve.ms);
    s.collect(1000).await;
    m.lid(false).await;
    let time = NewTime::new(TimeSource::Mat, m.machine.now() + 60_000, 2100);
    m.store.add_time(&time).unwrap();
    let done = s.contest(|c| c.now.as_ref().is_some_and(|n| n.result.is_some())).await;
    assert_eq!(done.now.unwrap().result.unwrap().ms, 2100);
    assert_eq!(s.again(&format!("Beat {}", solve.who)).await.page, AgainPage::Beat);
}

#[tokio::test(start_paused = true)]
async fn a_solve_that_is_gone_is_refused() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    for choice in [Choice::Play(How::Watch, 7), Choice::Beat(7)] {
        assert!(s.choose(choice).await.unwrap().message.contains("isn't in the library"));
    }
}
