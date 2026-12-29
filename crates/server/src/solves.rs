//! The clock of a smart cube, which counts its own turns. It's ready when somebody can take out what the machine
//! has mixed, starts with the first turn and stops once the cube is solved, or the case that was practiced.
//!
//! A race hears of the first turn and of the last one as well.
//!
//! Only a cube that the machine has just mixed counts. Of any other, nobody knows whether its turns are a solve
//! or somebody mixing it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep, sleep_until};
use twist_api::{SmartClock, SmartClockPhase, Split, TimeSource, TimedTurn};
use twist_cube::{Cube, Turn, notation};
use twist_practice::stages::{Goal, splits};
use twist_smartcube::Address;
use twist_smartcube::events::{Event, What};
use twist_smartcube::keeper::Why;
use twist_smartcube::session::Turned;

use crate::cubes::{Cubes, Watcher};
use crate::hands::ClockId;
use crate::play::turns_made;
use crate::race::PersonClock;
use crate::store::SqliteStore;
use crate::store::times::{BELIEVABLE_MS, InHand, NewTime};

/// A case can be done quicker than a whole cube.
const SHORTEST_CASE_MS: u32 = 200;
/// Turning a cube back to where it was within so many turns was no beginning, only a slip on taking it out.
const SLIP: usize = 2;
/// How long to watch a cube closely that nobody turns.
const WATCHED: Duration = Duration::from_secs(180);
/// A cube that was out of reach for longer than this may have been put away.
const LOST: Duration = Duration::from_secs(30);
/// Times on two connections are compared by when they were heard of, which is only so exact.
const JOINED_MS: u32 = 50;
const AT_ONCE: Duration = Duration::from_millis(2);

/// What the machine has mixed for somebody.
#[derive(Clone, Debug, PartialEq)]
struct Mixed {
    cube: Cube,
    goal: Goal,
    is_case: bool,
    /// When it could be taken out, in Unix milliseconds.
    since: Option<i64>,
}

impl Mixed {
    fn new(hand: &InHand) -> Option<Self> {
        let cube = Cube::solved().turned(notation::parse(hand.given.scramble.as_deref()?).ok()?.turns);
        let (goal, is_case) = (hand.given.goal, hand.given.case.is_some());
        (!cube.is_solved()).then_some(Mixed { cube, goal, is_case, since: hand.since })
    }
}

#[derive(Clone, Debug)]
struct Solve {
    mixed: Mixed,
    began: Instant,
    /// When the first turn was, in Unix milliseconds.
    began_at: i64,
    /// Each with its time since the first one.
    turns: Vec<(Turn, i64)>,
    /// The time of the last turn, also if nobody knows which one that was.
    last: i64,
    cube: Cube,
    /// Of the first turn and of the last one.
    unsure: [u32; 2],
    /// Turns are missing, or were measured in two parts.
    torn: bool,
    /// What the cube's clock says when this solve's says 0. `None` until its next turn on a new connection.
    zero: Option<i64>,
    /// When the last turn was heard of, in Unix milliseconds.
    heard_at: i64,
    lost_since: Option<Instant>,
}

/// A solve that is done.
#[derive(Debug, PartialEq)]
struct Done {
    ms: u32,
    unsure_ms: u32,
    look_ms: Option<u32>,
    turns: Vec<TimedTurn>,
    splits: Vec<Split>,
}

impl Solve {
    /// `late` is how long ago the first turn was when it was heard of.
    fn new(mixed: Mixed, first: &Turned, at: i64, late: Duration) -> Self {
        Solve {
            mixed,
            began: Instant::now().checked_sub(late).unwrap_or_else(Instant::now),
            began_at: at - late.as_millis() as i64,
            turns: vec![(first.turn, 0)],
            last: 0,
            cube: first.cube,
            unsure: [first.unsure, 0],
            torn: false,
            zero: Some(first.clock as i64),
            heard_at: at,
            lost_since: None,
        }
    }

    fn turned(&mut self, turned: &Turned, at: i64) {
        let clock = turned.clock as i64;
        let zero = *self.zero.get_or_insert(clock - (self.last + at - self.heard_at));
        self.last = (clock - zero).max(self.last);
        self.turns.push((turned.turn, self.last));
        self.unsure[1] = turned.unsure;
        (self.cube, self.heard_at) = (turned.cube, at);
    }

    /// The cube is like this now, and no turn tells how it got there. True if that ends the solve.
    fn jumped(&mut self, cube: Cube, at: i64) -> bool {
        self.lost_since = None;
        if cube == self.cube {
            return false;
        }
        (self.cube, self.torn) = (cube, true);
        let ends = self.mixed.goal.is_reached(&cube);
        if ends {
            // The last turn was some time since the one before it.
            let since = at - self.heard_at;
            self.last += since;
            self.unsure[1] = u32::try_from(since).unwrap_or(0);
        }
        ends
    }

    fn slipped(&self) -> bool {
        self.turns.len() <= SLIP && self.cube == self.mixed.cube
    }

    /// `None` if that can't have been a solve.
    fn done(&self) -> Option<Done> {
        let ms = u32::try_from(self.last).ok()?;
        let shortest = if self.mixed.is_case { SHORTEST_CASE_MS } else { *BELIEVABLE_MS.start() };
        if !(shortest..=*BELIEVABLE_MS.end()).contains(&ms) {
            return None;
        }
        let turns = self.turns.iter().map(|(t, ms)| (*t, u32::try_from(*ms).unwrap_or(0)));
        let turns: Vec<_> = turns.filter(|_| !self.torn).collect();
        let look = self.mixed.since.and_then(|since| u32::try_from(self.began_at - since).ok());
        Some(Done {
            ms,
            unsure_ms: self.unsure.iter().sum::<u32>() + if self.torn { JOINED_MS } else { 0 },
            look_ms: look,
            splits: splits(&self.mixed.cube, &turns),
            turns: turns.into_iter().map(|(t, ms)| TimedTurn { turn: t.to_string(), ms }).collect(),
        })
    }
}

/// The last solve, as its clock still shows it.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    ms: u32,
    unsure_ms: u32,
    time: Option<i64>,
    splits: Vec<Split>,
    turns: u32,
}

#[derive(Clone, Debug)]
enum Phase {
    /// Until then it's watched closely.
    Ready(Mixed, Instant),
    Solving(Box<Solve>),
    Stopped(Shown),
}

/// What everybody hears of one clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    cube: Address,
    phase: SmartClockPhase,
    began: Option<Instant>,
    shown: Shown,
}

/// What the clocks of the smart cubes show.
#[derive(Clone)]
pub struct Clocks(watch::Receiver<Vec<Clock>>);

impl Clocks {
    pub fn now(&self) -> Vec<SmartClock> {
        let clock = |c: &Clock| SmartClock {
            id: c.cube.to_string(),
            phase: c.phase,
            ms: c.began.map_or(c.shown.ms, |at| at.elapsed().as_millis() as u32),
            unsure_ms: c.shown.unsure_ms,
            time: c.shown.time,
            splits: c.shown.splits.clone(),
            turns: c.shown.turns,
        };
        self.0.borrow().iter().map(clock).collect()
    }

    /// Hears of every change.
    pub async fn changed(&mut self) -> Vec<SmartClock> {
        if self.0.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
        self.0.mark_unchanged();
        self.now()
    }

    pub fn mark_unchanged(&mut self) {
        self.0.mark_unchanged();
    }
}

/// How far the cube had got by its own clock when its first turn was heard of. One that was lost on the way comes
/// together with the ones after it. How long a single turn was on its way, nobody can tell.
fn behind(first: &Turned, address: Address, waiting: &VecDeque<Event>) -> Duration {
    let last = waiting.iter().rev().filter(|e| e.cube == address).find_map(|e| match &e.what {
        What::Turned(turned) => Some(turned.clock),
        _ => None,
    });
    Duration::from_millis(last.map_or(0, |clock| clock.saturating_sub(first.clock)))
}

/// Whether the cube says next that it's solved, which makes this only a correction.
fn solved_next(address: Address, waiting: &VecDeque<Event>) -> bool {
    waiting.iter().find(|e| e.cube == address).is_some_and(|e| e.what == What::Solved)
}

struct Table {
    store: Arc<SqliteStore>,
    /// Whoever wants to hear when somebody's clock starts and stops.
    tell_clock: Box<dyn Fn(Address, PersonClock) + Send + Sync>,
    /// Each connected cube, and whether the machine has it.
    cubes: HashMap<Address, (Cube, bool)>,
    phases: HashMap<Address, Phase>,
}

impl Table {
    async fn mixed(&self, at: i64) -> Option<Mixed> {
        let store = self.store.clone();
        Mixed::new(&spawn_blocking(move || store.in_hand(at)).await.ok()??)
    }

    /// Sees which clocks are ready now.
    async fn look(&mut self) {
        let mixed = self.mixed(i64::MAX).await;
        let ready =
            |cube: &Cube, inside: bool| mixed.as_ref().filter(|m| !inside && m.cube == *cube).cloned();
        for (address, (cube, inside)) in &self.cubes {
            let phase = self.phases.get(address);
            match (ready(cube, *inside), phase) {
                (_, Some(Phase::Solving(_))) => {}
                (Some(now), Some(Phase::Ready(before, _))) if now == *before => {}
                (Some(now), _) => {
                    let phase = Phase::Ready(now, Instant::now() + WATCHED);
                    self.phases.insert(*address, phase);
                }
                (None, Some(Phase::Ready(..))) => drop(self.phases.remove(address)),
                (None, _) => {}
            }
        }
    }

    async fn hear(&mut self, event: Event, waiting: &VecDeque<Event>, heard: Instant) {
        let (address, at) = (event.cube, event.at);
        match event.what {
            What::Turned(turned) => self.turned(address, &turned, at, waiting, heard).await,
            What::Is(cube) => {
                self.cubes.entry(address).or_insert((cube, false)).0 = cube;
                match self.phases.get_mut(&address) {
                    _ if solved_next(address, waiting) => {}
                    Some(Phase::Solving(solve)) => {
                        if solve.jumped(cube, at) {
                            self.finish(address, at).await;
                        }
                    }
                    _ => self.look().await,
                }
            }
            What::Solved => self.finish(address, at).await,
            What::InMachine(inside) => {
                if let Some((_, is)) = self.cubes.get_mut(&address) {
                    *is = inside;
                }
                if inside {
                    self.phases.remove(&address);
                }
                self.look().await;
            }
            What::Connected { .. } => {
                if let Some(Phase::Solving(solve)) = self.phases.get_mut(&address) {
                    solve.zero = None;
                }
            }
            What::Gone(why) => {
                self.cubes.remove(&address);
                match self.phases.get_mut(&address) {
                    Some(Phase::Solving(solve)) if why == Why::Lost => {
                        solve.lost_since = Some(Instant::now());
                    }
                    _ => drop(self.phases.remove(&address)),
                }
            }
            What::Held(_) | What::Battery(_) => {}
        }
    }

    async fn turned(
        &mut self,
        address: Address,
        turned: &Turned,
        at: i64,
        waiting: &VecDeque<Event>,
        heard: Instant,
    ) {
        let inside = self.cubes.get(&address).is_some_and(|(_, inside)| *inside);
        self.cubes.insert(address, (turned.cube, inside));
        if let Some(Phase::Solving(solve)) = self.phases.get_mut(&address) {
            solve.turned(turned, at);
            if solve.slipped() {
                self.phases.remove(&address);
                self.look().await;
                return;
            }
        } else {
            let before = turned.cube.turned([turned.turn.inverse()]);
            // Asked anew, since the news about the hands may still be on its way.
            let Some(mixed) = self.mixed(at).await.filter(|m| !inside && m.cube == before) else {
                if let Some(Phase::Ready(..)) = self.phases.get(&address) {
                    self.phases.remove(&address);
                }
                return;
            };
            let ago = heard.elapsed() + behind(turned, address, waiting);
            (self.tell_clock)(address, PersonClock::Started { ago });
            self.phases.insert(address, Phase::Solving(Box::new(Solve::new(mixed, turned, at, ago))));
        }
        // A whole cube says so by itself.
        let done = |s: &Solve| s.mixed.goal != Goal::Solved && s.mixed.goal.is_reached(&s.cube);
        if let Some(Phase::Solving(solve)) = self.phases.get(&address)
            && done(solve)
            && !turned.cube.is_solved()
        {
            self.finish(address, at).await;
        }
    }

    async fn finish(&mut self, address: Address, at: i64) {
        let Some(Phase::Solving(solve)) = self.phases.get(&address) else { return };
        let done = solve.done();
        self.phases.remove(&address);
        (self.tell_clock)(address, PersonClock::Stopped);
        let Some(done) = done else { return };
        let turns = turns_made(&done.turns).len() as u32;
        let new = NewTime {
            unsure_ms: done.unsure_ms,
            look_ms: done.look_ms,
            turns: done.turns,
            splits: done.splits.clone(),
            clock: Some(ClockId::Cube(address)),
            ..NewTime::new(TimeSource::SmartCube, at, done.ms)
        };
        let store = self.store.clone();
        let kept = match spawn_blocking(move || store.add_time(&new)).await {
            Ok(Ok(kept)) => Some(kept),
            Ok(Err(e)) => {
                tracing::error!("The time from the smart cube is lost: {e}");
                None
            }
            Err(_) => None,
        };
        // A better clock has measured the same solve, and shows its own time.
        if kept.as_ref().is_none_or(|t| t.source == TimeSource::SmartCube) {
            let (ms, unsure_ms, time) = (done.ms, done.unsure_ms, kept.map(|t| t.id));
            let shown = Shown { ms, unsure_ms, time, splits: done.splits, turns };
            self.phases.insert(address, Phase::Stopped(shown));
        }
    }

    /// When something ends that nobody tells of.
    fn next_end(&self) -> Option<Instant> {
        let end = |phase: &Phase| match phase {
            Phase::Ready(_, until) => Some(*until).filter(|at| *at > Instant::now()),
            Phase::Solving(solve) => solve.lost_since.map(|at| at + LOST),
            Phase::Stopped(_) => None,
        };
        self.phases.values().filter_map(end).min()
    }

    fn clean_up(&mut self) {
        let lost = |s: &Solve| s.lost_since.is_some_and(|at| at.elapsed() >= LOST);
        self.phases.retain(|_, phase| !matches!(phase, Phase::Solving(solve) if lost(solve)));
    }

    fn watched(&self) -> HashSet<Address> {
        let watched = |phase: &Phase| match phase {
            Phase::Ready(_, until) => *until > Instant::now(),
            Phase::Solving(_) => true,
            Phase::Stopped(_) => false,
        };
        self.phases.iter().filter(|(_, phase)| watched(phase)).map(|(address, _)| *address).collect()
    }

    fn clocks(&self) -> Vec<Clock> {
        let nothing = || Shown { ms: 0, unsure_ms: 0, time: None, splits: Vec::new(), turns: 0 };
        let clock = |(cube, phase): (&Address, &Phase)| {
            let (phase, began, shown) = match phase {
                Phase::Ready(..) => (SmartClockPhase::Ready, None, nothing()),
                Phase::Solving(solve) => (SmartClockPhase::Running, Some(solve.began), nothing()),
                Phase::Stopped(shown) => (SmartClockPhase::Stopped, None, shown.clone()),
            };
            Clock { cube: *cube, phase, began, shown }
        };
        let mut clocks: Vec<_> = self.phases.iter().map(clock).collect();
        clocks.sort_by_key(|c| c.cube);
        clocks
    }
}

/// Runs the clocks and keeps every solve for as long as the program runs. The second answer has the cubes that are
/// being solved.
pub fn follow(
    cubes: &Cubes,
    store: Arc<SqliteStore>,
    tell_clock: impl Fn(Address, PersonClock) + Send + Sync + 'static,
) -> (Clocks, watch::Receiver<Vec<Address>>) {
    let (tell, told) = watch::channel(Vec::new());
    let (tell_solving, solving) = watch::channel(Vec::new());
    let (mut events, cubes) = (cubes.events(), cubes.clone());
    let mut hands = store.hands_changed();
    let mut table =
        Table { store, tell_clock: Box::new(tell_clock), cubes: HashMap::new(), phases: HashMap::new() };
    tokio::spawn(async move {
        // Heard already, but not looked at yet.
        let mut waiting = VecDeque::new();
        loop {
            cubes.watch(Watcher::Clock, table.watched());
            let clocks = table.clocks();
            let running = |c: &&Clock| c.phase == SmartClockPhase::Running;
            let now: Vec<_> = clocks.iter().filter(running).map(|c| c.cube).collect();
            tell_solving.send_if_modified(|before| {
                before != &now && {
                    *before = now;
                    true
                }
            });
            tell.send_if_modified(|before| {
                before != &clocks && {
                    *before = clocks;
                    true
                }
            });
            let end = table.next_end();
            let next = tokio::select! {
                biased;
                next = async { match waiting.pop_front() {
                    Some(event) => Ok(event),
                    None => events.recv().await,
                }} => next,
                Ok(()) = hands.changed() => {
                    table.look().await;
                    continue;
                }
                () = sleep_until(end.unwrap_or_else(Instant::now)), if end.is_some() => {
                    table.clean_up();
                    continue;
                }
            };
            match next {
                Ok(event) => {
                    let heard = Instant::now();
                    if matches!(event.what, What::Is(_)) {
                        // What belongs to it follows at once.
                        sleep(AT_ONCE).await;
                    }
                    waiting.extend(std::iter::from_fn(|| events.try_recv().ok()));
                    table.hear(event, &waiting, heard).await;
                }
                Err(RecvError::Lagged(_)) => {
                    table.phases.clear();
                    table.cubes =
                        cubes.now().into_iter().map(|(a, cube, inside)| (a, (cube, inside))).collect();
                    table.look().await;
                }
                Err(RecvError::Closed) => return,
            }
        }
    });
    (Clocks(told), solving)
}
