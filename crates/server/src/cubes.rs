//! Smart cubes: joins what they say with what the machine does and with what is stored about them.
//!
//! [`Cubes::events`] is the one stream that everything else about smart cubes builds on.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::time::{Instant, sleep_until, timeout};
use twist_api::{Action, Event as Page, Outcome, RunProgress, SmartCube, SmartCubeName, SmartCubes};
use twist_cube::{Cube, notation};
use twist_machine::Machine;
use twist_machine::orientation::Orientation;
use twist_smartcube::events::{Event, Follower, What};
use twist_smartcube::keeper::{Keeper, Known, News, Why};
use twist_smartcube::radio::{Found, Link, Radio, RadioError};
use twist_smartcube::session::Report;
use twist_smartcube::{Address, model};
use twist_types::Turn;

use crate::store::SqliteStore;
use crate::store::cubes::SavedCube;

/// Without a turn for so long, a solve is over.
const REST: Duration = Duration::from_millis(1500);
/// The machine and the cube in it don't tell of the last turn at the same moment.
const SETTLE: Duration = Duration::from_millis(400);
/// Movements of a held cube smaller than this aren't worth telling, as the cosine of half the angle.
const STILL: f32 = 0.99999;
const CLOSE: Duration = Duration::from_secs(4);

/// For a build or a computer without Bluetooth.
pub struct NoRadio;

#[async_trait]
impl Radio for NoRadio {
    async fn look(&self, _: mpsc::Sender<Found>) -> RadioError {
        RadioError::Missing
    }

    async fn connect(&self, _: &Found) -> Result<Link, RadioError> {
        Err(RadioError::Missing)
    }
}

/// The smart cubes, as the rest of the program sees them.
#[derive(Clone)]
pub struct Cubes(Arc<Shared>);

struct Shared {
    inner: Mutex<Inner>,
    /// One for each radio, so that no cube of one waits for a cube of the other.
    keepers: Vec<Keeper>,
    /// Which cubes each of these wants to have watched closely.
    watched: Mutex<HashMap<Watcher, HashSet<Address>>>,
    ended: watch::Receiver<bool>,
}

/// Who needs every turn of a cube at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Watcher {
    Clock,
    Puppet,
}

/// What one keeper has said.
#[derive(Default)]
struct Heard {
    radio: bool,
    nearby: Vec<Found>,
}

struct Inner {
    heard: Vec<Heard>,
    /// The connected ones. The one turned last comes first.
    followers: Vec<Follower>,
    saved: Vec<SavedCube>,
    /// What the pages were told last, apart from turns.
    told: SmartCubes,
    /// How each cube was held when the pages were told last.
    held: Vec<(Address, [f32; 4])>,
    pages: broadcast::Sender<Page>,
    events: broadcast::Sender<Event>,
    store: watch::Sender<Vec<SavedCube>>,
}

impl Cubes {
    /// Must be called inside a Tokio runtime. Whatever happens to the radio, the machine never notices.
    pub fn start(radios: Vec<Arc<dyn Radio>>, machine: Machine, store: Arc<SqliteStore>) -> Self {
        let saved = store.smart_cubes().unwrap_or_else(|e| {
            tracing::error!("reading the smart cubes failed: {e}");
            Vec::new()
        });
        let known: Vec<_> =
            saved.iter().map(|c| Known { address: c.address, forgotten: c.forgotten }).collect();
        let (gather, news) = mpsc::channel(1);
        let mut keepers = Vec::new();
        for (from, radio) in radios.into_iter().enumerate() {
            let (keeper, mut its_news) = Keeper::start(radio, known.clone());
            keepers.push(keeper);
            let gather = gather.clone();
            tokio::spawn(async move {
                while let Some(one) = its_news.recv().await {
                    if gather.send((from, one)).await.is_err() {
                        return;
                    }
                }
            });
        }
        let (to_store, changed) = watch::channel(saved.clone());
        tokio::spawn(keep(store, changed));
        let (end, ended) = watch::channel(false);
        let mut inner = Inner {
            heard: keepers.iter().map(|_| Heard::default()).collect(),
            followers: Vec::new(),
            saved,
            told: SmartCubes::default(),
            held: Vec::new(),
            pages: broadcast::channel(1024).0,
            events: broadcast::channel(1024).0,
            store: to_store,
        };
        inner.told = inner.describe();
        let cubes =
            Cubes(Arc::new(Shared { inner: Mutex::new(inner), keepers, watched: Mutex::default(), ended }));
        tokio::spawn(follow(Arc::downgrade(&cubes.0), machine, news, end));
        cubes
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.inner()
    }

    /// Everything about every cube, as it happens.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.inner().events.subscribe()
    }

    /// The state now, and every change for the web page from now on.
    pub fn subscribe(&self) -> (SmartCubes, broadcast::Receiver<Page>) {
        let inner = self.inner();
        (inner.describe(), inner.pages.subscribe())
    }

    pub fn describe(&self) -> SmartCubes {
        self.inner().describe()
    }

    /// Connects to a cube that somebody chose. False if there is no such cube.
    pub async fn take(&self, address: Address) -> bool {
        {
            let mut inner = self.inner();
            let near = inner.nearby().find(|f| f.address == address).map(|f| f.name.clone());
            if near.is_none() && !inner.saved.iter().any(|c| c.address == address) {
                return false;
            }
            inner.remember(address, near.as_deref(), false);
        }
        // Only one of them ever hears it.
        for keeper in &self.0.keepers {
            keeper.take(address).await;
        }
        true
    }

    /// Lets go of a cube until somebody chooses it again. False if there is no such cube.
    pub async fn forget(&self, address: Address) -> bool {
        {
            let mut inner = self.inner();
            if !inner.saved.iter().any(|c| c.address == address) {
                return false;
            }
            inner.remember(address, None, true);
            inner.tell_if_changed();
        }
        for keeper in &self.0.keepers {
            keeper.forget(address).await;
        }
        true
    }

    /// Somebody says that this cube is solved now. False if it isn't connected.
    pub fn solved(&self, address: Address, at: i64) -> bool {
        self.inner().with(address, |f| f.is_solved(at))
    }

    /// Turns of these cubes that get lost must be noticed soon.
    pub fn watch(&self, who: Watcher, cubes: HashSet<Address>) {
        let mut watched = self.0.watched.lock().unwrap_or_else(|e| e.into_inner());
        watched.insert(who, cubes);
        let all: HashSet<_> = watched.values().flatten().copied().collect();
        for keeper in &self.0.keepers {
            keeper.watch(all.clone());
        }
    }

    /// The radio looks for no other cube while this one is connected.
    pub fn only(&self, cube: Option<Address>) {
        self.0.keepers.iter().for_each(|k| k.only(cube));
    }

    /// The cube in somebody's hand, of several the one that was turned last, and what happens to it from now on.
    pub fn in_hand(&self) -> Option<(Address, Cube, broadcast::Receiver<Event>)> {
        let inner = self.inner();
        let mut hands = inner.followers.iter().filter(|f| !f.in_machine());
        let found = hands.find_map(|f| Some((f.address(), f.cube()?)));
        found.map(|(address, cube)| (address, cube, inner.events.subscribe()))
    }

    /// The connected cubes, as far as anybody knows how they are.
    pub fn now(&self) -> Vec<(Address, Cube, bool)> {
        let inner = self.inner();
        inner.followers.iter().filter_map(|f| Some((f.address(), f.cube()?, f.in_machine()))).collect()
    }

    /// Ends the connections, so that nothing holds on to the cubes after this program.
    pub async fn close(&self) {
        for keeper in &self.0.keepers {
            keeper.close().await;
        }
        let _ = timeout(CLOSE, self.0.ended.clone().wait_for(|ended| *ended)).await;
    }
}

impl Shared {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Writes the newest record, away from the turns.
async fn keep(store: Arc<SqliteStore>, mut changed: watch::Receiver<Vec<SavedCube>>) {
    while changed.changed().await.is_ok() {
        let (store, cubes) = (store.clone(), changed.borrow_and_update().clone());
        let result = tokio::task::spawn_blocking(move || store.save_smart_cubes(&cubes)).await;
        if let Ok(Err(e)) = result {
            tracing::error!("saving the smart cubes failed: {e}");
        }
    }
}

fn name_of(address: Address, name: &str) -> SmartCubeName {
    SmartCubeName { id: address.to_string(), model: model(name).into(), name: name.into() }
}

impl Inner {
    fn nearby(&self) -> impl Iterator<Item = &Found> {
        self.heard.iter().flat_map(|h| &h.nearby)
    }

    fn describe(&self) -> SmartCubes {
        let connected = |address: Address| self.followers.iter().any(|f| f.address() == address);
        SmartCubes {
            radio: self.heard.iter().any(|h| h.radio),
            connected: self
                .followers
                .iter()
                .filter_map(|f| {
                    Some(SmartCube {
                        id: f.address().to_string(),
                        model: model(f.name()).into(),
                        name: f.name().into(),
                        cube: f.cube()?.to_string(),
                        battery: f.battery(),
                        held: f.held(),
                        in_machine: f.in_machine(),
                    })
                })
                .collect(),
            known: self
                .saved
                .iter()
                .filter(|c| !c.forgotten && !connected(c.address))
                .map(|c| name_of(c.address, &c.name))
                .collect(),
            nearby: self.nearby().map(|f| name_of(f.address, &f.name)).collect(),
        }
    }

    /// Turns, and how a cube is held, have events of their own, so they don't count as a change here.
    fn tell_if_changed(&mut self) {
        let now = self.describe();
        let mut before = self.told.clone();
        for (old, new) in before.connected.iter_mut().zip(&now.connected) {
            old.cube.clone_from(&new.cube);
            old.held = new.held;
        }
        if before != now {
            self.told = now.clone();
            let _ = self.pages.send(Page::SmartCubes(now));
        }
    }

    fn save(&self) {
        self.store.send_if_modified(|stored| {
            let changed = *stored != self.saved;
            stored.clone_from(&self.saved);
            changed
        });
    }

    fn remember(&mut self, address: Address, name: Option<&str>, forgotten: bool) {
        match self.saved.iter_mut().find(|c| c.address == address) {
            Some(cube) => {
                cube.forgotten = forgotten;
                if let Some(name) = name {
                    cube.name = name.into();
                }
            }
            None => self.saved.push(SavedCube {
                address,
                name: name.unwrap_or_default().into(),
                forgotten,
                differences: Vec::new(),
            }),
        }
        self.save();
    }

    /// Lets one connected cube do something, and tells everybody what came of it. False if it isn't connected.
    fn with(&mut self, address: Address, act: impl FnOnce(&mut Follower) -> Vec<Event>) -> bool {
        let Some(i) = self.followers.iter().position(|f| f.address() == address) else { return false };
        let events = act(&mut self.followers[i]);
        self.tell(events);
        let differences = self.followers[i].differences();
        if let Some(saved) = self.saved.iter_mut().find(|c| c.address == address)
            && saved.differences != differences
        {
            saved.differences = differences.to_vec();
            tracing::info!("Corrected what the smart cube {} believes about itself.", saved.name);
            self.save();
        }
        if self.followers[i].take_turned() && i > 0 {
            // The page shows the one in use.
            let follower = self.followers.remove(i);
            self.followers.insert(0, follower);
        }
        self.tell_if_changed();
        true
    }

    fn each(&mut self, mut act: impl FnMut(&mut Follower) -> Vec<Event>) {
        let all: Vec<Address> = self.followers.iter().map(Follower::address).collect();
        for address in all {
            self.with(address, &mut act);
        }
    }

    fn tell(&mut self, events: Vec<Event>) {
        for event in events {
            let id = event.cube.to_string();
            let page = match &event.what {
                What::Turned(t) => {
                    Some(Page::SmartTurn { id, turn: t.turn.to_string(), cube: t.cube.to_string() })
                }
                What::Held(way) => self.moved(event.cube, *way).then_some(Page::SmartHeld { id, way: *way }),
                // Nothing about this cube is as it was told.
                What::Is(_) => {
                    self.told = SmartCubes::default();
                    None
                }
                _ => None,
            };
            // Nobody listening is fine.
            let _ = self.events.send(event);
            if let Some(page) = page {
                let _ = self.pages.send(page);
            }
        }
    }

    fn moved(&mut self, address: Address, way: [f32; 4]) -> bool {
        let Some((_, last)) = self.held.iter_mut().find(|(a, _)| *a == address) else {
            self.held.push((address, way));
            return true;
        };
        let along: f32 = last.iter().zip(way).map(|(a, b)| a * b).sum();
        if along.abs() > STILL {
            return false;
        }
        *last = way;
        true
    }

    /// `from` is the number of the keeper.
    fn hear(&mut self, from: usize, news: News, at: i64) {
        match news {
            News::Radio(there) => {
                let before = self.describe().radio;
                self.heard[from].radio = there;
                match self.describe().radio {
                    true if !before => tracing::info!("Looking for smart cubes."),
                    false => tracing::info!("There is no Bluetooth."),
                    true => {}
                }
            }
            News::Nearby(found) => self.heard[from].nearby = found,
            News::Connected { address, name } => {
                tracing::info!("The smart cube {name} is connected.");
                self.remember(address, Some(&name), false);
                let saved = self.saved.iter().find(|c| c.address == address);
                let differences = saved.map(|c| c.differences.clone()).unwrap_or_default();
                self.followers.retain(|f| f.address() != address);
                self.held.retain(|(a, _)| *a != address);
                self.followers.insert(0, Follower::new(address, name.clone(), differences));
                self.tell(vec![Event { cube: address, at, what: What::Connected { name } }]);
                // The page hears of it with its first state, which is on its way.
                return;
            }
            News::Report { address, report, .. } => {
                self.with(address, |f| f.hear(&report, at));
                return;
            }
            News::Timing { address, timing } => {
                let name = self.followers.iter().find(|f| f.address() == address).map(Follower::name);
                let [middle, high] = timing.later;
                let answer = timing.answer.map_or("?".into(), |ms| ms.to_string());
                tracing::info!(
                    "{} turns of the smart cube {}: a question and its answer took {answer} ms at best, so the \
                     quickest turn was on its way for about half of that. The others took {middle} ms longer in \
                     the middle, and {high} ms for 95 of 100.",
                    timing.turns,
                    name.unwrap_or_default()
                );
            }
            News::Gone { address, why } => {
                if let Some(i) = self.followers.iter().position(|f| f.address() == address) {
                    let gone = self.followers.remove(i);
                    let how = match why {
                        Why::Asleep => "has fallen asleep",
                        Why::Lost => "is out of reach",
                        Why::LetGo => "was let go until somebody turns it",
                    };
                    tracing::info!("The smart cube {} {how}.", gone.name());
                    self.tell(vec![Event { cube: address, at, what: What::Gone(why) }]);
                }
            }
        }
        self.tell_if_changed();
    }
}

/// What the machine is doing, as far as it concerns a cube inside.
#[derive(Default)]
struct Inside {
    run: Option<RunProgress>,
    /// A run is going on, or the rest between two of them.
    busy: bool,
    /// When to compare, and with what.
    look: Option<(Instant, Cube)>,
}

fn turns_of(step: &[String], lies: Orientation) -> Vec<Turn> {
    let parsed = step.iter().filter_map(|t| notation::parse(t).ok()).flat_map(|p| p.turns);
    parsed.map(|t| Turn::new(lies.color_at(t.face), t.amount)).collect()
}

impl Inside {
    fn hear(&mut self, event: &Page, machine: &Machine, inner: &mut Inner, at: i64) {
        let lies = || machine.snapshot().orientation.and_then(Orientation::from_api);
        match event {
            Page::Machine(status) if !status.inputs.loop_closed => {
                self.look = None;
                inner.each(|f| f.machine_opened(at));
            }
            // It copies the cube in the hand, which would seem to be the one inside.
            Page::Run(RunProgress { action: Action::Puppet, .. }) => {
                (self.run, self.look, self.busy) = (None, None, true);
            }
            Page::Run(run) => {
                if self.run.as_ref().is_none_or(|r| r.id != run.id) {
                    self.look = None;
                    inner.each(|f| {
                        f.machine_begins();
                        vec![]
                    });
                }
                self.run = Some(run.clone());
                self.busy = true;
            }
            Page::StepDone { step, .. } => {
                let plan = self.run.as_ref().and_then(|r| r.plan.as_ref());
                let done = plan.and_then(|p| p.steps.get((*step as usize).checked_sub(1)?));
                if let (Some(done), Some(lies)) = (done, lies()) {
                    let turns = turns_of(done, lies);
                    inner.each(|f| f.machine_turned(&turns, at));
                }
            }
            Page::RunEnded(summary) => {
                // The rest after a round begins with an event of its own.
                self.busy = false;
                if summary.outcome != Outcome::Done || matches!(summary.action, Action::Puppet) {
                    return;
                }
                let cube = machine.snapshot().cube.and_then(|c| c.parse().ok());
                if let (Some(cube), Some(lies)) = (cube, lies()) {
                    self.look = Some((Instant::now() + SETTLE, lies.unload(&cube)));
                }
            }
            _ => {}
        }
    }
}

async fn follow(
    shared: std::sync::Weak<Shared>,
    machine: Machine,
    mut news: mpsc::Receiver<(usize, News)>,
    end: watch::Sender<bool>,
) {
    let (_, mut machine_events) = machine.subscribe();
    let mut inside = Inside::default();
    let mut rest: Option<Instant> = None;
    let far = || Instant::now() + Duration::from_secs(3600);
    loop {
        let look = inside.look.as_ref().map(|(at, _)| *at);
        tokio::select! {
            biased;
            one = news.recv() => {
                let Some((from, one)) = one else { break };
                let Some(shared) = shared.upgrade() else { break };
                if matches!(one, News::Report { report: Report::Turned(_), .. }) {
                    rest = Some(Instant::now() + REST);
                }
                shared.inner().hear(from, one, machine.now());
            }
            event = machine_events.recv() => {
                let Some(shared) = shared.upgrade() else { break };
                match event {
                    Ok(event) => {
                        let mut inner = shared.inner();
                        inside.hear(&event, &machine, &mut inner, machine.now());
                        let used = inner.followers.iter().filter(|f| inside.busy && f.in_machine());
                        let used: HashSet<_> = used.map(Follower::address).collect();
                        for keeper in &shared.keepers {
                            keeper.in_use(used.clone());
                        }
                    }
                    // Without all steps there is nothing to compare.
                    Err(RecvError::Lagged(_)) => inside = Inside::default(),
                    Err(RecvError::Closed) => break,
                }
            }
            () = sleep_until(rest.unwrap_or_else(far)), if rest.is_some() => {
                rest = None;
                let Some(shared) = shared.upgrade() else { break };
                shared.inner().each(|f| f.rests(machine.now()));
            }
            () = sleep_until(look.unwrap_or_else(far)), if look.is_some() => {
                let Some(shared) = shared.upgrade() else { break };
                if let Some((_, cube)) = inside.look.take() {
                    shared.inner().each(|f| f.machine_saw(&cube, machine.now()));
                }
            }
        }
    }
    let _ = end.send(true);
}
