//! Races against the machine.

use rand::Rng;
use rand::seq::IndexedRandom;

use super::*;
use crate::ScreenRace as R;

fn contest(two_cubes: bool, phase: Phase) -> Contest {
    let now = Heat {
        against: Against::Machine(Level::Even),
        two_cubes,
        phase,
        rival_ms: 23_200,
        limited: false,
        clock_ms: None,
        note: heapless::String::new(),
        result: None,
    };
    Contest { now: Some(now), two_cubes, ..idle() }
}

fn idle() -> Contest {
    Contest {
        levels_ms: [23_200, 27_800, 18_600, 1900],
        knows_you: true,
        won: heapless::Vec::from_slice(&[true, false, true]).unwrap(),
        level: Level::Even,
        two_cubes: false,
        now: None,
    }
}

fn done(two_cubes: bool, ms: u32, won: Option<bool>, even_ms: Option<u32>) -> Contest {
    let mut all = contest(two_cubes, Phase::Done);
    all.now.as_mut().unwrap().result = Some(HeatResult { ms, won, even_ms });
    all
}

pub fn anything(rng: &mut impl Rng) -> Contest {
    use Phase::*;
    let phase = *[Scramble, Machine, Again, Swap, Other, Ready, Going, Done].choose(rng).unwrap();
    let mut all = contest(rng.random(), phase);
    let heat = all.now.as_mut().unwrap();
    heat.rival_ms = rng.random();
    heat.limited = rng.random();
    heat.clock_ms = rng.random_bool(0.5).then(|| rng.random());
    let won = rng.random_bool(0.8).then(|| rng.random());
    heat.result =
        rng.random_bool(0.5).then(|| HeatResult { ms: rng.random(), won, even_ms: Some(rng.random()) });
    if rng.random_bool(0.2) { idle() } else { all }
}

impl Desk {
    fn at_race() -> Desk {
        let mut desk = Desk::ready();
        desk.send(ToScreen::Contest(idle()));
        desk.go(&[A::GoPlay, A::OpenRace]);
        desk
    }

    fn contest(&mut self, contest: Contest) {
        self.send(ToScreen::Contest(contest));
    }

    fn says(&self) -> std::string::String {
        plain(&self.look().race_words)
    }

    fn hold(&mut self) {
        self.tap(A::Rest);
        self.pass(600);
    }
}

fn plain(bytes: &[u8]) -> std::string::String {
    text(bytes).replace('\u{a0}', " ")
}

#[test]
fn every_level_has_its_time_in_view_and_is_chosen_with_a_tap() {
    let mut desk = Desk::at_race();
    let look = desk.look();
    assert_eq!(look.levels.each_ref().map(|l| text(l)), ["23.2", "27.8", "18.6", "1.9"]);
    assert_eq!((text(&look.timer_machine), text(&look.won_text)), ("23.20", "You won 2 of the last 3"));
    assert_eq!((look.level, look.race, look.two_cubes), (0, R::Race, false));
    desk.tap_entry(A::Level, 0, 2);
    assert_eq!(desk.heard(), [FromScreen::SetRace { level: Level::Hard, two_cubes: false }]);
    desk.contest(Contest { level: Level::Hard, ..idle() });
    desk.pass(2100);
    desk.tap(A::Cubes);
    assert_eq!(desk.heard(), [FromScreen::SetRace { level: Level::Hard, two_cubes: true }]);
    assert_eq!(text(&desk.look().timer_machine), "18.60");
    desk.contest(Contest { knows_you: false, won: heapless::Vec::new(), ..idle() });
    assert!(desk.says().starts_with("It takes a minute"));
}

#[test]
fn with_one_cube_the_machine_goes_first_and_can_be_cut_short() {
    let mut desk = Desk::at_race();
    desk.tap(A::Race);
    assert_eq!(desk.heard(), [FromScreen::Choose(Choice::Race)]);
    desk.contest(contest(false, Phase::Scramble));
    desk.show(Mode::Turning);
    desk.contest(contest(false, Phase::Machine));
    desk.send(ToScreen::View(View { can_skip: true, ..view(Mode::Turning) }));
    assert!(desk.look().can_skip && desk.page() == P::Running);
    desk.tap(A::Skip);
    assert_eq!(desk.heard(), [FromScreen::Skip]);
    desk.contest(contest(false, Phase::Again));
    desk.contest(contest(false, Phase::Ready));
    desk.show(Mode::Done);
    assert_eq!(desk.page(), P::Race);
    assert_eq!(desk.says(), "Your turn! Take the cube out. It has the same scramble.");
    desk.show(Mode::Blocked);
    assert_eq!(desk.page(), P::Race, "that is how the cube comes out");
}

#[test]
fn the_clock_tells_the_pi_at_once_and_shows_how_far_the_machine_is() {
    let mut desk = Desk::at_race();
    desk.contest(contest(true, Phase::Ready));
    desk.pass(GUARD_MS);
    assert_eq!(desk.says(), "Same scramble. It starts when you let go.");
    desk.hold();
    assert_eq!((desk.page(), desk.look().timer), (P::Race, ScreenTimer::Armed));
    desk.heard();
    desk.core.lift(desk.now);
    assert_eq!(desk.heard(), [FromScreen::Clock { running: true, ago_ms: 0, side: None }]);
    assert_eq!(desk.page(), P::Timer);
    // The machine turns now, and covers nothing.
    let mut going = contest(true, Phase::Going);
    going.now.as_mut().unwrap().clock_ms = Some(20);
    desk.contest(going.clone());
    desk.pass_with(11_500, &view(Mode::Turning));
    let look = desk.look();
    assert_eq!((desk.page(), look.timer, look.has_bar), (P::Timer, ScreenTimer::Solving, true));
    assert!((490..500).contains(&look.bar), "{}", look.bar);
    assert_eq!(text(&look.bar_words), "The machine");
    desk.pass_with(13_000, &view(Mode::Turning));
    assert_eq!((desk.look().bar, text(&desk.look().bar_words)), (1000, "The machine is done. Keep going!"));
    desk.heard();
    assert!(!desk.core.press(desk.now));
    desk.core.lift(desk.now);
    assert!(desk.heard().contains(&FromScreen::Clock { running: false, ago_ms: 0, side: None }));
    assert_eq!(desk.page(), P::Race, "the Pi's word on this clock doesn't bring it back");
}

#[test]
fn the_result_says_by_how_much_and_what_comes_next() {
    let mut desk = Desk::at_race();
    for (contest, words) in [
        (done(false, 22_109, Some(true), Some(22_272)), "You won by 1.10 s! It'll go for 22.3 next time."),
        (done(false, 24_000, Some(false), Some(24_167)), "0.80 s behind. It'll take 24.2 next time."),
        (done(false, 24_000, Some(false), None), "0.80 s behind."),
        // It can't go faster than at full speed.
        (done(false, 2600, Some(true), Some(1500)), "You won by 20.60 s! It'll go for 1.9 next time."),
        (done(true, 24_000, None, None), "You were alone this time."),
    ] {
        desk.contest(contest);
        assert_eq!((desk.says().as_str(), desk.look().race), (words, R::Again));
    }
    let mut alone = done(true, 24_000, None, None);
    alone.now.as_mut().unwrap().note = "The machine had to give up.".try_into().unwrap();
    desk.contest(alone);
    assert_eq!(desk.says(), "The machine had to give up.");
}

#[test]
fn the_next_race_need_not_wait_for_the_machines_cube() {
    let mut desk = Desk::at_race();
    desk.contest(contest(true, Phase::Ready));
    desk.show(Mode::Turning);
    desk.contest(done(true, 9000, Some(true), None));
    let look = desk.look();
    assert_eq!((desk.page(), look.can_race, look.turns_beside, look.can_start), (P::Race, true, true, false));
    desk.pass(GUARD_MS);
    desk.tap(A::Stop);
    desk.tap(A::Race);
    let frames = desk.frames();
    let [stop, race] = frames.as_slice() else { panic!("{frames:?}") };
    assert_eq!((&stop.message, &race.message), (&FromScreen::Stop, &FromScreen::Choose(Choice::Race)));
    desk.send(ToScreen::Answer { to: race.seq, refused: None });
    desk.contest(contest(true, Phase::Scramble));
    desk.show(Mode::Turning);
    assert_eq!(desk.page(), P::Running);
    desk.contest(contest(true, Phase::Swap));
    desk.show(Mode::Done);
    assert_eq!((desk.page(), desk.look().race), (P::Race, R::OtherCube));
    desk.pass(GUARD_MS);
    desk.heard();
    desk.tap(A::OtherCube);
    assert_eq!(desk.heard(), [FromScreen::Choose(Choice::OtherCube)]);
}

#[test]
fn a_finger_that_rests_too_early_is_told_what_is_missing() {
    let mut desk = Desk::at_race();
    for (contest, words) in [
        (idle(), Some("Tap Race first.")),
        (done(false, 9000, Some(true), None), Some("Tap Race again for the next one.")),
        (contest(true, Phase::Swap), None),
        (contest(false, Phase::Ready), None),
    ] {
        desk.contest(contest);
        desk.pass(GUARD_MS);
        desk.tap(A::Rest);
        assert_eq!(desk.look().timer == ScreenTimer::Resting, words.is_none());
        assert_eq!(desk.refusal().map(|r| r.trim().into()), words.map(std::string::String::from));
        desk.core.lose_finger();
    }
}

#[test]
fn another_clock_shows_here_and_a_race_from_the_web_page_brings_the_page_up() {
    let mut desk = Desk::ready();
    desk.send(ToScreen::Contest(idle()));
    desk.contest(contest(false, Phase::Machine));
    desk.contest(contest(false, Phase::Ready));
    assert_eq!(desk.page(), P::Race);
    let mut going = contest(false, Phase::Going);
    going.now.as_mut().unwrap().clock_ms = Some(1000);
    desk.contest(going);
    desk.pass(500);
    let look = desk.look();
    assert_eq!((desk.page(), text(&look.timer_digits)), (P::Timer, "1.50"));
    assert!(look.runs_elsewhere && look.has_bar);
    desk.contest(done(false, 9000, Some(true), None));
    assert_eq!(desk.page(), P::Race);

    // Whoever plugs the screen in finds Home, not an old race.
    let mut desk = Desk::ready();
    desk.contest(contest(false, Phase::Ready));
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn if_the_machine_is_not_in_it_the_clock_says_so() {
    let mut desk = Desk::at_race();
    let mut alone = contest(true, Phase::Swap);
    alone.now.as_mut().unwrap().note =
        "The machine is open, so you would be on your own.".try_into().unwrap();
    desk.contest(alone.clone());
    assert!(desk.says().contains("on your own"));
    desk.pass(GUARD_MS);
    desk.hold();
    desk.core.lift(desk.now);
    alone.now.as_mut().unwrap().phase = Phase::Going;
    desk.contest(alone);
    let look = desk.look();
    assert!(!look.has_bar && text(&look.bar_words).contains("on your own"));
}
