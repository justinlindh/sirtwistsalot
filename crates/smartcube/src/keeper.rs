//! Looks after the connections: finds the cubes it knows whenever one wakes up, takes a new one if it's the
//! only one near, and comes back after a loss.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep_until, timeout};
use twist_cube::Cube;

use crate::Address;
use crate::radio::{Found, Link, Radio, RadioError};
use crate::session::{Report, Session, Timing};

/// Looking takes the radio away from everything else, so it's done in turns with resting.
const LOOK: Duration = Duration::from_secs(2);
const REST: Duration = Duration::from_secs(1);
/// With a cube connected, another one can wait a little.
const REST_CONNECTED: Duration = Duration::from_secs(4);
/// While a cube is being turned, the radio belongs to it alone.
const STILL: Duration = Duration::from_secs(10);
/// How often to see if there is a radio by now.
const NO_RADIO: Duration = Duration::from_secs(5);
/// Longer than any radio may take.
const CONNECT: Duration = Duration::from_secs(30);
/// How long a cube counts as near after it was last heard.
const NEAR: Duration = Duration::from_secs(12);
/// How long it stays in the list to choose from.
const LISTED: Duration = Duration::from_secs(60);
/// A weaker signal than this comes from another room.
const WEAKEST: i16 = -80;
const FIRST_RETRY: Duration = Duration::from_secs(2);
const LAST_RETRY: Duration = Duration::from_secs(30);
/// Before trying something again that turned out to be no cube of a known kind.
const UNKNOWN_RETRY: Duration = Duration::from_secs(600);
/// A connection that has said nothing understandable by then is of no use.
const FIRST_WORD: Duration = Duration::from_secs(10);
/// A cube that was lost after so long without a turn has fallen asleep.
const ASLEEP: Duration = Duration::from_secs(30);

/// A cube that isn't turned for so long is let go, to spare its battery and so that a phone can have it.
const IDLE: Duration = Duration::from_secs(5 * 60);
/// How soon to ask again, if it's in use without being turned.
const IDLE_IN_USE: Duration = Duration::from_secs(10);
/// A cube that was let go stays awake for a while. If so many searches in a row haven't heard it, it was asleep,
/// and only a turn can have woken it.
const SILENT_LOOKS: u32 = 3;
/// Without such a silence, a short look at the cube tells if it was turned. Each one waits twice as long as the
/// one before, since it may keep the cube awake.
const FIRST_PEEK: Duration = Duration::from_secs(30);
const LAST_PEEK: Duration = Duration::from_secs(8 * 60);
/// How long such a look waits for a turn.
const PEEK: Duration = Duration::from_secs(2);

/// News that may wait for whoever reads it.
const NEWS: usize = 256;

/// A cube that was taken before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub address: Address,
    /// It's only taken again if somebody picks it.
    pub forgotten: bool,
}

/// Why a cube is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Asleep,
    /// Out of reach, or the connection broke.
    Lost,
    /// Nobody has turned it for a while, so the machine let go of it. It comes back with the next turn.
    LetGo,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// Whether there is Bluetooth at all.
    Radio(bool),
    /// Cubes that are awake and that somebody has to choose from. Said whenever the list changes.
    Nearby(Vec<Found>),
    /// The cube has said how it is. From now on it's a known one.
    Connected {
        address: Address,
        name: String,
    },
    Report {
        address: Address,
        report: Report,
        heard: Instant,
    },
    /// Of a connection that ends now, if there was anything to measure.
    Timing {
        address: Address,
        timing: Timing,
    },
    Gone {
        address: Address,
        why: Why,
    },
}

enum Order {
    Take(Address),
    Forget(Address),
    Close,
}

/// Stops everything when it is dropped.
pub struct Keeper {
    orders: mpsc::Sender<Order>,
    in_use: Arc<Mutex<HashSet<Address>>>,
    watched: watch::Sender<HashSet<Address>>,
    only: Arc<Mutex<Option<Address>>>,
}

impl Keeper {
    /// Must be called inside a Tokio runtime.
    pub fn start(radio: Arc<dyn Radio>, known: Vec<Known>) -> (Self, mpsc::Receiver<News>) {
        let (orders, inbox) = mpsc::channel(16);
        let (news, outbox) = mpsc::channel(NEWS);
        let work = Work {
            radio,
            news,
            known: known.into_iter().map(|k| (k.address, k.forgotten)).collect(),
            strangers: HashMap::new(),
            let_go: HashMap::new(),
            in_use: Arc::default(),
            watched: watch::Sender::default(),
            only: Arc::default(),
            trouble: HashMap::new(),
            links: JoinSet::new(),
            open: HashMap::new(),
            last_turn: Arc::default(),
            has_radio: None,
            listed: Vec::new(),
        };
        let (in_use, watched, only) = (work.in_use.clone(), work.watched.clone(), work.only.clone());
        tokio::spawn(work.run(inbox));
        (Keeper { orders, in_use, watched, only }, outbox)
    }

    /// Connects to one from the list, now and from now on.
    pub async fn take(&self, address: Address) {
        let _ = self.orders.send(Order::Take(address)).await;
    }

    /// Lets go of a cube, and never takes it by itself again.
    pub async fn forget(&self, address: Address) {
        let _ = self.orders.send(Order::Forget(address)).await;
    }

    /// These are kept, even if nobody turns them.
    pub fn in_use(&self, cubes: HashSet<Address>) {
        *lock(&self.in_use) = cubes;
    }

    /// Somebody's time may depend on every turn of these. See [`Session::watch`].
    pub fn watch(&self, cubes: HashSet<Address>) {
        self.watched.send_if_modified(|old| {
            let changed = *old != cubes;
            *old = cubes;
            changed
        });
    }

    /// While this cube is connected, the radio belongs to it alone, also in a pause.
    pub fn only(&self, cube: Option<Address>) {
        *lock(&self.only) = cube;
    }

    /// Ends every connection. The news ends once that is done.
    pub async fn close(&self) {
        let _ = self.orders.send(Order::Close).await;
    }
}

struct Stranger {
    found: Found,
    last: Instant,
}

/// A cube that wasn't turned for a while.
struct LetGo {
    /// As it was then.
    cube: Cube,
    /// Searches in a row that haven't heard it.
    silent: u32,
    heard: bool,
    /// When to see if it was turned, and how long to wait after that.
    peek: Instant,
    wait: Duration,
}

struct Trouble {
    until: Instant,
    wait: Duration,
}

struct Work {
    radio: Arc<dyn Radio>,
    news: mpsc::Sender<News>,
    /// Each with whether it was forgotten.
    known: HashMap<Address, bool>,
    /// Those that are neither known nor connected, and the forgotten ones.
    strangers: HashMap<Address, Stranger>,
    /// Known cubes that are free for others until somebody turns them.
    let_go: HashMap<Address, LetGo>,
    in_use: Arc<Mutex<HashSet<Address>>>,
    watched: watch::Sender<HashSet<Address>>,
    only: Arc<Mutex<Option<Address>>>,
    /// Cubes that couldn't be connected to lately.
    trouble: HashMap<Address, Trouble>,
    /// Each ends with its cube, if that was let go.
    links: JoinSet<(Address, Option<Cube>)>,
    /// Dropping the sender ends the connection.
    open: HashMap<Address, mpsc::Sender<()>>,
    last_turn: Arc<Mutex<Option<Instant>>>,
    has_radio: Option<bool>,
    listed: Vec<Found>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// What ended a moment of looking.
enum Seen {
    Order(Option<Order>),
    /// Worth connecting to at once.
    Cube(Found),
    Nothing,
    Error(RadioError),
}

impl Work {
    async fn run(mut self, mut orders: mpsc::Receiver<Order>) {
        let mut next = Instant::now();
        loop {
            let seen = tokio::select! {
                order = orders.recv() => Seen::Order(order),
                Some(ended) = self.links.join_next() => {
                    if let Ok((address, idle)) = ended {
                        self.open.remove(&address);
                        if let Some(cube) = idle {
                            let (peek, wait) = (Instant::now() + FIRST_PEEK, FIRST_PEEK);
                            let one = LetGo { cube, silent: 0, heard: false, peek, wait };
                            self.let_go.insert(address, one);
                        }
                        // It may have been a short interruption.
                        next = next.min(Instant::now() + FIRST_RETRY);
                    }
                    continue;
                }
                () = sleep_until(next) => match self.still_until() {
                    Some(later) => {
                        next = later;
                        continue;
                    }
                    None => self.look(&mut orders).await,
                },
            };
            match seen {
                Seen::Order(None | Some(Order::Close)) => break,
                Seen::Order(Some(Order::Take(address))) => {
                    self.known.insert(address, false);
                    self.trouble.remove(&address);
                    self.let_go.remove(&address);
                    // Somebody is waiting for it, whatever the other cube does.
                    *lock(&self.last_turn) = None;
                    next = Instant::now();
                }
                Seen::Order(Some(Order::Forget(address))) => {
                    self.known.insert(address, true);
                    self.open.remove(&address);
                    self.let_go.remove(&address);
                }
                Seen::Cube(found) => {
                    self.connect(found).await;
                    next = Instant::now() + REST;
                }
                Seen::Nothing => {
                    self.radio_is(true).await;
                    self.count_silence();
                    let one = self.only_one_near();
                    self.list(one.as_ref()).await;
                    if let Some(found) = one {
                        self.connect(found).await;
                    }
                    next = Instant::now() + if self.open.is_empty() { REST } else { REST_CONNECTED };
                }
                Seen::Error(e) => {
                    // Anything else may work the next time.
                    if e == RadioError::Missing {
                        self.radio_is(false).await;
                    } else {
                        tracing::debug!("looking for smart cubes failed: {e}");
                    }
                    next = Instant::now() + NO_RADIO;
                }
            }
        }
        self.open.clear();
        while self.links.join_next().await.is_some() {}
    }

    async fn tell(&self, news: News) {
        let _ = self.news.send(news).await;
    }

    async fn radio_is(&mut self, there: bool) {
        if self.has_radio.replace(there) != Some(there) {
            self.tell(News::Radio(there)).await;
        }
    }

    /// When to look at the earliest, if a cube is being turned.
    fn still_until(&self) -> Option<Instant> {
        if lock(&self.only).is_some_and(|cube| self.open.contains_key(&cube)) {
            return Some(Instant::now() + REST);
        }
        let last = lock(&self.last_turn).filter(|_| !self.open.is_empty())?;
        Some(last + STILL).filter(|later| *later > Instant::now())
    }

    /// Returns early for a known cube, and leaves the radio free again.
    async fn look(&mut self, orders: &mut mpsc::Receiver<Order>) -> Seen {
        let radio = self.radio.clone();
        let (tx, mut rx) = mpsc::channel(16);
        let looking = radio.look(tx);
        tokio::pin!(looking);
        let end = Instant::now() + LOOK;
        loop {
            tokio::select! {
                e = &mut looking => return Seen::Error(e),
                Some(found) = rx.recv() => {
                    if self.heard(&found) {
                        return Seen::Cube(found);
                    }
                }
                order = orders.recv() => return Seen::Order(order),
                () = sleep_until(end) => return Seen::Nothing,
            }
        }
    }

    /// Whether to connect to it without waiting for others.
    fn heard(&mut self, found: &Found) -> bool {
        let now = Instant::now();
        if self.open.contains_key(&found.address) {
            return false;
        }
        if self.known.get(&found.address) == Some(&false) {
            if self.trouble.get(&found.address).is_some_and(|t| t.until > now) {
                return false;
            }
            let Some(free) = self.let_go.get_mut(&found.address) else { return true };
            free.heard = true;
            return free.silent >= SILENT_LOOKS || free.peek <= now;
        }
        if found.connected {
            // Another program has it.
            return false;
        }
        self.strangers.insert(found.address, Stranger { found: found.clone(), last: now });
        false
    }

    /// Only whole searches count, since one that ended early may have missed a cube.
    fn count_silence(&mut self) {
        for free in self.let_go.values_mut() {
            let heard = std::mem::take(&mut free.heard);
            // Once it was asleep, being heard is what brings it back.
            if free.silent < SILENT_LOOKS {
                free.silent = if heard { 0 } else { free.silent + 1 };
            }
        }
    }

    /// A new cube, if there is nothing else that somebody could mean.
    fn only_one_near(&self) -> Option<Found> {
        let now = Instant::now();
        if !self.open.is_empty() {
            return None;
        }
        let mut near = self
            .strangers
            .values()
            .filter(|s| s.last + NEAR > now && s.found.signal.is_none_or(|dbm| dbm >= WEAKEST));
        let one = near.next().filter(|_| near.next().is_none())?;
        let address = one.found.address;
        let wanted = !self.known.contains_key(&address);
        let ready = self.trouble.get(&address).is_none_or(|t| t.until <= now);
        (wanted && ready).then(|| one.found.clone())
    }

    async fn list(&mut self, taken: Option<&Found>) {
        let now = Instant::now();
        self.strangers.retain(|_, s| s.last + LISTED > now);
        let mut found: Vec<Found> = self.strangers.values().map(|s| s.found.clone()).collect();
        found.retain(|f| Some(f.address) != taken.map(|t| t.address));
        found.sort_by_key(|f| f.address);
        let addresses = |list: &[Found]| list.iter().map(|f| f.address).collect::<Vec<_>>();
        if addresses(&found) != addresses(&self.listed) {
            self.listed.clone_from(&found);
            self.tell(News::Nearby(found)).await;
        }
    }

    async fn connect(&mut self, cube: Found) {
        let result = timeout(CONNECT, self.radio.connect(&cube)).await.unwrap_or(Err(RadioError::Timeout));
        let link = match result {
            Ok(link) => link,
            Err(e) => {
                tracing::info!("connecting to the smart cube {} failed: {e}", cube.name);
                self.failed(cube.address, e == RadioError::Unknown);
                return;
            }
        };
        let (stop, stopped) = mpsc::channel(1);
        let (known, understood) = tokio::sync::oneshot::channel();
        let (address, name) = (cube.address, cube.name);
        // After it has slept, there is no doubt that somebody turned it.
        let unturned = self.let_go.get(&address).filter(|f| f.silent < SILENT_LOOKS).map(|f| f.cube);
        let follow = Follow {
            address,
            name: name.clone(),
            news: self.news.clone(),
            last_turn: self.last_turn.clone(),
            in_use: self.in_use.clone(),
            watched: self.watched.subscribe(),
            unturned,
            known: Some(known),
        };
        self.links.spawn(follow.run(link, stopped));
        match understood.await {
            Ok(Met::Used) => {
                self.known.insert(address, false);
                self.strangers.remove(&address);
                self.trouble.remove(&address);
                self.let_go.remove(&address);
                self.open.insert(address, stop);
                self.list(None).await;
            }
            Ok(Met::Unturned) => {
                self.trouble.remove(&address);
                if let Some(free) = self.let_go.get_mut(&address) {
                    free.wait = (free.wait * 2).min(LAST_PEEK);
                    free.peek = Instant::now() + free.wait;
                }
            }
            Err(_) => {
                tracing::info!("the smart cube {name} says nothing that makes sense");
                self.failed(address, true);
            }
        }
    }

    fn failed(&mut self, address: Address, unknown: bool) {
        let wait = match self.trouble.get(&address) {
            _ if unknown && self.known.get(&address) != Some(&false) => UNKNOWN_RETRY,
            Some(before) => (before.wait * 2).min(LAST_RETRY),
            None => FIRST_RETRY,
        };
        self.trouble.insert(address, Trouble { until: Instant::now() + wait, wait });
    }
}

/// What a new connection has found.
enum Met {
    Used,
    /// It's as it was when it was let go, and nobody is turning it.
    Unturned,
}

/// One connection, from its first packet to its last.
struct Follow {
    address: Address,
    name: String,
    news: mpsc::Sender<News>,
    last_turn: Arc<Mutex<Option<Instant>>>,
    in_use: Arc<Mutex<HashSet<Address>>>,
    watched: watch::Receiver<HashSet<Address>>,
    /// It was let go like this, and nobody is told of it before it has been turned.
    unturned: Option<Cube>,
    /// Told once the cube has said how it is. Dropped without a word if it never does.
    known: Option<tokio::sync::oneshot::Sender<Met>>,
}

impl Follow {
    /// From now on everybody hears of this cube.
    async fn announce(&mut self) {
        if let Some(known) = self.known.take() {
            let news = News::Connected { address: self.address, name: self.name.clone() };
            let _ = self.news.send(news).await;
            let _ = known.send(Met::Used);
        }
    }

    /// Gives back the cube if it was let go.
    async fn run(mut self, link: Link, mut stopped: mpsc::Receiver<()>) -> (Address, Option<Cube>) {
        let Link { generation, addresses, mut packets, commands, closed } = link;
        let began = Instant::now();
        let mut turned = began;
        let ms = |at: Instant| (at - began).as_millis() as u64;
        let mut session = Session::new(generation, &addresses, 0);
        let (mut goodbye, mut idle) = (false, false);
        let mut cube = None;
        let mut let_go = began + IDLE;
        let mut peek_end = None;
        // What came before the cube has said how it is.
        let mut early = Vec::new();
        'connection: loop {
            for packet in session.outgoing() {
                // The cube is asked again if this gets lost.
                let _ = commands.try_send(packet);
            }
            for report in session.reports() {
                let heard = Instant::now();
                match &report {
                    Report::Unreadable => break 'connection,
                    Report::Goodbye => {
                        goodbye = true;
                        break 'connection;
                    }
                    Report::Turned(t) => {
                        cube = Some(t.cube);
                        (turned, let_go) = (heard, heard + IDLE);
                        *lock(&self.last_turn) = Some(heard);
                        self.announce().await;
                    }
                    Report::Is(is) => {
                        cube = Some(*is);
                        // Without a turn that is known, there were some that aren't.
                        let_go = heard + IDLE;
                        if self.unturned == Some(*is) {
                            peek_end = Some(heard + PEEK);
                        } else {
                            self.announce().await;
                        }
                    }
                    Report::Held(_) | Report::Battery(_) => {}
                }
                early.push(report);
                if self.known.is_none() {
                    for report in early.drain(..) {
                        // The next one comes soon, and turns must never wait behind them.
                        if matches!(report, Report::Held(_)) && self.news.capacity() < NEWS / 2 {
                            continue;
                        }
                        let news = News::Report { address: self.address, report, heard };
                        let _ = self.news.send(news).await;
                    }
                }
            }
            session.watch(self.watched.borrow_and_update().contains(&self.address), ms(Instant::now()));
            let due = began + Duration::from_millis(session.due());
            tokio::select! {
                Ok(()) = self.watched.changed() => {}
                packet = packets.recv() => match packet {
                    Some(packet) => session.receive(&packet, ms(Instant::now())),
                    None => break,
                },
                () = sleep_until(due) => session.tick(ms(Instant::now())),
                _ = stopped.recv(), if self.known.is_none() => break,
                () = sleep_until(peek_end.unwrap_or(began + FIRST_WORD)), if self.known.is_some() => {
                    if let Some(known) = self.known.take_if(|_| peek_end.is_some()) {
                        // Nobody has heard of it, so nobody needs to hear that it's gone.
                        drop((packets, commands));
                        let _ = timeout(CONNECT, closed).await;
                        let _ = known.send(Met::Unturned);
                        return (self.address, None);
                    }
                    break;
                }
                () = sleep_until(let_go), if self.known.is_none() => {
                    if !lock(&self.in_use).contains(&self.address) {
                        idle = true;
                        break;
                    }
                    let_go = Instant::now() + IDLE_IN_USE;
                }
            }
        }
        // Ends the connection, if it's still there.
        drop((packets, commands));
        let _ = timeout(CONNECT, closed).await;
        if self.known.is_none() {
            let why = match (idle, goodbye || turned.elapsed() >= ASLEEP) {
                (true, _) => Why::LetGo,
                (false, true) => Why::Asleep,
                (false, false) => Why::Lost,
            };
            if let Some(timing) = session.timing() {
                let _ = self.news.send(News::Timing { address: self.address, timing }).await;
            }
            let _ = self.news.send(News::Gone { address: self.address, why }).await;
        }
        (self.address, cube.filter(|_| idle))
    }
}
