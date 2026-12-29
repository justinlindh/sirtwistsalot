//! Watch yourself.

use twist_api::{RepeatPace, Split, TimeSource, TimedTurn};
use twist_screen::{AgainPage, Pace, Yourself};

use super::*;
use crate::store::times::NewTime;

impl Screen {
    async fn yourself(&mut self, fits: impl Fn(&Yourself) -> bool) -> Yourself {
        self.find(|m| match m {
            ToScreen::Yourself(Some(solve)) if fits(&solve) => Some(solve),
            _ => None,
        })
        .await
    }
}

/// Of `R2 U`, in quarter turns, as a smart cube tells them.
fn solve(at: i64, ms: u32) -> NewTime {
    let turn = |(turn, ms): (&str, u32)| TimedTurn { turn: turn.into(), ms };
    NewTime {
        scramble: Some("R2 U".into()),
        turns: [("U'", 0), ("R", ms - 100), ("R", ms)].map(turn).into(),
        splits: vec![Split { name: "Cross".into(), ms, look_ms: Some(200) }],
        ..NewTime::new(TimeSource::Typed, at, ms)
    }
}

#[tokio::test(start_paused = true)]
async fn the_newest_solve_with_turns_is_shown_and_any_other_can_be_picked() {
    let m = Mocked::used("R").await;
    let mut s = m.screen().await;
    s.find(|m| (m == ToScreen::Yourself(None)).then_some(())).await;
    let add = |new: NewTime| yours_id(m.store.add_time(&new).unwrap().id);
    let first = add(solve(1_000_000, 9000));
    let known = s.yourself(|y| y.id == first).await;
    assert_eq!((known.ms, known.turns, known.is_best, known.parts.len()), (9000, 2, true, 1));
    // Nobody knows the turns of this one.
    add(NewTime::new(TimeSource::Mat, 2_000_000, 8000));
    let second = add(solve(3_000_000, 10_000));
    assert!(!s.yourself(|y| y.id == second).await.is_best);
    let (_, rows) = s.list_like(List::Times, |t| t.count == 3).await;
    assert_eq!(rows.iter().map(|r| r.plays).collect::<Vec<_>>(), [true, false, true]);

    assert_eq!(s.ask(FromScreen::PickTime(first)).await, None);
    s.yourself(|y| y.id == first).await;
    // The next one with a smart cube is what somebody wants to see then.
    let third = add(solve(4_000_000, 11_000));
    s.yourself(|y| y.id == third).await;
}

fn yours_id(id: i64) -> u32 {
    crate::screen::yours::id(id)
}

#[tokio::test(start_paused = true)]
async fn it_is_repeated_at_three_speeds_and_offered_again() {
    let m = Mocked::used("R").await;
    let mut s = m.screen().await;
    let id = yours_id(m.store.add_time(&solve(1_000_000, 9000)).unwrap().id);
    s.yourself(|y| y.id == id).await;
    for (pace, expected, title, note) in [
        (Pace::Slow, RepeatPace::Quarter, "A quarter of the speed", "9.00\u{a0}s, slow motion"),
        (Pace::Double, RepeatPace::Double, "Twice as fast", "9.00\u{a0}s, twice as fast"),
        (Pace::Real, RepeatPace::Real, "With your own pauses", "9.00\u{a0}s"),
    ] {
        assert_eq!(s.choose(Choice::Yourself(pace, id)).await, None);
        let view = s.view(|v| v.mode == Mode::Turning && v.counting).await;
        assert_eq!(view.title, title);
        s.mode(Mode::Done).await;
        let last = m.machine.snapshot().last_run.unwrap();
        assert!(matches!(last.action, Action::Repeat { pace, .. } if pace == expected), "{last:?}");
        let again = s.find(|m| match m {
            ToScreen::Again(Some(again)) if again.note == note => Some(again),
            _ => None,
        });
        assert_eq!(again.await.page, AgainPage::Yourself);
        s.collect(1000).await;
    }
    m.store.keep_time(id.into(), false).unwrap();
    s.find(|m| (m == ToScreen::Yourself(None)).then_some(())).await;
    assert!(s.choose(Choice::Again).await.unwrap().message.contains("deleted"));
}
