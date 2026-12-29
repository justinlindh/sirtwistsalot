//! The turning cube, the timer, races, and how the machine is.

use std::string::String;

use super::*;
use crate::ScreenHealth as H;
use crate::ScreenTimer as T;
use crate::timer::{AGAIN_MS, ARM_MS, LONGEST_MS, SHORTEST_MS};

/// Newest first, with numbers that go down.
fn yours(times: &[u32]) -> Yours {
    let entry = |(i, ms): (usize, &u32)| ByHand { id: 90 - i as u32, ms: *ms, machine_ms: None, case: None };
    Yours {
        solves: times.len() as u32,
        best_ms: times.iter().min().copied(),
        average_of_5_ms: None,
        average_of_12_ms: None,
        session: 1,
        entry: 0,
        recent: times.iter().enumerate().map(entry).collect(),
    }
}

fn health() -> Health {
    Health {
        temperature_c: Some(52),
        low_power: false,
        controller: Controller::Answers,
        motor_mv: 24_060,
        loop_closed: true,
        top_camera: true,
        lower_camera: true,
        runs: 128,
        turns: 2345,
        free_mb: 45_800,
        version: "0.1.0".try_into().unwrap(),
    }
}

fn plain(bytes: &[u8]) -> String {
    text(bytes).replace('\u{a0}', " ")
}

impl Desk {
    /// A finger comes down on the large area, if the pages hear of it.
    fn finger(&mut self) {
        if self.core.press(self.now) {
            self.tap(A::Rest);
        }
    }

    fn lift(&mut self) {
        self.core.lift(self.now);
    }

    /// Solves by hand in this time.
    fn solve(&mut self, ms: u64) {
        self.finger();
        self.pass(ARM_MS);
        self.lift();
        assert_eq!(self.look().timer, T::Solving);
        self.pass_connected(ms);
        assert!(!self.core.press(self.now), "a touch that stops the timer does nothing else");
        self.lift();
    }

    /// Lets time pass while the Pi keeps repeating what it said last, if it has said anything.
    fn pass_connected(&mut self, ms: u64) {
        for _ in 0..ms / 1000 {
            self.pass(1000);
            if let Some(view) = self.core.seen.as_ref().map(|s| s.view.clone()) {
                self.send(ToScreen::View(view));
            }
        }
        self.pass(ms % 1000);
    }

    /// Says yes to the time that was just sent.
    fn answer_time(&mut self) {
        self.pass(50);
        let sent = self.frames();
        let time = sent.iter().find(|f| matches!(f.message, FromScreen::ByHand { .. })).unwrap();
        self.send(ToScreen::Answer { to: time.seq, refused: None });
    }

    fn timer_page() -> Desk {
        let mut desk = Desk::ready();
        desk.go(&[A::OpenMore, A::OpenTimer]);
        desk
    }

    fn words(&self) -> String {
        plain(&self.look().timer_words)
    }
}

// The turning cube

#[test]
fn an_unused_screen_shows_the_cube_then_dims_and_goes_dark() {
    let mut desk = Desk::ready();
    desk.pass_with(IDLE_MS - 1000, &view(Mode::Ready));
    assert_eq!((desk.page(), desk.look().light), (P::Home, 100));
    let mut light = 100;
    for ms in [IDLE_MS, DIM_MS, DARK_MS] {
        desk.pass_with(ms - desk.core.idle_for(desk.now) + 500, &view(Mode::Ready));
        assert_eq!(desk.page(), P::Idle);
        assert!(desk.look().light < light);
        light = desk.look().light;
    }
    assert_eq!(light, 0);
}

#[test]
fn the_waking_touch_brings_the_page_back_and_does_nothing_else() {
    for ms in [IDLE_MS, DIM_MS, DARK_MS] {
        let mut desk = Desk::ready();
        desk.go(&[A::OpenMore, A::OpenTimes]);
        desk.pass_with(ms, &view(Mode::Ready));
        assert!(!desk.core.press(desk.now));
        assert_eq!((desk.page(), desk.look().light), (P::Times, 100));
        assert!(desk.core.press(desk.now), "the next one counts");
    }
}

#[test]
fn a_run_an_open_lid_and_a_new_problem_wake_it() {
    let lid = titled(Mode::Blocked, "Close the lever and the lid");
    let fault = titled(Mode::Blocked, "A motor driver shut itself off");
    for (before, after, page) in [
        (view(Mode::Ready), view(Mode::Reading), P::Running),
        (view(Mode::Ready), lid.clone(), P::Home),
        (lid.clone(), view(Mode::Ready), P::Home),
        (lid, fault, P::Home),
    ] {
        let mut desk = Desk::ready();
        desk.pass_with(DARK_MS, &before);
        assert_eq!(desk.page(), P::Idle);
        desk.send(ToScreen::View(after));
        assert_eq!((desk.page(), desk.look().light), (page, 100));
    }
}

#[test]
fn news_that_need_nobody_do_not_wake_it() {
    let mut desk = Desk::ready();
    desk.pass_with(IDLE_MS, &view(Mode::Ready));
    let clock = Some(Clock { minute: 5, twelve: false });
    desk.send(ToScreen::View(View { clock, solves: 7, ..view(Mode::Ready) }));
    desk.send(ToScreen::Yours(yours(&[20_000])));
    desk.send(ToScreen::Health(health()));
    assert_eq!(desk.page(), P::Idle);
}

#[test]
fn it_stays_awake_during_a_run() {
    let mut desk = Desk::ready();
    desk.pass_with(IDLE_MS * 2, &view(Mode::Turning));
    assert_eq!((desk.page(), desk.look().light), (P::Running, 100));
    desk.pass_with(IDLE_MS - 1000, &view(Mode::Done));
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn the_turning_cube_is_the_last_one_that_was_known() {
    let mut desk = Desk::ready();
    desk.pass_with(IDLE_MS, &view(Mode::Ready));
    assert_eq!((desk.look().cube[0], desk.look().cube[53]), (0, 5), "solved, until there is one");
    let cube = core::iter::repeat_n(Face::L, 54).collect();
    desk.send(ToScreen::View(View { cube: Some(cube), ..view(Mode::Done) }));
    desk.show(Mode::Blocked);
    assert!(!desk.look().has_cube, "Home shows only what is known now");
    desk.pass_with(IDLE_MS, &view(Mode::Blocked));
    assert_eq!((desk.page(), desk.look().has_cube, desk.look().cube), (P::Idle, true, [4; 54]));
}

#[test]
fn the_time_of_day_shows_only_if_the_pi_knows_it() {
    let mut desk = Desk::ready();
    for (minute, twelve, expected) in [
        (0, false, "0:00"),
        (1309, false, "21:49"),
        (0, true, "12:00"),
        (721, true, "12:01"),
        (1309, true, "9:49"),
        (1440, false, ""),
        (u16::MAX, true, ""),
    ] {
        desk.send(ToScreen::View(View { clock: Some(Clock { minute, twelve }), ..view(Mode::Ready) }));
        assert_eq!(text(&desk.look().idle_clock), expected);
    }
    desk.show(Mode::Ready);
    assert_eq!(text(&desk.look().idle_clock), "");
}

#[test]
fn a_fault_shows_beside_the_turning_cube_but_an_open_lid_does_not() {
    let mut desk = Desk::ready();
    for (ring, expected) in [(Ring::Red, "A face jammed"), (Ring::Dark, "")] {
        let view = View { ring, ..titled(Mode::Blocked, "A face jammed") };
        desk.pass_with(IDLE_MS + 1000, &view);
        assert_eq!((desk.page(), text(&desk.look().idle_trouble)), (P::Idle, expected));
        desk.show(Mode::Ready);
    }
}

// The timer

#[test]
fn the_timer_starts_when_a_finger_that_has_rested_lifts() {
    let mut desk = Desk::timer_page();
    assert_eq!(desk.look().timer, T::Ready);
    desk.finger();
    desk.pass(ARM_MS - 50);
    assert_eq!(desk.look().timer, T::Resting);
    desk.lift();
    assert_eq!(desk.look().timer, T::Ready, "that was too short");
    desk.finger();
    desk.pass(ARM_MS);
    assert_eq!((desk.look().timer, text(&desk.look().timer_digits)), (T::Armed, "0.00"));
    desk.lift();
    desk.pass_connected(12_340);
    assert_eq!((desk.look().timer, text(&desk.look().timer_digits)), (T::Solving, "12.34"));
    assert!(!desk.core.press(desk.now));
    desk.pass(1000);
    assert_eq!((desk.look().timer, text(&desk.look().timer_digits)), (T::Solved, "12.34"));
    assert_eq!(desk.heard(), [FromScreen::ByHand { number: 1, ms: 12_340, ago_ms: 50 }]);
}

#[test]
fn a_finger_that_gets_lost_does_not_start_the_timer() {
    let mut desk = Desk::timer_page();
    desk.finger();
    desk.pass(ARM_MS);
    desk.core.lose_finger();
    desk.lift();
    assert_eq!(desk.look().timer, T::Ready);
}

#[test]
fn nothing_interrupts_a_running_timer() {
    let mut desk = Desk::timer_page();
    desk.finger();
    desk.pass(ARM_MS);
    desk.lift();
    desk.pass_with(IDLE_MS * 2, &view(Mode::Ready));
    desk.send(ToScreen::View(titled(Mode::Blocked, "Close the lever and the lid")));
    desk.send(ToScreen::View(titled(Mode::Blocked, "A motor driver shut itself off")));
    desk.show(Mode::Turning);
    desk.pass(u64::from(SILENCE_MS) * 2);
    desk.send(ToScreen::Progress(Progress::Restarting));
    desk.greet();
    let look = desk.look();
    assert_eq!((look.page, look.timer, look.light, look.notice), (P::Timer, T::Solving, 100, false));
    assert_eq!(text(&look.timer_digits), "6:07.00");
}

#[test]
fn an_open_lid_leaves_the_timer_page_up() {
    let mut desk = Desk::timer_page();
    desk.send(ToScreen::View(titled(Mode::Blocked, "Close the lever and the lid")));
    assert_eq!(
        (desk.page(), text(&desk.look().timer_why)),
        (P::Timer, "No race yet. Close the lever and the lid.")
    );
    // So does a scramble by the machine, but not one that went wrong.
    for (end, page) in [(Mode::Done, P::Timer), (Mode::Failed, P::Home)] {
        desk.show(Mode::Turning);
        assert_eq!(desk.page(), P::Running);
        desk.show(end);
        assert_eq!(desk.page(), page);
    }
}

#[test]
fn a_time_reaches_the_pi_even_after_a_silence() {
    let mut desk = Desk::timer_page();
    desk.pass(10_000);
    desk.heard();
    assert_eq!(desk.page(), P::Timer, "it needs no Pi");
    desk.solve(20_000);
    desk.solve(30_000);
    assert!(desk.heard().iter().all(is_hello));
    desk.greet();
    desk.show(Mode::Ready);
    desk.pass(100);
    let first = desk.heard();
    let [FromScreen::ByHand { number: 1, ms: 20_000, ago_ms }] = first[..] else { panic!("{first:?}") };
    // The second solve took 30 s, and a finger rested before that.
    assert!((30_000 + ARM_MS as u32..31_000).contains(&ago_ms), "{ago_ms}");
    // Without an answer it asks again, and doesn't bother anybody with that.
    desk.pass_with(AGAIN_MS, &view(Mode::Ready));
    assert_eq!(desk.notice(), None);
    let mut answer = |number, ms| {
        let sent = desk.frames();
        let fits = |m: &FromScreen| matches!(m, FromScreen::ByHand { number: n, ms: t, .. } if (*n, *t) == (number, ms));
        let seq = sent.iter().find(|f| fits(&f.message)).unwrap().seq;
        desk.send(ToScreen::Answer { to: seq, refused: None });
        desk.pass(50);
    };
    answer(1, 20_000);
    answer(2, 30_000);
    desk.pass_with(AGAIN_MS * 2, &view(Mode::Ready));
    assert_eq!(desk.heard(), []);
}

#[test]
fn a_slip_of_the_finger_does_not_count() {
    let mut desk = Desk::timer_page();
    desk.solve(u64::from(SHORTEST_MS) - 50);
    desk.pass(100);
    assert_eq!((desk.words().as_str(), desk.heard()), ("Too quick to count.", vec![]));
}

#[test]
fn a_timer_that_was_left_running_ends_by_itself() {
    let mut desk = Desk::timer_page();
    desk.finger();
    desk.pass(ARM_MS);
    desk.lift();
    desk.pass_with(LONGEST_MS, &view(Mode::Ready));
    assert_eq!((desk.look().timer, desk.heard()), (T::Ready, vec![]));
    desk.pass_with(IDLE_MS, &view(Mode::Ready));
    assert_eq!(desk.page(), P::Idle);
}

#[test]
fn a_time_is_compared_with_the_machines() {
    let average = |ms| View { average_of_5_ms: Some(ms), best_ms: Some(1), ..view(Mode::Ready) };
    let best = View { best_ms: Some(2000), ..view(Mode::Ready) };
    for (ms, best_before, view, name, words) in [
        (24_310, 9000, average(1420), "The machine, on average", "The machine was 17 times as fast."),
        (3000, 2000, average(2000), "The machine, on average", "Close! The machine was 1.5 times as fast."),
        (2100, 2000, average(2000), "The machine, on average", "So close! The machine was just ahead."),
        (1500, 1000, best.clone(), "The machine's best", "You beat the machine!"),
        (40_000, 50_000, best, "The machine's best", "Your best so far! The machine was 20 times as fast."),
        (40_000, 50_000, view(Mode::Ready), "", "Your best so far!"),
        (40_000, 30_000, view(Mode::Ready), "", ""),
    ] {
        let mut desk = Desk::timer_page();
        desk.send(ToScreen::View(view));
        desk.send(ToScreen::Yours(yours(&[best_before])));
        desk.solve(ms);
        assert_eq!((text(&desk.look().timer_machine_name), desk.words().as_str()), (name, words));
    }
}

#[test]
fn one_tap_deletes_the_time_and_one_brings_it_back() {
    let mut desk = Desk::timer_page();
    desk.send(ToScreen::Yours(yours(&[30_000])));
    desk.solve(1250);
    desk.pass(50);
    let time = desk.frames().into_iter().find(|f| matches!(f.message, FromScreen::ByHand { .. })).unwrap();
    desk.send(ToScreen::Answer { to: time.seq, refused: None });
    assert!(!desk.look().can_delete, "the Pi hasn't said yet what it calls this one");
    let entry = |id, ms| ByHand { id, ms, machine_ms: None, case: None };
    let recent = [entry(91, 1250), entry(90, 30_000)].into_iter().collect();
    let both = Yours { solves: 2, recent, ..yours(&[]) };
    desk.send(ToScreen::Yours(both.clone()));
    assert!(desk.look().can_delete);
    desk.tap(A::DeleteLast);
    assert_eq!(
        (desk.words().as_str(), desk.look().can_undo, desk.look().can_delete),
        ("Deleted.", true, false)
    );
    let frames = desk.frames();
    assert_eq!(frames[0].message, FromScreen::Keep { id: 91, keep: false });
    desk.send(ToScreen::Answer { to: frames[0].seq, refused: None });
    desk.send(ToScreen::Yours(yours(&[30_000])));
    desk.tap(A::Undo);
    assert_eq!(desk.heard(), [FromScreen::Keep { id: 91, keep: true }]);
    assert!(!desk.look().can_undo && desk.look().can_delete);
}

#[test]
fn older_times_can_be_deleted_from_their_page() {
    for way in [&[A::OpenMore, A::OpenTimer, A::OpenYours][..], &[A::OpenMore, A::OpenTimes, A::OpenYours]] {
        let mut desk = Desk::ready();
        desk.send(ToScreen::Yours(yours(&[10_000, 20_000, 30_000])));
        desk.go(way);
        let list = desk.look().yours;
        assert_eq!((desk.page(), list.count), (P::Yours, 3));
        assert_eq!(plain(&desk.core.solve(1).unwrap().time), "20.00 s");
        assert_eq!(words::by_hand(Some(62_459)), "1:02.45");
        // The list changes right under the finger.
        desk.send(ToScreen::Yours(yours(&[5000, 10_000, 20_000, 30_000])));
        desk.tap_entry(A::Delete, list.revision, 1);
        assert_eq!(desk.heard(), []);
        desk.tap_entry(A::Delete, desk.look().yours.revision, 1);
        assert_eq!(desk.heard(), [FromScreen::Keep { id: 89, keep: false }]);
        assert!(desk.look().can_undo);
        desk.tap(A::Back);
        desk.tap(A::Back);
        assert_eq!((desk.page(), desk.look().can_undo), (P::More, false));
    }
}

// Sessions, and times from elsewhere

/// The same times and one more, which the Pi got from something else.
fn one_more(before: &Yours, id: u32, ms: u32) -> Yours {
    let mut yours = before.clone();
    yours.recent.insert(0, ByHand { id, ms, machine_ms: None, case: None }).unwrap();
    yours.solves += 1;
    yours
}

#[test]
fn a_time_from_a_mat_shows_on_the_timer_page() {
    let mut desk = Desk::timer_page();
    let before = yours(&[30_000]);
    desk.send(ToScreen::Yours(before.clone()));
    assert_eq!(desk.look().timer, T::Ready, "that one is old");
    desk.pass_with(IDLE_MS, &view(Mode::Ready));
    assert_eq!(desk.page(), P::Idle);
    desk.send(ToScreen::Yours(one_more(&before, 91, 20_330)));
    let look = desk.look();
    assert_eq!((look.page, look.timer, text(&look.timer_digits)), (P::Timer, T::Solved, "20.33"));
    assert_eq!((desk.words().as_str(), look.can_delete), ("Your best so far!", true));
    // Once it's deleted, the one before is no news.
    desk.tap(A::DeleteLast);
    desk.send(ToScreen::Yours(before));
    assert_eq!((desk.words().as_str(), desk.look().can_undo), ("Deleted.", true));
}

#[test]
fn a_time_from_elsewhere_never_disturbs_a_solve() {
    let mut desk = Desk::timer_page();
    let before = yours(&[30_000]);
    desk.send(ToScreen::Yours(before.clone()));
    desk.finger();
    desk.pass(ARM_MS);
    desk.lift();
    desk.pass_connected(5000);
    desk.send(ToScreen::Yours(one_more(&before, 91, 20_330)));
    assert_eq!((desk.look().timer, text(&desk.look().timer_digits)), (T::Solving, "5.00"));
}

#[test]
fn the_time_of_a_mat_counts_for_the_same_solve() {
    let mut desk = Desk::timer_page();
    let before = yours(&[30_000]);
    desk.send(ToScreen::Yours(before.clone()));
    desk.solve(20_000);
    desk.pass(50);
    let sent = desk.frames();
    let time = sent.iter().find(|f| matches!(f.message, FromScreen::ByHand { .. })).unwrap();
    // The Pi may tell of it before it answers.
    desk.send(ToScreen::Yours(one_more(&before, 91, 20_120)));
    assert_eq!(text(&desk.look().timer_digits), "20.00");
    desk.send(ToScreen::Answer { to: time.seq, refused: None });
    assert_eq!((text(&desk.look().timer_digits), desk.look().can_delete), ("20.12", true));
}

#[test]
fn practice_shows_its_case_and_is_compared_with_nothing() {
    let mut desk = Desk::timer_page();
    desk.send(ToScreen::View(View { best_ms: Some(1420), ..view(Mode::Ready) }));
    let before = yours(&[30_000]);
    desk.send(ToScreen::Yours(before.clone()));
    let mut now = one_more(&before, 91, 2100);
    now.recent[0].case = Some("PLL T".try_into().unwrap());
    desk.send(ToScreen::Yours(now));
    let look = desk.look();
    assert_eq!((desk.words().as_str(), text(&look.timer_machine)), ("Practice: PLL T", ""));
    assert_eq!(plain(&desk.core.solve(0).unwrap().about), "PLL T");
}

#[test]
fn the_bars_belong_to_the_time_on_the_page() {
    let mut desk = Desk::timer_page();
    let before = yours(&[30_000]);
    desk.send(ToScreen::Yours(before.clone()));
    desk.send(ToScreen::Yours(one_more(&before, 91, 20_000)));
    let part = |name: &str, ms, look_ms| Split { name: name.try_into().unwrap(), ms, look_ms };
    let parts = [part("Cross", 2500, Some(1000)), part("F2L", 10_000, None)].into_iter().collect();
    desk.send(ToScreen::Splits(Splits { id: 91, parts }));
    let look = desk.look();
    assert_eq!(look.parts, 2);
    let bars =
        look.splits.map(|s| (text(&s.name).to_string(), text(&s.time).to_string(), s.looking, s.turning));
    assert_eq!(bars[0], ("Cross".into(), "2.50".into(), 10, 15));
    assert_eq!(bars[1], ("F2L".into(), "10.00".into(), 0, 100));
    desk.send(ToScreen::Yours(one_more(&before, 92, 19_000)));
    assert_eq!(desk.look().parts, 0);
}

#[test]
fn the_averages_stand_in_one_line() {
    let line = |of_5, of_12, best| {
        let mut desk = Desk::timer_page();
        desk.send(ToScreen::Yours(Yours {
            average_of_5_ms: of_5,
            average_of_12_ms: of_12,
            best_ms: best,
            ..yours(&[])
        }));
        text(&desk.look().your_averages).to_string()
    };
    let all = line(Some(19_870), Some(80_540), Some(17_020));
    assert_eq!(all, "Average of 5: 19.87, of 12: 1:20.54, best: 17.02");
    assert_eq!(line(None, None, Some(17_020)), "Best: 17.02");
    assert_eq!(line(None, None, None), "");
}

#[test]
fn a_session_is_picked_from_the_timer_page() {
    let mut desk = Desk::timer_page();
    desk.send(ToScreen::Yours(yours(&[30_000])));
    desk.solve(20_000);
    desk.answer_time();
    let look = desk.look();
    assert_eq!((text(&look.session_name), look.session, look.sessions.count), ("New cube", 0, 3));
    desk.tap(A::OpenSessions);
    assert_eq!(desk.page(), P::Sessions);
    // An old entry picks nothing.
    desk.tap_entry(A::Session, look.sessions.revision + 1, 1);
    assert_eq!(desk.notice().as_deref(), Some("The list has just changed."));
    desk.tap(A::Dismiss);
    desk.tap_entry(A::Session, look.sessions.revision, 1);
    let pick = Pick { revision: look.sessions.revision, index: 1 };
    assert_eq!(desk.heard(), [FromScreen::SetSession(pick)]);
    assert_eq!((desk.page(), desk.look().timer), (P::Timer, T::Ready));
    // The newest time of the other session is old, whatever its number.
    let other = Yours { session: 2, entry: 1, ..one_more(&yours(&[]), 200, 41_000) };
    desk.send(ToScreen::Yours(other));
    assert_eq!((text(&desk.look().session_name), desk.look().timer), ("One-handed", T::Ready));
}

#[test]
fn an_open_lid_closes_the_sessions_but_not_the_timer() {
    let mut desk = Desk::timer_page();
    desk.tap(A::OpenSessions);
    desk.send(ToScreen::View(titled(Mode::Blocked, "Close the lever and the lid")));
    assert_eq!(desk.page(), P::Timer);
    desk.tap(A::OpenSessions);
    desk.tap(A::Back);
    assert_eq!(desk.page(), P::Timer);
}

// Races

#[test]
fn a_race_takes_one_tap_and_ends_on_the_timer_page() {
    let mut desk = Desk::timer_page();
    desk.tap(A::Race);
    desk.answer(None);
    let race = |mode, race| View { race: Some(race), ..view(mode) };
    for mode in [Mode::Reading, Mode::Turning, Mode::Checking, Mode::Turning] {
        desk.pass_with(1000, &race(mode, Race::Machine));
        assert_eq!(desk.page(), P::Running);
    }
    let ready = race(Mode::Done, Race::Yours { machine_ms: 1420 });
    desk.send(ToScreen::View(ready.clone()));
    assert_eq!(desk.page(), P::Timer);
    assert_eq!(desk.words(), "Your turn! The machine took 1.42 s for this scramble. Take the cube out.");
    // The cube has to come out for this.
    let open = View { race: ready.race, ..titled(Mode::Blocked, "Close the lever and the lid") };
    desk.pass_with(5000, &open);
    assert_eq!((desk.page(), text(&desk.look().timer_why)), (P::Timer, ""));
    desk.solve(28_400);
    let look = desk.look();
    assert_eq!(
        (text(&look.timer_machine_name), plain(&look.timer_machine).as_str()),
        ("The machine", "1.42")
    );
    assert_eq!(desk.words(), "The machine was 20 times as fast.");
}

#[test]
fn a_race_that_fails_says_why() {
    let mut desk = Desk::timer_page();
    desk.send(ToScreen::View(View { race: Some(Race::Machine), ..view(Mode::Turning) }));
    desk.show(Mode::Failed);
    assert_eq!(desk.page(), P::Home);
}

// How the machine is

#[test]
fn a_healthy_machine_says_so_in_one_line() {
    let mut desk = Desk::ready();
    assert!(!desk.look().health_known);
    desk.send(ToScreen::Health(health()));
    let look = desk.look();
    assert_eq!((look.is_healthy, text(&look.health_words)), (true, "All is well."));
    let values: StdVec<_> = look.health.iter().map(|r| plain(&r.value)).collect();
    let expected = [
        "52 °C",
        "24.1 V",
        "Answers",
        "Both answer",
        "45 GB free",
        "Robot tips",
        "128 runs, 2345 turns",
        "0.1.0",
    ];
    assert_eq!(values, expected);
    assert!(look.health.iter().all(|r| r.state != H::Bad));
}

#[test]
fn everything_that_is_wrong_is_marked_and_the_worst_comes_first() {
    let ok = health();
    for (health, row, words) in [
        (
            Health { controller: Controller::Missing, motor_mv: 0, ..ok.clone() },
            2,
            "The motor controller doesn't answer.",
        ),
        (
            Health { controller: Controller::OtherProgram, ..ok.clone() },
            2,
            "The motor controller needs an update.",
        ),
        (Health { top_camera: false, lower_camera: false, ..ok.clone() }, 3, "The cameras don't answer."),
        (Health { top_camera: false, ..ok.clone() }, 3, "The top camera doesn't answer."),
        (Health { lower_camera: false, ..ok.clone() }, 3, "The lower camera doesn't answer."),
        (Health { motor_mv: 900, ..ok.clone() }, 1, "The motors have no power."),
        (Health { low_power: true, ..ok.clone() }, 0, "The Raspberry Pi gets too little power."),
        (Health { temperature_c: Some(81), ..ok.clone() }, 0, "The Raspberry Pi is hot."),
        (Health { free_mb: 400, ..ok.clone() }, 4, "The memory card is nearly full."),
    ] {
        let mut desk = Desk::ready();
        desk.send(ToScreen::Health(health));
        let look = desk.look();
        assert_eq!((look.is_healthy, text(&look.health_words)), (false, words));
        let bad: StdVec<_> = (0..8).filter(|i| look.health[*i].state == H::Bad).collect();
        assert_eq!(bad, [row], "{words}");
    }
}

#[test]
fn an_open_lid_is_no_fault_but_a_red_ring_is() {
    let mut desk = Desk::ready();
    desk.send(ToScreen::Health(Health { loop_closed: false, motor_mv: 0, temperature_c: None, ..health() }));
    desk.send(ToScreen::View(View {
        ring: Ring::Dark,
        ..titled(Mode::Blocked, "Close the lever and the lid")
    }));
    let look = desk.look();
    assert_eq!((look.is_healthy, text(&look.health[1].value)), (true, "Off while the lid is open"));
    desk.send(ToScreen::View(View {
        ring: Ring::Red,
        ..titled(Mode::Blocked, "A motor driver shut itself off")
    }));
    let look = desk.look();
    assert_eq!((look.is_healthy, text(&look.health_words)), (false, "A motor driver shut itself off"));
}
