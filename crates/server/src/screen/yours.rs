//! A person's times as the screen shows them.

use twist_api::{PracticeChoice, Session, Time, TimesOverview};
use twist_machine::store::Result;
use twist_screen::{ByHand, Near, Row, Solved, Split, Splits, Yours, Yourself};

use super::lists::{Entries, Times};
use super::practice::{self, Made};
use super::text::{name, sentences};
use crate::store::SqliteStore;

pub struct Now {
    /// Those with times, the last used first.
    pub sessions: Entries,
    pub times: Times,
    pub yours: Yours,
    /// Of the newest time.
    pub splits: Option<Splits>,
    /// The solve with a smart cube that the machine can repeat.
    pub yourself: Option<Own>,
    pub choice: PracticeChoice,
    /// The person's time for what a run left, with the number of that run.
    pub solved: Option<(i64, Solved)>,
}

/// As on the web page.
pub fn near(unsure_ms: u32) -> Near {
    match unsure_ms {
        ..10 => Near::Exact,
        10..1000 => Near::Tenths,
        _ => Near::Seconds,
    }
}

/// Numbers in the database never get this high.
pub fn id(id: i64) -> u32 {
    u32::try_from(id).unwrap_or(u32::MAX)
}

/// A solve that somebody has picked to see it again. It gives way to the next one with a smart cube.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picked {
    pub id: i64,
    /// The newest one at that time.
    pub newest: Option<i64>,
}

pub struct Own {
    pub solve: Yourself,
    pub scramble: String,
}

pub fn can_repeat(time: &Time) -> bool {
    time.scramble.is_some() && !time.turns.is_empty()
}

fn splits(time: &Time) -> impl Iterator<Item = Split> {
    time.splits.iter().map(|s| Split { name: name(&s.name), ms: s.ms, look_ms: s.look_ms })
}

fn yourself(store: &SqliteStore, picked: Option<Picked>) -> Result<Option<Own>> {
    let newest = store.newest_with_turns()?;
    let find = |id: Option<i64>| Ok(id.map(|id| store.time(id)).transpose()?.flatten().filter(can_repeat));
    let time = match find(picked.filter(|p| p.newest == newest).map(|p| p.id))? {
        Some(time) => Some(time),
        None => find(newest)?,
    };
    let Some(time) = time else { return Ok(None) };
    let best = store.best_of(time.session)?;
    let solve = Yourself {
        id: id(time.id),
        ms: time.ms,
        near: near(time.unsure_ms),
        turns: u16::try_from(crate::play::turns_made(&time.turns).len()).unwrap_or(u16::MAX),
        is_best: time.case.is_none() && best.is_some_and(|best| time.ms <= best),
        parts: splits(&time).collect(),
        took_ms: None,
    };
    Ok(time.scramble.map(|scramble| Own { solve, scramble }))
}

/// `version` is that of the store's times, from before this.
pub fn read(store: &SqliteStore, version: u64, made: Option<&Made>, picked: Option<Picked>) -> Result<Now> {
    let TimesOverview { session, sessions, solves, best_ms, averages, practice, .. } = store.times(0)?;
    let solved = match made {
        Some(made) => practice::solved(store, made, &practice)?.map(|solved| (made.run, solved)),
        None => None,
    };
    let newest = store.session_times(session, 0, 1)?.pop();
    let average = |of| averages.iter().find(|a| a.of == of).and_then(|a| a.now_ms);
    let by_hand = |t: &Time| ByHand {
        id: id(t.id),
        ms: t.ms,
        near: near(t.unsure_ms),
        machine_ms: t.machine_ms,
        case: t.case.as_deref().map(name),
    };
    let parts = newest
        .as_ref()
        .filter(|t| !t.splits.is_empty())
        .map(|t| Splits { id: id(t.id), parts: splits(t).collect() });
    let chosen = sessions.iter().position(|s| s.id == session);
    let yours = Yours {
        solves,
        best_ms,
        average_of_5_ms: average(5),
        average_of_12_ms: average(12),
        session: id(session),
        name: chosen.map(|i| sentences(&sessions[i].name)).unwrap_or_default(),
        newest: newest.as_ref().map(by_hand),
    };
    let row = |s: Session| {
        let note = if s.solves == 1 { "1 time".into() } else { format!("{} times", s.solves) };
        (s.id.to_string(), Row { name: sentences(&s.name), note: name(&note), ..Row::default() })
    };
    Ok(Now {
        times: Times { session, count: store.session_size(session)?, version },
        sessions: Entries {
            chosen: chosen.and_then(|i| u16::try_from(i).ok()),
            rows: sessions.into_iter().map(row).collect(),
            about: 0,
        },
        yours,
        splits: parts,
        yourself: yourself(store, picked)?,
        choice: store.practice_choice(),
        solved,
    })
}
