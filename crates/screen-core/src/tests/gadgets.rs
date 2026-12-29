//! What the screen says about mats and smart cubes.

use std::string::String;

use twist_screen::{Gadgets, Mat, SmartCube, Whereabouts as W};

use super::*;
use crate::gadgets::{AGAIN_MS, BATTERY_MS, GONE_MS, SHOWN_MS, STALE_MS};

fn mats(first: Mat, second: Mat) -> Gadgets {
    Gadgets { mats: [first, second], ..Gadgets::default() }
}

fn cube(at: W, battery: Option<u8>) -> Gadgets {
    let cube = SmartCube { id: 7, name: "GAN i3".try_into().unwrap(), battery, at };
    Gadgets { cubes: [cube].into_iter().collect(), ..Gadgets::default() }
}

impl Desk {
    /// Ready, and with nothing connected so far.
    fn bare() -> Desk {
        let mut desk = Desk::ready();
        desk.gadgets(Gadgets::default());
        desk
    }

    fn gadgets(&mut self, gadgets: Gadgets) {
        self.send(ToScreen::Gadgets(gadgets));
        self.pass(50);
    }

    /// Lets time pass on a page that nothing happens on.
    fn quiet(&mut self, ms: u64) {
        self.pass_with(ms, &view(Mode::Ready));
    }

    fn news(&self) -> Option<String> {
        let look = self.look();
        let is_news = matches!(look.word_about, ScreenWord::Mat | ScreenWord::SmartCube);
        is_news.then(|| text(&look.word).into())
    }
}

#[test]
fn a_mat_is_announced_and_the_notice_goes_by_itself() {
    let mut desk = Desk::bare();
    desk.gadgets(mats(Mat::There, Mat::Absent));
    assert_eq!(desk.news().as_deref(), Some("Mat connected"));
    assert_eq!((desk.look().word_about, desk.look().mats, desk.look().signs), (ScreenWord::Mat, 1, true));
    desk.quiet(SHOWN_MS - 500);
    assert!(desk.news().is_some());
    desk.quiet(1000);
    assert_eq!((desk.news(), desk.look().mats), (None, 1));
    desk.gadgets(mats(Mat::There, Mat::There));
    assert_eq!((desk.news().as_deref(), desk.look().mats), (Some("Second mat connected"), 2));
}

#[test]
fn a_mat_alone_in_the_second_jack_is_just_a_mat() {
    let mut desk = Desk::bare();
    desk.gadgets(mats(Mat::Absent, Mat::There));
    assert_eq!(desk.news().as_deref(), Some("Mat connected"));
}

#[test]
fn a_smart_cube_is_announced_with_its_battery() {
    let mut desk = Desk::bare();
    desk.gadgets(cube(W::Here, None));
    assert_eq!(desk.news(), None, "the battery is on its way");
    desk.gadgets(cube(W::Here, Some(80)));
    assert_eq!(desk.news().as_deref(), Some("GAN i3 connected, battery 80%"));
    let look = desk.look();
    assert_eq!(
        (look.word_about, look.cube_battery, look.cube_battery_low),
        (ScreenWord::SmartCube, 80, false)
    );
    desk.gadgets(cube(W::Here, Some(15)));
    assert!(desk.look().cube_battery_low);

    // Without a battery to tell of, it doesn't wait for long.
    let mut desk = Desk::bare();
    desk.gadgets(cube(W::Here, None));
    desk.quiet(BATTERY_MS + 500);
    assert_eq!((desk.news().as_deref(), desk.look().cube_battery), (Some("GAN i3 connected"), -1));
}

#[test]
fn what_was_there_before_is_no_news() {
    let mut desk = Desk::ready();
    desk.gadgets(Gadgets { mats: [Mat::There, Mat::Absent], ..cube(W::Here, Some(80)) });
    assert_eq!((desk.news(), desk.look().mats, desk.look().has_smart_cube), (None, 1, true));
    // So it is after the Pi has started anew.
    desk.pass(u64::from(SILENCE_MS) + 1000);
    assert!(!desk.look().signs);
    desk.greet();
    desk.show(Mode::Ready);
    desk.gadgets(mats(Mat::There, Mat::There));
    assert_eq!((desk.news(), desk.look().mats), (None, 2));
}

#[test]
fn a_tap_on_the_notice_leads_to_the_timer_for_a_mat_only() {
    for (gadgets, page) in [(mats(Mat::There, Mat::Absent), P::Timer), (cube(W::Here, Some(80)), P::Home)] {
        let mut desk = Desk::bare();
        desk.gadgets(gadgets);
        desk.go(&[A::Word]);
        assert_eq!((desk.page(), desk.news()), (page, None));
        // There is nothing left to tap.
        desk.go(&[A::Word]);
        assert_eq!(desk.page(), page);
    }
}

#[test]
fn a_loose_plug_brings_one_notice() {
    let mut desk = Desk::bare();
    let mut heard = 0;
    for _ in 0..20 {
        for (mat, ms) in [(Mat::There, 2000), (Mat::Absent, 5000)] {
            desk.gadgets(mats(mat, Mat::Absent));
            let before = desk.news().is_some();
            heard += u32::from(before && mat == Mat::There);
            desk.quiet(ms);
        }
    }
    assert_eq!(heard, 1);
    // After a real pause it's worth a word again.
    desk.quiet(AGAIN_MS);
    desk.gadgets(mats(Mat::There, Mat::Absent));
    assert!(desk.news().is_some());
}

#[test]
fn a_cube_that_was_let_go_comes_back_without_a_word() {
    let mut desk = Desk::bare();
    desk.gadgets(cube(W::Here, Some(80)));
    desk.quiet(SHOWN_MS + 500);
    for (gone, says) in [(W::LetGo, false), (W::Asleep, true), (W::Lost, true)] {
        desk.gadgets(cube(gone, Some(80)));
        desk.quiet(AGAIN_MS * 2);
        assert_eq!((desk.news(), desk.look().has_smart_cube), (None, false), "{gone:?} says nothing itself");
        desk.gadgets(cube(W::Here, Some(80)));
        assert_eq!(desk.news().is_some(), says, "{gone:?}");
        desk.quiet(SHOWN_MS + 500);
    }
}

#[test]
fn something_lost_in_the_middle_of_a_solve_is_said_once() {
    let gone_mat = (mats(Mat::Running, Mat::Absent), mats(Mat::Absent, Mat::Absent), "Mat connection lost");
    let gone_cube = (cube(W::Solving, Some(80)), cube(W::Lost, Some(80)), "GAN i3 connection lost");
    for (solving, gone, words) in [gone_mat, gone_cube] {
        let mut desk = Desk::ready();
        desk.gadgets(solving.clone());
        desk.gadgets(gone.clone());
        desk.quiet(GONE_MS - 500);
        assert_eq!(desk.news(), None, "it may come back at once");
        desk.quiet(500);
        assert_eq!(desk.news().as_deref(), Some(words));
        desk.quiet(SHOWN_MS + GONE_MS);
        assert_eq!(desk.news(), None);
        // Whoever has heard that it's lost wants to hear that it's back.
        desk.gadgets(solving);
        desk.gadgets(match words {
            "Mat connection lost" => mats(Mat::There, Mat::Absent),
            _ => cube(W::Here, Some(80)),
        });
        assert!(desk.news().is_some_and(|n| n.contains("connected")));
    }
}

#[test]
fn a_short_gap_in_a_solve_is_no_loss() {
    let mut desk = Desk::ready();
    desk.gadgets(cube(W::Solving, Some(80)));
    desk.gadgets(cube(W::Lost, Some(80)));
    desk.quiet(GONE_MS - 1000);
    desk.gadgets(cube(W::Solving, Some(80)));
    desk.quiet(GONE_MS * 2);
    assert_eq!(desk.news(), None);
}

#[test]
fn it_wakes_the_idle_screen() {
    let mut desk = Desk::bare();
    desk.go(&[A::GoTimer, A::OpenTimes]);
    desk.quiet(DARK_MS);
    assert_eq!((desk.page(), desk.look().light, desk.look().signs), (P::Idle, 0, false));
    desk.gadgets(mats(Mat::There, Mat::Absent));
    assert_eq!((desk.page(), desk.look().light), (P::Times, 100));
    assert!(desk.news().is_some());
}

#[test]
fn a_run_is_never_covered_and_old_news_are_dropped() {
    for (ms, says) in [(STALE_MS - 2000, true), (STALE_MS + 2000, false)] {
        let mut desk = Desk::bare();
        desk.show(Mode::Turning);
        desk.gadgets(mats(Mat::There, Mat::Absent));
        desk.pass_with(ms, &view(Mode::Turning));
        assert_eq!(desk.news(), None);
        desk.show(Mode::Done);
        desk.pass(50);
        assert_eq!(desk.news().is_some(), says, "after {ms} ms");
    }
    // One that is up makes room.
    let mut desk = Desk::bare();
    desk.gadgets(mats(Mat::There, Mat::Absent));
    desk.show(Mode::Turning);
    desk.pass(50);
    assert_eq!(desk.news(), None);
}

#[test]
fn a_running_clock_is_never_covered() {
    // The one on the screen.
    let mut desk = Desk::bare();
    desk.go(&[A::GoTimer, A::Rest]);
    desk.pass(600);
    desk.core.lift(desk.now);
    desk.gadgets(cube(W::Here, Some(80)));
    desk.quiet(3000);
    assert_eq!(
        (desk.look().timer, desk.news(), desk.look().signs),
        (crate::ScreenTimer::Solving, None, false)
    );
    assert!(!desk.core.press(desk.now));
    desk.pass(50);
    assert!(desk.news().is_some());

    // And that of a mat.
    let mut desk = Desk::ready();
    let with = |mat| Gadgets { mats: [mat, Mat::Absent], ..cube(W::Here, Some(80)) };
    desk.gadgets(mats(Mat::Running, Mat::Absent));
    desk.gadgets(with(Mat::Running));
    desk.quiet(3000);
    assert_eq!(desk.news(), None);
    desk.gadgets(with(Mat::There));
    assert_eq!(desk.news().as_deref(), Some("GAN i3 connected, battery 80%"));
}

#[test]
fn two_at_once_come_one_after_the_other() {
    let mut desk = Desk::bare();
    desk.gadgets(Gadgets { mats: [Mat::There, Mat::Absent], ..cube(W::Here, Some(80)) });
    assert_eq!(desk.news().as_deref(), Some("Mat connected"));
    desk.quiet(SHOWN_MS + 500);
    assert_eq!(desk.news().as_deref(), Some("GAN i3 connected, battery 80%"));
}

#[test]
fn any_number_of_cubes_over_time_is_fine() {
    let mut desk = Desk::bare();
    for id in 0..30 {
        let mut one = cube(W::Here, Some(80));
        one.cubes[0].id = id;
        desk.gadgets(one);
        assert!(desk.news().is_some(), "cube {id}");
        desk.quiet(SHOWN_MS + 500);
    }
}
