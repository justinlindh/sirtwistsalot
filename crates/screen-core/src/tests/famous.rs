//! The library, showing a solve, and beating one.

use super::*;

pub fn solve(number: u32) -> Solve {
    Solve {
        number,
        who: "Nightshift Nelly".try_into().unwrap(),
        place: "Fogbottom Winter Games, 2026".try_into().unwrap(),
        ms: 4110,
        turns: Some(38),
        by: "Slow-Mo Sven".try_into().unwrap(),
        sign: "World record".try_into().unwrap(),
        has_scramble: true,
        cube: Some(core::iter::repeat_n(Face::R, 54).collect()),
        takes_ms: None,
    }
}

pub fn shown(how: How) -> Shown {
    Shown {
        number: 7,
        how,
        surprise: false,
        who: "Nightshift Nelly".try_into().unwrap(),
        ms: 4110,
        real_ms: None,
        turns: 38,
        by: "Slow-Mo Sven".try_into().unwrap(),
        own: (how == How::Own).then_some((18, 1900)),
        has_turns: true,
    }
}

pub fn contest(rival_ms: u32, result: Option<u32>) -> Contest {
    let now = Heat {
        against: Against::Solve("Nightshift Nelly".try_into().unwrap()),
        two_cubes: false,
        phase: if result.is_some() { Phase::Done } else { Phase::Ready },
        rival_ms,
        limited: false,
        clock_ms: None,
        note: heapless::String::new(),
        result: result.map(|ms| HeatResult { ms, won: Some(ms < rival_ms), even_ms: None }),
    };
    Contest {
        levels_ms: [20_000; 4],
        knows_you: true,
        won: heapless::Vec::new(),
        level: Level::Even,
        two_cubes: false,
        now: Some(now),
    }
}

fn famous(solve: Option<Solve>) -> ToScreen {
    ToScreen::Famous(Famous { way: Way::Records, new: 3, can_surprise: true, solve })
}

impl Desk {
    fn at_famous() -> Desk {
        let mut desk = Desk::ready();
        desk.go(&[A::GoPlay, A::OpenFamous]);
        desk.send(famous(Some(solve(7))));
        desk
    }

    fn runs(&mut self, after: Mode) {
        self.show(Mode::Turning);
        // It's repeated every few seconds, and during a run nothing has been shown yet.
        self.send(ToScreen::Shown(None));
        self.show(after);
    }
}

#[test]
fn a_solve_is_watched_and_then_the_page_after_it_comes() {
    for (act, choice, page) in [
        (A::Watch, Choice::Play(How::Watch, 7), P::Shown),
        (A::Slow, Choice::Play(How::Slow, 7), P::Shown),
        (A::Beat, Choice::Beat(7), P::Beat),
        (A::Surprise, Choice::Surprise, P::Shown),
    ] {
        let mut desk = Desk::at_famous();
        let look = desk.look();
        assert_eq!(
            (text(&look.solve_turns), text(&look.solve_by)),
            ("38 turns, 9.2 a second", "Turns by Slow-Mo Sven")
        );
        assert_eq!((look.cube, text(&look.solve_time)), ([1; 54], "4.11"));
        assert!(text(&look.aside).starts_with("3 new"));
        desk.tap(act);
        assert_eq!(desk.heard(), [FromScreen::Choose(choice)]);
        desk.runs(Mode::Done);
        assert_eq!(desk.page(), page);
        // The cube may come out to be looked at.
        desk.show(Mode::Blocked);
        assert_eq!(desk.page(), page);
        // A run that nobody asked for here shows on Home.
        desk.show(Mode::Ready);
        desk.show(Mode::Turning);
        desk.show(Mode::Done);
        assert_eq!(desk.page(), P::Home);
    }
}

#[test]
fn without_turns_a_solve_can_only_be_beaten() {
    let mut desk = Desk::at_famous();
    desk.send(famous(Some(Solve { turns: None, ..solve(7) })));
    desk.tap(A::Watch);
    desk.tap(A::Slow);
    assert_eq!(desk.heard(), []);
    assert!(text(&desk.look().solve_by).is_empty());
    desk.send(famous(Some(Solve { has_scramble: false, ..solve(7) })));
    desk.tap(A::Beat);
    assert_eq!(desk.heard(), []);
}

#[test]
fn it_says_how_long_the_machine_needs_if_that_is_longer() {
    let mut desk = Desk::at_famous();
    desk.send(famous(Some(Solve { takes_ms: Some(42_400), ..solve(7) })));
    assert_eq!(text(&desk.look().solve_turns), "Takes 42\u{a0}s here");
    desk.send(famous(Some(Solve { takes_ms: Some(125_000), ..solve(7) })));
    assert_eq!(text(&desk.look().solve_turns), "Takes 2\u{a0}min 5\u{a0}s here");
}

#[test]
fn with_the_lid_open_a_surprise_is_one_to_look_at() {
    let mut desk = Desk::at_famous();
    desk.show(Mode::Blocked);
    assert_eq!(desk.page(), P::Famous, "the cube may go in now");
    desk.tap(A::Surprise);
    assert_eq!(desk.heard(), [FromScreen::PickAny]);
}

#[test]
fn a_solve_that_fails_shows_on_home() {
    let mut desk = Desk::at_famous();
    desk.tap(A::Watch);
    desk.runs(Mode::Failed);
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn the_page_after_a_solve_leads_on() {
    let beat = Choice::Beat(7);
    for (after, words, other, page) in [
        (shown(How::Watch), "38 turns, 9.2 a second", ("Machine's way", Choice::Play(How::Own, 7)), P::Shown),
        (shown(How::Slow), "38 turns, 9.2 a second", ("Machine's way", Choice::Play(How::Own, 7)), P::Shown),
        (
            shown(How::Own),
            "18 turns. Nightshift Nelly needed 38, in 4.11\u{a0}s.",
            ("Their way", Choice::Play(How::Watch, 7)),
            P::Shown,
        ),
        (
            Shown { surprise: true, real_ms: Some(9800), ..shown(How::Watch) },
            "The machine took 9.80\u{a0}s. It can't go faster now.",
            ("Another surprise", Choice::Surprise),
            P::Shown,
        ),
    ] {
        for (act, choice, then) in [
            (A::Beat, beat, P::Beat),
            (A::Repeat, Choice::Play(after.how, 7), P::Shown),
            (A::Other, other.1, page),
        ] {
            let mut desk = Desk::at_famous();
            desk.tap(A::Watch);
            desk.runs(Mode::Done);
            desk.send(ToScreen::Shown(Some(after.clone())));
            desk.heard();
            let look = desk.look();
            assert_eq!((text(&look.left_text), text(&look.other)), (words, other.0));
            // Whoever worked out the turns is named, but not beside the machine's own.
            assert_eq!(text(&look.solve_by).is_empty(), after.how == How::Own);
            desk.pass(GUARD_MS);
            desk.tap(act);
            assert_eq!(desk.heard(), [FromScreen::Choose(choice)]);
            desk.runs(Mode::Done);
            assert_eq!(desk.page(), then);
        }
    }
}

#[test]
fn once_something_else_is_on_the_cube_the_library_is_back() {
    let mut desk = Desk::at_famous();
    desk.tap(A::Watch);
    desk.runs(Mode::Done);
    desk.send(ToScreen::Shown(Some(shown(How::Watch))));
    assert_eq!(desk.page(), P::Shown);
    desk.send(ToScreen::Shown(None));
    assert_eq!(desk.page(), P::Famous);
}

#[test]
fn a_solve_is_beaten_with_the_timer_and_tried_again() {
    let mut desk = Desk::at_famous();
    desk.tap(A::Beat);
    desk.runs(Mode::Done);
    desk.send(ToScreen::Contest(contest(4110, None)));
    desk.pass(GUARD_MS);
    let look = desk.look();
    assert_eq!((text(&look.rival), text(&look.timer_machine)), ("Nightshift Nelly", "4.11"));
    assert_eq!(text(&look.timer_words), "Take the cube out. It has the same scramble.");
    desk.show(Mode::Blocked);
    desk.pass(GUARD_MS);
    desk.tap(A::Rest);
    assert_eq!((desk.page(), desk.look().timer), (P::Beat, ScreenTimer::Resting));
    desk.pass(600);
    desk.core.lift(desk.now);
    assert_eq!(desk.page(), P::Timer, "the clock has the whole screen");
    desk.pass(2000);
    assert!(!desk.core.press(desk.now));
    desk.core.lift(desk.now);
    assert_eq!((desk.page(), desk.look().timer), (P::Beat, ScreenTimer::Solved));
    for (ms, words) in [(3008, "You were 1.11\u{a0}s faster!"), (5000, "0.89\u{a0}s more. Again?")] {
        desk.send(ToScreen::Contest(contest(4110, Some(ms))));
        assert_eq!(text(&desk.look().timer_words), words);
    }

    // It takes the last thing used, so that has to be this.
    desk.show(Mode::Ready);
    desk.pass(GUARD_MS);
    desk.heard();
    desk.tap(A::Again);
    assert_eq!(desk.heard(), []);
    let (name, note) = ("Beat Nelly".try_into().unwrap(), "4.11".try_into().unwrap());
    desk.send(ToScreen::Again(Some(Again { name, note, page: AgainPage::Beat })));
    desk.tap(A::Again);
    assert_eq!(desk.heard(), [FromScreen::Choose(Choice::Again)]);
    desk.runs(Mode::Done);
    assert_eq!(desk.page(), P::Beat);
}

#[test]
fn where_the_results_are_from_stands_beside_the_list_until_the_next_tap() {
    let mut desk = Desk::at_famous();
    let rows = vec![Row { plays: true, ..row("Nightshift Nelly") }, row("Pip Squeakley")];
    desk.send_table(List::Solves, 7, 1, rows, Some(0));
    assert_eq!(desk.rows(List::Solves).iter().map(|r| r.plays).collect::<StdVec<_>>(), [true, false]);
    desk.tap(A::Notice);
    assert!(desk.look().telling && desk.heard().is_empty());
    desk.tap_entry(A::FamousSolve, 7, 1);
    assert!(!desk.look().telling);
    desk.heard();
    desk.tap(A::Notice);
    desk.tap(A::GoHome);
    desk.go(&[A::GoPlay, A::OpenFamous]);
    assert!(!desk.look().telling);
}
