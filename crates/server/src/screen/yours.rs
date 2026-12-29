//! A person's times as the screen shows them.

use twist_api::{Time, TimesOverview};
use twist_machine::store::Result;
use twist_screen::{ByHand, Name, RECENT, Split, Splits, Yours};

use super::text::{name, sentences};
use crate::store::SqliteStore;

/// So many sessions can be picked on the screen, those that were used last. The web page has all.
const MOST_SESSIONS: usize = 40;

pub enum Session {
    Known(i64),
    New,
}

pub struct Now {
    /// What can be picked, with its name.
    pub sessions: Vec<(Session, String)>,
    pub yours: Yours,
    /// Of the newest time.
    pub splits: Option<Splits>,
}

/// Numbers in the database never get this high.
fn id(id: i64) -> u32 {
    u32::try_from(id).unwrap_or(u32::MAX)
}

pub fn read(store: &SqliteStore) -> Result<Now> {
    let TimesOverview { session, mut sessions, solves, best_ms, averages, .. } = store.times(0)?;
    let newest = store.newest_times(RECENT as u32)?;
    // The chosen one is always among them.
    if let Some(at) = sessions.iter().position(|s| s.id == session).filter(|at| *at >= MOST_SESSIONS) {
        sessions.swap(MOST_SESSIONS - 1, at);
    }
    sessions.truncate(MOST_SESSIONS);
    let entry = sessions.iter().position(|s| s.id == session).unwrap_or(0) as u8;
    let average = |of| averages.iter().find(|a| a.of == of).and_then(|a| a.now_ms);
    let by_hand = |t: &Time| ByHand {
        id: id(t.id),
        ms: t.ms,
        machine_ms: t.machine_ms,
        case: t.case.as_deref().map(name),
    };
    let splits = newest.first().filter(|t| !t.splits.is_empty()).map(|t| Splits {
        id: id(t.id),
        parts: t.splits.iter().map(|s| Split { name: name(&s.name), ms: s.ms, look_ms: s.look_ms }).collect(),
    });
    let yours = Yours {
        solves,
        best_ms,
        average_of_5_ms: average(5),
        average_of_12_ms: average(12),
        session: id(session),
        entry,
        recent: newest.iter().map(by_hand).collect(),
    };
    let short = |name: &str| -> Name { sentences(name) };
    let known = sessions.into_iter().map(|s| (Session::Known(s.id), short(&s.name).to_string()));
    let sessions = known.chain([(Session::New, "New session".into())]).collect();
    Ok(Now { sessions, yours, splits })
}
