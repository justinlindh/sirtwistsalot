//! Practice, solving a part, and using something again.

use std::string::String;

use super::*;

fn left(by: LeftBy, case: Option<&str>) -> Left {
    Left {
        run: 12,
        by,
        case: case.map(|c| c.try_into().unwrap()),
        up: Face::D,
        front: Face::F,
        cube: core::iter::repeat_n(Face::D, 54).collect(),
        solved: None,
    }
}

fn practice(set: Set, left: Option<Left>) -> ToScreen {
    ToScreen::Practice(Practice { set, picked: 0, left })
}

fn solved(ms: u32, solves: u32, best_ms: u32, average_of_5_ms: Option<u32>) -> Option<Solved> {
    Some(Solved { ms, near: Near::Exact, solves, best_ms: Some(best_ms), average_of_5_ms })
}

impl Desk {
    fn on(acts: &[A]) -> Desk {
        let mut desk = Desk::ready();
        desk.go(acts);
        desk
    }

    fn left(&self) -> (String, String) {
        let look = self.look();
        (text(&look.left_title).into(), text(&look.left_text).into())
    }
}

#[test]
fn a_case_is_a_secret_until_somebody_asks_or_has_solved_it() {
    let mut desk = Desk::on(&[A::GoPractice]);
    assert_eq!(desk.left().0, "Pick what to practice");
    assert!(!desk.look().can_tell);
    let mut ja = left(LeftBy::Set(Set::Pll), Some("Ja"));
    desk.send(practice(Set::Pll, Some(ja.clone())));
    let hold = "Take it out like this: yellow on top, green in front.";
    assert_eq!(desk.left(), ("PLL, your turn".into(), hold.into()));
    assert_eq!((desk.look().can_tell, desk.look().cube), (true, [3; 54]));
    desk.go(&[A::Which]);
    assert_eq!(desk.left().1, "It's the Ja perm.");
    desk.go(&[A::Which]);
    assert_eq!(desk.left().1, hold);

    // The next one is a secret again.
    desk.go(&[A::Which]);
    let next = Left { run: 13, case: Some("T".try_into().unwrap()), ..ja.clone() };
    desk.send(practice(Set::Pll, Some(next)));
    assert_eq!(desk.left().1, hold);

    for (solved, words) in [
        (solved(2840, 1, 2840, None), "PLL Ja. "),
        (solved(2840, 6, 2841, Some(3080)), "PLL Ja. Your best yet! Average of 5: 3.08"),
        (solved(3050, 3, 2100, None), "PLL Ja. Best: 2.10"),
    ] {
        ja.solved = solved;
        desk.send(practice(Set::Pll, Some(ja.clone())));
        let time = words::digits(solved.unwrap().ms.into()).to_string();
        assert_eq!((desk.left(), desk.look().left_is_time), ((time, words.into()), true));
        assert!(!desk.look().can_tell, "there is nothing left to tell");
    }
}

#[test]
fn a_set_without_cases_has_nothing_to_tell() {
    let mut desk = Desk::on(&[A::GoPractice]);
    desk.send(practice(Set::Cross, Some(left(LeftBy::Set(Set::Cross), None))));
    assert_eq!(
        (desk.left().0.as_str(), desk.look().set, desk.look().can_tell),
        ("Cross, your turn", 3, false)
    );
    desk.go(&[A::Which]);
    assert!(desk.left().1.starts_with("Take it out"));
    desk.send(practice(Set::Oll, Some(left(LeftBy::Set(Set::Oll), Some("21")))));
    desk.go(&[A::Which, A::Which]);
    assert_eq!(desk.left().1, "It's OLL 21.");
}

#[test]
fn each_page_speaks_only_of_its_own_cube() {
    let mut desk = Desk::on(&[A::OpenPart]);
    assert_eq!(desk.left().0, "Solve part of it");
    desk.send(practice(Set::Pll, Some(left(LeftBy::Set(Set::Pll), Some("Ja")))));
    assert_eq!((desk.left().0.as_str(), desk.look().has_cube), ("Solve part of it", false));
    desk.send(practice(Set::Pll, Some(left(LeftBy::Stop(Stop::TwoPairs), None))));
    let words =
        "Take it out like this: yellow on top, green in front. Two pairs and the last layer are yours.";
    assert_eq!(desk.left(), ("Solved up to two pairs".into(), words.into()));
    assert!(desk.look().has_cube);
    desk.go(&[A::GoPractice]);
    assert_eq!(desk.left().0, "Pick what to practice");
}

#[test]
fn with_the_lid_open_a_kind_can_still_be_chosen() {
    let mut desk = Desk::on(&[A::GoPractice]);
    desk.send(ToScreen::View(titled(Mode::Blocked, "Close the lever and the lid")));
    assert_eq!(desk.page(), P::Practice, "the cube has to come out for this");
    desk.tap_entry(A::Set, 0, 2);
    assert_eq!(desk.heard(), [FromScreen::SetPractice(Set::F2l)]);
    desk.go(&[A::NextCase]);
    // No page has more than these.
    desk.show(Mode::Ready);
    desk.tap_entry(A::Set, 0, 5);
    desk.go(&[A::GoHome, A::OpenPart]);
    desk.tap_entry(A::Stage, 0, 6);
    assert_eq!(desk.heard(), []);
}

#[test]
fn a_fault_brings_home_up_but_the_timer_stays() {
    let fault = View { ring: Ring::Red, ..titled(Mode::Blocked, "A motor driver shut itself off") };
    for (way, page) in [
        (&[A::GoPractice][..], P::Home),
        (&[A::GoPractice, A::OpenPick], P::Home),
        (&[A::OpenPart], P::Home),
        (&[A::GoTimer], P::Timer),
    ] {
        let mut desk = Desk::on(way);
        desk.send(ToScreen::View(fault.clone()));
        assert_eq!(desk.page(), page);
    }
}

#[test]
fn picked_cases_are_marked() {
    let mut desk = Desk::on(&[A::GoPractice, A::OpenPick]);
    let marked = |name, mark| Row { mark, ..row(name) };
    let rows = vec![marked("Dot", Mark::Picked), marked("Line", Mark::Partly), marked("Cross", Mark::Plain)];
    desk.send_table(List::Cases, 8, 1, rows, None);
    let marks: StdVec<_> = desk.rows(List::Cases).iter().map(|r| (r.picked, r.partly)).collect();
    assert_eq!(marks, [(true, false), (false, true), (false, false)]);
}

fn again(page: AgainPage) -> ToScreen {
    let (name, note) = ("PLL practice".try_into().unwrap(), "The next case".try_into().unwrap());
    ToScreen::Again(Some(Again { name, note, page }))
}

#[test]
fn again_shows_once_something_was_used_and_ends_on_its_page() {
    for (page, expected) in [
        (AgainPage::Practice, P::Practice),
        (AgainPage::Part, P::Part),
        (AgainPage::Timer, P::Timer),
        (AgainPage::Home, P::Home),
    ] {
        let mut desk = Desk::ready();
        assert!(!desk.look().has_again);
        desk.go(&[A::Again]);
        desk.send(again(page));
        let look = desk.look();
        assert_eq!(
            (look.has_again, text(&look.again_name), text(&look.again_note)),
            (true, "PLL practice", "The next case")
        );
        desk.tap(A::Again);
        assert_eq!(desk.page(), P::Home, "until the run begins");
        desk.answer(None);
        desk.show(Mode::Turning);
        desk.show(Mode::Done);
        assert_eq!(desk.page(), expected);
        // An ordinary run afterwards leads nowhere else.
        desk.go(&[A::GoHome]);
        desk.show(Mode::Turning);
        desk.show(Mode::Done);
        assert_eq!(desk.page(), P::Home);
    }
}

#[test]
fn again_that_was_refused_leads_nowhere() {
    let mut desk = Desk::ready();
    desk.send(again(AgainPage::Practice));
    desk.tap(A::Again);
    desk.answer(Some(note("The machine is already busy.", "")));
    desk.show(Mode::Turning);
    desk.show(Mode::Done);
    assert_eq!(desk.page(), P::Home);
}
