//! Lists, of which only the rows in view are here.

use std::string::String;

use super::*;
use crate::list::AGAIN_MS;

fn time(id: u32, ms: u32) -> Row {
    Row { id, ms: Some(ms), ..row("Mat") }
}

/// Such a list, newest first. The numbers go down.
fn times(count: u32) -> StdVec<Row> {
    (0..count).map(|i| time(5000 - i, 10_000 + i * 1000)).collect()
}

fn want(list: List, revision: u16, from: u16) -> FromScreen {
    FromScreen::Want { list, revision, from }
}

impl Desk {
    /// On the page with the times, with so many of them.
    fn with_times(count: u32) -> Desk {
        let mut desk = Desk::ready();
        desk.go(&[A::GoTimer, A::OpenTimes]);
        desk.send_table(List::Times, 7, 1, times(count), None);
        desk
    }

    fn time(&mut self, index: u16) -> Option<String> {
        let now = self.now;
        let row = self.core.row(now, List::Times, index)?;
        Some(if row.deleted { format!("-{}", text(&row.time)) } else { text(&row.time).to_string() })
    }

    fn all_times(&mut self) -> StdVec<String> {
        self.rows(List::Times);
        (0..self.look().times.count).map(|i| self.time(i).unwrap()).collect()
    }
}

#[test]
fn only_what_is_looked_at_is_asked_for() {
    let mut desk = Desk::with_times(2500);
    assert_eq!((desk.look().times.count, desk.heard()), (2500, vec![]));
    assert_eq!([1, 2, 3, 4].map(|i| desk.time(i)), [const { None }; 4]);
    // Four rows come together, and none is asked for twice.
    assert_eq!(desk.heard(), [want(List::Times, 7, 0), want(List::Times, 7, 4)]);
    let before = desk.look().rows;
    desk.send(ToScreen::Rows(Rows {
        list: List::Times,
        revision: 7,
        from: 0,
        rows: times(4).into_iter().collect(),
    }));
    assert_ne!(desk.look().rows, before, "the page has to look again");
    assert_eq!((desk.time(1).as_deref(), desk.time(4)), (Some("11.00"), None));
    assert_eq!(desk.heard(), []);
}

#[test]
fn a_long_list_can_be_scrolled_to_its_end_and_back() {
    let mut desk = Desk::with_times(2500);
    let there = (0..2500).step_by(3);
    for i in there.clone().chain(there.rev()) {
        for near in [i, i + 1, i + 2].into_iter().filter(|n| *n < 2500) {
            desk.time(near);
        }
        assert_eq!(desk.serve(), []);
        assert_eq!(desk.time(i), Some(words::digits(10_000 + u64::from(i) * 1000).to_string()));
    }
    assert_eq!(desk.time(2500), None);
    assert_eq!(desk.heard(), []);
}

/// A flick of the finger passes many rows that nobody waits for any more.
#[test]
fn the_rows_that_were_looked_at_last_come_first() {
    let mut desk = Desk::with_times(400);
    for i in 0..400 {
        desk.time(i);
    }
    let asked = desk.heard();
    assert_eq!(asked.len(), 2, "never more than two at once");
    for _ in 0..3 {
        desk.pass(AGAIN_MS);
        desk.time(399);
        desk.serve();
    }
    assert!(desk.time(399).is_some());
}

#[test]
fn lost_rows_are_asked_for_again() {
    let mut desk = Desk::with_times(4);
    desk.time(0);
    assert_eq!(desk.heard(), [want(List::Times, 7, 0)]);
    desk.pass(AGAIN_MS);
    assert_eq!(desk.serve(), []);
    assert_eq!(desk.time(0).as_deref(), Some("10.00"));
    desk.pass(AGAIN_MS * 2);
    assert_eq!(desk.heard(), []);
}

#[test]
fn a_change_shows_the_old_rows_until_the_new_ones_are_here() {
    let mut desk = Desk::with_times(3);
    desk.all_times();
    let mut now = times(3);
    now.insert(0, time(6000, 9000));
    desk.send_table(List::Times, 8, 1, now, None);
    assert_eq!(desk.time(0).as_deref(), Some("10.00"));
    // But nobody can tap one, since something else may be there by now.
    desk.tap_entry(A::Delete, 8, 0);
    desk.tap_entry(A::Delete, 7, 0);
    assert_eq!(desk.serve(), []);
    assert_eq!(desk.all_times(), ["9.00", "10.00", "11.00", "12.00"]);
    // The times of another session are never shown for those of this one.
    desk.send_table(List::Times, 9, 2, times(2), None);
    assert_eq!(desk.time(0), None);
}

#[test]
fn rows_of_another_list_are_dropped() {
    let mut desk = Desk::with_times(3);
    desk.time(0);
    let rows = |revision| Rows { list: List::Times, revision, from: 0, rows: times(3).into_iter().collect() };
    desk.send(ToScreen::Rows(rows(6)));
    assert_eq!(desk.time(0), None);
    desk.send(ToScreen::Rows(rows(7)));
    assert!(desk.time(0).is_some());
}

#[test]
fn a_repeated_table_changes_nothing_but_the_chosen_one() {
    let mut desk = Desk::ready();
    assert_eq!(desk.rows(List::Speeds).iter().map(|r| text(&r.name)).collect::<StdVec<_>>(), SPEEDS);
    let before = desk.look();
    desk.greet();
    desk.show(Mode::Ready);
    desk.heard();
    assert_eq!((desk.look().speeds, desk.look().rows), (before.speeds, before.rows));
    desk.send_names(List::Speeds, 7, &SPEEDS, Some(2));
    assert_eq!(desk.look().speeds.chosen, 2);
    assert!(desk.core.row(desk.now, List::Speeds, 0).is_some());
    desk.send_names(List::Speeds, 7, &SPEEDS, None);
    assert_eq!(desk.look().speeds.chosen, -1);
}

#[test]
fn a_picture_of_a_pattern_comes_with_its_row() {
    let mut desk = Desk::ready();
    let stickers = [0, 1, 2, 3, 4, 5, 0, 1, 2].map(|i: usize| Face::ALL[i]);
    let rows = vec![Row { picture: Some(Picture::new(stickers)), ..row("Six spots") }, row("Plain")];
    desk.send_table(List::Patterns, 9, 0, rows, None);
    let rows = desk.rows(List::Patterns);
    assert_eq!((rows[0].has_picture, rows[0].picture), (true, [0, 1, 2, 3, 4, 5, 0, 1, 2]));
    assert!(!rows[1].has_picture);
}

// Deleting

#[test]
fn a_deleted_time_keeps_its_place_until_its_page_closes() {
    let mut desk = Desk::with_times(4);
    desk.all_times();
    desk.tap_entry(A::Delete, 7, 1);
    assert_eq!(desk.heard(), [FromScreen::Keep { id: 4999, keep: false }]);
    // At once, before the Pi has said a word, and after it as well.
    let expected = ["10.00", "-11.00", "12.00", "13.00"];
    assert_eq!([0, 1, 2, 3].map(|i| desk.time(i).unwrap()), expected);
    let mut rest = times(4);
    rest.remove(1);
    desk.send_table(List::Times, 8, 1, rest.clone(), None);
    assert_eq!(desk.all_times(), expected);
    desk.go(&[A::GoTimer, A::OpenTimes]);
    assert_eq!(desk.all_times(), ["10.00", "12.00", "13.00"]);
}

#[test]
fn undo_takes_it_back() {
    for told in [false, true] {
        let mut desk = Desk::with_times(3);
        desk.all_times();
        desk.tap_entry(A::Delete, 7, 2);
        desk.answer(None);
        if told {
            desk.send_table(List::Times, 8, 1, times(2), None);
        }
        assert_eq!(desk.all_times(), ["10.00", "11.00", "-12.00"]);
        desk.tap_entry(A::Undo, 0, 0);
        assert_eq!(desk.heard(), [FromScreen::Keep { id: 4998, keep: true }]);
        desk.send_table(List::Times, 9, 1, times(3), None);
        assert_eq!(desk.all_times(), ["10.00", "11.00", "12.00"]);
    }
}

#[test]
fn a_second_one_can_be_deleted_right_after_the_first() {
    // Above the first one, and below it.
    for (index, id, expected) in [
        (0, 5000, ["-10.00", "12.00", "13.00"]),
        (2, 4998, ["10.00", "-12.00", "13.00"]),
        (3, 4997, ["10.00", "12.00", "-13.00"]),
    ] {
        let mut desk = Desk::with_times(4);
        desk.all_times();
        desk.tap_entry(A::Delete, 7, 1);
        desk.answer(None);
        let mut rest = times(4);
        rest.remove(1);
        desk.send_table(List::Times, 8, 1, rest.clone(), None);
        desk.all_times();
        // The deleted one has nothing more to delete.
        desk.tap_entry(A::Delete, 8, 1);
        assert_eq!(desk.heard(), []);
        desk.tap_entry(A::Delete, 8, index);
        assert_eq!(desk.heard(), [FromScreen::Keep { id, keep: false }]);
        assert_eq!(desk.all_times(), expected);
        rest.retain(|r| r.id != id);
        desk.send_table(List::Times, 9, 1, rest, None);
        assert_eq!(desk.all_times(), expected);
    }
}

#[test]
fn a_deletion_that_was_refused_did_not_happen() {
    let mut desk = Desk::with_times(2);
    desk.all_times();
    desk.tap_entry(A::Delete, 7, 0);
    desk.answer(Some(note("The memory card failed.", "")));
    assert_eq!(desk.all_times(), ["10.00", "11.00"]);
}

#[test]
fn a_new_time_ends_the_way_back() {
    let mut desk = Desk::with_times(3);
    desk.all_times();
    desk.tap_entry(A::Delete, 7, 1);
    desk.answer(None);
    let mut now = times(3);
    now.remove(1);
    now.insert(0, time(6000, 9000));
    desk.send_table(List::Times, 8, 1, now, None);
    assert_eq!(desk.all_times(), ["9.00", "10.00", "12.00"]);
}

#[test]
fn a_deleted_time_is_gone_from_the_timer_too() {
    let mut desk = Desk::ready();
    desk.go(&[A::GoTimer]);
    let newest = |id, ms| Yours {
        solves: 1,
        best_ms: Some(ms),
        average_of_5_ms: None,
        average_of_12_ms: None,
        session: 1,
        name: "New cube".try_into().unwrap(),
        newest: Some(ByHand { id, ms, near: Near::Exact, machine_ms: None, case: None }),
    };
    desk.send(ToScreen::Yours(newest(4000, 30_000)));
    desk.send(ToScreen::Yours(newest(5000, 10_000)));
    assert_eq!(desk.look().timer, crate::ScreenTimer::Solved);
    desk.go(&[A::OpenTimes]);
    desk.send_table(List::Times, 7, 1, times(2), None);
    desk.all_times();
    desk.tap_entry(A::Delete, 7, 0);
    desk.answer(None);
    desk.send(ToScreen::Yours(newest(4000, 30_000)));
    desk.go(&[A::GoTimer]);
    assert_eq!(desk.look().timer, crate::ScreenTimer::Ready);
}
