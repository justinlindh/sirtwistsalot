//! Decides what the radio does, so that the machine can always be reached.
//!
//! It keeps no memory of its own. What is saved is with the radio, and each round begins with a look at what
//! that is doing. So it doesn't matter when the program or the power ends.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::time::{Instant, sleep, timeout};
use twist_api::{Problem, WifiFailure, WifiLock, WifiNetwork, WifiNow};

use crate::radio::{Heard, JoinError, Link, Look, Own, Radio, Wish};
use crate::{OWN_NAME, words};

#[derive(Clone, Copy, Debug)]
pub struct Times {
    /// Without a network for this long, the machine opens its own.
    pub patience: Duration,
    /// The same where no network is known, so that there is nothing to wait for but a slow cable.
    pub nothing_known: Duration,
    /// The longest try to get into a network.
    pub limit: Duration,
    /// Between the wish to change the network and doing it, so that the page still gets its answer.
    pub farewell: Duration,
    /// How often the machine closes its own network to look for a known one.
    pub again: Duration,
    /// A device in the machine's own network that hasn't used the page for this long doesn't count. Phones
    /// join it by themselves once they know it, and would otherwise keep the machine from going back.
    pub idle: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Times {
            patience: Duration::from_secs(60),
            nothing_known: Duration::from_secs(15),
            limit: Duration::from_secs(30),
            farewell: Duration::from_secs(1),
            again: Duration::from_secs(4 * 60),
            idle: Duration::from_secs(10 * 60),
        }
    }
}

impl Times {
    /// For the mock, where nobody wants to wait.
    pub fn quick() -> Self {
        let real = Times::default();
        Times {
            patience: real.patience / 6,
            nothing_known: real.nothing_known / 3,
            limit: real.limit / 3,
            again: real.again / 6,
            ..real
        }
    }
}

const TICK: Duration = Duration::from_secs(2);
/// While there is nothing to do.
const SLOW_TICK: Duration = Duration::from_secs(15);
/// How often the networks nearby are looked for while a page shows them.
const FRESH: Duration = Duration::from_secs(15);
/// A page that shows them asks at least this often.
const WATCHED: Duration = Duration::from_secs(10);
/// A device in the machine's own network counts as gone when neither the radio nor the page has heard of it for
/// this long.
const QUIET: Duration = Duration::from_secs(60);
/// The radio should end a try by itself. This much later, it's taken to hang.
const GRACE: Duration = Duration::from_secs(10);
/// The program is often ready before the Wi-Fi is. That is worth no word.
const SILENCE: Duration = Duration::from_secs(60);

/// Everything there is to know.
#[derive(Clone, Debug)]
pub struct Status {
    pub now: WifiNow,
    pub cable: bool,
    pub ip: Option<String>,
    /// The strongest first, and each name once.
    pub nearby: Vec<WifiNetwork>,
    pub known: Vec<String>,
    pub failed: Option<WifiFailure>,
    /// The machine's own network, as soon as it's known.
    pub own: Option<Own>,
    /// It's open, or closed only for a moment to look for others.
    pub own_open: bool,
    /// Somebody wants it here.
    pub own_chosen: bool,
}

enum Order {
    Join(Wish, oneshot::Sender<()>),
    UseOwn(oneshot::Sender<()>),
    Forget(String, oneshot::Sender<Result<(), Problem>>),
}

/// What the page has done lately.
#[derive(Default)]
struct Visits {
    list_shown: Option<Instant>,
    used: Option<Instant>,
}

/// Looks after the Wi-Fi until the last one of these is gone.
#[derive(Clone)]
pub struct Keeper {
    status: watch::Receiver<Status>,
    orders: mpsc::Sender<Order>,
    visits: Arc<Mutex<Visits>>,
    nudge: Arc<Notify>,
}

fn lock(visits: &Mutex<Visits>) -> MutexGuard<'_, Visits> {
    visits.lock().unwrap_or_else(|e| e.into_inner())
}

impl Keeper {
    /// Must be called inside a Tokio runtime.
    pub fn start(radio: Arc<dyn Radio>, times: Times) -> Self {
        let first = Status {
            now: WifiNow::Alone,
            cable: false,
            ip: None,
            nearby: Vec::new(),
            known: Vec::new(),
            failed: None,
            own: None,
            own_open: false,
            own_chosen: false,
        };
        let (told, status) = watch::channel(first);
        let (orders, inbox) = mpsc::channel(1);
        let visits = Arc::<Mutex<Visits>>::default();
        let nudge = Arc::<Notify>::default();
        let task = Task {
            radio,
            times,
            told,
            visits: visits.clone(),
            alone_since: None,
            own_closed: false,
            opened: Instant::now(),
            searched: None,
            tidy: false,
            heard_of: Instant::now(),
        };
        tokio::spawn(task.run(inbox, nudge.clone()));
        Keeper { status, orders, visits, nudge }
    }

    pub fn status(&self) -> watch::Receiver<Status> {
        self.status.clone()
    }

    /// Somebody looks at the list, so it should be fresh.
    pub fn list_shown(&self) {
        lock(&self.visits).list_shown = Some(Instant::now());
        self.nudge.notify_one();
    }

    /// Somebody uses the page, whatever part of it.
    pub fn page_used(&self) {
        lock(&self.visits).used = Some(Instant::now());
    }

    /// Returns once the status tells of the new try, but before the machine leaves its present network. So the
    /// answer still gets out.
    pub async fn join(&self, wish: Wish) -> Result<(), Problem> {
        let wish = check(wish, &self.status.borrow())?;
        let (begun, wait) = oneshot::channel();
        self.orders.try_send(Order::Join(wish, begun)).map_err(|_| words::busy())?;
        // It ends without a word if there is nothing to do.
        let _ = wait.await;
        Ok(())
    }

    /// Opens the machine's own network, which then stays until somebody chooses another one. Returns like
    /// [`Keeper::join`].
    pub async fn use_own(&self) -> Result<(), Problem> {
        match self.status.borrow().now {
            WifiNow::Missing => return Err(words::missing()),
            WifiNow::Joining { .. } => return Err(words::busy()),
            _ => {}
        }
        let (begun, wait) = oneshot::channel();
        self.orders.try_send(Order::UseOwn(begun)).map_err(|_| words::busy())?;
        let _ = wait.await;
        Ok(())
    }

    pub async fn forget(&self, name: String) -> Result<(), Problem> {
        {
            let status = self.status.borrow();
            match &status.now {
                // Whoever asks for this would lose the machine. With a cable, nobody does.
                WifiNow::Joined { name: now, .. } if *now == name && !status.cable => {
                    return Err(words::in_use());
                }
                WifiNow::Joining { .. } => return Err(words::busy()),
                _ => {}
            }
        }
        let (reply, answer) = oneshot::channel();
        self.orders.try_send(Order::Forget(name, reply)).map_err(|_| words::busy())?;
        answer.await.unwrap_or_else(|_| Err(words::missing()))
    }
}

/// Finds what can be seen to go wrong without trying.
fn check(mut wish: Wish, status: &Status) -> Result<Wish, Problem> {
    match status.now {
        WifiNow::Missing => return Err(words::missing()),
        WifiNow::Joining { .. } => return Err(words::busy()),
        _ => {}
    }
    if wish.name.is_empty() || wish.name.len() > 32 || wish.name == OWN_NAME {
        return Err(words::bad_name());
    }
    let lock = status.nearby.iter().find(|n| n.name == wish.name).map(|n| n.lock);
    match (lock, &wish.password) {
        (Some(WifiLock::Other), _) => return Err(words::not_possible(&wish.name)),
        (Some(WifiLock::Open), _) => wish.password = None,
        (Some(WifiLock::Password), None) if !status.known.contains(&wish.name) => {
            return Err(words::needs_password(&wish.name));
        }
        (_, Some(password)) => {
            let text = &password.0;
            let is_key = text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit());
            let is_phrase =
                (8..=63).contains(&text.len()) && text.bytes().all(|b| (b' '..=b'~').contains(&b));
            if !is_key && !is_phrase {
                return Err(words::bad_password());
            }
        }
        _ => {}
    }
    Ok(wish)
}

/// How many of four bars this is. Also the order of the list, so that names don't jump about under a finger.
fn bars(strength: u8) -> u8 {
    strength / 25
}

fn nearby(heard: &[Heard]) -> Vec<WifiNetwork> {
    let mut names = BTreeMap::<&str, &Heard>::new();
    for h in heard.iter().filter(|h| !h.name.is_empty() && h.name != OWN_NAME) {
        let best = names.entry(&h.name).or_insert(h);
        if h.strength > best.strength {
            *best = h;
        }
    }
    let network = |h: &Heard| WifiNetwork { name: h.name.clone(), strength: h.strength, lock: h.lock };
    let mut list: Vec<_> = names.into_values().map(network).collect();
    list.sort_by_key(|n| std::cmp::Reverse(bars(n.strength)));
    list
}

/// Where to go if a new network doesn't work.
enum Back {
    To(String),
    Own,
    Nowhere,
}

struct Task {
    radio: Arc<dyn Radio>,
    times: Times,
    told: watch::Sender<Status>,
    visits: Arc<Mutex<Visits>>,
    alone_since: Option<Instant>,
    /// The machine's own network is closed only for a moment, to look for others.
    own_closed: bool,
    opened: Instant,
    searched: Option<Instant>,
    /// Nothing is left of a try that the program's end cut off, and the machine's own network is known.
    tidy: bool,
    /// When the radio last answered.
    heard_of: Instant,
}

impl Task {
    async fn run(mut self, mut orders: mpsc::Receiver<Order>, nudge: Arc<Notify>) {
        loop {
            tokio::select! {
                biased;
                order = orders.recv() => match order {
                    Some(Order::Join(wish, begun)) => self.change(wish, begun).await,
                    Some(Order::UseOwn(begun)) => self.use_own(begun).await,
                    Some(Order::Forget(name, reply)) => {
                        let result = self.radio.forget(&name).await.map_err(|e| {
                            tracing::warn!("a network couldn't be forgotten: {e}");
                            words::missing()
                        });
                        self.look().await;
                        let _ = reply.send(result);
                    }
                    None => return,
                },
                // Whoever wants another network doesn't wait for this to end.
                () = self.round(&nudge) => {}
            }
        }
    }

    fn since(&self, visit: fn(&Visits) -> Option<Instant>) -> Duration {
        visit(&lock(&self.visits)).map_or(Duration::MAX, |at| at.elapsed())
    }

    fn joining(&self, name: &str) {
        let now = WifiNow::Joining { name: name.into() };
        self.told.send_modify(|s| (s.now, s.ip) = (now, None));
    }

    fn opened(&mut self, own: Own) {
        self.own_closed = false;
        self.alone_since = None;
        self.opened = Instant::now();
        let ip = own.ip.map(|ip| ip.to_string());
        self.told.send_modify(|s| (s.now, s.ip, s.own, s.own_open) = (WifiNow::Own, ip, Some(own), true));
    }

    /// Finds out how things are, and tells everybody.
    async fn look(&mut self) -> Option<Look> {
        let look = match self.radio.look().await {
            Ok(look) => {
                self.heard_of = Instant::now();
                look
            }
            Err(_) if self.heard_of.elapsed() < SILENCE => return None,
            Err(e) => {
                if self.told.borrow().now != WifiNow::Missing {
                    tracing::warn!("the Wi-Fi doesn't answer: {e}");
                }
                Look { link: Link::Missing, ..Look::default() }
            }
        };
        if look.cable || matches!(look.link, Link::Joined(_)) {
            self.own_closed = false;
        }
        let list = nearby(&look.heard);
        self.told.send_modify(|s| {
            s.now = match &look.link {
                Link::Missing => WifiNow::Missing,
                // What it tries by itself is no reason to refuse somebody's choice.
                Link::Nothing | Link::Joining(_) => WifiNow::Alone,
                Link::Joined(name) => WifiNow::Joined {
                    name: name.clone(),
                    strength: list.iter().find(|n| n.name == *name).map_or(0, |n| n.strength),
                },
                Link::Own => WifiNow::Own,
            };
            s.cable = look.cable;
            s.ip = look.ip.map(|ip| ip.to_string());
            // With its own network open, the radio hears nothing. What it heard before still helps.
            if look.link != Link::Own || !list.is_empty() {
                s.nearby = list;
            }
            s.known.clone_from(&look.known);
            s.own_open = look.link == Link::Own || self.own_closed;
            s.own_chosen = look.own_chosen;
        });
        (look.link != Link::Missing).then_some(look)
    }

    /// One look, whatever has to follow from it, and the time until the next one.
    async fn round(&mut self, nudge: &Notify) {
        let calm = match self.look().await {
            Some(look) => {
                // Its own network early, so that somebody without a touchscreen can look up the password at home.
                if !self.tidy
                    && self.radio.discard().await.is_ok()
                    && let Ok(own) = self.radio.own().await
                {
                    self.told.send_modify(|s| s.own = Some(own));
                    self.tidy = true;
                }
                self.decide(&look).await;
                look.cable || matches!(look.link, Link::Joined(_))
            }
            None => {
                self.alone_since = None;
                false
            }
        };
        let watched = self.since(|v| v.list_shown) < WATCHED;
        let _ = timeout(if calm && !watched { SLOW_TICK } else { TICK }, nudge.notified()).await;
    }

    async fn decide(&mut self, look: &Look) {
        if look.own_chosen {
            // After it couldn't be opened, not again at once.
            let wait = self.alone_since.is_some_and(|at| at.elapsed() < self.times.nothing_known);
            if look.link != Link::Own && !wait {
                self.open().await;
            }
            return;
        }
        if look.cable || matches!(look.link, Link::Joined(_)) {
            self.alone_since = None;
            if look.link == Link::Own {
                tracing::info!("There is a cable, so the machine's own Wi-Fi ends.");
                self.close().await;
                return;
            }
            let stale = self.searched.is_none_or(|at| at.elapsed() >= FRESH);
            if stale && self.since(|v| v.list_shown) < WATCHED {
                self.search().await;
                self.look().await;
            }
            return;
        }
        if look.link == Link::Own {
            let used = self.since(|v| v.used);
            let nobody = (look.guests == 0 && used >= QUIET) || used >= self.times.idle;
            if !look.known.is_empty() && nobody && self.opened.elapsed() >= self.times.again {
                self.look_for_known().await;
            }
            return;
        }
        let since = *self.alone_since.get_or_insert_with(Instant::now);
        let patience = if look.known.is_empty() { self.times.nothing_known } else { self.times.patience };
        // A try that is under way may still end well.
        let trying = matches!(look.link, Link::Joining(_)) && since.elapsed() < patience + self.times.limit;
        if self.own_closed || (since.elapsed() >= patience && !trying) {
            if look.known.is_empty() {
                self.open().await;
            } else {
                // NetworkManager listens less and less often, and may not have heard one yet that has just come.
                self.look_for_known().await;
            }
        }
    }

    async fn open(&mut self) -> bool {
        match self.radio.open().await {
            Ok(own) => {
                if !self.told.borrow().own_open {
                    tracing::info!("The machine has opened its own Wi-Fi.");
                }
                self.opened(own);
                true
            }
            Err(e) => {
                tracing::warn!("the machine's own Wi-Fi couldn't be opened: {e}");
                // Not again at once.
                self.alone_since = Some(Instant::now());
                self.own_closed = false;
                false
            }
        }
    }

    async fn close(&mut self) {
        if let Err(e) = self.radio.close().await {
            tracing::warn!("the machine's own Wi-Fi couldn't be closed: {e}");
        }
    }

    async fn search(&mut self) {
        self.searched = Some(Instant::now());
        if let Err(e) = self.radio.search().await {
            tracing::debug!("looking for networks failed: {e}");
        }
    }

    async fn try_known(&self, name: &str) -> bool {
        let wish = Wish { name: name.into(), password: None, hidden: false };
        self.try_to_join(&wish).await.is_ok()
    }

    async fn try_to_join(&self, wish: &Wish) -> Result<(), JoinError> {
        let limit = self.times.limit;
        timeout(limit + GRACE, self.radio.join(wish, limit)).await.unwrap_or(Err(JoinError::Refused))
    }

    /// Joins a known network if one is near, and otherwise opens the machine's own. If that is open, it's closed
    /// for a moment, since the radio can't listen meanwhile.
    async fn look_for_known(&mut self) {
        self.own_closed = true;
        self.close().await;
        self.search().await;
        let Some(look) = self.look().await else { return };
        let list = nearby(&look.heard);
        for name in look.known.iter().filter(|k| list.iter().any(|n| n.name == **k)) {
            if self.try_known(name).await {
                self.look().await;
                return;
            }
        }
        self.open().await;
    }

    async fn choose_own(&self, chosen: bool) {
        if let Err(e) = self.radio.choose_own(chosen).await {
            tracing::warn!("the choice of the machine's own Wi-Fi couldn't be saved: {e}");
        }
    }

    /// Somebody wants the machine's own network here.
    async fn use_own(&mut self, begun: oneshot::Sender<()>) {
        let Some(look) = self.look().await else { return };
        self.told.send_modify(|s| s.failed = None);
        if look.link != Link::Own {
            self.joining(OWN_NAME);
        }
        let _ = begun.send(());
        self.choose_own(true).await;
        if look.link != Link::Own {
            sleep(self.times.farewell).await;
            if !self.open().await {
                self.choose_own(false).await;
                self.tell_failure(OWN_NAME, words::own_failed());
                if let Link::Joined(name) = &look.link {
                    self.joining(name);
                    self.try_known(name).await;
                }
            }
        }
        self.look().await;
    }

    /// Somebody wants another network. If that doesn't work, everything is as before.
    async fn change(&mut self, wish: Wish, begun: oneshot::Sender<()>) {
        let Some(look) = self.look().await else {
            self.tell_failure(&wish.name, words::missing());
            return;
        };
        let back = match look.link {
            Link::Joined(name) if name == wish.name && wish.password.is_none() => return,
            Link::Joined(name) => Back::To(name),
            Link::Own => Back::Own,
            _ if self.own_closed => Back::Own,
            _ => Back::Nowhere,
        };
        self.told.send_modify(|s| s.failed = None);
        self.joining(&wish.name);
        let _ = begun.send(());
        sleep(self.times.farewell).await;
        if matches!(back, Back::Own) {
            self.own_closed = true;
            self.close().await;
        }
        match self.try_to_join(&wish).await {
            Ok(()) => {
                self.own_closed = false;
                self.alone_since = None;
                if let Err(e) = self.radio.keep().await {
                    tracing::warn!("a Wi-Fi couldn't be saved: {e}");
                    self.tell_failure(&wish.name, words::not_kept(&wish.name));
                }
                if look.own_chosen {
                    self.choose_own(false).await;
                }
            }
            Err(why) => {
                tracing::info!("Joining a Wi-Fi failed: {why}. Going back.");
                if let Err(e) = self.radio.discard().await {
                    tracing::warn!("a Wi-Fi that failed couldn't be removed: {e}");
                }
                self.tell_failure(&wish.name, words::failed(&wish.name, why));
                match back {
                    Back::To(name) => {
                        self.joining(&name);
                        self.try_known(&name).await;
                    }
                    Back::Own => drop(self.open().await),
                    Back::Nowhere => {}
                }
            }
        }
        self.look().await;
    }

    fn tell_failure(&self, name: &str, problem: Problem) {
        self.told.send_modify(|s| s.failed = Some(WifiFailure { name: name.into(), problem }));
    }
}
