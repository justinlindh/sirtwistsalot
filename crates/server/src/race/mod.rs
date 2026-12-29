//! Races against the machine, and against a solve that somebody did.
//!
//! One task owns the race that is on. It hears of everything through its inbox and the machine's events, so
//! nothing here waits for a person. Every movement is an ordinary run of the machine, asked for by a tap on
//! *Race* or *My other cube is in*.

pub mod even;

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{Instant, sleep, sleep_until};
use twist_api::{
    Action, BeatStart, Event, LevelTime, Mat, MatPhase, Outcome, Problem, Race, RaceLevel, RaceNow,
    RacePhase, RaceResult, RaceStart, Rival, RunSummary, Time, TimeSource,
};
use twist_machine::problem::{internal, problem};
use twist_machine::{Armed, Early, LONGEST_RUN, Machine};
use twist_smartcube::Address;

use crate::hands::Given;
use crate::store::SqliteStore;
use crate::store::races::{NewRace, Standing};

/// A time that hasn't come this long after a clock has stopped won't come any more.
const TIME_COMES: Duration = Duration::from_secs(3);
/// The turn under way is over by then.
const LONGEST_TURN: Duration = Duration::from_secs(5);
/// A race that waited for the person goes on after a restart, if it isn't older than this.
const KEPT_MS: i64 = 60 * 60 * 1000;
const LONGEST_NAME: usize = 100;

const LEVELS: [RaceLevel; 4] = [RaceLevel::Even, RaceLevel::Easy, RaceLevel::Hard, RaceLevel::Full];

/// Such as 21.3 s, since nobody aims at a hundredth.
pub(crate) fn tenths(ms: u32) -> u32 {
    (ms + 50) / 100 * 100
}

/// Times count in hundredths, as everywhere. A draw is no win.
pub(crate) fn beats(yours_ms: u32, rival_ms: u32) -> bool {
    yours_ms / 10 < rival_ms / 10
}

/// What the machine aims at. `None` is as fast as it goes.
fn goal(level: RaceLevel, even_ms: u32) -> Option<u32> {
    let share = match level {
        RaceLevel::Even => 1.0,
        RaceLevel::Easy => 1.2,
        RaceLevel::Hard => 0.8,
        RaceLevel::Full => return None,
    };
    Some(tenths((f64::from(even_ms) * share) as u32).clamp(100, LONGEST_RUN.as_millis() as u32))
}

/// What a person's clock does, whatever kind it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonClock {
    /// So long ago, as far as whatever measures it can tell. The machine ends its solve by that, even if it hears
    /// of the start a little late.
    Started { ago: Duration },
    /// Its time comes through `add_time` like any other, if there is one.
    Stopped,
}

type Reply = oneshot::Sender<Result<(), Problem>>;

enum Ask {
    Start(RaceStart, Reply),
    Beat(BeatStart, Reply),
    /// The person's other cube is in.
    Swapped(Reply),
    Skip(Reply),
    /// The machine begins anew.
    Anew,
    /// A clock started at this moment.
    Started(TimeSource, Instant),
    Stopped,
    /// What the machine says about the solve it was to get ready, for the race with this number.
    Ready(u64, Result<Armed, Problem>),
    /// How to write the scramble of the race with this number.
    Scramble(u64, String),
}

/// Ways to the races.
#[derive(Clone)]
pub struct Races {
    inbox: mpsc::UnboundedSender<Ask>,
    told: watch::Receiver<Told>,
}

/// The state, and since when the person's clock has been running.
#[derive(Clone, Default, PartialEq)]
struct Told {
    race: Race,
    clock: Option<Instant>,
}

impl Races {
    /// Looks after races for as long as the program runs.
    pub fn start(machine: Machine, store: Arc<SqliteStore>) -> Self {
        let (inbox, asks) = mpsc::unbounded_channel();
        let (tell, told) = watch::channel(Told::default());
        let table = Table {
            armed: machine.armed(),
            machine,
            store,
            tell,
            inbox: inbox.clone(),
            race: None,
            standing: None,
            number: 0,
        };
        tokio::spawn(table.look_after(asks));
        Races { inbox, told }
    }

    pub fn now(&self) -> Race {
        let Told { mut race, clock } = self.told.borrow().clone();
        if let Some(now) = &mut race.now {
            now.clock_ms = clock.map(|at| at.elapsed().as_millis() as u32);
        }
        race
    }

    /// Hears of every change.
    pub async fn changed(&mut self) -> Race {
        if self.told.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
        self.told.mark_unchanged();
        self.now()
    }

    pub fn mark_unchanged(&mut self) {
        self.told.mark_unchanged();
    }

    async fn ask(&self, ask: impl FnOnce(Reply) -> Ask) -> Result<(), Problem> {
        let (reply, answer) = oneshot::channel();
        let _ = self.inbox.send(ask(reply));
        answer.await.unwrap_or_else(|_| Err(internal()))
    }

    /// Answers once the first run starts.
    pub async fn race(&self, start: RaceStart) -> Result<(), Problem> {
        self.ask(|reply| Ask::Start(start, reply)).await
    }

    pub async fn beat(&self, start: BeatStart) -> Result<(), Problem> {
        self.ask(|reply| Ask::Beat(start, reply)).await
    }

    pub async fn swapped(&self) -> Result<(), Problem> {
        self.ask(Ask::Swapped).await
    }

    /// Like a start of the program: only a race whose machine is done goes on.
    pub fn begin_anew(&self) {
        let _ = self.inbox.send(Ask::Anew);
    }

    pub async fn skip(&self) -> Result<(), Problem> {
        self.ask(Ask::Skip).await
    }

    /// Whatever measures a person's time calls this the moment its clock starts and the moment it stops: the
    /// touchscreen, a mat, a smart cube or the web page. It returns at once, and does nothing if no race waits
    /// for it. If several of them measure the same solve, the first one to start counts.
    ///
    /// The time itself goes through `add_time`, before or after the clock has stopped.
    pub fn clock(&self, source: TimeSource, clock: PersonClock) {
        let now = Instant::now();
        let _ = self.inbox.send(match clock {
            PersonClock::Started { ago } => Ask::Started(source, now.checked_sub(ago).unwrap_or(now)),
            PersonClock::Stopped => Ask::Stopped,
        });
    }

    /// For whoever knows when the clock of a smart cube starts and stops.
    pub fn cubes_clock(&self) -> impl Fn(Address, PersonClock) + Send + Sync + 'static {
        let races = self.clone();
        move |_, clock| races.clock(TimeSource::SmartCube, clock)
    }

    /// Passes on when the clock of a speed mat starts and stops, for as long as the program runs.
    pub fn listen_to_mats(&self, mut mats: watch::Receiver<Vec<Mat>>) {
        let races = self.clone();
        tokio::spawn(async move {
            let mut were_running = running(&mats.borrow_and_update());
            while mats.changed().await.is_ok() {
                let now = running(&mats.borrow_and_update());
                let known = |list: &[(u8, Duration)], jack| list.iter().any(|(other, _)| *other == jack);
                for (jack, ago) in now.iter().copied().filter(|(jack, _)| !known(&were_running, *jack)) {
                    tracing::debug!("the mat in jack {jack} has started");
                    races.clock(TimeSource::Mat, PersonClock::Started { ago });
                }
                if were_running.iter().any(|(jack, _)| !known(&now, *jack)) {
                    races.clock(TimeSource::Mat, PersonClock::Stopped);
                }
                were_running = now;
            }
        });
    }
}

/// The jacks whose mats run, and how long ago each clock started. The display is older than its frame by the time
/// that takes on the wire.
pub(crate) fn running(mats: &[Mat]) -> Vec<(u8, Duration)> {
    let ago = |m: &Mat| Duration::from_millis(m.ms.into()) + twist_mats::frame::on_the_wire(m.thousandths);
    mats.iter().filter(|m| m.phase == MatPhase::Running).map(|m| (m.jack, ago(m))).collect()
}

/// The race that is on.
struct On {
    number: u64,
    now: RaceNow,
    standing: Standing,
    /// What the machine aims at.
    goal: Option<u32>,
    /// The cube with the scramble, held the usual way, once it's known.
    cube: Option<String>,
    /// The run that belongs to the race now. `None` until its first word.
    run: Option<Action>,
    /// A run has been asked for, and hasn't ended.
    running: bool,
    skip: bool,
    /// With two cubes: the person can have theirs by now.
    taken: bool,
    /// With two cubes: the other one has its scramble.
    other_in: bool,
    /// With two cubes: the machine began together with the person.
    together: bool,
    clock: Option<Instant>,
    stopped: Option<Instant>,
    /// The number of the time that it ended with.
    time: Option<i64>,
}

/// What a restart leaves of a race.
#[derive(Serialize, Deserialize)]
struct Kept {
    at: i64,
    against: Rival,
    scramble: Option<String>,
    rival_ms: u32,
    limited: bool,
}

struct Table {
    machine: Machine,
    store: Arc<SqliteStore>,
    armed: watch::Receiver<Option<Armed>>,
    tell: watch::Sender<Told>,
    inbox: mpsc::UnboundedSender<Ask>,
    race: Option<On>,
    standing: Option<Standing>,
    number: u64,
}

pub(crate) fn same(a: &Action, b: &Action) -> bool {
    serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
}

fn not_now(message: &str) -> Problem {
    problem("not_now", message, "Tap Race for a new one.")
}

impl Table {
    async fn look_after(mut self, mut asks: mpsc::UnboundedReceiver<Ask>) {
        let mut events = self.machine.subscribe().1;
        let mut times = self.store.times_changed();
        self.standing = self.read_standing().await;
        self.pick_up().await;
        loop {
            self.publish();
            let gives_up = self.race.as_ref().and_then(|r| r.stopped).map(|at| at + TIME_COMES);
            tokio::select! {
                biased;
                ask = asks.recv() => match ask {
                    Some(ask) => self.on_ask(ask).await,
                    None => return,
                },
                event = events.recv() => match event {
                    Ok(Event::Run(run)) => self.on_run(run.action).await,
                    Ok(Event::RunEnded(run)) => self.on_ended(run).await,
                    Ok(Event::Machine(now)) if !now.inputs.loop_closed => self.on_opened(),
                    Ok(_) => {}
                    Err(RecvError::Lagged(_)) => self.over().await,
                    Err(RecvError::Closed) => return,
                },
                Ok(()) = self.armed.changed() => self.on_armed().await,
                Ok(()) = times.changed() => self.on_times().await,
                () = sleep_until(gives_up.unwrap_or_else(Instant::now)), if gives_up.is_some() => {
                    self.no_time().await;
                }
            }
        }
    }

    async fn with_store<T: Send + 'static>(
        &self,
        work: impl FnOnce(&SqliteStore) -> twist_machine::store::Result<T> + Send + 'static,
    ) -> Option<T> {
        let store = self.store.clone();
        match tokio::task::spawn_blocking(move || work(&store)).await {
            Ok(Ok(found)) => Some(found),
            Ok(Err(e)) => {
                tracing::error!("a race couldn't use the store: {e}");
                None
            }
            Err(_) => None,
        }
    }

    async fn read_standing(&self) -> Option<Standing> {
        self.with_store(SqliteStore::standing).await
    }

    fn publish(&self) {
        let full = tenths(self.machine.full_speed().as_millis() as u32);
        let levels = self.standing.iter().flat_map(|s| {
            LEVELS.map(|level| LevelTime { level, ms: goal(level, s.even.ms).unwrap_or(full).max(full) })
        });
        let new = Told {
            race: Race {
                levels: levels.collect(),
                knows_you: self.standing.as_ref().is_some_and(|s| s.even.known),
                won: self.standing.as_ref().map(|s| s.won.clone()).unwrap_or_default(),
                now: self.race.as_ref().map(|r| r.now.clone()),
            },
            clock: self.race.as_ref().and_then(|r| r.clock),
        };
        self.tell.send_if_modified(|old| {
            let news = *old != new;
            if news {
                *old = new;
            }
            news
        });
    }

    async fn on_ask(&mut self, ask: Ask) {
        match ask {
            Ask::Start(start, reply) => drop(reply.send(self.start(start).await)),
            Ask::Beat(start, reply) => drop(reply.send(self.beat(start).await)),
            Ask::Swapped(reply) => drop(reply.send(self.swapped().await)),
            Ask::Skip(reply) => drop(reply.send(self.skip().await)),
            Ask::Anew => {
                self.race = None;
                self.pick_up().await;
            }
            Ask::Started(source, at) => {
                tracing::debug!("the clock of {source:?} has run for {:?}", at.elapsed());
                self.clock_started(at).await;
            }
            Ask::Stopped => self.clock_stopped().await,
            Ask::Ready(number, armed) => self.ready(number, armed).await,
            Ask::Scramble(number, text) => {
                if let Some(race) = self.race.as_mut().filter(|r| r.number == number) {
                    race.now.scramble = Some(text);
                    if race.taken {
                        self.lend(false);
                    }
                }
            }
        }
    }

    /// Asks the machine for a run that belongs to the race.
    async fn run(&mut self, action: Action, phase: RacePhase) -> Result<(), Problem> {
        self.machine.act(action.clone()).await?;
        if let Some(race) = &mut self.race {
            (race.run, race.running, race.now.phase) = (Some(action), true, phase);
        }
        Ok(())
    }

    /// The same for one that follows by itself. Without it, the race is off.
    async fn next(&mut self, action: Action, phase: RacePhase) {
        if let Err(p) = self.run(action, phase).await {
            tracing::info!("The race can't go on: {}", p.message);
            self.over().await;
        }
    }

    /// Nobody waits for the rest of a solve from a race that is over. The next one scrambles that cube anyway.
    async fn leave_the_last(&self) {
        if !self.race.as_ref().is_some_and(|r| r.running && r.now.phase == RacePhase::Done) {
            return;
        }
        self.machine.end_early(Early::Skip).await;
        let since = Instant::now();
        while self.machine.snapshot().run.is_some() && since.elapsed() < LONGEST_TURN {
            sleep(Duration::from_millis(10)).await;
        }
    }

    async fn begin(
        &mut self,
        against: Rival,
        two_cubes: bool,
        goal: Option<u32>,
        rival_ms: u32,
        first: Action,
    ) -> Result<(), Problem> {
        self.leave_the_last().await;
        let standing = self.read_standing().await.ok_or_else(twist_machine::problem::storage)?;
        self.machine.act(first.clone()).await?;
        self.over().await;
        self.number += 1;
        self.race = Some(On {
            number: self.number,
            now: RaceNow {
                against,
                two_cubes,
                phase: RacePhase::Scramble,
                scramble: None,
                rival_ms,
                limited: false,
                clock_ms: None,
                note: None,
                result: None,
            },
            standing,
            goal,
            cube: None,
            // Which scramble the machine picks shows in its first word.
            run: Some(first).filter(|a| !matches!(a, Action::Scramble { cube: None })),
            running: true,
            skip: false,
            taken: false,
            other_in: false,
            together: false,
            clock: None,
            stopped: None,
            time: None,
        });
        Ok(())
    }

    async fn start(&mut self, start: RaceStart) -> Result<(), Problem> {
        self.standing = self.read_standing().await;
        let even = self.standing.as_ref().map_or(even::UNKNOWN_MS, |s| s.even.ms);
        let goal = goal(start.level, even);
        let full = tenths(self.machine.full_speed().as_millis() as u32);
        let rival = goal.unwrap_or(full).max(full);
        let against = Rival::Machine { level: start.level };
        self.begin(against, start.two_cubes, goal, rival, Action::Scramble { cube: None }).await
    }

    async fn beat(&mut self, start: BeatStart) -> Result<(), Problem> {
        let BeatStart { name, scramble, ms } = start;
        if ms == 0 || ms > 3_600_000 || name.chars().count() > LONGEST_NAME {
            return Err(problem("bad_request", "That solve can't be right.", "Check its name and time."));
        }
        let first = Action::SetScramble { text: scramble.clone() };
        self.begin(Rival::Solve { name }, false, None, ms, first).await?;
        if let Some(race) = &mut self.race {
            race.now.scramble = Some(scramble);
        }
        Ok(())
    }

    /// The other cube gets the same scramble.
    async fn swapped(&mut self) -> Result<(), Problem> {
        let swap = |r: &&On| r.now.phase == RacePhase::Swap;
        let found = self.race.as_ref().filter(swap).and_then(|r| Some((r.cube.clone()?, r.other_in)));
        let Some((cube, other_in)) = found else {
            return Err(not_now("There is no race that waits for another cube."));
        };
        if !other_in && self.store.hands().is_inside() {
            let fix = "Take it out, and put your other one in.";
            return Err(problem("same_cube", "The cube inside is the one for you.", fix));
        }
        self.run(Action::Scramble { cube: Some(cube) }, RacePhase::Other).await?;
        if let Some(race) = &mut self.race {
            race.now.note = None;
        }
        Ok(())
    }

    /// With two cubes, the person takes the first one out. From here on, its first turn may come at any moment.
    fn on_opened(&mut self) {
        let swap = |r: &&mut On| r.now.phase == RacePhase::Swap && !r.taken;
        let Some(race) = self.race.as_mut().filter(swap) else { return };
        race.taken = true;
        self.lend(false);
    }

    /// Whatever goes into the machine next, the person's solve is about the scramble of this race.
    fn lend(&self, together: bool) {
        let Some(race) = &self.race else { return };
        self.store.hands().lend(Given {
            scramble: race.now.scramble.clone(),
            machine_ms: together.then_some(race.now.rival_ms),
            ..Given::default()
        });
    }

    async fn skip(&mut self) -> Result<(), Problem> {
        match &mut self.race {
            Some(race) if !race.now.two_cubes && matches!(race.now.against, Rival::Machine { .. }) => {
                match race.now.phase {
                    RacePhase::Scramble => race.skip = true,
                    RacePhase::Machine => {
                        race.skip = true;
                        self.machine.end_early(Early::Skip).await;
                    }
                    _ => {}
                }
                Ok(())
            }
            _ => Err(not_now("There is nothing to skip.")),
        }
    }

    /// Any run that isn't the race's own ends it.
    async fn on_run(&mut self, action: Action) {
        let Some(race) = &mut self.race else { return };
        match &race.run {
            // Its first one has yet to say anything.
            None if race.running => self.first_word(action),
            Some(own) if race.running && same(own, &action) => {}
            _ => self.over().await,
        }
    }

    /// The first run says which scramble it has picked.
    fn first_word(&mut self, action: Action) {
        let (Some(race), Action::Scramble { cube: Some(cube) }) = (&mut self.race, &action) else { return };
        race.cube = Some(cube.clone());
        race.run = Some(action.clone());
        let (machine, inbox, number) = (self.machine.clone(), self.inbox.clone(), race.number);
        tokio::spawn(async move {
            if let Ok(Some(text)) = machine.preview(action).await.map(|plan| plan.scramble) {
                let _ = inbox.send(Ask::Scramble(number, text));
            }
        });
    }

    async fn on_ended(&mut self, run: RunSummary) {
        let Some(race) = &mut self.race else { return };
        if !race.running || !race.run.as_ref().is_some_and(|own| same(own, &run.action)) {
            return;
        }
        race.running = false;
        let (phase, well) = (race.now.phase, run.outcome == Outcome::Done);
        let skipped = phase == RacePhase::Machine && race.skip && run.problem.is_none();
        match phase {
            // With two cubes the person goes on alone, whatever became of the machine.
            RacePhase::Going if well => {}
            RacePhase::Going => {
                race.together = false;
                race.now.note = Some("The machine had to give up. This one is yours alone.".into());
                self.lend(false);
            }
            RacePhase::Done => {}
            _ if !well && !skipped => self.over().await,
            RacePhase::Scramble if race.now.two_cubes => race.now.phase = RacePhase::Swap,
            RacePhase::Scramble if race.skip || !matches!(race.now.against, Rival::Machine { .. }) => {
                self.your_turn().await;
            }
            RacePhase::Scramble => {
                let solve = Action::SolveIn { total_ms: race.goal };
                self.next(solve, RacePhase::Machine).await;
            }
            RacePhase::Machine => {
                if let Some(clock) = run.times.clock.filter(|_| well) {
                    race.now.limited = clock.limited;
                    if clock.limited || race.goal.is_none() {
                        race.now.rival_ms = clock.ms;
                    }
                }
                let again = Action::Scramble { cube: race.cube.clone() };
                self.next(again, RacePhase::Again).await;
            }
            RacePhase::Again => self.your_turn().await,
            RacePhase::Other if run.turns == 0 && !race.other_in => {
                race.now.phase = RacePhase::Swap;
                race.now.note =
                    Some("That is still the scrambled cube, which is yours. Put your other one in.".into());
            }
            RacePhase::Other => {
                race.other_in = true;
                let (machine, inbox) = (self.machine.clone(), self.inbox.clone());
                let (number, action) = (race.number, Action::SolveIn { total_ms: race.goal });
                tokio::spawn(async move {
                    let _ = inbox.send(Ask::Ready(number, machine.arm(action).await));
                });
            }
            RacePhase::Swap | RacePhase::Ready => {}
        }
    }

    /// With one cube, the person takes it out now.
    async fn your_turn(&mut self) {
        let Some(race) = &mut self.race else { return };
        race.now.phase = RacePhase::Ready;
        if let Rival::Machine { .. } = race.now.against {
            self.store.hands().raced_on(race.now.rival_ms, race.now.scramble.clone());
        }
        let kept = Kept {
            at: self.machine.now(),
            against: race.now.against.clone(),
            scramble: race.now.scramble.clone(),
            rival_ms: race.now.rival_ms,
            limited: race.now.limited,
        };
        if let Ok(text) = serde_json::to_string(&kept) {
            self.with_store(move |store| store.keep_race(Some(&text))).await;
        }
    }

    /// Goes on with a race that a restart has interrupted, if only the person was still missing.
    async fn pick_up(&mut self) {
        let Some(Some(text)) = self.with_store(SqliteStore::kept_race).await else { return };
        let Ok(kept) = serde_json::from_str::<Kept>(&text) else { return };
        let age = self.machine.now() - kept.at;
        let (Some(standing), 0..=KEPT_MS) = (self.standing.clone(), age) else { return };
        let machine_ms = matches!(kept.against, Rival::Machine { .. }).then_some(kept.rival_ms);
        let given = Given { scramble: kept.scramble.clone(), machine_ms, ..Given::default() };
        // As before, it counts from when the machine is opened.
        self.store.hands().made(given, None);
        self.race = Some(On {
            number: 0,
            now: RaceNow {
                against: kept.against,
                two_cubes: false,
                phase: RacePhase::Ready,
                scramble: kept.scramble,
                rival_ms: kept.rival_ms,
                limited: kept.limited,
                clock_ms: None,
                note: None,
                result: None,
            },
            standing,
            goal: None,
            cube: None,
            run: None,
            running: false,
            skip: false,
            taken: false,
            other_in: false,
            together: false,
            clock: None,
            stopped: None,
            time: None,
        });
    }

    /// With two cubes, the machine is ready to begin, or can't be.
    async fn ready(&mut self, number: u64, armed: Result<Armed, Problem>) {
        let Some(race) = self.race.as_mut().filter(|r| r.number == number && r.now.phase == RacePhase::Other)
        else {
            return;
        };
        match armed {
            Ok(armed) => {
                race.now.phase = RacePhase::Ready;
                race.now.limited = armed.limited;
                if armed.limited || race.goal.is_none() {
                    race.now.rival_ms = armed.total.as_millis() as u32;
                }
                self.lend(true);
                // It may have been let go again in the meantime.
                self.on_armed().await;
            }
            Err(p) => {
                race.now.phase = RacePhase::Swap;
                race.now.note = Some(p.message);
            }
        }
    }

    /// The machine doesn't wait any more, although nobody has begun.
    async fn on_armed(&mut self) {
        let lost = self.armed.borrow_and_update().is_none();
        let Some(race) = &mut self.race else { return };
        if !lost || !race.now.two_cubes || race.now.phase != RacePhase::Ready {
            return;
        }
        race.now.phase = RacePhase::Swap;
        let why = match self.machine.snapshot().machine.blocked {
            Some(p) if p.code == "lid_open" => "The machine is open, so you would be on your own.",
            Some(_) => "The machine can't start now, so you would be on your own.",
            None => "The machine has stopped waiting.",
        };
        race.now.note = Some(why.into());
        self.lend(false);
    }

    async fn clock_started(&mut self, at: Instant) {
        let Some(race) = &mut self.race else { return };
        if race.clock.is_some() {
            return;
        }
        match race.now.phase {
            RacePhase::Ready if race.now.two_cubes => {
                // Nothing comes before this, since the person's clock runs already.
                let began = self.machine.begin(at).await;
                race.together = began.is_ok();
                if race.together {
                    (race.run, race.running) = (Some(Action::SolveIn { total_ms: race.goal }), true);
                } else {
                    race.now.note = Some("The machine wasn't ready. This one is yours alone.".into());
                }
            }
            RacePhase::Ready => {}
            RacePhase::Swap | RacePhase::Other => {
                race.now.note = Some("The machine isn't in it. This one is yours alone.".into());
            }
            _ => return,
        }
        (race.clock, race.stopped, race.now.phase) = (Some(at), None, RacePhase::Going);
        if race.now.two_cubes && !race.together {
            self.lend(false);
        }
    }

    async fn clock_stopped(&mut self) {
        let Some(race) = self.race.as_mut().filter(|r| r.now.phase == RacePhase::Going) else { return };
        race.stopped.get_or_insert_with(Instant::now);
        self.hurry().await;
    }

    /// The person is done, so nobody watches the machine's time any more. Its cube is wanted for the next race.
    async fn hurry(&self) {
        if self.race.as_ref().is_some_and(|r| r.together && r.running) {
            self.machine.end_early(Early::Hurry).await;
        }
    }

    /// The clock has stopped without a time, such as after a slip of the finger.
    async fn no_time(&mut self) {
        let Some(race) = &mut self.race else { return };
        (race.clock, race.stopped) = (None, None);
        if race.now.phase == RacePhase::Going {
            match race.now.two_cubes {
                true => self.over().await,
                false => race.now.phase = RacePhase::Ready,
            }
        }
    }

    async fn on_times(&mut self) {
        if let Some(standing) = self.read_standing().await {
            self.standing = Some(standing);
        }
        let Some(race) = &self.race else { return };
        let Some(id) = self.store.time_with_given() else { return };
        let time = self.with_store(move |store| store.time(id)).await.flatten();
        match (race.now.phase, time) {
            (RacePhase::Ready | RacePhase::Going | RacePhase::Swap | RacePhase::Other, Some(time))
                if race.time != Some(id) =>
            {
                self.finish(time).await;
            }
            // Deleted, so it can be done again. With two cubes both would need their scramble first.
            (RacePhase::Done, None) if race.time == Some(id) && race.now.two_cubes => self.over().await,
            (RacePhase::Done, None) if race.time == Some(id) => {
                if let Some(race) = &mut self.race {
                    (race.now.phase, race.now.result) = (RacePhase::Ready, None);
                }
            }
            // Taken back, or measured by something better as well.
            (RacePhase::Ready, Some(time)) => self.finish(time).await,
            (RacePhase::Done, Some(time))
                if race.time == Some(id) && race.now.result.as_ref().is_some_and(|r| r.ms != time.ms) =>
            {
                self.finish(time).await;
            }
            _ => {}
        }
    }

    async fn finish(&mut self, time: Time) {
        let Some(race) = &mut self.race else { return };
        let alone = race.now.two_cubes && !race.together;
        let won = (!alone).then(|| beats(time.ms, race.now.rival_ms));
        let level = match race.now.against {
            Rival::Machine { level } => Some(level),
            Rival::Solve { .. } => None,
        };
        let even_ms = (level == Some(RaceLevel::Even) && !alone).then(|| race.standing.even.after(time.ms));
        race.now.result = Some(RaceResult { ms: time.ms, won, even_ms });
        (race.now.phase, race.time) = (RacePhase::Done, Some(time.id));
        (race.clock, race.stopped) = (None, None);
        self.hurry().await;
        let to_beat_ms = self.race.as_ref().map_or(0, |r| r.now.rival_ms);
        if let (Some(won), Some(_)) = (won, level) {
            let race = NewRace { time: time.id, to_beat_ms, won, even_ms };
            self.with_store(move |store| store.add_race(&race)).await;
        }
        if let Some(standing) = self.read_standing().await {
            self.standing = Some(standing);
        }
        self.with_store(|store| store.keep_race(None)).await;
    }

    async fn over(&mut self) {
        if self.race.take().is_some() {
            self.store.hands().take_back();
            self.with_store(|store| store.keep_race(None)).await;
        }
    }
}
