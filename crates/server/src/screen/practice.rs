//! What there is to practice, and what the machine has left to a person.

use std::collections::HashSet;

use twist_api::{
    Action, Handover, Outcome, PracticeChoice, PracticeSet, PracticedCase, RunSummary, SolveStage,
};
use twist_cube::Cube;
use twist_machine::Snapshot;
use twist_machine::orientation::Orientation;
use twist_machine::store::Result;
use twist_screen::{Left, LeftBy, Mark, Practice, Row, Set, Solved, Stop};

use super::lists::Entries;
use super::text::name;
use super::view::colors;
use crate::store::SqliteStore;
use crate::store::averages::{counted, to_ms};

pub fn set_of(set: Set) -> PracticeSet {
    match set {
        Set::Pll => PracticeSet::Pll,
        Set::Oll => PracticeSet::Oll,
        Set::F2l => PracticeSet::F2l,
        Set::Cross => PracticeSet::Cross,
        Set::LastLayer => PracticeSet::LastLayer,
    }
}

fn set_to_screen(set: PracticeSet) -> Set {
    match set {
        PracticeSet::Pll => Set::Pll,
        PracticeSet::Oll => Set::Oll,
        PracticeSet::F2l => Set::F2l,
        PracticeSet::Cross => Set::Cross,
        PracticeSet::LastLayer => Set::LastLayer,
    }
}

pub fn stage_of(stop: Stop) -> SolveStage {
    match stop {
        Stop::Cross => SolveStage::Cross,
        Stop::OnePair => SolveStage::OnePair,
        Stop::TwoPairs => SolveStage::TwoPairs,
        Stop::ThreePairs => SolveStage::ThreePairs,
        Stop::F2l => SolveStage::F2l,
        Stop::Oll => SolveStage::Oll,
    }
}

fn stop_to_screen(stage: SolveStage) -> Stop {
    match stage {
        SolveStage::Cross => Stop::Cross,
        SolveStage::OnePair => Stop::OnePair,
        SolveStage::TwoPairs => Stop::TwoPairs,
        SolveStage::ThreePairs => Stop::ThreePairs,
        SolveStage::F2l => Stop::F2l,
        SolveStage::Oll => Stop::Oll,
    }
}

/// The chosen cases of a set. `None` if it has none to choose from.
fn chosen(choice: &mut PracticeChoice, set: PracticeSet) -> Option<&mut Vec<String>> {
    match set {
        PracticeSet::Pll => Some(&mut choice.pll),
        PracticeSet::Oll => Some(&mut choice.oll),
        PracticeSet::F2l => Some(&mut choice.f2l),
        PracticeSet::LastLayer | PracticeSet::Cross => None,
    }
}

pub fn picked(choice: &PracticeChoice) -> Vec<String> {
    chosen(&mut choice.clone(), choice.set).cloned().unwrap_or_default()
}

/// What the screen offers of a set: its cases, or groups of them where there are too many. Each has a key, a
/// name, and the cases that it stands for.
fn offered(set: PracticeSet) -> Vec<(String, &'static str, Vec<&'static str>)> {
    let key = |name| twist_practice::title(set, Some(name));
    let groups = twist_practice::groups(set);
    if groups.is_empty() {
        let all = twist_practice::names_of(set).into_iter();
        return all.map(|id| (key(id), id, vec![id])).collect();
    }
    groups.into_iter().map(|g| (key(g.name), g.name, g.ids)).collect()
}

pub fn cases(choice: &PracticeChoice) -> Entries {
    let picked: HashSet<String> = picked(choice).into_iter().collect();
    let row = |(key, title, ids): (String, &str, Vec<&str>)| {
        let all = ids.len();
        let (mark, note) = match ids.iter().filter(|id| picked.contains(**id)).count() {
            0 => (Mark::Plain, format!("{all} cases")),
            n if n == all => (Mark::Picked, format!("{all} cases")),
            n => (Mark::Partly, format!("{n} of {all} cases")),
        };
        let note = if all > 1 { note } else { String::new() };
        (key, Row { name: name(title), note: name(&note), mark, ..Row::default() })
    };
    Entries {
        rows: offered(choice.set).into_iter().map(row).collect(),
        chosen: None,
        about: set_to_screen(choice.set) as u32,
    }
}

/// Picks what `key` stands for, or no longer if all of it is picked.
pub fn toggle(choice: &mut PracticeChoice, key: &str) {
    let sets = [PracticeSet::Pll, PracticeSet::Oll, PracticeSet::F2l];
    for set in sets {
        let Some((.., ids)) = offered(set).into_iter().find(|(k, ..)| k == key) else { continue };
        let Some(chosen) = chosen(choice, set) else { continue };
        let is_picked = |id: &str| chosen.iter().any(|c| c == id);
        if ids.iter().all(|id| is_picked(id)) {
            chosen.retain(|c| !ids.contains(&c.as_str()));
        } else {
            let new: Vec<String> = ids.iter().filter(|id| !is_picked(id)).map(|id| id.to_string()).collect();
            chosen.extend(new);
        }
    }
}

pub fn clear(choice: &mut PracticeChoice) {
    if let Some(chosen) = chosen(choice, choice.set) {
        chosen.clear();
    }
}

/// The last run, if a person goes on with what it left.
pub struct Made {
    pub run: i64,
    since: i64,
    by: LeftBy,
    handover: Handover,
}

pub fn made(now: &Snapshot) -> Option<Made> {
    let last: &RunSummary =
        now.last_run.as_ref().filter(|r| now.run.is_none() && r.outcome == Outcome::Done)?;
    let (by, handover) = match &last.action {
        Action::Practice { set, handover, .. } => (LeftBy::Set(set_to_screen(*set)), handover),
        Action::SolveUpTo { stage, handover, .. } => (LeftBy::Stop(stop_to_screen(*stage)), handover),
        _ => return None,
    };
    Some(Made { run: last.id, since: last.started_at, by, handover: handover.clone()? })
}

/// The person's time for this cube, once there is one.
pub fn solved(store: &SqliteStore, made: &Made, all: &[PracticedCase]) -> Result<Option<Solved>> {
    let case = &made.handover.case;
    let newest = store.times_of_case(case, 1)?.pop().filter(|time| time.at > made.since);
    let near = newest.as_ref().map(|time| super::yours::near(time.unsure_ms)).unwrap_or_default();
    let ms = newest.and_then(|time| to_ms(counted(time.ms, time.penalty)));
    Ok(ms.zip(all.iter().find(|p| p.case == *case)).map(|(ms, all)| Solved {
        ms,
        near,
        solves: all.solves,
        best_ms: all.best_ms,
        average_of_5_ms: all.average_of_5_ms,
    }))
}

fn left(made: Made, solved: Option<Solved>) -> Option<Left> {
    let hold = Orientation::from_api(made.handover.hold)?;
    let cube = hold.load(&made.handover.cube.parse::<Cube>().ok()?);
    let case = match made.by {
        LeftBy::Set(set) => {
            let title = twist_practice::title(set_of(set), None);
            made.handover.case.strip_prefix(&title).map(str::trim).filter(|id| !id.is_empty())
        }
        LeftBy::Stop(_) => None,
    };
    Some(Left {
        run: super::yours::id(made.run),
        by: made.by,
        case: case.map(name),
        up: made.handover.hold.up,
        front: made.handover.hold.front,
        cube: colors(&cube.to_string(), &hold)?,
        solved,
    })
}

/// `solved` comes with the number of the run that it's about.
pub fn practice(now: &Snapshot, choice: &PracticeChoice, solved: Option<(i64, Solved)>) -> Practice {
    let left = made(now).and_then(|made| {
        let solved = solved.filter(|(run, _)| *run == made.run).map(|(_, solved)| solved);
        left(made, solved)
    });
    Practice {
        set: set_to_screen(choice.set),
        picked: u8::try_from(picked(choice).len()).unwrap_or(u8::MAX),
        left,
    }
}
