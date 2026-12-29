//! The library of famous solves, with those that people added here. It answers the page, and keeps the list
//! up to date.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use tokio::sync::watch;
use twist_api::{
    FamousSolve, Library, Orientation, Problem, RecordKind, SolveCheck, SolveSource, SolveSummary, Time,
    TimedTurn, WrittenTurn,
};
use twist_cube::notation::{Hold, Written};
use twist_famous::{BUILT_IN, Entry, Event, List, OWN, Record, Solve, Unusable, Wrong};
use twist_machine::Clock;

use crate::play::turns_made;
use twist_machine::problem::problem;
use twist_machine::store::Result;

use crate::store::SqliteStore;
use crate::store::famous::{Fetched, OwnSolve, Seen};

pub mod mock;
#[cfg(test)]
mod tests;
pub mod updates;

use updates::Source;

const WEEK_MS: i64 = 7 * 24 * 3_600_000;
const DAY_MS: i64 = 24 * 3_600_000;
/// So that a backup stays small.
const MOST_OWN: usize = 500;
const LONGEST_MS: u32 = 3_600_000;
/// The best solve with a smart cube.
const BEST: &str = "yours-best";

/// Where lists of famous solves come from.
pub struct Lists {
    pub built_in: Cow<'static, str>,
    /// Knows of newer ones.
    pub source: Option<Arc<dyn Source>>,
}

impl Lists {
    /// The one that came with the program, and no other.
    pub fn built_in() -> Lists {
        Lists { built_in: BUILT_IN.into(), source: None }
    }
}

pub struct Famous {
    store: Arc<SqliteStore>,
    clock: Clock,
    source: Option<Arc<dyn Source>>,
    shelf: RwLock<Arc<Shelf>>,
    /// Counts the changes to the library.
    changed: watch::Sender<u64>,
}

/// The list in use.
struct Shelf {
    list: List,
    /// How many turns each of its solves has.
    turns: Vec<Option<u32>>,
    seen: HashMap<String, Seen>,
}

/// A list that can be used, with anything odd about it in the log.
fn read(text: &str, from: &str) -> std::result::Result<List, Unusable> {
    let list = List::read(text)?;
    for what in &list.left_out {
        tracing::warn!("a famous solve in the list {from} is left out: {what}");
    }
    Ok(list)
}

fn count(solve: &Solve) -> u32 {
    solve.count() as u32
}

fn names(turns: &[Written]) -> String {
    turns.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" ")
}

/// A scramble as everybody writes it, without comments and brackets.
fn in_short(scramble: &str) -> String {
    twist_cube::notation::written(scramble).map(|turns| names(&turns)).unwrap_or_default()
}

fn written_turn(turn: &Written) -> WrittenTurn {
    let Hold { up, front } = turn.hold;
    WrittenTurn {
        name: turn.name.clone(),
        turns: turn.turns.iter().map(ToString::to_string).collect(),
        hold: Orientation { up, front },
        ms: None,
    }
}

fn record(record: Record) -> RecordKind {
    match record {
        Record::World => RecordKind::World,
        Record::African => RecordKind::African,
        Record::Asian => RecordKind::Asian,
        Record::European => RecordKind::European,
        Record::NorthAmerican => RecordKind::NorthAmerican,
        Record::Oceanian => RecordKind::Oceanian,
        Record::SouthAmerican => RecordKind::SouthAmerican,
        Record::National => RecordKind::National,
    }
}

/// One of the people's own, with only what is known of such a one.
fn plain_summary(
    id: String,
    source: SolveSource,
    player: &str,
    ms: u32,
    at: i64,
    turns: u32,
) -> SolveSummary {
    SolveSummary {
        id,
        source,
        player: player.into(),
        ms,
        competition: None,
        date: None,
        until: None,
        at: Some(at),
        one_handed: false,
        average: false,
        record: None,
        first_under: None,
        turns: Some(turns),
        has_scramble: true,
        is_new: false,
    }
}

fn plain_solve(
    summary: SolveSummary,
    scramble: &str,
    solve: &Solve,
    turns_by: Option<String>,
) -> FamousSolve {
    FamousSolve {
        summary,
        why: None,
        round: None,
        attempt: None,
        average_of: Vec::new(),
        part_of_average_ms: None,
        results: None,
        link: None,
        scramble: Some(in_short(scramble)),
        start: Some(solve.start.to_string()),
        turns: solve.turns.iter().map(written_turn).collect(),
        turns_by,
    }
}

/// The time's own turns, if they solve its scramble.
fn solve_of(time: &Time) -> Option<(&str, Vec<TimedTurn>, Solve)> {
    let made = turns_made(&time.turns);
    let turns: Vec<&str> = made.iter().map(|t| t.turn.as_str()).collect();
    let scramble = time.scramble.as_deref()?;
    let solve = twist_famous::solve(scramble, &turns.join(" ")).ok()?;
    // Each has its time.
    (solve.turns.len() == made.len()).then_some((scramble, made, solve))
}

impl Shelf {
    /// Of two lists the later one counts. If they are from the same day, that's the fetched one.
    fn choose(store: &SqliteStore, built_in: &str) -> Result<List> {
        let mut list = match read(built_in, "that came with the program") {
            Ok(list) => list,
            Err(e) => {
                tracing::error!("the list of famous solves that came with the program can't be used: {e}");
                let (updated, export, notice) = Default::default();
                List { updated, export, notice, solves: Vec::new(), left_out: Vec::new() }
            }
        };
        if let Some(fetched) = store.fetched_list()? {
            match read(&fetched.text, "that was fetched") {
                Ok(fetched) if fetched.updated >= list.updated => list = fetched,
                Ok(_) => {}
                Err(e) => tracing::warn!("the stored list of famous solves can't be used: {e}"),
            }
        }
        Ok(list)
    }

    /// Notes what wasn't there before, or had no turns.
    fn new(store: &SqliteStore, list: List, now: i64) -> Result<Shelf> {
        let turns = list.solves.iter().map(|e| e.solve()?.ok().as_ref().map(count)).collect::<Vec<_>>();
        let mut seen = store.seen_solves()?;
        let at = if seen.is_empty() { 0 } else { now };
        let mut news = Vec::new();
        for (entry, turns) in list.solves.iter().zip(&turns) {
            let with_turns = turns.is_some();
            if seen.get(&entry.id).is_none_or(|s| with_turns && !s.with_turns) {
                news.push((entry.id.clone(), Seen { at, with_turns }));
            }
        }
        if !news.is_empty() {
            store.save_seen_solves(&news)?;
        }
        seen.extend(news);
        Ok(Shelf { list, turns, seen })
    }

    fn summary(&self, entry: &Entry, turns: Option<u32>, now: i64) -> SolveSummary {
        SolveSummary {
            id: entry.id.clone(),
            source: SolveSource::Famous,
            player: entry.player.clone(),
            ms: entry.time.ms(),
            competition: Some(entry.competition.clone()),
            date: Some(entry.date.clone()),
            until: entry.until.clone(),
            at: None,
            one_handed: entry.event == Event::OneHanded,
            average: entry.times.is_some(),
            record: entry.record.map(record),
            first_under: entry.first_under,
            turns,
            has_scramble: entry.scramble.is_some(),
            is_new: self.seen.get(&entry.id).is_some_and(|s| s.at > 0 && now - s.at < WEEK_MS),
        }
    }

    fn one(&self, id: &str, now: i64) -> Option<FamousSolve> {
        let (entry, turns) = self.list.solves.iter().zip(&self.turns).find(|(e, _)| e.id == id)?;
        let solve = entry.solve().and_then(|s| s.ok());
        let start = entry.scramble.as_deref().and_then(|s| twist_famous::check::scrambled(s).ok());
        Some(FamousSolve {
            summary: self.summary(entry, *turns, now),
            why: entry.why.clone(),
            round: entry.round.clone(),
            attempt: entry.attempt,
            average_of: entry.times.iter().flatten().map(|t| t.ms()).collect(),
            part_of_average_ms: entry.of_average.map(|t| t.ms()),
            results: entry.results.clone(),
            link: entry.link.clone(),
            scramble: entry.scramble.as_deref().map(in_short),
            start: start.map(|cube| cube.to_string()),
            turns: solve.iter().flat_map(|s| &s.turns).map(written_turn).collect(),
            turns_by: entry.turns_by.clone(),
        })
    }
}

/// What the form for one's own solves sends.
#[derive(serde::Deserialize)]
pub struct Typed {
    #[serde(default)]
    pub player: String,
    pub ms: Option<u32>,
    pub scramble: String,
    pub turns: String,
    #[serde(default)]
    pub turns_by: String,
}

impl Typed {
    fn time(&self) -> Option<u32> {
        // A competition's clock shows hundredths.
        self.ms.filter(|ms| (10..=LONGEST_MS).contains(ms))
    }

    /// Whether it can be added, and what to say about it.
    pub fn check(&self) -> SolveCheck {
        let solve = twist_famous::solve(&self.scramble, &self.turns);
        let message = match (&solve, self.time()) {
            (Err(wrong), _) => wrong.to_string(),
            (Ok(_), None) => "It solves the cube. How long did it take?".into(),
            (Ok(solve), Some(ms)) => {
                let turns = count(solve);
                let some = if turns == 1 { "turn" } else { "turns" };
                format!("Solved! {turns} {some}, {:.1} a second.", turns as f32 * 1000.0 / ms as f32)
            }
        };
        let wrong = solve.as_ref().err();
        SolveCheck {
            solved: wrong.is_none(),
            message,
            at: wrong.and_then(Wrong::at).map(|at| at as u32),
            in_scramble: wrong.is_some_and(Wrong::in_scramble),
        }
    }

    fn into_own(self, at: i64) -> std::result::Result<OwnSolve, Problem> {
        let refused = |message: String, fix: &str| problem("bad_solve", message, fix);
        let solve = twist_famous::solve(&self.scramble, &self.turns)
            .map_err(|wrong| refused(wrong.to_string(), "Correct it, then add it again."))?;
        let Some(ms) = self.time() else {
            return Err(refused("That time can't be right.".into(), "Use one of up to an hour."));
        };
        let name = |text: &str| -> std::result::Result<String, Problem> {
            let name = twist_famous::tidy(text);
            if name.chars().count() > twist_famous::LONGEST_NAME {
                let fix = format!("Use at most {} letters.", twist_famous::LONGEST_NAME);
                return Err(refused("That name is too long.".into(), &fix));
            }
            Ok(name)
        };
        let (player, turns_by) = (name(&self.player)?, name(&self.turns_by)?);
        Ok(OwnSolve {
            at,
            player: if player.is_empty() { "You".into() } else { player },
            ms,
            scramble: in_short(&self.scramble),
            turns: names(&solve.turns),
            turns_by: Some(turns_by).filter(|n| !n.is_empty()),
        })
    }
}

/// The number of a solve that somebody added here.
fn own_number(id: &str) -> Option<i64> {
    id.strip_prefix(OWN)?.parse().ok()
}

impl Famous {
    pub fn open(store: Arc<SqliteStore>, clock: Clock, from: Lists) -> Result<Arc<Famous>> {
        let Lists { built_in, source } = from;
        let shelf = Shelf::new(&store, Shelf::choose(&store, &built_in)?, clock())?;
        let (shelf, changed) = (RwLock::new(Arc::new(shelf)), watch::Sender::new(0));
        Ok(Arc::new(Famous { store, clock, source, shelf, changed }))
    }

    /// Hears of every change to the library, once it's on disk.
    pub fn changed(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    fn tell_changed(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    fn shelf(&self) -> Arc<Shelf> {
        self.shelf.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn best(&self) -> Result<Option<FamousSolve>> {
        let times = self.store.best_with_turns()?;
        Ok(times.iter().find_map(|time| {
            let (scramble, made, solve) = solve_of(time)?;
            let summary =
                plain_summary(BEST.into(), SolveSource::SmartCube, "You", time.ms, time.at, count(&solve));
            let mut best = plain_solve(summary, scramble, &solve, None);
            for (turn, timed) in best.turns.iter_mut().zip(&made) {
                turn.ms = Some(timed.ms);
            }
            Some(best)
        }))
    }

    pub fn library(&self) -> Result<Library> {
        let (shelf, now) = (self.shelf(), (self.clock)());
        let entries = shelf.list.solves.iter().zip(&shelf.turns);
        let mut solves: Vec<_> = entries.map(|(e, turns)| shelf.summary(e, *turns, now)).collect();
        let new = solves.iter().filter(|s| s.is_new).count() as u32;
        solves.extend(self.best()?.map(|best| best.summary));
        for (number, own) in self.store.own_solves()? {
            // It was checked before it was stored, so only damage could leave it out here.
            if let Ok(solve) = twist_famous::solve(&own.scramble, &own.turns) {
                let id = format!("{OWN}{number}");
                solves.push(plain_summary(id, SolveSource::Own, &own.player, own.ms, own.at, count(&solve)));
            }
        }
        Ok(Library { solves, new, notice: shelf.list.notice.clone() })
    }

    /// Everything about one solve, whether it's a famous one or not.
    pub fn one(&self, id: &str) -> Result<Option<FamousSolve>> {
        if id == BEST {
            return self.best();
        }
        let Some(number) = own_number(id) else { return Ok(self.shelf().one(id, (self.clock)())) };
        let Some(own) = self.store.own_solve(number)? else { return Ok(None) };
        let Ok(solve) = twist_famous::solve(&own.scramble, &own.turns) else { return Ok(None) };
        let summary = plain_summary(id.into(), SolveSource::Own, &own.player, own.ms, own.at, count(&solve));
        Ok(Some(plain_solve(summary, &own.scramble, &solve, own.turns_by)))
    }

    /// Adds one that somebody typed in, and returns its id.
    pub fn add(&self, typed: Typed) -> Result<std::result::Result<String, Problem>> {
        let own = match typed.into_own((self.clock)()) {
            Ok(own) => own,
            Err(problem) => return Ok(Err(problem)),
        };
        if self.store.own_solves()?.len() >= MOST_OWN {
            let message = format!("There are {MOST_OWN} solves of your own already.");
            return Ok(Err(problem("library_full", message, "Delete one first.")));
        }
        let number = self.store.add_own_solve(&own)?;
        self.tell_changed();
        Ok(Ok(format!("{OWN}{number}")))
    }

    /// Deletes a solve that somebody added here, or takes it back. False if there is no such solve.
    pub fn keep(&self, id: &str, keep: bool) -> Result<bool> {
        let Some(number) = own_number(id) else { return Ok(false) };
        let there = self.store.keep_own_solve(number, keep)?;
        self.tell_changed();
        Ok(there)
    }

    /// For the backup, the oldest first.
    pub fn own(&self) -> Result<Vec<OwnSolve>> {
        Ok(self.store.own_solves()?.into_iter().rev().map(|(_, own)| own).collect())
    }

    /// Adds what a backup has and this machine doesn't. Nothing here is lost by it.
    pub fn restore(&self, solves: Vec<OwnSolve>) -> Result<()> {
        let mut here = self.own()?;
        for solve in solves {
            let at = solve.at;
            let typed = Typed {
                player: solve.player,
                ms: Some(solve.ms),
                scramble: solve.scramble,
                turns: solve.turns,
                turns_by: solve.turns_by.unwrap_or_default(),
            };
            let Ok(own) = typed.into_own(at) else {
                tracing::warn!("a solve in the backup is left out, since it can't be used");
                continue;
            };
            if here.contains(&own) {
                continue;
            }
            if here.len() >= MOST_OWN {
                tracing::warn!("the backup has more solves than there is room for");
                break;
            }
            self.store.add_own_solve(&own)?;
            here.push(own);
        }
        self.tell_changed();
        Ok(())
    }

    /// Asks once whether there is a newer list, and takes it. Returns whether anything is different now.
    /// Whatever can't be used leaves the list as it is.
    pub async fn look_for_news(self: &Arc<Self>) -> anyhow::Result<bool> {
        let Some(source) = self.source.clone() else { return Ok(false) };
        let this = self.clone();
        let known = tokio::task::spawn_blocking(move || this.store.fetched_list()).await??;
        let newest = source.newest(known.and_then(|k| k.etag).as_deref()).await?;
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let changed = match newest {
                Some(newest) => this.take(&newest)?,
                None => false,
            };
            this.store.save_list_checked_at((this.clock)())?;
            Ok(changed)
        })
        .await?
    }

    fn take(&self, newest: &Fetched) -> anyhow::Result<bool> {
        let list = match read(&newest.text, "that was fetched") {
            Ok(list) => list,
            Err(e) => {
                // Neither will change before the next look.
                tracing::info!("the newest list of famous solves isn't for this version: {e}");
                return Ok(false);
            }
        };
        let now = self.shelf();
        if list.updated < now.list.updated {
            return Ok(false);
        }
        self.store.save_fetched_list(newest)?;
        if list == now.list {
            return Ok(false);
        }
        let shelf = Shelf::new(&self.store, list, (self.clock)())?;
        tracing::info!("there is a newer list of famous solves, with {} of them", shelf.list.solves.len());
        *self.shelf.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(shelf);
        self.tell_changed();
        Ok(true)
    }

    /// How long until the next look is due.
    fn due_in_ms(&self) -> Result<i64> {
        let last = self.store.list_checked_at()?;
        let since = last.map_or(i64::MAX, |last| (self.clock)().saturating_sub(last));
        // The clock may have been set back.
        Ok(if since < 0 { 0 } else { DAY_MS.saturating_sub(since).max(0) })
    }
}
