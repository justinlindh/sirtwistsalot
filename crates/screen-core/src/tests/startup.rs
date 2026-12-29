//! The start and the end of the machine.

use std::string::String;

use super::*;
use crate::ScreenStep as S;

const W: S = S::Waiting;
const U: S = S::UnderWay;
const D: S = S::Done;
const T: S = S::Trouble;

impl Desk {
    fn say(&mut self, progress: Progress) {
        self.send(ToScreen::Progress(progress));
    }

    /// The Pi repeats itself every second.
    fn keep_saying(&mut self, seconds: u32, progress: &Progress) {
        for _ in 0..seconds {
            self.say(progress.clone());
            self.pass(1000);
        }
    }

    /// The program runs, but the motors and the cameras may not be there yet.
    fn wait_for(&mut self, motors: Step, cameras: Step) {
        let starting = Starting { program: Step::Done, motors, cameras, ..Starting::program("") };
        self.say(Progress::Starting(starting));
        self.send(ToScreen::View(View { starting: true, ..view(Mode::Blocked) }));
    }

    fn steps(&self) -> [S; 6] {
        let look = self.look();
        assert!(look.start_has_steps);
        look.start_steps
    }

    /// The two texts of the startup page.
    fn told(&self) -> (String, String) {
        let look = self.look();
        assert_eq!(look.page, P::Startup);
        let texts = (text(&look.start_title).to_string(), text(&look.start_text).to_string());
        assert!(texts.0.len() < 96 && texts.1.len() < 96, "one is cut off: {texts:?}");
        texts
    }

    fn title(&self) -> String {
        self.told().0
    }
}

fn card(about: &str) -> Progress {
    Progress::Starting(Starting::card(about))
}

fn program(about: &str) -> Progress {
    Progress::Starting(Starting::program(about))
}

#[test]
fn a_pi_that_is_still_starting_does_not_count_as_silent() {
    let mut desk = Desk::alone();
    for _ in 0..20 {
        desk.pass(1000);
        assert_ne!(desk.page(), P::Silent);
    }
}

#[test]
fn a_start_goes_through_its_steps_and_then_home() {
    let mut desk = Desk::alone();
    assert_eq!(desk.steps(), [D, U, W, W, W, W]);
    assert_eq!(desk.told(), ("Starting".into(), "".into()));
    desk.pass(8000);
    desk.keep_saying(2, &card("Checking the data partition."));
    assert_eq!(desk.steps(), [D, D, U, W, W, W]);
    assert_eq!(desk.told().1, "Checking the data partition.");
    desk.keep_saying(2, &program(""));
    assert_eq!(desk.steps(), [D, D, D, U, W, W]);
    desk.greet();
    assert_eq!(desk.steps(), [D, D, D, U, W, W]);
    desk.wait_for(Step::Done, Step::UnderWay);
    assert_eq!(desk.steps(), [D, D, D, D, D, U]);
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn lost_words_do_not_hold_up_the_start() {
    let mut desk = Desk::alone();
    desk.pass(9000);
    desk.greet();
    assert_eq!(desk.steps(), [D, D, D, U, W, W]);
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Home);

    let mut desk = Desk::alone();
    desk.greet();
    desk.send(ToScreen::View(View { starting: true, ..view(Mode::Blocked) }));
    assert_eq!(desk.page(), P::Startup);
    desk.show(Mode::Blocked);
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn only_a_slow_step_shows_its_seconds() {
    let mut desk = Desk::alone();
    desk.pass(3950);
    assert_eq!(desk.look().start_seconds, [0; 6]);
    desk.pass(50);
    assert_eq!(desk.look().start_seconds, [0, 4, 0, 0, 0, 0]);
    // Other words about the same step don't begin it anew.
    desk.keep_saying(5, &card("Checking."));
    desk.keep_saying(7, &card("Repairing."));
    assert_eq!(desk.look().start_seconds, [0, 0, 12, 0, 0, 0]);
    desk.say(program(""));
    assert_eq!(desk.look().start_seconds, [0; 6]);
}

#[test]
fn a_pi_without_a_word_is_said_after_a_minute() {
    let mut desk = Desk::alone();
    desk.pass(59_950);
    assert_eq!(desk.title(), "Starting");
    desk.pass(50);
    assert_eq!(desk.steps(), [D, T, W, W, W, W]);
    let fix = "Switch off, wait ten seconds and switch on. If that doesn't help, check the memory card.";
    assert_eq!(desk.told(), ("The Raspberry Pi isn't starting.".into(), fix.into()));
    // It was only late.
    desk.say(card(""));
    assert_eq!(desk.steps(), [D, D, U, W, W, W]);
    assert_eq!(desk.title(), "Starting");
}

#[test]
fn a_start_that_falls_silent_says_at_which_step() {
    let cases = [
        (card("Checking."), [D, D, T, W, W, W], "The start stopped at the memory card.", "check that card."),
        (program(""), [D, D, D, T, W, W], "The start stopped at the program.", "install it again."),
    ];
    for (last, steps, title, fix) in cases {
        let mut desk = Desk::alone();
        desk.pass(5000);
        desk.say(last.clone());
        desk.pass(14_950);
        assert_eq!(desk.title(), "Starting");
        desk.pass(50);
        assert_eq!(desk.steps(), steps);
        let told = desk.told();
        assert_eq!(told.0, title);
        assert!(told.1.ends_with(fix), "{told:?}");
        desk.say(last);
        assert_eq!(desk.title(), "Starting");
    }
}

#[test]
fn what_the_pi_says_went_wrong_stays() {
    let mut desk = Desk::alone();
    let failed = Starting::card("").failed("The card can't be read.", "Put in another one.");
    desk.say(Progress::Starting(failed));
    let told = ("The card can't be read.".into(), "Put in another one.".into());
    assert_eq!(desk.told(), told);
    desk.pass(200_000);
    assert_eq!(desk.told(), told);
    assert_eq!(desk.steps(), [D, D, T, W, W, W]);
}

/// Its service starts it again after a few seconds, for as long as it takes.
#[test]
fn a_program_that_fails_again_and_again_is_said_and_does_not_flicker() {
    let mut desk = Desk::alone();
    let failed = Progress::Starting(Starting::program("").failed("The program didn't start.", "Wait."));
    desk.keep_saying(2, &program("Loading"));
    desk.keep_saying(1, &failed);
    desk.pass(3000);
    assert_eq!(desk.title(), "Starting", "the next try may well work");
    for _ in 0..5 {
        desk.keep_saying(3, &program("Loading"));
        desk.keep_saying(1, &failed);
        assert_eq!(desk.title(), "The program didn't start.");
        desk.pass(3000);
        desk.keep_saying(3, &program("Loading"));
        assert_eq!(desk.title(), "The program didn't start.");
    }
    // This time it gets further.
    desk.keep_saying(6, &program("Loading"));
    assert_eq!(desk.title(), "Starting");
    desk.greet();
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn a_run_does_not_wait_for_the_startup_page() {
    {
        let (mode, page) = (Mode::Reading, P::Running);
        let mut desk = Desk::alone();
        desk.greet();
        desk.wait_for(Step::Done, Step::UnderWay);
        assert_eq!(desk.page(), P::Startup);
        desk.send(ToScreen::View(View { starting: true, ..view(mode) }));
        assert_eq!(desk.page(), page);
    }
}

#[test]
fn silence_after_the_program_ran_is_not_a_start() {
    let mut desk = Desk::alone();
    desk.greet();
    desk.wait_for(Step::Done, Step::UnderWay);
    desk.pass(u64::from(SILENCE_MS));
    assert_eq!(desk.page(), P::Silent);
    desk.pass(100_000);
    assert_eq!(desk.page(), P::Silent);
    // Until the Pi starts again by itself.
    desk.say(card(""));
    assert_eq!(desk.steps(), [D, D, U, W, W, W]);
}

#[test]
fn a_program_that_starts_again_is_a_start() {
    let mut desk = Desk::ready();
    desk.go(&[A::OpenMore]);
    desk.say(program("Starting the program again."));
    assert_eq!(desk.steps(), [D, D, D, U, W, W]);
    // The old one still answers for a moment.
    desk.greet();
    assert_eq!(desk.steps(), [D, D, D, U, W, W]);
    desk.pass(3000);
    desk.keep_saying(3, &program(""));
    desk.greet();
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn a_restart_leads_into_the_start() {
    let mut desk = Desk::ready();
    desk.keep_saying(3, &Progress::Restarting);
    desk.greet();
    assert_eq!(desk.title(), "Restarting");
    assert_eq!(desk.steps(), [D, U, W, W, W, W]);
    desk.pass(20_000);
    assert_eq!(desk.title(), "Restarting");
    desk.say(card(""));
    assert_eq!(desk.title(), "Starting");
    assert_eq!(desk.steps(), [D, D, U, W, W, W]);

    let mut desk = Desk::ready();
    desk.say(Progress::Restarting);
    desk.pass(60_000);
    assert_eq!(desk.title(), "The Raspberry Pi isn't starting.");
    // Here only the program speaks.
    desk.greet();
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn a_shutdown_never_asks_anyone_to_wait() {
    let mut desk = Desk::ready();
    desk.say(Progress::ShuttingDown);
    assert_eq!(desk.title(), "Shutting down");
    assert!(!desk.look().start_has_steps);
    desk.greet();
    desk.pass(500_000);
    assert_eq!(desk.title(), "Shutting down");
    desk.say(Progress::SwitchOff);
    assert_eq!(desk.title(), "Shut down");
    desk.pass(500_000);
    assert_eq!(desk.title(), "Shut down");
    // The Pi has a button of its own.
    desk.say(card(""));
    assert_eq!(desk.title(), "Starting");

    // It was called off.
    let mut desk = Desk::ready();
    desk.say(Progress::ShuttingDown);
    desk.greet();
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Home);
}

/// Whoever speaks during the start can't hear which version the screen has.
#[test]
fn progress_counts_with_another_version_too() {
    let other = || ToScreen::Hello { protocol: PROTOCOL_VERSION + 1, version: Name::new() };
    let mut desk = Desk::alone();
    desk.say(card(""));
    desk.say(program(""));
    desk.send(other());
    assert_eq!(desk.page(), P::Mismatch);
    desk.say(Progress::Restarting);
    desk.send(other());
    assert_eq!(desk.title(), "Restarting");
    desk.pass(10_000);
    desk.say(card(""));
    assert_eq!(desk.steps(), [D, D, U, W, W, W]);
    desk.send(other());
    desk.say(Progress::ShuttingDown);
    desk.send(other());
    assert_eq!(desk.title(), "Shutting down");
}

#[test]
fn news_about_the_start_wakes_the_screen() {
    let mut desk = Desk::alone();
    desk.pass(IDLE_MS);
    assert!(desk.look().light < 100);
    desk.say(card(""));
    assert!(desk.look().light == 100);
}

#[test]
fn a_start_never_goes_dark_but_a_machine_that_is_off_does() {
    let stuck = Starting::card("").failed("The memory card can't be written.", "Switch off and on.");
    for (progress, light) in [
        (card("Repairing the data partition."), DIM_LIGHT),
        (Progress::Starting(stuck), DIM_LIGHT),
        (Progress::Restarting, DIM_LIGHT),
        (Progress::SwitchOff, 0),
    ] {
        let mut desk = Desk::alone();
        desk.say(progress);
        desk.pass(DARK_MS * 2);
        assert_eq!((desk.page(), desk.look().light), (P::Startup, light));
        assert!(!desk.core.press(desk.now));
        assert_eq!(desk.look().light, 100);
    }
    // Not even one that nobody has said a word about.
    let mut desk = Desk::alone();
    desk.pass(DARK_MS * 2);
    assert_eq!(desk.look().light, DIM_LIGHT);
}

#[test]
fn the_turning_cube_and_the_timer_wait_for_the_end_of_the_start() {
    let mut desk = Desk::alone();
    desk.keep_saying(400, &card("Repairing the data partition."));
    assert_eq!(desk.page(), P::Startup);
    for act in [A::OpenMore, A::OpenTimer, A::OpenHealth, A::Rest] {
        desk.tap(act);
    }
    assert_eq!((desk.page(), desk.look().timer), (P::Startup, crate::ScreenTimer::Ready));
    // A restart that begins on the timer's page shows the start, and then Home.
    let mut desk = Desk::ready();
    desk.go(&[A::OpenMore, A::OpenTimer]);
    desk.say(Progress::Restarting);
    assert_eq!(desk.page(), P::Startup);
    desk.pass(5000);
    desk.greet();
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Home);
}
