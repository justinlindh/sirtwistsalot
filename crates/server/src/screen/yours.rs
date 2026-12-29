//! A person's times as the screen shows them.

use twist_api::{PracticeChoice, Session, Time, TimesOverview};
use twist_machine::store::Result;
use twist_screen::{ByHand, Near, Row, Solved, Split, Splits, Yours};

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

/// `version` is that of the store's times, from before this.
pub fn read(store: &SqliteStore, version: u64, made: Option<&Made>) -> Result<Now> {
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
    let splits = newest.as_ref().filter(|t| !t.splits.is_empty()).map(|t| Splits {
        id: id(t.id),
        parts: t.splits.iter().map(|s| Split { name: name(&s.name), ms: s.ms, look_ms: s.look_ms }).collect(),
    });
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
        splits,
        choice: store.practice_choice(),
        solved,
    })
}
