//! Duels: two people, two cubes, the same scramble, and a running score.
//!
//! One task owns the duel. Both cubes are mixed by ordinary runs of the machine, each asked for by a tap. From
//! then on nothing here moves anything: each player's clock starts and stops by itself, and the times come
//! through `add_time` like all others.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{Instant, sleep_until};
use twist_api::{
    Action, Duel, DuelPhase, DuelSide, DuelStart, Event, Mat, Outcome, Problem, RunSummary, Time,
};
use twist_machine::Machine;
use twist_machine::problem::{internal, problem};
use twist_smartcube::Address;

use crate::cubes::Cubes;
use crate::hands::{ClockId, Given, Pair, Side};
use crate::race::{PersonClock, beats, running, same};
use crate::store::SqliteStore;

/// A time that hasn't come this long after a clock has stopped won't come any more.
const TIME_COMES: Duration = Duration::from_secs(3);
const LONGEST_NAME: usize = 30;

type Reply = oneshot::Sender<Result<(), Problem>>;

enum Ask {
    Start(DuelStart, Reply),
    /// The other cube is in.
    Swapped(Reply),
    Leave,
    Started(ClockId, Instant),
    Stopped(ClockId),
    /// How to write the scramble of the round with this number.
    Scramble(u64, String),
}

/// Ways to the duel.
#[derive(Clone)]
pub struct Duels {
    inbox: mpsc::UnboundedSender<Ask>,
    told: watch::Receiver<Told>,
}

/// The state, and since when each clock has been running.
#[derive(Clone, Default, PartialEq)]
struct Told {
    duel: Option<Duel>,
    running: [Option<Instant>; 2],
}

impl Duels {
    /// Looks after duels for as long as the program runs.
    pub fn start(
        machine: Machine,
        store: Arc<SqliteStore>,
        cubes: Cubes,
        mats: watch::Receiver<Vec<Mat>>,
    ) -> Self {
        let (inbox, asks) = mpsc::unbounded_channel();
        let (tell, told) = watch::channel(Told::default());
        let table = Table { machine, store, cubes, mats, tell, inbox: inbox.clone(), on: None, number: 0 };
        tokio::spawn(table.look_after(asks));
        Duels { inbox, told }
    }

    pub fn now(&self) -> Option<Duel> {
        let Told { duel, running } = self.told.borrow().clone();
        let mut duel = duel?;
        for (side, began) in duel.sides.iter_mut().zip(running) {
            side.running_ms = began.map(|at| at.elapsed().as_millis() as u32);
        }
        Some(duel)
    }

    /// Hears of every change.
    pub async fn changed(&mut self) -> Option<Duel> {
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

    /// Begins a round. Answers once the first cube is being mixed.
    pub async fn begin(&self, start: DuelStart) -> Result<(), Problem> {
        self.ask(|reply| Ask::Start(start, reply)).await
    }

    pub async fn swapped(&self) -> Result<(), Problem> {
        self.ask(Ask::Swapped).await
    }

    /// Ends the duel with its score.
    pub fn leave(&self) {
        let _ = self.inbox.send(Ask::Leave);
    }

    /// Like [`Races::clock`](crate::race::Races::clock), but says which clock it is. Mats are heard anyway.
    pub fn clock(&self, id: ClockId, clock: PersonClock) {
        let now = Instant::now();
        let _ = self.inbox.send(match clock {
            PersonClock::Started { ago } => Ask::Started(id, now.checked_sub(ago).unwrap_or(now)),
            PersonClock::Stopped => Ask::Stopped(id),
        });
    }
}

#[derive(Default)]
struct Player {
    name: String,
    /// The smart cube that the machine has mixed for them.
    cube: Option<Address>,
    /// The first clock that has started counts for the page.
    clock: Option<ClockId>,
    began: Option<Instant>,
    stopped: Option<Instant>,
    time: Option<Time>,
}

struct Round {
    number: u64,
    phase: DuelPhase,
    /// The cube with the scramble, held the usual way, once it's known.
    mixed: Option<String>,
    scramble: Option<String>,
    /// The run that belongs to the duel now. `None` until its first word.
    run: Option<Action>,
    running: bool,
    note: Option<String>,
}

struct On {
    players: [Player; 2],
    /// The times of each round that both have finished.
    rounds: Vec<[i64; 2]>,
    wins: [u32; 2],
    round: Option<Round>,
}

struct Table {
    machine: Machine,
    store: Arc<SqliteStore>,
    cubes: Cubes,
    mats: watch::Receiver<Vec<Mat>>,
    tell: watch::Sender<Told>,
    inbox: mpsc::UnboundedSender<Ask>,
    on: Option<On>,
    number: u64,
}

fn name_of(clock: ClockId) -> String {
    match clock {
        ClockId::Mat(jack) => format!("Mat {jack}"),
        ClockId::Cube(_) => "Smart cube".into(),
        ClockId::Page(_) => "Web page".into(),
        ClockId::Screen(_) => "Touchscreen".into(),
    }
}

fn winner(ms: [u32; 2]) -> Option<usize> {
    match ms {
        [a, b] if beats(a, b) => Some(0),
        [a, b] if beats(b, a) => Some(1),
        _ => None,
    }
}

impl Table {
    async fn look_after(mut self, mut asks: mpsc::UnboundedReceiver<Ask>) {
        let mut events = self.machine.subscribe().1;
        let mut times = self.store.times_changed();
        let mut mats = self.mats.clone();
        let mut were_running = running(&mats.borrow_and_update());
        loop {
            self.publish();
            let gives_up = self.gives_up();
            tokio::select! {
                biased;
                ask = asks.recv() => match ask {
                    Some(ask) => self.on_ask(ask).await,
                    None => return,
                },
                event = events.recv() => match event {
                    Ok(Event::Run(run)) => self.on_run(&run.action),
                    Ok(Event::RunEnded(run)) => self.on_ended(&run),
                    Ok(_) => {}
                    Err(RecvError::Lagged(_)) => self.break_off(),
                    Err(RecvError::Closed) => return,
                },
                Ok(()) = mats.changed() => {
                    let now = running(&mats.borrow_and_update());
                    let known = |list: &[(u8, Duration)], jack| list.iter().any(|(other, _)| *other == jack);
                    for (jack, ago) in now.iter().filter(|(jack, _)| !known(&were_running, *jack)) {
                        let at = Instant::now();
                        self.started(ClockId::Mat(*jack), at.checked_sub(*ago).unwrap_or(at));
                    }
                    for (jack, _) in were_running.iter().filter(|(jack, _)| !known(&now, *jack)) {
                        self.stopped(ClockId::Mat(*jack));
                    }
                    were_running = now;
                }
                Ok(()) = times.changed() => self.on_times().await,
                () = sleep_until(gives_up.unwrap_or_else(Instant::now)), if gives_up.is_some() => self.no_time(),
            }
        }
    }

    fn publish(&self) {
        let duel = self.on.as_ref().map(|on| {
            let round = on.round.as_ref();
            let done = round.is_some_and(|r| r.phase == DuelPhase::Done);
            let ms = |p: &Player| p.time.as_ref().map(|t| t.ms);
            let sides = [0, 1].map(|n| {
                let player = &on.players[n];
                DuelSide {
                    player: player.name.clone(),
                    wins: on.wins[n],
                    clock: player.clock.map(name_of),
                    running_ms: None,
                    ms: ms(player),
                    unsure_ms: player.time.as_ref().map_or(0, |t| t.unsure_ms),
                }
            });
            let both = on.players.each_ref().map(ms);
            Duel {
                sides,
                phase: round.map(|r| r.phase),
                scramble: round.filter(|_| done).and_then(|r| r.scramble.clone()),
                winner: match both {
                    [Some(a), Some(b)] if done => winner([a, b]).map(|n| n as u8),
                    _ => None,
                },
                note: round.and_then(|r| r.note.clone()),
            }
        });
        let running = self.on.as_ref().map_or([None; 2], |on| {
            on.players.each_ref().map(|p| p.began.filter(|_| p.stopped.is_none() && p.time.is_none()))
        });
        let new = Told { duel, running };
        self.tell.send_if_modified(|old| {
            let news = *old != new;
            *old = new;
            news
        });
    }

    async fn on_ask(&mut self, ask: Ask) {
        match ask {
            Ask::Start(start, reply) => drop(reply.send(self.start(start).await)),
            Ask::Swapped(reply) => drop(reply.send(self.swapped().await)),
            Ask::Leave => {
                self.store.hands().pair = None;
                self.on = None;
            }
            Ask::Started(clock, at) => self.started(clock, at),
            Ask::Stopped(clock) => self.stopped(clock),
            Ask::Scramble(number, text) => {
                let round = self.on.as_mut().and_then(|on| on.round.as_mut());
                if let Some(round) = round.filter(|r| r.number == number) {
                    round.scramble = Some(text);
                    self.give();
                }
            }
        }
    }

    async fn start(&mut self, start: DuelStart) -> Result<(), Problem> {
        let first = Action::Scramble { cube: None };
        self.machine.act(first).await?;
        let on = self.on.get_or_insert_with(|| On {
            players: [1, 2].map(|n| Player { name: format!("Player {n}"), ..Player::default() }),
            rounds: Vec::new(),
            wins: [0; 2],
            round: None,
        });
        if let Some(names) = start.players {
            for (player, name) in on.players.iter_mut().zip(names) {
                let name: String = name.trim().chars().take(LONGEST_NAME).collect();
                if !name.is_empty() {
                    player.name = name;
                }
            }
        }
        for player in &mut on.players {
            *player = Player { name: std::mem::take(&mut player.name), ..Player::default() };
        }
        self.number += 1;
        on.round = Some(Round {
            number: self.number,
            phase: DuelPhase::Scramble,
            mixed: None,
            scramble: None,
            run: None,
            running: true,
            note: None,
        });
        self.store.hands().pair = None;
        Ok(())
    }

    async fn swapped(&mut self) -> Result<(), Problem> {
        let round = self.on.as_mut().and_then(|on| on.round.as_mut()).filter(|r| r.phase == DuelPhase::Swap);
        let Some((round, mixed)) = round.and_then(|r| r.mixed.clone().map(|mixed| (r, mixed))) else {
            let fix = "Tap Duel for a new round.";
            return Err(problem("not_now", "There is no duel that waits for another cube.", fix));
        };
        let action = Action::Scramble { cube: Some(mixed) };
        self.machine.act(action.clone()).await?;
        (round.run, round.running, round.phase, round.note) = (Some(action), true, DuelPhase::Other, None);
        Ok(())
    }

    /// Any run that isn't the duel's own ends the round, but not the duel.
    fn on_run(&mut self, action: &Action) {
        let Some(round) = self.on.as_mut().and_then(|on| on.round.as_mut()) else { return };
        match (&round.run, action) {
            (None, Action::Scramble { cube: Some(cube) }) if round.running => {
                (round.run, round.mixed) = (Some(action.clone()), Some(cube.clone()));
                let (machine, inbox, number) = (self.machine.clone(), self.inbox.clone(), round.number);
                let action = action.clone();
                tokio::spawn(async move {
                    if let Ok(Some(text)) = machine.preview(action).await.map(|plan| plan.scramble) {
                        let _ = inbox.send(Ask::Scramble(number, text));
                    }
                });
            }
            (Some(own), _) if round.running && same(own, action) => {}
            _ => self.break_off(),
        }
    }

    /// The cubes aren't what they should be any more. A finished round stays in view.
    fn break_off(&mut self) {
        self.store.hands().pair = None;
        let Some(on) = &mut self.on else { return };
        if on.round.as_ref().is_some_and(|r| r.phase != DuelPhase::Done) {
            on.round = None;
        }
    }

    fn on_ended(&mut self, run: &RunSummary) {
        let Some(on) = &mut self.on else { return };
        let Some(round) = &mut on.round else { return };
        if !round.running || !round.run.as_ref().is_some_and(|own| same(own, &run.action)) {
            return;
        }
        round.running = false;
        if run.outcome != Outcome::Done {
            // What went wrong is said where the run is.
            return self.break_off();
        }
        let inside = self.cubes.now().into_iter().find(|(.., inside)| *inside).map(|(address, ..)| address);
        match round.phase {
            DuelPhase::Scramble => {
                round.phase = DuelPhase::Swap;
                on.players[0].cube = inside;
                self.give();
            }
            DuelPhase::Other if run.turns == 0 => {
                round.phase = DuelPhase::Swap;
                let name = &on.players[0].name;
                round.note =
                    Some(format!("That is still the first cube, which is for {name}. Put the other one in."));
            }
            DuelPhase::Other => {
                round.phase = DuelPhase::Ready;
                on.players[1].cube = inside;
            }
            DuelPhase::Swap | DuelPhase::Ready | DuelPhase::Done => {}
        }
    }

    /// From here on, both players' times are about this scramble.
    fn give(&self) {
        let Some(on) = &self.on else { return };
        let Some(round) = on.round.as_ref().filter(|r| r.phase != DuelPhase::Scramble) else { return };
        let mut hands = self.store.hands();
        let given = Given { scramble: round.scramble.clone(), ..Given::default() };
        match &mut hands.pair {
            Some(pair) => pair.given = given,
            None => {
                let sides = on.players.each_ref().map(|p| Side { player: p.name.clone(), ..Side::default() });
                hands.pair = Some(Pair { given, sides });
            }
        }
    }

    /// Whose clock this is. The first player has the cube that was mixed first, and the mat in the lower jack.
    fn side_of(&self, clock: ClockId) -> Option<usize> {
        let players = &self.on.as_ref()?.players;
        // A side that nothing has claimed yet.
        let free = || (0..2).find(|n| players[*n].cube.is_none() && players[*n].clock.is_none());
        match clock {
            ClockId::Page(n) | ClockId::Screen(n) => Some(n).filter(|n| *n < 2),
            ClockId::Cube(address) => players.iter().position(|p| p.cube == Some(address)).or_else(free),
            ClockId::Mat(jack) => {
                let jacks: Vec<u8> = self.mats.borrow().iter().map(|m| m.jack).collect();
                match jacks.iter().position(|j| *j == jack) {
                    Some(n) if jacks.len() > 1 => Some(n).filter(|n| *n < 2),
                    _ => free().or_else(|| (0..2).find(|n| players[*n].clock.is_none())),
                }
            }
        }
    }

    fn started(&mut self, clock: ClockId, at: Instant) {
        let waits = |on: &On| {
            let phase = on.round.as_ref().map(|r| r.phase);
            matches!(phase, Some(DuelPhase::Swap | DuelPhase::Other | DuelPhase::Ready))
        };
        if !self.on.as_ref().is_some_and(waits) {
            return;
        }
        let known = self.store.hands().pair.as_ref().and_then(|p| p.side_of(clock));
        let Some(n) = known.or_else(|| self.side_of(clock)) else { return };
        if let Some(pair) = self.store.hands().pair.as_mut().filter(|_| known.is_none()) {
            pair.sides[n].clocks.push(clock);
        }
        let Some(player) = self.on.as_mut().map(|on| &mut on.players[n]) else { return };
        if player.began.is_none() && player.time.is_none() {
            (player.clock, player.began, player.stopped) = (Some(clock), Some(at), None);
        }
    }

    fn stopped(&mut self, clock: ClockId) {
        let Some(on) = &mut self.on else { return };
        if let Some(player) = on.players.iter_mut().find(|p| p.clock == Some(clock)) {
            player.stopped.get_or_insert_with(Instant::now);
        }
    }

    fn gives_up(&self) -> Option<Instant> {
        let waits = |p: &Player| p.stopped.filter(|_| p.time.is_none()).map(|at| at + TIME_COMES);
        self.on.as_ref()?.players.iter().filter_map(waits).min()
    }

    /// A clock has stopped without a time, such as after a slip of the finger. It can start again.
    fn no_time(&mut self) {
        let Some(on) = &mut self.on else { return };
        let gone =
            |p: &&mut Player| p.time.is_none() && p.stopped.is_some_and(|at| at.elapsed() >= TIME_COMES);
        for player in on.players.iter_mut().filter(gone) {
            (player.clock, player.began, player.stopped) = (None, None, None);
        }
    }

    async fn time(&self, id: i64) -> Option<Time> {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || store.time(id)).await.ok()?.ok()?
    }

    async fn on_times(&mut self) {
        if self.on.is_none() {
            return;
        }
        let ids = self.store.hands().pair.as_ref().map(|p| p.sides.each_ref().map(|s| s.time));
        for (n, id) in ids.into_iter().flatten().enumerate() {
            let Some(id) = id else { continue };
            let time = self.time(id).await;
            if let Some(on) = &mut self.on {
                on.players[n].time = time;
            }
        }
        if let Some(on) = &mut self.on
            && let [Some(a), Some(b)] = on.players.each_ref().map(|p| p.time.as_ref().map(|t| t.id))
            && let Some(round) = on.round.as_mut().filter(|r| r.phase != DuelPhase::Done)
        {
            round.phase = DuelPhase::Done;
            on.rounds.push([a, b]);
        }
        self.count().await;
    }

    /// Counts anew, since a better clock may have corrected a time, and one that was deleted doesn't count.
    async fn count(&mut self) {
        let rounds = self.on.as_ref().map(|on| on.rounds.clone()).unwrap_or_default();
        let mut wins = [0; 2];
        for [a, b] in rounds {
            if let (Some(a), Some(b)) = (self.time(a).await, self.time(b).await)
                && let Some(n) = winner([a.ms, b.ms])
            {
                wins[n] += 1;
            }
        }
        if let Some(on) = &mut self.on {
            on.wins = wins;
        }
    }
}
