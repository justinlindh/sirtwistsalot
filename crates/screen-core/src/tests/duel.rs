//! Duels: two people, two fingers, one screen.

use rand::Rng;
use rand::seq::IndexedRandom;
use twist_screen::{Duel, DuelPhase, DuelSide, Near};

use crate::timer::ARM_MS;

use super::*;

const LEFT: usize = 0;
const RIGHT: usize = 1;

fn duel(phase: DuelPhase) -> Duel {
    let side = |name: &str, wins| DuelSide {
        player: name.try_into().unwrap(),
        wins,
        clock: heapless::String::new(),
        running_ms: None,
        ms: None,
        near: Near::Exact,
    };
    Duel {
        sides: [side("Mia", 2), side("Ben", 1)],
        phase: Some(phase),
        scramble: heapless::String::new(),
        winner: None,
        note: heapless::String::new(),
    }
}

pub fn anything(rng: &mut impl Rng) -> Option<Duel> {
    let phases = [DuelPhase::Scramble, DuelPhase::Swap, DuelPhase::Other, DuelPhase::Ready, DuelPhase::Done];
    let mut all = duel(*phases.choose(rng).unwrap());
    if rng.random_bool(0.1) {
        all.phase = None;
    }
    for side in &mut all.sides {
        side.running_ms = rng.random_bool(0.3).then(|| rng.random());
        side.ms = rng.random_bool(0.3).then(|| rng.random());
    }
    all.winner = rng.random_bool(0.5).then(|| rng.random());
    rng.random_bool(0.9).then_some(all)
}

/// Both cubes are out, and nobody has begun.
fn ready() -> Desk {
    let mut desk = Desk::ready();
    desk.send(ToScreen::Duel(Some(duel(DuelPhase::Other))));
    desk.send(ToScreen::Duel(Some(duel(DuelPhase::Ready))));
    desk.pass(GUARD_MS);
    assert_eq!(desk.page(), P::Duel, "it comes up by itself");
    desk.heard();
    desk
}

impl Desk {
    fn press_half(&mut self, finger: usize, half: usize) -> bool {
        self.core.press_half(self.now, finger, half, true)
    }

    fn lift_half(&mut self, finger: usize) {
        self.core.lift_half(self.now, finger);
    }

    fn sides(&self) -> [(ScreenTimer, std::string::String); 2] {
        self.look().duelists.map(|side| (side.clock, text(&side.time).to_string()))
    }
}

fn words(desk: &Desk) -> std::string::String {
    text(&desk.look().duel_words).into()
}

#[test]
fn two_taps_mix_both_cubes_and_no_page_shows_the_scramble() {
    let mut desk = Desk::ready();
    desk.go(&[A::GoPlay, A::OpenDuel]);
    assert_eq!(desk.look().duel, ScreenDuel::Begin);
    desk.tap(A::Duel);
    desk.granted(FromScreen::Choose(Choice::Duel));
    desk.send(ToScreen::Duel(Some(duel(DuelPhase::Scramble))));
    desk.show(Mode::Turning);
    assert_eq!((desk.page(), desk.look().duel), (P::Duel, ScreenDuel::Turning));
    assert_eq!(words(&desk), "It scrambles the cube for Mia.");
    desk.pass(GUARD_MS);
    desk.tap(A::Stop);
    assert_eq!(desk.heard(), [FromScreen::Stop]);
    desk.show(Mode::Done);
    desk.send(ToScreen::Duel(Some(duel(DuelPhase::Swap))));
    assert_eq!((desk.page(), desk.look().duel), (P::Duel, ScreenDuel::SecondCube));
    assert_eq!(words(&desk), "This one is for Mia. Take it out, and put in the one for Ben.");
    desk.pass(GUARD_MS);
    desk.tap(A::SecondCube);
    desk.granted(FromScreen::Choose(Choice::SecondCube));
    // Not even while it sleeps.
    desk.pass_with(IDLE_MS, &view(Mode::Done));
    assert_eq!((desk.page(), desk.look().cube), (P::Idle, SOLVED));
}

#[test]
fn two_fingers_run_two_clocks_at_the_same_time() {
    let mut desk = ready();
    assert!(desk.press_half(0, LEFT));
    desk.pass(100);
    assert!(desk.press_half(1, RIGHT));
    desk.pass(ARM_MS - 100);
    assert_eq!(desk.sides().map(|(clock, _)| clock), [ScreenTimer::Armed, ScreenTimer::Resting]);
    desk.pass(100);
    desk.lift_half(1);
    assert_eq!(desk.heard(), [FromScreen::Clock { running: true, ago_ms: 0, side: Some(1) }]);
    desk.pass(250);
    desk.lift_half(0);
    assert_eq!(desk.heard(), [FromScreen::Clock { running: true, ago_ms: 0, side: Some(0) }]);
    let mut both = duel(DuelPhase::Ready);
    for side in &mut both.sides {
        side.running_ms = Some(0);
    }
    for _ in 0..20 {
        desk.send(ToScreen::Duel(Some(both.clone())));
        desk.pass_with(500, &view(Mode::Blocked));
    }
    assert_eq!(
        desk.sides(),
        [(ScreenTimer::Solving, "10.00".into()), (ScreenTimer::Solving, "10.25".into())]
    );
    assert_eq!((desk.page(), desk.look().duel), (P::Duel, ScreenDuel::Running));
    desk.heard();
    // Whichever finger it is, its half counts, and that all of it.
    assert!(desk.core.press_half(desk.now, 0, RIGHT, false));
    desk.lift_half(0);
    let heard = desk.heard();
    assert_eq!(heard[0], FromScreen::Clock { running: false, ago_ms: 0, side: Some(1) });
    desk.pass(500);
    let heard = [&heard[1..], &desk.heard()].concat();
    let sent = |m: &FromScreen| matches!(m, FromScreen::ByHand { ms: 10_250, side: Some(1), .. });
    assert!(heard.iter().any(sent), "{heard:?}");
    assert_eq!(desk.sides()[1], (ScreenTimer::Solved, "10.25".into()));
    assert_eq!(desk.sides()[0], (ScreenTimer::Solving, "10.50".into()));
}

#[test]
fn a_slip_starts_over_and_a_side_with_another_clock_has_none_here() {
    let mut desk = ready();
    let mut now = duel(DuelPhase::Ready);
    now.sides[1].running_ms = Some(3000);
    now.sides[1].clock = "Mat 1".try_into().unwrap();
    desk.send(ToScreen::Duel(Some(now)));
    desk.pass(500);
    let look = desk.look();
    assert_eq!(desk.sides()[1], (ScreenTimer::Solving, "3.50".into()));
    assert_eq!(text(&look.duelists[1].hint), "Mat 1");
    assert!(!desk.press_half(1, RIGHT));
    assert!(desk.press_half(0, LEFT));
    desk.pass(ARM_MS);
    desk.lift_half(0);
    desk.pass(300);
    assert!(desk.press_half(0, LEFT));
    desk.lift_half(0);
    let clock = |running| FromScreen::Clock { running, ago_ms: 0, side: Some(0) };
    assert_eq!(desk.heard(), [clock(true), clock(false)], "no time");
    assert_eq!(desk.sides()[0].0, ScreenTimer::Ready);
}

#[test]
fn the_end_names_the_winner_and_by_how_much() {
    let mut desk = ready();
    let mut done = duel(DuelPhase::Done);
    (done.sides[0].ms, done.sides[1].ms, done.winner) = (Some(18_429), Some(17_000), Some(1));
    done.scramble = "R U F2".try_into().unwrap();
    desk.send(ToScreen::Duel(Some(done.clone())));
    let look = desk.look();
    assert_eq!((words(&desk).as_str(), text(&look.duel_scramble)), ("Ben wins by 1.42\u{a0}s.", "R U F2"));
    assert_eq!(look.duelists.map(|s| s.has_won), [false, true]);
    assert_eq!((look.duel, text(&look.duel_score)), (ScreenDuel::Again, "2 : 1"));
    done.winner = None;
    desk.send(ToScreen::Duel(Some(done)));
    assert_eq!(words(&desk), "A draw.");
    desk.tap(A::LeaveDuel);
    desk.granted(FromScreen::LeaveDuel);
    assert_eq!(desk.page(), P::Play);
}

#[test]
fn one_from_before_doesnt_come_up_by_itself() {
    let mut desk = Desk::ready();
    desk.send(ToScreen::Duel(Some(duel(DuelPhase::Ready))));
    assert_eq!(desk.page(), P::Home);
}

/// A smart cube's clock and the others belong to a side of the duel now.
#[test]
fn no_other_clock_takes_the_page() {
    let mut desk = ready();
    desk.send(ToScreen::CubeClock(CubeClock::Running { ms: 100 }));
    assert_eq!(desk.page(), P::Duel);
    desk.send(ToScreen::CubeClock(CubeClock::Off));
    assert_eq!(desk.page(), P::Duel);
}
