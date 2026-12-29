//! Times of solves with a smart cube, which counts its own turns.
//!
//! Only a cube that the machine has just mixed counts. Of any other, nobody knows whether its turns are a solve
//! or somebody mixing it.

use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use twist_api::{TimeSource, TimedTurn};
use twist_cube::{Cube, notation};
use twist_smartcube::Address;
use twist_smartcube::events::What;
use twist_smartcube::session::Turned;

use crate::cubes::Cubes;
use crate::store::SqliteStore;
use crate::store::times::{BELIEVABLE_MS, NewTime};

struct Solve {
    turns: Vec<Turned>,
    /// Since the last turn, something happened to the cube that no turn explains.
    broken: bool,
}

/// Whether this turn is the first one of the cube that the machine has mixed and somebody holds now.
async fn begins(store: &Arc<SqliteStore>, turned: &Turned, at: i64) -> bool {
    let store = store.clone();
    let scramble = spawn_blocking(move || store.scramble_in_hand(at)).await;
    let Ok(Ok(Some(scramble))) = scramble else { return false };
    let Ok(mixed) = notation::parse(&scramble) else { return false };
    let before = turned.cube.turned([turned.turn.inverse()]);
    before == Cube::solved().turned(mixed.turns) && !before.is_solved()
}

fn time(solve: &Solve, at: i64) -> Option<NewTime> {
    let (first, last) = (solve.turns.first()?.clock, solve.turns.last()?.clock);
    let since = |clock: u64| u32::try_from(clock.saturating_sub(first)).unwrap_or(u32::MAX);
    let ms = Some(since(last)).filter(|ms| BELIEVABLE_MS.contains(ms))?;
    let turns =
        solve.turns.iter().map(|t| TimedTurn { turn: t.turn.to_string(), ms: since(t.clock) }).collect();
    Some(NewTime { turns, ..NewTime::new(TimeSource::SmartCube, at, ms) })
}

/// Keeps every solve for as long as the program runs. The answer has the cubes that are being solved.
pub fn follow(cubes: &Cubes, store: Arc<SqliteStore>) -> watch::Receiver<Vec<Address>> {
    let (told, solving) = watch::channel(Vec::new());
    let mut events = cubes.events();
    tokio::spawn(async move {
        let mut solves: HashMap<Address, Solve> = HashMap::new();
        loop {
            told.send_if_modified(|before| {
                let now: Vec<_> = solves.keys().copied().collect();
                let changed = *before != now;
                *before = now;
                changed
            });
            let event = match events.recv().await {
                Ok(event) => event,
                Err(RecvError::Lagged(_)) => {
                    solves.clear();
                    continue;
                }
                Err(RecvError::Closed) => return,
            };
            let cube = event.cube;
            match event.what {
                What::Turned(turned) => {
                    if let Some(solve) = solves.get_mut(&cube).filter(|s| !s.broken) {
                        solve.turns.push(turned);
                    } else {
                        solves.remove(&cube);
                        if begins(&store, &turned, event.at).await {
                            solves.insert(cube, Solve { turns: vec![turned], broken: false });
                        }
                    }
                }
                // If this is only a correction of what solved means, `Solved` follows at once.
                What::Is(_) => {
                    if let Some(solve) = solves.get_mut(&cube) {
                        solve.broken = true;
                    }
                }
                What::Solved => {
                    let new = solves.remove(&cube).and_then(|solve| time(&solve, event.at));
                    let store = store.clone();
                    let Some(new) = new else { continue };
                    if let Ok(Err(e)) = spawn_blocking(move || store.add_time(&new)).await {
                        tracing::error!("The time from the smart cube is lost: {e}");
                    }
                }
                What::InMachine(true) | What::Gone(_) => drop(solves.remove(&cube)),
                What::Connected { .. } | What::InMachine(false) | What::Held(_) | What::Battery(_) => {}
            }
        }
    });
    solving
}
