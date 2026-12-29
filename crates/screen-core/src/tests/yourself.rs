//! Watch yourself.

use rand::Rng;
use twist_screen::{Near, Pace, Split, Yourself};

use super::*;

fn solve(id: u32) -> Yourself {
    let part = |name: &str, ms, look_ms| Split { name: name.try_into().unwrap(), ms, look_ms: Some(look_ms) };
    Yourself {
        id,
        ms: 18_420,
        near: Near::Exact,
        turns: 48,
        is_best: true,
        parts: [part("Cross", 2000, 500), part("F2L", 10_000, 4000)].into_iter().collect(),
        took_ms: None,
    }
}

pub fn anything(rng: &mut impl Rng) -> Option<Yourself> {
    let took_ms = rng.random_bool(0.3).then(|| rng.random());
    rng.random_bool(0.8).then(|| Yourself {
        ms: rng.random(),
        turns: rng.random(),
        took_ms,
        ..solve(rng.random_range(0..9))
    })
}

#[test]
fn three_taps_show_ones_last_solve_in_its_own_time() {
    let mut desk = Desk::ready();
    desk.go(&[A::GoPlay, A::OpenYourself]);
    assert!(!desk.look().has_yourself);
    desk.tap(A::Watch);
    assert_eq!(desk.heard(), [], "there is nothing to repeat yet");
    desk.send(ToScreen::Yourself(Some(solve(7))));
    let look = desk.look();
    assert_eq!(
        (text(&look.yourself_time), text(&look.yourself_words)),
        ("18.42", "48 turns. Your best so far!")
    );
    assert_eq!((look.parts, look.splits[1].looking, look.splits[1].turning), (2, 40, 60));
    for (act, pace) in [(A::Watch, Pace::Real), (A::Slow, Pace::Slow), (A::Fast, Pace::Double)] {
        desk.tap(act);
        desk.granted(FromScreen::Choose(Choice::Yourself(pace, 7)));
        desk.show(Mode::Turning);
        assert_eq!(desk.page(), P::Running);
        desk.show(Mode::Done);
        assert_eq!(desk.page(), P::Yourself);
        desk.pass(GUARD_MS);
    }
    desk.send(ToScreen::Yourself(Some(Yourself { took_ms: Some(19_100), ..solve(7) })));
    assert!(text(&desk.look().yourself_took).contains("19.10"));
}

#[test]
fn a_time_with_its_turns_leads_there_and_shows_itself() {
    let mut desk = Desk::ready();
    desk.send(ToScreen::Yourself(Some(solve(9))));
    let row = |id, plays| Row { id, ms: Some(20_000), plays, ..Row::default() };
    desk.send_table(List::Times, 7, 1, vec![row(9, true), row(8, false), row(4, true)], None);
    desk.go(&[A::GoTimer, A::OpenTimes]);
    assert_eq!(desk.rows(List::Times).iter().map(|r| r.plays).collect::<StdVec<_>>(), [true, false, true]);
    desk.tap_entry(A::OpenTime, 7, 1);
    assert_eq!((desk.page(), desk.heard()), (P::Times, vec![]), "nobody knows its turns");
    desk.tap_entry(A::OpenTime, 7, 2);
    // Never another one's time in the meantime.
    assert_eq!((desk.page(), desk.look().has_yourself), (P::Yourself, false));
    desk.granted(FromScreen::PickTime(4));
    desk.send(ToScreen::Yourself(Some(solve(4))));
    assert!(desk.look().has_yourself);
}
