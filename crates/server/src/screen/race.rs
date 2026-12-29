//! A race on one cube: the machine scrambles it, solves it, and scrambles it the same way again for a person.
//!
//! The machine goes first, so that one tap is enough, and the result is there once the person is done.

use std::sync::Arc;

use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use twist_api::{Action, Event, Outcome, Problem, RunSummary};
use twist_machine::Machine;

use crate::store::SqliteStore;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    Scramble,
    Solve,
    /// The same scramble once more.
    Again,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Machine(Round),
    /// The person's turn, or over once there is a time for it. That one may have been deleted since.
    Yours {
        machine_ms: u32,
        time: Option<(i64, bool)>,
    },
}

impl State {
    /// What a person who solves the cube now is up against.
    pub fn to_beat(self) -> Option<u32> {
        match self {
            State::Yours { machine_ms, time: None | Some((_, false)) } => Some(machine_ms),
            _ => None,
        }
    }
}

/// `None` without a race.
pub type Told = Arc<watch::Sender<Option<State>>>;

pub struct Races {
    pub told: Told,
    store: Arc<SqliteStore>,
    task: Option<JoinHandle<()>>,
}

impl Races {
    pub fn new(told: Told, store: Arc<SqliteStore>) -> Self {
        Races { told, store, task: None }
    }

    /// Answers once the first run starts.
    pub async fn start(&mut self, machine: &Machine) -> Result<(), Problem> {
        let events = machine.subscribe().1;
        machine.act(Action::Scramble { cube: None }).await?;
        if let Some(old) = self.task.take() {
            old.abort();
            let _ = old.await;
        }
        self.told.send_replace(Some(State::Machine(Round::Scramble)));
        let (machine, told, store) = (machine.clone(), self.told.clone(), self.store.clone());
        self.task = Some(tokio::spawn(async move {
            go_on(&machine, &told, &store, events).await;
            told.send_replace(None);
        }));
        Ok(())
    }

    /// Notes the person's time, by its number in the store.
    pub fn finish(&self, id: i64) {
        self.told.send_if_modified(|state| match state {
            Some(State::Yours { time: time @ (None | Some((_, false))), .. }) => {
                *time = Some((id, true));
                true
            }
            _ => false,
        });
    }

    /// With its time deleted, the race can be finished again.
    pub fn keep(&self, id: i64, keep: bool) {
        self.told.send_if_modified(|state| match state {
            Some(State::Yours { time: Some((of, kept)), .. }) if *of == id && *kept != keep => {
                *kept = keep;
                true
            }
            _ => false,
        });
    }
}

/// Lets the race end with a time that something other than the screen has measured, and go on if that time is
/// deleted on the web page.
pub async fn follow(told: Told, store: Arc<SqliteStore>) {
    let mut changes = store.times_changed();
    while changes.changed().await.is_ok() {
        let store = store.clone();
        let ended = tokio::task::spawn_blocking(move || store.race_time()).await;
        let Ok(Ok(Some(ended))) = ended else { continue };
        told.send_if_modified(|state| match state {
            Some(State::Yours { time, .. }) if *time != Some(ended) => {
                *time = Some(ended);
                true
            }
            _ => false,
        });
    }
}

/// Returns when the race is over, for whatever reason.
async fn go_on(
    machine: &Machine,
    told: &Told,
    store: &SqliteStore,
    mut events: broadcast::Receiver<Event>,
) -> Option<()> {
    let first = ended(machine, &mut events).await?;
    let Action::Scramble { cube: Some(scramble) } = first.action else { return None };
    next(machine, told, Round::Solve, Action::Solve).await?;
    let solve = ended(machine, &mut events).await?;
    next(machine, told, Round::Again, Action::Scramble { cube: Some(scramble.clone()) }).await?;
    let last = ended(machine, &mut events).await?;
    // Unless somebody else's came in between.
    if !matches!(solve.action, Action::Solve)
        || !matches!(last.action, Action::Scramble { cube: Some(cube) } if cube == scramble)
    {
        return None;
    }
    let machine_ms = solve.times.total_ms?;
    store.hands().raced(machine_ms);
    told.send_replace(Some(State::Yours { machine_ms, time: None }));
    // Any other run takes the scramble away.
    while !matches!(events.recv().await, Ok(Event::Run(_)) | Err(_)) {}
    None
}

async fn next(machine: &Machine, told: &Told, round: Round, action: Action) -> Option<()> {
    // Stop may have been tapped in between.
    let goes_on = told.send_if_modified(|state| {
        let goes_on = matches!(state, Some(State::Machine(_)));
        if goes_on {
            *state = Some(State::Machine(round));
        }
        goes_on
    });
    if !goes_on {
        return None;
    }
    let started = machine.act(action).await;
    started.inspect_err(|p| tracing::info!("The race can't go on: {}", p.message)).ok()
}

/// The run that is about to start or going on, if it ends well.
async fn ended(machine: &Machine, events: &mut broadcast::Receiver<Event>) -> Option<RunSummary> {
    loop {
        match events.recv().await.ok()? {
            Event::RunEnded(run) => return (run.outcome == Outcome::Done).then_some(run),
            // One that hasn't begun by now never will.
            Event::Machine(now) if !now.inputs.loop_closed && machine.snapshot().run.is_none() => {
                return None;
            }
            _ => {}
        }
    }
}
