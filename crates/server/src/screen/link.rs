//! One connection to the screen, from its greeting until the wire is gone.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{Notify, mpsc, watch};
use tokio::time::{Instant, sleep, sleep_until};
use twist_api::{
    Action, DuelStart, Event, FamousSolve, PracticeSet, Problem, RaceStart, RepeatPace, ScreenInfo,
    SmartClock, SmartClockPhase, Stage, Statistics, TimeSource,
};
use twist_machine::hardware::Wire;
use twist_machine::problem::{internal, problem, storage};
use twist_machine::{Machine, Snapshot};
use twist_protocol::frame::{Decoder, encode};
use twist_screen::{
    Again, Choice, Contest, CubeClock, Duel, FromScreen, Gadgets, Health, How, List, PROTOCOL_VERSION, Pace,
    Pick, Practice, Progress, Puppet, Rows, SILENCE_MS, Shown, Starting, ToScreen, VIEW_EVERY_MS, View,
    Yourself,
};
use twist_wifi::{Keeper, Status};

use super::About;
use super::again::{Last, Used};
use super::contest::{RaceChoice, api_level, contest};
use super::duel::{self, duel};
use super::famous::{self, Page, Played};
use super::herald::{self, Ending};
use super::lists::{self, Lists, PROFILE};
use super::practice::{self, set_of, stage_of};
use super::puppet::puppet;
use super::text::sentences;
use super::update::{Outcome, Program, Update};
use super::view::{Extras, Facts, entry, health, is_idle, is_news, missing_parts, refusal, view};
use super::wifi::{self, wifi};
use super::yours::{self, Picked};
use crate::cubes::Cubes;
use crate::duel::Duels;
use crate::famous::Famous as Shelves;
use crate::hands::ClockId;
use crate::play;
use crate::race::{PersonClock, Races};
use crate::solves::Clocks;
use crate::store::SqliteStore;
use crate::store::times::{BELIEVABLE_MS, NewTime};

/// The motor controller and the cameras are there within this time after the program's start, or something is
/// wrong with them. Then Home says what, instead of keeping people waiting.
const PARTS_WAIT: Duration = Duration::from_secs(3);
/// If the program still runs this long after it was told to end, it won't.
const ENDING_LASTS: Duration = Duration::from_secs(60);

const SHORTEST_GAP: Duration = Duration::from_millis(100);
const LONGEST_GAP: Duration = Duration::from_millis(VIEW_EVERY_MS as u64);
const SILENCE: Duration = Duration::from_millis(SILENCE_MS as u64);
/// A greeting is followed by both lists, so a flood of them gets no more answers than this.
const GREETING_GAP: Duration = Duration::from_millis(250);
/// A wire that takes nothing for this long counts as gone.
const STUCK: Duration = Duration::from_secs(2);
/// Taps that are taken at once, and how long it takes until there is one more.
const TAPS: u32 = 10;
const TAP_EVERY: Duration = Duration::from_secs(2);
/// Scrolling asks for rows faster than anybody taps.
const WANTS: u32 = 40;
const WANT_EVERY: Duration = Duration::from_millis(20);
const ALL_LISTS: [List; 7] =
    [List::Patterns, List::Speeds, List::Sessions, List::Times, List::Cases, List::Groups, List::Solves];
/// Under which the level of a race is remembered.
const RACE: &str = "race_choice";
const STOP_GAP: Duration = Duration::from_millis(200);
/// How often everything outside of the view is sent again, in case it got lost, and the computer is measured.
const REPEAT: Duration = Duration::from_secs(5);
/// How often the log hears of a damaged message, and of a screen that comes and goes.
const NOTE_EVERY: Duration = Duration::from_secs(600);
const CONNECTED_EVERY: Duration = Duration::from_secs(30);
/// Tries per version, for a screen that never takes its new program.
const MOST_TRIES: u32 = 5;
const NEXT_TRY: Duration = Duration::from_secs(10);

/// What outlives a connection.
pub struct Memory {
    lists: Lists,
    /// How often each version was sent to a screen. One that never takes it isn't worn out.
    tries: HashMap<String, u32>,
    noted_at: Option<Instant>,
    ending: watch::Receiver<Ending>,
    race: watch::Receiver<RaceChoice>,
    requests_library: Arc<watch::Sender<Library>>,
    used: watch::Receiver<Option<Used>>,
    library: watch::Receiver<Library>,
}

impl Memory {
    pub fn new(machine: &Machine, ending: watch::Receiver<Ending>, requests: &Requests) -> Self {
        Memory {
            lists: Lists::new(machine),
            tries: HashMap::new(),
            noted_at: None,
            ending,
            race: requests.race.subscribe(),
            used: requests.used.subscribe(),
            library: requests.library.subscribe(),
            requests_library: requests.library.clone(),
        }
    }
}

impl Memory {
    /// Keeps where the library's page had to go, without telling anybody.
    fn library_page(&self, page: Page) {
        self.requests_library.send_if_modified(|library| {
            library.page = page;
            false
        });
    }
}

enum Job {
    Choose(Action),
    Use(Used),
    Again,
    Set(&'static str, Value),
    ByHand {
        number: u16,
        ms: u32,
        ago_ms: u32,
        side: Option<u8>,
    },
    Keep {
        id: u32,
        keep: bool,
    },
    /// `None` for a new one.
    Session(Option<i64>),
    Practice(Change),
    Look(famous::Change),
    Play(How, u32),
    Beat(u32),
    PickTime(i64),
    Yourself(RepeatPace, i64),
    SetRace(RaceChoice),
    OtherCube,
    SecondCube,
    LeaveDuel,
    UseOwnNet,
}

/// Where somebody looks at the library, and what they have played.
#[derive(Clone, Default, PartialEq)]
struct Library {
    page: Page,
    played: Option<Played>,
    /// Of one's own.
    picked: Option<Picked>,
}

/// To what is practiced.
enum Change {
    Set(PracticeSet),
    /// An entry of the cases, by its key.
    Case(String),
    Clear,
}

pub struct Request {
    job: Job,
    /// Where the answer goes, with the sequence number of the question.
    reply: Option<(u16, mpsc::UnboundedSender<News>)>,
}

/// Ways to the machine. Whoever sends a request goes on without waiting for it.
pub struct Requests {
    jobs: mpsc::Sender<Request>,
    stop: Arc<Notify>,
    race: Arc<watch::Sender<RaceChoice>>,
    used: Last,
    library: Arc<watch::Sender<Library>>,
}

impl Requests {
    /// The machine began anew, and nobody remembers where the library was open. What is stored stays.
    pub fn forget(&self) {
        self.library.send_replace(Library::default());
    }
}

/// Does something with the store without holding up anything else.
async fn on_disk<T: Send + 'static>(
    work: impl FnOnce() -> twist_machine::store::Result<T> + Send + 'static,
) -> Result<T, Problem> {
    let result = tokio::task::spawn_blocking(work).await;
    result.map_err(|_| internal())?.map_err(|e| {
        tracing::error!("what the touchscreen sent couldn't be stored: {e}");
        storage()
    })
}

/// Starts something that Home offers again afterwards. What was chosen for practice stays chosen.
async fn use_it(used: Used, worker: &mut Worker) -> Result<(), Problem> {
    let Worker { machine, store, last, races, race, .. } = worker;
    match used {
        Used::Practice { set } => {
            let store = store.clone();
            let choice = on_disk(move || store.change_practice_choice(|c| c.set = set)).await?;
            let cases = practice::picked(&choice);
            machine.act(Action::Practice { set, cases, color: choice.color, handover: None }).await
        }
        Used::Part { stage } => {
            let store = store.clone();
            let choice = on_disk(move || store.change_practice_choice(|c| c.stage = stage)).await?;
            machine.act(Action::SolveUpTo { stage, color: choice.color, handover: None }).await
        }
        Used::Pattern { id } => machine.act(Action::Pattern { id }).await,
        // Nobody else can tell what these two are for.
        Used::Timer => {
            machine.act(Action::Scramble { cube: None }).await?;
            last.note(Used::Timer);
            Ok(())
        }
        Used::Race => {
            let RaceChoice { level, two_cubes } = *race.borrow();
            races.race(RaceStart { level: api_level(level), two_cubes }).await?;
            last.note(Used::Race);
            Ok(())
        }
        Used::Play { id, slow, .. } => {
            let how = if slow { How::Slow } else { How::Watch };
            worker.play(id, how, false).await
        }
        Used::Beat { id, .. } => worker.beat(id).await,
        Used::Duel => {
            worker.duels.begin(DuelStart::default()).await?;
            worker.last.note(Used::Duel);
            Ok(())
        }
        Used::Yourself { id, pace, .. } => worker.repeat(id, pace).await,
        Used::Puppet => crate::puppet::start(&worker.machine, &worker.cubes).await,
        Used::Surprise => {
            let (shelves, mut page) = (worker.shelves.clone(), worker.library.borrow().page.clone());
            let found = on_disk(move || {
                let id = page.surprise(&shelves.library()?, true);
                Ok(id.map(|id| (id, page)))
            });
            let (id, page) = found.await?.ok_or_else(|| {
                problem("no_turns", "No solve has its turns yet.", "Pick one, and beat it.")
            })?;
            worker.library.send_modify(|library| library.page = page);
            worker.play(id, How::Watch, true).await
        }
    }
}

/// What the requests need.
struct Worker {
    duels: Duels,
    wifi: Option<Keeper>,
    cubes: Cubes,
    machine: Machine,
    store: Arc<SqliteStore>,
    last: Last,
    races: Races,
    shelves: Arc<Shelves>,
    race: Arc<watch::Sender<RaceChoice>>,
    library: Arc<watch::Sender<Library>>,
}

impl Worker {
    async fn solve(&self, id: String) -> Result<FamousSolve, Problem> {
        let shelves = self.shelves.clone();
        on_disk(move || shelves.one(&id)).await?.ok_or_else(gone)
    }

    /// The id of the solve with this number.
    async fn id_of(&self, number: u32) -> Result<String, Problem> {
        let shelves = self.shelves.clone();
        let find = move || {
            Ok(shelves.library()?.solves.into_iter().map(|s| s.id).find(|id| famous::number(id) == number))
        };
        on_disk(find).await?.ok_or_else(gone)
    }

    async fn play(&self, id: String, how: How, surprise: bool) -> Result<(), Problem> {
        let solve = self.solve(id.clone()).await?;
        self.machine.act(play::action(&solve, famous::api_of(how))?).await?;
        let who = famous::who(&solve.summary);
        self.library.send_modify(|library| {
            library.played = Some(Played { solve: solve.summary, how, surprise });
        });
        match how {
            _ if surprise => self.last.note(Used::Surprise),
            How::Watch | How::Slow => self.last.note(Used::Play { id, who, slow: how == How::Slow }),
            // It comes after one of the others, which is the one to do again.
            How::Own => {}
        }
        Ok(())
    }

    /// A solve that somebody here did.
    async fn repeat(&self, id: i64, pace: RepeatPace) -> Result<(), Problem> {
        let store = self.store.clone();
        let time = on_disk(move || store.time(id)).await?.ok_or_else(|| {
            problem("not_found", "That solve was deleted.", "Pick another one from your times.")
        })?;
        self.machine.act(play::again(&time, pace)?).await?;
        self.last.note(Used::Yourself { id, ms: time.ms, pace });
        self.pick(id).await
    }

    async fn pick(&self, id: i64) -> Result<(), Problem> {
        let store = self.store.clone();
        let newest = on_disk(move || store.newest_with_turns()).await?;
        self.library.send_modify(|library| library.picked = Some(Picked { id, newest }));
        Ok(())
    }

    async fn beat(&self, id: String) -> Result<(), Problem> {
        let solve = self.solve(id.clone()).await?;
        self.races.beat(play::to_beat(&solve)?).await?;
        let who = famous::who(&solve.summary);
        self.last.note(Used::Beat { id, who, ms: solve.summary.ms });
        Ok(())
    }
}

/// One that runs counts more than one that only could.
fn cube_clock(clocks: &[SmartClock]) -> CubeClock {
    let find = |phase| clocks.iter().find(|c| c.phase == phase);
    match find(SmartClockPhase::Running) {
        Some(clock) => CubeClock::Running { ms: clock.ms },
        None if find(SmartClockPhase::Ready).is_some() => CubeClock::Ready,
        None => CubeClock::Off,
    }
}

/// Together with what the machine took for it just now, if its present speed is too slow for it.
fn yourself(solve: Option<&yours::Own>, now: &Snapshot) -> Option<Yourself> {
    let yours::Own { solve, scramble: of } = solve?;
    let is_it = |action: &Action| matches!(action, Action::Repeat { scramble, done_ms: Some(_), pace: RepeatPace::Real, .. } if scramble == of);
    let last = now.last_run.as_ref().filter(|r| now.run.is_none() && r.outcome == twist_api::Outcome::Done);
    let clock = last.filter(|r| is_it(&r.action)).and_then(|r| r.times.clock).filter(|c| c.limited);
    Some(Yourself { took_ms: clock.map(|c| c.ms).filter(|ms| *ms > solve.ms), ..solve.clone() })
}

/// The screen counts a running clock by itself.
fn same_but_time(old: &Contest, new: &Contest) -> bool {
    let mut old = old.clone();
    if let (Some(old), Some(new)) = (&mut old.now, &new.now)
        && old.clock_ms.is_some() == new.clock_ms.is_some()
    {
        old.clock_ms = new.clock_ms;
    }
    old == *new
}

fn gone() -> Problem {
    problem("not_found", "That solve isn't in the library anymore.", "Pick another one.")
}

/// Does what was asked, one thing after another. Any number of stops that come at once are one.
pub fn requests(machine: Machine, store: Arc<SqliteStore>, about: &About) -> Requests {
    let (jobs, mut queue) = mpsc::channel::<Request>(8);
    let stop = Arc::new(Notify::new());
    let race = Arc::new(watch::Sender::new(store.remembered(RACE).unwrap_or_default()));
    let used = Last::new(store.clone());
    tokio::spawn(used.clone().follow(machine.clone()));
    let library = Arc::new(watch::Sender::new(Library::default()));
    let mut worker = Worker {
        duels: about.duels.clone(),
        wifi: about.wifi.clone(),
        cubes: about.cubes.clone(),
        machine: machine.clone(),
        store: store.clone(),
        last: used.clone(),
        races: about.races.clone(),
        shelves: about.famous.clone(),
        race: race.clone(),
        library: library.clone(),
    };
    let (stopping, asked) = (machine.clone(), stop.clone());
    tokio::spawn(async move {
        loop {
            asked.notified().await;
            stopping.stop().await;
            sleep(STOP_GAP).await;
        }
    });
    tokio::spawn(async move {
        while let Some(Request { job, reply }) = queue.recv().await {
            let store = store.clone();
            let result = match job {
                Job::Choose(action) => machine.act(action).await,
                Job::Use(used) => use_it(used, &mut worker).await,
                Job::Play(how, number) => match worker.id_of(number).await {
                    Ok(id) => worker.play(id, how, false).await,
                    Err(p) => Err(p),
                },
                Job::Beat(number) => match worker.id_of(number).await {
                    Ok(id) => worker.beat(id).await,
                    Err(p) => Err(p),
                },
                Job::PickTime(id) => worker.pick(id).await,
                Job::Yourself(pace, id) => worker.repeat(id, pace).await,
                Job::Look(change) => {
                    let (shelves, mut page) = (worker.shelves.clone(), worker.library.borrow().page.clone());
                    let done = on_disk(move || {
                        page.change(&shelves.library()?, change);
                        Ok(page)
                    });
                    done.await.map(|page| worker.library.send_modify(|library| library.page = page))
                }
                Job::SetRace(choice) => {
                    worker.race.send_replace(choice);
                    on_disk(move || store.remember(RACE, &choice)).await
                }
                Job::UseOwnNet => match &worker.wifi {
                    Some(keeper) => keeper.use_own().await,
                    None => Err(problem("not_found", "This machine's Wi-Fi isn't run from here.", "")),
                },
                Job::SecondCube => worker.duels.swapped().await,
                Job::LeaveDuel => {
                    worker.duels.leave();
                    Ok(())
                }
                Job::OtherCube => worker.races.swapped().await,
                Job::Again => match worker.last.get() {
                    Some(used) => use_it(used, &mut worker).await,
                    None => Err(problem("not_found", "Nothing was used yet.", "Choose something first.")),
                },
                Job::Practice(change) => {
                    let done = on_disk(move || {
                        store.change_practice_choice(|choice| match &change {
                            Change::Set(set) => choice.set = *set,
                            Change::Case(key) => practice::toggle(choice, key),
                            Change::Clear => practice::clear(choice),
                        })
                    });
                    done.await.map(drop)
                }
                Job::ByHand { number, ms, ago_ms, side } => {
                    let new = NewTime {
                        number: Some(number.into()),
                        clock: side.map(|n| ClockId::Screen(n.into())),
                        ..NewTime::new(TimeSource::Touchscreen, machine.now() - i64::from(ago_ms), ms)
                    };
                    on_disk(move || store.add_time(&new)).await.map(drop)
                }
                Job::Keep { id, keep } => {
                    let id = i64::from(id);
                    let done = on_disk(move || store.keep_time(id, keep)).await;
                    done.map(drop)
                }
                Job::Session(Some(id)) => on_disk(move || store.choose_session(id)).await.map(drop),
                Job::Session(None) => {
                    let now = machine.now();
                    on_disk(move || store.new_session(now)).await.map(drop)
                }
                // Each save is a version of its own, so what is in use already isn't saved again.
                Job::Set(key, value) if machine.snapshot().settings.values.get(key) == Some(&value) => Ok(()),
                Job::Set(key, value) => machine.set(key, value).await.map(drop),
            };
            if let Err(p) = &result {
                tracing::debug!("the touchscreen's choice was refused: {}", p.message);
            }
            if let Some((to, sender)) = reply {
                let _ = sender.send(News::Answer(to, result));
            }
        }
    });
    Requests { jobs, stop, race, used, library }
}

/// What other tasks found out for this connection.
enum News {
    Answer(u16, Result<(), Problem>),
    Statistics(Statistics),
    /// `None` if they couldn't be read.
    Yours(Option<Box<yours::Now>>),
    /// Rows of the times.
    Rows(Box<Rows>),
    /// `None` if the library couldn't be read. The page may have had to move on.
    Famous(Option<Box<(Page, famous::Now)>>),
    /// How long the machine would take for this solve, if that's longer than it should.
    Takes(u32, Option<u32>),
    Facts(Facts),
    Program(Option<Program>),
}

struct Screen {
    version: String,
    chip: u16,
    /// Speaks the same version of the protocol.
    matches: bool,
}

/// Lets something happen a few times at once, and then only now and then.
struct Allowance {
    most: u32,
    every: Duration,
    left: u32,
    since: Instant,
}

impl Allowance {
    fn new(most: u32, every: Duration, now: Instant) -> Self {
        Allowance { most, every, left: most, since: now }
    }

    fn take(&mut self, now: Instant) -> bool {
        while self.left < self.most && now >= self.since + self.every {
            self.left += 1;
            self.since += self.every;
        }
        if self.left == self.most {
            self.since = now;
        }
        let ok = self.left > 0;
        self.left = self.left.saturating_sub(1);
        ok
    }
}

pub struct Link<'a> {
    machine: &'a Machine,
    store: &'a Arc<SqliteStore>,
    about: &'a About,
    told: &'a watch::Sender<Option<ScreenInfo>>,
    requests: &'a Requests,
    memory: &'a mut Memory,

    decoder: Decoder,
    /// Encoded, and not yet on the wire.
    out: Vec<u8>,
    seq: u16,
    screen: Option<Screen>,
    heard_at: Instant,
    greeted_at: Option<Instant>,
    /// When something last went out, or there was nothing to send.
    moved_at: Instant,
    began: Instant,
    /// The machine has had all of its parts since then, or enough time for them.
    complete: bool,
    /// When the screen last heard that this is the end.
    ending_at: Option<Instant>,
    view: Option<(View, Instant)>,
    /// Something may have changed since the last view.
    changed: bool,
    idle: bool,
    statistics: Statistics,
    yours: Option<Box<yours::Now>>,
    times: watch::Receiver<u64>,
    /// Counts the changes to what is practiced.
    choice: watch::Receiver<u64>,
    practice: Option<(Practice, Instant)>,
    again: Option<(Option<Again>, Instant)>,
    /// They are being read, and whether they have changed since that began.
    reading_yours: Option<bool>,
    famous: Option<Box<famous::Now>>,
    famous_at: Option<Instant>,
    shelves: watch::Receiver<u64>,
    /// It is being read, and whether something has changed since that began.
    reading_famous: Option<bool>,
    races: Races,
    contest: Option<(Contest, Instant)>,
    clocks: Clocks,
    clock: Option<(CubeClock, Instant)>,
    puppet: Option<(Puppet, Instant)>,
    duels: Duels,
    duel: Option<(Option<Duel>, Instant)>,
    wifi: Option<watch::Receiver<Status>>,
    /// When that last went out. `None` if it has changed since.
    wifi_at: Option<Instant>,
    shown: Option<(Option<Shown>, Instant)>,
    yourself: Option<(Option<Yourself>, Instant)>,
    /// A solve that is repeated, and since when it turns.
    turning: Option<(i64, Instant)>,
    gadgets: watch::Receiver<Gadgets>,
    /// When they last went out. `None` if they have changed since.
    gadgets_at: Option<Instant>,
    /// When `yours` last went out. `None` if it has changed since.
    yours_at: Option<Instant>,
    facts: Option<Facts>,
    /// When the facts were last asked for.
    facts_at: Option<Instant>,
    health: Option<(Health, Instant)>,
    taps: Allowance,
    wants: Allowance,
    /// When all tables last went out.
    tables_at: Instant,
    damaged: u32,
    noted_at: Option<Instant>,
    update: Option<Update>,
    /// Not before this.
    update_at: Instant,
    news: mpsc::UnboundedSender<News>,
    inbox: mpsc::UnboundedReceiver<News>,
}

impl<'a> Link<'a> {
    pub fn new(
        machine: &'a Machine,
        store: &'a Arc<SqliteStore>,
        about: &'a About,
        told: &'a watch::Sender<Option<ScreenInfo>>,
        requests: &'a Requests,
        memory: &'a mut Memory,
    ) -> Self {
        let now = Instant::now();
        let (news, inbox) = mpsc::unbounded_channel();
        Link {
            machine,
            store,
            about,
            told,
            requests,
            memory,
            decoder: Decoder::new(),
            out: Vec::new(),
            seq: 0,
            screen: None,
            heard_at: now,
            greeted_at: None,
            moved_at: now,
            began: now,
            complete: false,
            ending_at: None,
            view: None,
            changed: true,
            idle: false,
            statistics: Statistics::default(),
            yours: None,
            times: store.times_changed(),
            choice: store.practice_changed(),
            practice: None,
            again: None,
            reading_yours: None,
            famous: None,
            famous_at: None,
            shelves: about.famous.changed(),
            reading_famous: None,
            races: about.races.clone(),
            contest: None,
            clocks: about.clocks.clone(),
            clock: None,
            puppet: None,
            duels: about.duels.clone(),
            duel: None,
            wifi: wifi::status(about.wifi.as_ref()),
            wifi_at: None,
            shown: None,
            yourself: None,
            turning: None,
            gadgets: about.gadgets.clone(),
            gadgets_at: None,
            yours_at: None,
            facts: None,
            facts_at: None,
            health: None,
            taps: Allowance::new(TAPS, TAP_EVERY, now),
            wants: Allowance::new(WANTS, WANT_EVERY, now),
            tables_at: now,
            damaged: 0,
            noted_at: None,
            update: None,
            update_at: now,
            news,
            inbox,
        }
    }

    pub async fn talk(mut self, wire: Box<dyn Wire>) {
        let (mut from, mut to) = tokio::io::split(wire);
        let mut events = self.machine.subscribe().1;
        let mut turns = self.about.cubes.events();
        let mut bytes = [0; 512];
        self.idle = is_idle(&self.machine.snapshot());
        self.greet();
        loop {
            let now = Instant::now();
            let wake = self.do_what_is_due(now);
            if now >= self.moved_at + STUCK && !self.out.is_empty() {
                return;
            }
            // In no fixed order, so that a flood from one side doesn't silence the others.
            tokio::select! {
                read = from.read(&mut bytes) => match read {
                    Ok(n) if n > 0 => bytes[..n].iter().for_each(|b| self.hear(*b)),
                    _ => return,
                },
                sent = to.write(&self.out), if !self.out.is_empty() => match sent {
                    Ok(n) if n > 0 => {
                        self.out.drain(..n);
                        self.moved_at = Instant::now();
                    }
                    _ => return,
                },
                event = events.recv() => self.on_event(event.ok()),
                // The hand is quicker than the view.
                Ok(_) | Err(RecvError::Lagged(_)) = turns.recv() => self.send_puppet(Instant::now()),
                Some(news) = self.inbox.recv() => self.on_news(news),
                () = herald::next(&mut self.memory.ending) => {}
                Ok(()) = self.memory.race.changed() => self.changed = true,
                Ok(()) = self.times.changed() => {
                    self.read_yours();
                    // The best one with a smart cube is in there.
                    self.read_famous();
                }
                Ok(()) = self.shelves.changed() => self.read_famous(),
                Ok(()) = self.memory.library.changed() => {
                    self.changed = true;
                    self.read_famous();
                    self.read_yours();
                }
                _ = self.races.changed() => self.changed = true,
                _ = self.clocks.changed() => self.changed = true,
                _ = self.duels.changed() => self.changed = true,
                Ok(()) = self.choice.changed() => self.read_yours(),
                Ok(()) = self.memory.used.changed() => self.changed = true,
                () = wifi::changed(&mut self.wifi) => (self.wifi_at, self.changed) = (None, true),
                Ok(()) = self.gadgets.changed() => (self.gadgets_at, self.changed) = (None, true),
                () = sleep_until(wake) => {}
            }
        }
    }

    // ---- To the screen ----

    fn send(&mut self, message: &ToScreen) {
        self.seq = self.seq.wrapping_add(1);
        if self.out.is_empty() {
            self.moved_at = Instant::now();
        }
        match encode(self.seq, message) {
            Ok(frame) => self.out.extend_from_slice(&frame),
            Err(e) => tracing::error!("a message to the touchscreen couldn't be written: {e:?}"),
        }
    }

    fn greet(&mut self) {
        self.greeted_at = Some(Instant::now());
        self.send(&ToScreen::Hello { protocol: PROTOCOL_VERSION, version: entry(&self.about.version) });
    }

    /// Says how long this list is now. The screen asks for its rows.
    fn send_table(&mut self, list: List) {
        if self.screen.as_ref().is_some_and(|s| s.matches) {
            self.send(&ToScreen::Table(self.memory.lists.table(list)));
        }
    }

    fn send_tables(&mut self, now: Instant) {
        self.tables_at = now;
        for list in ALL_LISTS {
            // These wait for the store, right after the start.
            if self.memory.lists.is_read(list) {
                self.send_table(list);
            }
        }
    }

    /// Sends whatever is due, and says when to look again.
    fn do_what_is_due(&mut self, now: Instant) -> Instant {
        let mut wake = now + LONGEST_GAP;
        // While it writes a part of a new program, the screen may be silent for longer.
        let writes = self.update.as_ref().is_some_and(|u| u.deadline().is_some());
        if self.screen.is_some() && !writes {
            let silent_at = self.heard_at + SILENCE;
            if now >= silent_at {
                tracing::debug!("the touchscreen went silent");
                self.screen = None;
                self.update = None;
                self.tell();
            } else {
                wake = wake.min(silent_at);
            }
        }
        if let Some(words) = self.ending(now) {
            // Every version understands this, so it needs no greeting.
            if self.out.is_empty() && self.ending_at.is_none_or(|at| now >= at + LONGEST_GAP) {
                self.send(&ToScreen::Progress(words));
                self.ending_at = Some(now);
            }
        } else if self.screen.as_ref().is_some_and(|s| s.matches) && self.out.is_empty() {
            let gap = if self.changed { SHORTEST_GAP } else { LONGEST_GAP };
            if self.view.as_ref().is_none_or(|(_, at)| now >= *at + gap) {
                self.send_view(now);
                self.send_the_rest(now);
            }
            let gap = if self.changed { SHORTEST_GAP } else { LONGEST_GAP };
            wake = self.view.as_ref().map_or(wake, |(_, at)| wake.min(*at + gap));
        }
        if !self.out.is_empty() {
            wake = wake.min(self.moved_at + STUCK);
        }
        self.go_on_updating(now).map_or(wake, |at| wake.min(at))
    }

    fn ending(&self, now: Instant) -> Option<Progress> {
        let ending = self.memory.ending.borrow();
        ending.as_ref().filter(|(_, at)| now < *at + ENDING_LASTS).map(|(words, _)| words.clone())
    }

    /// What the machine still waits for, right after its start.
    fn missing(&mut self, now: Instant, machine: &Snapshot) -> Option<Starting> {
        let missing = missing_parts(machine).filter(|_| !self.complete && now < self.began + PARTS_WAIT);
        self.complete |= missing.is_none();
        missing
    }

    fn send_view(&mut self, now: Instant) {
        self.changed = false;
        let snapshot = self.machine.snapshot();
        // Before the view, or the page would show the cube from before the run for a moment.
        self.send_practice(now, &snapshot);
        self.send_puppet(now);
        self.send_duel(now);
        // A run is about to begin, or something short is going on. Only if it lasts is it worth a word.
        let busy = snapshot.run.is_none() && !is_idle(&snapshot) && snapshot.calibration.active.is_none();
        if busy && self.view.as_ref().is_some_and(|(_, at)| now < *at + LONGEST_GAP) {
            return;
        }
        let missing = self.missing(now, &snapshot);
        let new = View { starting: missing.is_some(), ..self.look(&snapshot) };
        let due = self.view.as_ref().is_none_or(|(old, at)| now >= *at + LONGEST_GAP || is_news(old, &new));
        if due {
            if let Some(starting) = missing {
                self.send(&ToScreen::Progress(Progress::Starting(starting)));
            }
            self.send(&ToScreen::View(new.clone()));
            self.view = Some((new, now));
        }
    }

    fn send_practice(&mut self, now: Instant, snapshot: &Snapshot) {
        let Some(yours) = &self.yours else { return };
        let new = practice::practice(snapshot, &yours.choice, yours.solved);
        let own = yourself(yours.yourself.as_ref(), snapshot);
        if self.practice.as_ref().is_none_or(|(old, at)| *old != new || now >= *at + REPEAT) {
            self.send(&ToScreen::Practice(new.clone()));
            self.practice = Some((new, now));
        }
        let used = self.memory.used.borrow_and_update().clone();
        let again = used.and_then(|used| {
            used.to_screen(|id| self.memory.lists.pattern(id), &self.races.now(), *self.memory.race.borrow())
        });
        if self.again.as_ref().is_none_or(|(old, at)| *old != again || now >= *at + REPEAT) {
            self.send(&ToScreen::Again(again.clone()));
            self.again = Some((again, now));
        }
        if self.yourself.as_ref().is_none_or(|(old, at)| *old != own || now >= *at + REPEAT) {
            self.send(&ToScreen::Yourself(own.clone()));
            self.yourself = Some((own, now));
        }
        let shown = famous::shown(snapshot, self.memory.library.borrow().played.as_ref());
        if self.shown.as_ref().is_none_or(|(old, at)| *old != shown || now >= *at + REPEAT) {
            self.send(&ToScreen::Shown(shown.clone()));
            self.shown = Some((shown, now));
        }
        let new = contest(self.races.now(), *self.memory.race.borrow_and_update());
        if self.contest.as_ref().is_none_or(|(old, at)| !same_but_time(old, &new) || now >= *at + REPEAT) {
            self.send(&ToScreen::Contest(new.clone()));
            self.contest = Some((new, now));
        }
        let new = cube_clock(&self.clocks.now());
        // It counts by itself.
        let same = |old: &CubeClock| std::mem::discriminant(old) == std::mem::discriminant(&new);
        if self.clock.as_ref().is_none_or(|(old, at)| !same(old) || now >= *at + REPEAT) {
            self.send(&ToScreen::CubeClock(new));
            self.clock = Some((new, now));
        }
    }

    fn send_puppet(&mut self, now: Instant) {
        if !self.screen.as_ref().is_some_and(|s| s.matches) {
            return;
        }
        let new = puppet(&self.machine.snapshot(), &self.about.cubes.describe());
        if self.puppet.as_ref().is_none_or(|(old, at)| *old != new || now >= *at + REPEAT) {
            self.send(&ToScreen::Puppet(new.clone()));
            self.puppet = Some((new, now));
        }
    }

    fn send_duel(&mut self, now: Instant) {
        let new = self.duels.now().map(duel);
        let same = |old: &Option<Duel>| duel::same_but_time(old.as_ref(), new.as_ref());
        if self.duel.as_ref().is_none_or(|(old, at)| !same(old) || now >= *at + REPEAT) {
            self.send(&ToScreen::Duel(new.clone()));
            self.duel = Some((new, now));
        }
    }

    /// Everything that isn't in the view.
    fn send_the_rest(&mut self, now: Instant) {
        let is_due = |at: Option<Instant>| at.is_none_or(|at| now >= at + REPEAT);
        if let Some(now_yours) = self.yours.as_ref().filter(|_| is_due(self.yours_at)) {
            let yours = ToScreen::Yours(now_yours.yours.clone());
            let splits = now_yours.splits.clone().map(ToScreen::Splits);
            self.yours_at = Some(now);
            self.send(&yours);
            splits.iter().for_each(|splits| self.send(splits));
        }
        if let Some(library) = self.famous.as_ref().filter(|_| is_due(self.famous_at)) {
            let messages =
                [ToScreen::Famous(library.famous.clone()), ToScreen::Notice(sentences(&library.notice))];
            self.famous_at = Some(now);
            messages.iter().for_each(|m| self.send(m));
        }
        if is_due(Some(self.tables_at)) {
            self.send_tables(now);
        }
        if is_due(self.wifi_at) {
            self.wifi_at = Some(now);
            let now = self.wifi.as_ref().map(|status| wifi(&status.borrow()));
            self.send(&ToScreen::Wifi(now));
        }
        if is_due(self.gadgets_at) {
            self.gadgets_at = Some(now);
            let gadgets = self.gadgets.borrow().clone();
            self.send(&ToScreen::Gadgets(gadgets));
        }
        if is_due(self.facts_at) {
            self.facts_at = Some(now);
            self.find_facts();
        }
        if let Some(facts) = &self.facts {
            let new = health(&self.machine.snapshot(), facts, &self.about.version);
            let old = self.health.as_ref();
            if old.is_none_or(|(old, at)| now >= *at + if *old == new { REPEAT } else { LONGEST_GAP }) {
                self.send(&ToScreen::Health(new.clone()));
                self.health = Some((new, now));
            }
        }
    }

    fn find_facts(&self) {
        let (vitals, data) = (self.about.vitals, self.about.data.clone());
        self.ask_store("work", move |store| {
            let (runs, turns) = store.work()?;
            Ok(News::Facts(Facts {
                temperature_c: vitals.temperature_c(),
                low_power: vitals.power_warning(),
                free_bytes: vitals.free_bytes(&data),
                runs,
                turns,
            }))
        });
    }

    fn look(&self, now: &Snapshot) -> View {
        let pattern = |id: &str| self.memory.lists.pattern(id);
        let library = self.memory.library.borrow();
        let played = library.played.as_ref();
        let turning = self.turning.filter(|(id, _)| now.run.as_ref().is_some_and(|r| r.id == *id));
        view(
            now,
            &Extras {
                statistics: &self.statistics,
                tips: now.machine.tips,
                pattern: &pattern,
                mock: self.about.mock,
                clock: (self.about.time_of_day)(),
                race: self.races.now(),
                turning_ms: turning.map(|(_, since)| since.elapsed().as_millis() as u32),
                place: now.run.as_ref().and_then(|r| famous::place_of(played, &r.action)),
            },
        )
    }

    // ---- From the machine ----

    /// `None` if some were missed.
    fn on_event(&mut self, event: Option<Event>) {
        self.changed = true;
        self.note_turning();
        match event {
            // Each finished step is one, and says nothing else.
            Some(Event::StepDone { .. }) => return,
            Some(Event::RunEnded(_)) => self.count_solves(),
            Some(Event::Settings(_)) => {
                self.check_speeds();
                self.find_takes();
            }
            None => {
                self.count_solves();
                self.check_speeds();
            }
            Some(_) => {}
        }
        self.idle = is_idle(&self.machine.snapshot());
    }

    /// The clock of a solve that is repeated begins with its first turn.
    fn note_turning(&mut self) {
        let now = self.machine.snapshot();
        let run = now
            .run
            .as_ref()
            .filter(|r| matches!(r.action, Action::Repeat { .. } | Action::SolveIn { .. }) && !r.preparing);
        if let Some(id) = run.filter(|r| r.stage == Stage::Turn).map(|r| r.id)
            && self.turning.is_none_or(|(old, _)| old != id)
        {
            self.turning = Some((id, Instant::now()));
        }
    }

    fn read_famous(&mut self) {
        if self.reading_famous.is_some() {
            self.reading_famous = Some(true);
            return;
        }
        self.reading_famous = Some(false);
        let shelves = self.about.famous.clone();
        let mut page = self.memory.library.borrow().page.clone();
        self.ask_store("library", move |_| {
            let mut read = || {
                let library = shelves.library()?;
                page.settle(&library);
                let solve = page.id.as_ref().map(|id| shelves.one(id)).transpose()?.flatten();
                Ok::<_, twist_machine::store::StoreError>((page.clone(), famous::read(library, &page, solve)))
            };
            let read = read().inspect_err(|e| tracing::warn!("the library couldn't be read: {e}"));
            Ok(News::Famous(read.ok().map(Box::new)))
        });
    }

    fn on_famous(&mut self, read: Option<Box<(Page, famous::Now)>>) {
        if self.reading_famous.take() == Some(true) {
            self.read_famous();
        }
        let Some((page, mut now)) = read.map(|read| *read) else { return };
        // Only so that the page is the same next time. Nobody else has to hear of it.
        self.memory.library_page(page);
        if self.memory.lists.change_groups(std::mem::take(&mut now.groups)) {
            self.send_table(List::Groups);
        }
        if self.memory.lists.change_solves(std::mem::take(&mut now.solves)) {
            self.send_table(List::Solves);
        }
        let known = self.famous.as_ref().and_then(|f| f.famous.solve.as_ref());
        if let Some(new) = &mut now.famous.solve {
            new.takes_ms = known.filter(|old| old.number == new.number).and_then(|old| old.takes_ms);
        }
        self.famous = Some(Box::new(now));
        self.famous_at = None;
        self.changed = true;
        self.find_takes();
    }

    /// How long the machine would take for the chosen solve, with these tips at this speed.
    fn find_takes(&self) {
        let Some(solve) = self.famous.as_ref().and_then(|f| f.all.clone()) else { return };
        if solve.turns.is_empty() || solve.scramble.is_none() {
            return;
        }
        let (machine, news) = (self.machine.clone(), self.news.clone());
        tokio::spawn(async move {
            let times = play::times(&machine, &solve).await;
            let takes = times.ok().filter(|t| t.watch.limited).map(|t| t.watch.ms);
            drop(news.send(News::Takes(famous::number(&solve.summary.id), takes)));
        });
    }

    fn check_speeds(&mut self) {
        if self.memory.lists.check_speeds(self.machine) {
            self.send_table(List::Speeds);
        }
    }

    fn count_solves(&self) {
        self.ask_store("statistics", |store| Ok(News::Statistics(store.statistics()?)));
    }

    /// One reading at a time, or an older one could come last and stay.
    fn read_yours(&mut self) {
        if self.reading_yours.is_some() {
            self.reading_yours = Some(true);
            return;
        }
        self.reading_yours = Some(false);
        let version = *self.times.borrow();
        let made = practice::made(&self.machine.snapshot());
        let picked = self.memory.library.borrow().picked;
        self.ask_store("times by hand", move |store| {
            let read = yours::read(store, version, made.as_ref(), picked)
                .inspect_err(|e| tracing::warn!("the times couldn't be read: {e}"));
            Ok(News::Yours(read.ok().map(Box::new)))
        });
    }

    /// The answer comes as news.
    fn ask_store(
        &self,
        what: &'static str,
        ask: impl FnOnce(&SqliteStore) -> twist_machine::store::Result<News> + Send + 'static,
    ) {
        let (store, news) = (self.store.clone(), self.news.clone());
        tokio::task::spawn_blocking(move || match ask(&store) {
            Ok(found) => drop(news.send(found)),
            Err(e) => tracing::warn!("the {what} for the touchscreen couldn't be read: {e}"),
        });
    }

    fn on_news(&mut self, news: News) {
        match news {
            News::Answer(to, result) => {
                let refused = result.err().map(|p| refusal(&p));
                self.send(&ToScreen::Answer { to, refused });
            }
            News::Statistics(statistics) => {
                self.statistics = statistics;
                self.changed = true;
            }
            News::Yours(yours) => {
                if self.reading_yours.take() == Some(true) {
                    self.read_yours();
                }
                let Some(mut yours) = yours else { return };
                if self.memory.lists.change_times(yours.times) {
                    self.send_table(List::Times);
                }
                if self.memory.lists.change_sessions(std::mem::take(&mut yours.sessions)) {
                    self.send_table(List::Sessions);
                }
                if self.memory.lists.change_cases(practice::cases(&yours.choice)) {
                    self.send_table(List::Cases);
                }
                self.yours = Some(yours);
                self.yours_at = None;
                self.changed = true;
            }
            News::Rows(rows) => {
                if rows.revision == self.memory.lists.table(List::Times).revision {
                    self.send(&ToScreen::Rows(*rows));
                }
            }
            News::Facts(facts) => self.facts = Some(facts),
            News::Famous(read) => self.on_famous(read),
            News::Takes(number, takes) => {
                let solve = self.famous.as_mut().and_then(|f| f.famous.solve.as_mut());
                if let Some(solve) = solve.filter(|s| s.number == number && s.takes_ms != takes) {
                    solve.takes_ms = takes;
                    (self.famous_at, self.changed) = (None, true);
                }
            }
            News::Program(program) => self.on_program(program),
        }
    }

    // ---- From the screen ----

    fn hear(&mut self, byte: u8) {
        match self.decoder.push::<FromScreen>(byte) {
            None => {}
            Some(Ok(frame)) => self.on_message(frame.seq, frame.message),
            // A wire with nothing at its end picks up noise all the time.
            Some(Err(_)) if self.screen.is_none() => {}
            Some(Err(e)) => {
                self.damaged += 1;
                let now = Instant::now();
                if self.noted_at.is_none_or(|at| now >= at + NOTE_EVERY) {
                    self.noted_at = Some(now);
                    tracing::warn!(
                        "The wire to the touchscreen damages messages: {} so far ({e:?}).",
                        self.damaged
                    );
                }
            }
        }
    }

    fn on_message(&mut self, seq: u16, message: FromScreen) {
        let now = Instant::now();
        self.heard_at = now;
        if let FromScreen::Hello { protocol, version, chip } = message {
            return self.on_hello(now, protocol == PROTOCOL_VERSION, version.as_str().into(), chip);
        }
        let Some(screen) = &self.screen else {
            if self.greeted_at.is_none_or(|at| now >= at + LONGEST_GAP) && self.out.is_empty() {
                self.greet();
            }
            return;
        };
        match message {
            FromScreen::Update { next } => {
                let outcome = self.update.as_mut().and_then(|u| u.answered(next));
                self.end_update(outcome);
            }
            _ if !screen.matches => {}
            FromScreen::Stop => self.requests.stop.notify_one(),
            FromScreen::Choose(choice) => {
                let job = match choice {
                    Choice::Solve => Ok(Job::Choose(Action::Solve)),
                    Choice::Scramble => Ok(Job::Choose(Action::Scramble { cube: None })),
                    Choice::Next => Ok(Job::Use(Used::Timer)),
                    Choice::Race => Ok(Job::Use(Used::Race)),
                    Choice::Practice(set) => Ok(Job::Use(Used::Practice { set: set_of(set) })),
                    Choice::SolveUpTo(stop) => Ok(Job::Use(Used::Part { stage: stage_of(stop) })),
                    Choice::Again => Ok(Job::Again),
                    Choice::Puppet => Ok(Job::Use(Used::Puppet)),
                    Choice::OtherCube => Ok(Job::OtherCube),
                    Choice::Duel => Ok(Job::Use(Used::Duel)),
                    Choice::SecondCube => Ok(Job::SecondCube),
                    Choice::Play(how, number) => Ok(Job::Play(how, number)),
                    Choice::Beat(number) => Ok(Job::Beat(number)),
                    Choice::Yourself(pace, id) => {
                        let pace = match pace {
                            Pace::Real => RepeatPace::Real,
                            Pace::Slow => RepeatPace::Quarter,
                            Pace::Double => RepeatPace::Double,
                        };
                        Ok(Job::Yourself(pace, id.into()))
                    }
                    Choice::Surprise => Ok(Job::Use(Used::Surprise)),
                    Choice::Pattern(pick) => {
                        self.picked(List::Patterns, pick).map(|id| Job::Use(Used::Pattern { id }))
                    }
                };
                self.on_tap(now, seq, job);
            }
            FromScreen::ByHand { number, ms, ago_ms, side } => {
                let job = if BELIEVABLE_MS.contains(&ms) {
                    Ok(Job::ByHand { number, ms, ago_ms, side })
                } else {
                    Err(problem("bad_request", "That time can't be right.", "Solve the cube once more."))
                };
                self.on_tap(now, seq, job);
            }
            FromScreen::Keep { id, keep } => self.on_tap(now, seq, Ok(Job::Keep { id, keep })),
            FromScreen::SetSpeed(pick) => {
                let job = self.picked(List::Speeds, pick).map(|name| Job::Set(PROFILE, json!(name)));
                self.on_tap(now, seq, job);
            }
            FromScreen::SetSession(pick) => {
                let picked = self.picked(List::Sessions, pick);
                self.on_tap(now, seq, picked.map(|key| Job::Session(key.parse().ok())));
            }
            FromScreen::SetPractice(set) => {
                self.on_tap(now, seq, Ok(Job::Practice(Change::Set(set_of(set)))));
            }
            FromScreen::PickCase(pick) => {
                let picked = self.picked(List::Cases, pick);
                self.on_tap(now, seq, picked.map(|key| Job::Practice(Change::Case(key))));
            }
            FromScreen::ClearCases => self.on_tap(now, seq, Ok(Job::Practice(Change::Clear))),
            FromScreen::LookBy(way) => self.on_tap(now, seq, Ok(Job::Look(famous::Change::By(way)))),
            FromScreen::PickGroup(pick) => {
                let picked = self.picked(List::Groups, pick).map(famous::Change::Group);
                self.on_tap(now, seq, picked.map(Job::Look));
            }
            FromScreen::PickSolve(pick) => {
                let picked = self.picked(List::Solves, pick).map(famous::Change::Solve);
                self.on_tap(now, seq, picked.map(Job::Look));
            }
            FromScreen::SetRace { level, two_cubes } => {
                self.on_tap(now, seq, Ok(Job::SetRace(RaceChoice { level, two_cubes })));
            }
            FromScreen::Skip => {
                let races = self.races.clone();
                tokio::spawn(async move { races.skip().await });
            }
            // Nothing comes before this. The machine may wait for it.
            FromScreen::Clock { running, ago_ms, side } => {
                let ago = Duration::from_millis(ago_ms.into());
                let clock = if running { PersonClock::Started { ago } } else { PersonClock::Stopped };
                match side {
                    Some(side) => self.duels.clock(ClockId::Screen(side.into()), clock),
                    None => self.races.clock(TimeSource::Touchscreen, clock),
                }
            }
            FromScreen::LeaveDuel => self.on_tap(now, seq, Ok(Job::LeaveDuel)),
            FromScreen::PickTime(id) => self.on_tap(now, seq, Ok(Job::PickTime(id.into()))),
            FromScreen::UseOwnNet => self.on_tap(now, seq, Ok(Job::UseOwnNet)),
            FromScreen::PickAny => self.on_tap(now, seq, Ok(Job::Look(famous::Change::Any))),
            FromScreen::NewSession => self.on_tap(now, seq, Ok(Job::Session(None))),
            FromScreen::Want { list, revision, from } => self.on_want(now, list, revision, from),
            FromScreen::Heartbeat | FromScreen::Hello { .. } => {}
        }
    }

    fn picked(&self, list: List, pick: Pick) -> Result<String, Problem> {
        let found = self.memory.lists.picked(list, pick.revision, pick.index);
        found.map(String::from).ok_or_else(|| {
            problem("not_found", "That list has changed in the meantime.", "Look at it again, then pick.")
        })
    }

    fn on_want(&mut self, now: Instant, list: List, revision: u16, from: u16) {
        if !self.wants.take(now) {
            // It asks again soon.
            return;
        }
        if revision != self.memory.lists.table(list).revision {
            return self.send_table(list);
        }
        if let Some(rows) = self.memory.lists.rows(list, from) {
            return self.send(&ToScreen::Rows(rows));
        }
        let session = self.memory.lists.session();
        self.ask_store("times by hand", move |store| {
            Ok(News::Rows(Box::new(lists::times(store, session, revision, from)?)))
        });
    }

    fn on_tap(&mut self, now: Instant, seq: u16, job: Result<Job, Problem>) {
        if !self.taps.take(now) {
            return;
        }
        match job {
            Ok(job) => self.ask(job, Some(seq)),
            Err(p) => self.on_news(News::Answer(seq, Err(p))),
        }
    }

    /// Without an answer the screen says that it didn't work, so a full queue needs none.
    fn ask(&self, job: Job, seq: Option<u16>) {
        let reply = seq.map(|seq| (seq, self.news.clone()));
        let _ = self.requests.jobs.try_send(Request { job, reply });
    }

    fn on_hello(&mut self, now: Instant, matches: bool, version: String, chip: u16) {
        let is_known = self.screen.is_some();
        if is_known && self.greeted_at.is_some_and(|at| now < at + GREETING_GAP) {
            return;
        }
        // One that waits for the end of its update keeps greeting.
        let same = self.screen.as_ref().is_some_and(|s| s.version == version && s.chip == chip);
        if !same {
            let noted = &mut self.memory.noted_at;
            if noted.is_none_or(|at| now >= at + CONNECTED_EVERY) {
                *noted = Some(now);
                tracing::info!("The touchscreen is connected, with version {version}.");
            }
            self.update = None;
        }
        // The tips or the profiles may have changed while there was no screen.
        self.check_speeds();
        self.screen = Some(Screen { version, chip, matches });
        self.greet();
        if matches {
            let mut url = heapless::String::new();
            if url.push_str(&self.about.url).is_ok() {
                self.send(&ToScreen::Address { url });
            }
            self.send_tables(now);
            self.view = None;
            self.health = None;
            self.practice = None;
            self.again = None;
            self.shown = None;
            self.contest = None;
            self.clock = None;
            self.puppet = None;
            self.duel = None;
            self.yourself = None;
            self.wifi_at = None;
            self.famous_at = None;
            self.read_famous();
            self.gadgets_at = None;
            self.count_solves();
            self.read_yours();
        }
        if !same {
            self.look_for_program(chip);
        }
        self.tell();
    }

    fn tell(&self) {
        let info = self.screen.as_ref().map(|s| ScreenInfo {
            version: s.version.clone(),
            matches: s.matches,
            updating: self.update.as_ref().filter(|u| u.has_begun()).map(Update::progress),
        });
        self.told.send_replace(info);
    }

    // ---- A new program for the screen ----

    fn look_for_program(&self, chip: u16) {
        let Some(folder) = self.about.programs.clone().filter(|_| chip != 0) else { return };
        let news = self.news.clone();
        tokio::task::spawn_blocking(move || drop(news.send(News::Program(Program::find(&folder, chip)))));
    }

    fn on_program(&mut self, program: Option<Program>) {
        let Some((screen, program)) = self.screen.as_ref().zip(program) else { return };
        if self.update.is_some() || program.version == screen.version {
            return;
        }
        if self.memory.tries.get(&program.version).is_some_and(|n| *n >= MOST_TRIES) {
            return;
        }
        self.update = Some(Update::new(Arc::new(program)));
    }

    /// Says when to look again.
    fn go_on_updating(&mut self, now: Instant) -> Option<Instant> {
        let outcome = self.update.as_mut()?.overdue(now);
        self.end_update(outcome);
        let update = self.update.as_mut()?;
        if now < self.update_at {
            return Some(self.update_at);
        }
        if self.idle && self.out.is_empty() {
            let begins = !update.has_begun();
            if let Some(message) = update.next(now) {
                if begins {
                    let version = update.program.version.clone();
                    tracing::info!("Sending version {version} to the touchscreen.");
                    *self.memory.tries.entry(version).or_default() += 1;
                }
                self.send(&message);
                self.tell();
            }
        }
        self.update.as_ref()?.deadline()
    }

    fn end_update(&mut self, outcome: Option<Outcome>) {
        let Some(update) = self.update.take_if(|_| outcome.is_some()) else { return };
        let version = &update.program.version;
        if outcome == Some(Outcome::Done) {
            tracing::info!("The touchscreen has version {version}, and restarts with it.");
            // It introduces itself again. Until then it's the one from before.
            self.screen = None;
            self.update_at = Instant::now() + NEXT_TRY;
        } else if self.memory.tries.get(version).is_some_and(|n| *n >= MOST_TRIES) {
            tracing::warn!("The touchscreen didn't take version {version}. It keeps the one that it has.");
        } else {
            tracing::info!("Sending version {version} to the touchscreen was cut short.");
            self.update_at = Instant::now() + NEXT_TRY;
            self.update = Some(Update::new(update.program.clone()));
        }
        self.tell();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_cube_counts_more_than_one_that_waits() {
        let clock = |phase, ms| SmartClock {
            id: "A".into(),
            phase,
            ms,
            unsure_ms: 0,
            time: None,
            splits: Vec::new(),
            turns: 0,
        };
        use SmartClockPhase::{Ready, Running, Stopped};
        assert_eq!(cube_clock(&[]), CubeClock::Off);
        assert_eq!(cube_clock(&[clock(Stopped, 9)]), CubeClock::Off);
        assert_eq!(cube_clock(&[clock(Stopped, 9), clock(Ready, 0)]), CubeClock::Ready);
        assert_eq!(cube_clock(&[clock(Ready, 0), clock(Running, 7)]), CubeClock::Running { ms: 7 });
    }
}
