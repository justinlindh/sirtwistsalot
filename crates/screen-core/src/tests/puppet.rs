//! Puppet: the machine copies a smart cube.

use rand::Rng;
use rand::seq::IndexedRandom;
use twist_screen::Puppet;

use super::*;

fn cube(color: Face) -> Option<heapless::Vec<Face, 54>> {
    Some(core::iter::repeat_n(color, 54).collect())
}

fn puppet(is_on: bool, hand: Option<Face>, inside: Option<Face>, behind: Option<u8>) -> ToScreen {
    ToScreen::Puppet(Puppet { is_on, hand: hand.and_then(cube), inside: inside.and_then(cube), behind })
}

pub fn anything(rng: &mut impl Rng) -> Puppet {
    let mut some = |odds| rng.random_bool(odds).then(|| cube(*Face::ALL.choose(rng).unwrap())).flatten();
    let (hand, inside) = (some(0.8), some(0.8));
    Puppet { is_on: rng.random_bool(0.3), hand, inside, behind: rng.random_bool(0.8).then(|| rng.random()) }
}

fn words(desk: &Desk) -> std::string::String {
    text(&desk.look().puppet_words).into()
}

#[test]
fn it_needs_a_cube_in_the_hand_and_then_one_tap() {
    let mut desk = Desk::ready();
    desk.go(&[A::GoPlay, A::OpenPuppet]);
    assert!(words(&desk).starts_with("Needs a smart cube") && !desk.look().has_hand);
    desk.send(puppet(false, Some(Face::R), None, None));
    let look = desk.look();
    assert_eq!((look.has_hand, look.hand, look.has_inside), (true, [1; 54], false));
    desk.tap(A::Puppet);
    assert_eq!(desk.heard(), [FromScreen::Choose(Choice::Puppet)]);
    desk.send(puppet(true, Some(Face::R), None, None));
    desk.show(Mode::Turning);
    // Its own page stays, and has a way out.
    assert_eq!((desk.page(), desk.look().puppet_is_on), (P::Puppet, true));
    desk.pass(GUARD_MS);
    desk.tap(A::Stop);
    assert_eq!(desk.heard(), [FromScreen::Stop]);
    desk.send(puppet(false, Some(Face::R), None, None));
    // Letting go is a stop, and no news for whoever did it.
    desk.show(Mode::Failed);
    assert_eq!(desk.page(), P::Puppet);
}

#[test]
fn something_that_goes_wrong_has_to_be_seen() {
    let mut desk = Desk::ready();
    desk.go(&[A::GoPlay, A::OpenPuppet]);
    desk.send(puppet(true, Some(Face::R), None, None));
    desk.show(Mode::Turning);
    desk.send(puppet(false, Some(Face::R), None, None));
    desk.show(Mode::Failed);
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn started_elsewhere_it_shows_all_the_same_and_leaves_no_trace() {
    let mut desk = Desk::ready();
    desk.send(puppet(true, Some(Face::R), Some(Face::R), Some(0)));
    desk.show(Mode::Turning);
    assert_eq!(desk.page(), P::Puppet);
    desk.send(puppet(false, Some(Face::R), None, None));
    desk.show(Mode::Done);
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn being_behind_is_said_only_after_a_moment() {
    let mut desk = Desk::ready();
    let state = |desk: &Desk| -> std::string::String { text(&desk.look().puppet_state).into() };
    desk.send(puppet(true, Some(Face::R), None, None));
    desk.show(Mode::Turning);
    assert_eq!(state(&desk), "Looking at the cube");
    desk.send(puppet(true, Some(Face::R), Some(Face::U), Some(0)));
    assert_eq!(state(&desk), "Just like yours");
    for (behind, words) in
        [(Some(1), "1 turn behind"), (Some(5), "5 turns behind"), (None, "Finding the way")]
    {
        desk.send(puppet(true, Some(Face::R), Some(Face::U), Some(0)));
        desk.send(puppet(true, Some(Face::R), Some(Face::U), behind));
        assert_eq!(state(&desk), "Just like yours");
        desk.pass(400);
        assert_eq!(state(&desk), words);
    }
}
