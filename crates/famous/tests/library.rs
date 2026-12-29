//! Checks `famous/solves.json`, more strictly than a machine that fetches it.

use std::collections::HashMap;

use chrono::NaiveDate;
use serde_json::Value;
use twist_famous::{BUILT_IN, Entry, List, Time};

fn library() -> List {
    List::read(BUILT_IN).unwrap()
}

fn day(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
}

#[test]
fn every_entry_can_be_used() {
    let list = library();
    assert!(!list.solves.is_empty());
    assert_eq!(list.left_out, Vec::<String>::new());
}

/// Finds misspelled fields, which are ignored elsewhere.
#[test]
fn every_field_is_known() {
    let file: Value = serde_json::from_str(BUILT_IN).unwrap();
    let mut names: Vec<_> = file.as_object().unwrap().keys().map(String::as_str).collect();
    names.sort();
    assert_eq!(names, ["export", "format", "notice", "solves", "updated"]);
    for entry in file["solves"].as_array().unwrap() {
        let known: Entry = serde_json::from_value(entry.clone()).unwrap();
        assert_eq!(serde_json::to_value(known).unwrap(), *entry);
    }
}

#[test]
fn turns_solve_the_cube_and_name_who_worked_them_out() {
    for entry in library().solves {
        if entry.turns.is_none() {
            continue;
        }
        assert!(entry.turns_by.is_some(), "{} doesn't say who worked out the turns", entry.id);
        match entry.solve() {
            Some(Ok(solve)) => {
                let a_second = solve.count() as f32 / (entry.time.0 as f32 / 100.0);
                assert!(a_second < 25.0, "{}: nobody makes {a_second} turns a second", entry.id);
            }
            Some(Err(wrong)) => panic!("{}: {wrong}", entry.id),
            None => panic!("{} has turns but no scramble", entry.id),
        }
    }
}

#[test]
fn times_and_dates_make_sense() {
    let list = library();
    assert!(list.export <= list.updated);
    for e in &list.solves {
        assert!((Time(100)..=Time(12_000)).contains(&e.time), "{}: {}", e.id, e.time);
        assert!(e.id.contains(&e.time.to_string().replace(['.', ':'], "-")), "{} has another time", e.id);
        // The first world championship.
        assert!(e.date.as_str() >= "1982-06-05", "{}: {}", e.id, e.date);
        // The results have to be in the export.
        let last = e.until.as_ref().unwrap_or(&e.date);
        assert!(*last <= list.export, "{} is later than the export", e.id);
        assert!((day(last) - day(&e.date)).num_days() < 7, "{} takes too long", e.id);
        let results = e.results.as_deref().unwrap_or_default();
        assert!(results.starts_with("https://www.worldcubeassociation.org/competitions/"), "{}", e.id);
        assert!(e.why.is_some() || e.record.is_some(), "{} doesn't say why it's known", e.id);
    }
}

#[test]
fn nothing_is_in_there_twice() {
    let mut seen = HashMap::new();
    for e in library().solves {
        let what = (e.player, e.competition, e.time.0, e.event as u8, e.times.is_some());
        if let Some(other) = seen.insert(what, e.id.clone()) {
            panic!("{} and {other} are the same", e.id);
        }
    }
}

/// Such as the first one under 5 seconds.
#[test]
fn the_first_one_is_the_first_one() {
    let list = library();
    for first in &list.solves {
        let Some(under) = first.first_under else { continue };
        let same = |e: &&Entry| e.event == first.event && e.times.is_some() == first.times.is_some();
        for e in list.solves.iter().filter(same).filter(|e| e.time.0 < under * 100 && e.id != first.id) {
            assert!(e.date > first.date, "{} was under {under} before {}", e.id, first.id);
        }
    }
}

/// The World Cube Association asks for the date of the export in its notice.
#[test]
fn the_notice_has_the_date_of_the_export() {
    let list = library();
    let written = day(&list.export).format("%B %-d, %Y").to_string();
    assert!(list.notice.contains("World Cube"), "{}", list.notice);
    assert!(list.notice.contains(&written), "{} doesn't say {written}", list.notice);
}
