//! The clock that a smart cube runs by itself, and times that are only nearly known.

use super::*;

impl Desk {
    fn clock(&mut self, clock: CubeClock) {
        self.send(ToScreen::CubeClock(clock));
    }

    /// Whether the large clock is up, and what it shows.
    fn running(&self) -> Option<std::string::String> {
        let look = self.look();
        let runs = look.page == P::Timer && look.timer == ScreenTimer::Solving && look.stops_by_itself;
        runs.then(|| text(&look.timer_digits).into())
    }
}

#[test]
fn the_first_turn_brings_the_clock_up_wherever_somebody_is() {
    for (way, after) in [
        (&[][..], P::Timer),
        (&[A::GoTimer], P::Timer),
        (&[A::GoPractice], P::Practice),
        (&[A::OpenPart], P::Part),
        (&[A::GoPlay, A::OpenPatterns], P::Timer),
    ] {
        let mut desk = Desk::ready();
        desk.go(way);
        desk.show(Mode::Blocked);
        desk.go(way);
        desk.clock(CubeClock::Ready);
        assert!(desk.look().cube_is_ready && desk.running().is_none());
        desk.clock(CubeClock::Running { ms: 200 });
        desk.pass(1300);
        assert_eq!(desk.running().as_deref(), Some("1.50"));
        desk.clock(CubeClock::Off);
        assert_eq!((desk.page(), desk.running()), (after, None));
    }
}

#[test]
fn a_touch_puts_the_clock_away_and_does_nothing_else() {
    let mut desk = Desk::ready();
    desk.clock(CubeClock::Running { ms: 0 });
    desk.pass(1000);
    assert!(!desk.core.press(desk.now));
    desk.core.lift(desk.now);
    assert_eq!((desk.page(), desk.running()), (P::Home, None));
    // The Pi says it again now and then.
    desk.clock(CubeClock::Running { ms: 1000 });
    assert_eq!(desk.running(), None);
    desk.clock(CubeClock::Off);
    assert_eq!(desk.page(), P::Home);
    desk.clock(CubeClock::Running { ms: 0 });
    assert!(desk.running().is_some(), "the next solve has its clock again");
}

#[test]
fn neither_a_run_nor_the_finger_makes_way_for_it() {
    let mut desk = Desk::ready();
    desk.show(Mode::Turning);
    desk.clock(CubeClock::Running { ms: 0 });
    assert_eq!(desk.page(), P::Running);
    let mut desk = Desk::ready();
    desk.go(&[A::GoTimer, A::Rest]);
    desk.pass(600);
    desk.core.lift(desk.now);
    desk.clock(CubeClock::Running { ms: 9000 });
    assert_eq!(text(&desk.look().timer_digits), "0.00", "the finger was first");
}

#[test]
fn it_wakes_the_screen_but_a_forgotten_cube_lets_it_sleep() {
    let mut desk = Desk::ready();
    let ready = view(Mode::Ready);
    desk.pass_with(IDLE_MS + 1000, &ready);
    assert_eq!(desk.page(), P::Idle);
    desk.clock(CubeClock::Running { ms: 0 });
    assert!(desk.running().is_some() && desk.look().light == 100);
    desk.pass_with(10 * 60_000, &ready);
    assert!(desk.running().is_some(), "a beginner may take that long");
    desk.pass_with(FORGOTTEN_MS, &ready);
    assert_eq!(desk.page(), P::Idle);
}

#[test]
fn a_time_shows_only_the_digits_that_are_known() {
    for (near, shown) in [(Near::Exact, "18.42"), (Near::Tenths, "~18.4"), (Near::Seconds, "~18")] {
        assert_eq!(words::nearly(18_427, near), shown);
    }
    assert_eq!(words::nearly(u32::MAX, Near::Tenths), "~71582:47.2");
    let mut desk = Desk::ready();
    desk.go(&[A::GoTimer]);
    let yours = |id, ms, near| {
        ToScreen::Yours(Yours {
            solves: id,
            best_ms: Some(ms),
            average_of_5_ms: None,
            average_of_12_ms: None,
            session: 1,
            name: "New cube".try_into().unwrap(),
            newest: Some(ByHand { id, ms, near, machine_ms: None, case: None }),
        })
    };
    desk.send(yours(1, 20_000, Near::Exact));
    desk.send(yours(2, 18_427, Near::Tenths));
    assert_eq!(text(&desk.look().timer_digits), "~18.4");
    let rows = vec![Row { ms: Some(18_427), near: Near::Tenths, ..row("Smart cube") }];
    desk.send_table(List::Times, 3, 1, rows, None);
    assert_eq!(text(&desk.rows(List::Times)[0].time), "~18.4");
}
