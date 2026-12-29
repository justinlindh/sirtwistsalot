//! The mock Wi-Fi: made-up networks at home and somewhere else. Nothing here touches this computer's own.

use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use tokio::time::{Instant, sleep};
use twist_api::WifiLock;
use twist_wifi::{Heard, JoinError, Link, Look, Own, Password, Radio, RadioError, Wish};

use crate::world::SharedWorld;

/// Of every made-up network that has one.
pub const PASSWORD: &str = "speedcube";

/// How long the radio takes until it joins a known network by itself.
const BY_ITSELF: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It's in the list, but is gone as soon as somebody wants to join it.
    Vanishes,
    NoAddress,
}

#[derive(Clone, Debug)]
pub struct Network {
    pub name: String,
    pub strength: u8,
    pub lock: WifiLock,
    pub hidden: bool,
    pub trouble: Option<Trouble>,
}

impl Network {
    pub fn new(name: &str, strength: u8, lock: WifiLock) -> Self {
        Network { name: name.into(), strength, lock, hidden: false, trouble: None }
    }

    fn with(self, trouble: Trouble) -> Self {
        Network { trouble: Some(trouble), ..self }
    }
}

fn at_home() -> Vec<Network> {
    vec![
        Network::new("Twist Home", 88, WifiLock::Password),
        Network::new("Neighbor's Wi-Fi", 71, WifiLock::Password),
        Network::new("Open Sesame", 64, WifiLock::Open),
        Network::new("Broken Router", 58, WifiLock::Password).with(Trouble::NoAddress),
        Network::new("Campus", 41, WifiLock::Other),
        Network::new("Vanishing Act", 20, WifiLock::Password).with(Trouble::Vanishes),
        Network { hidden: true, ..Network::new("Secret Lair", 60, WifiLock::Password) },
    ]
}

fn elsewhere() -> Vec<Network> {
    vec![
        Network::new("Cube Shop", 82, WifiLock::Password),
        Network::new("Competition Hall", 66, WifiLock::Password),
        Network::new("Food Court Free Wi-Fi", 45, WifiLock::Open),
        Network::new("Vanishing Act", 20, WifiLock::Password).with(Trouble::Vanishes),
    ]
}

/// What the memory card holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    /// Names and passwords, the latest choice first.
    pub known: Vec<(String, Option<String>)>,
    pub own_password: Option<String>,
    pub own_chosen: bool,
}

struct Air {
    away: bool,
    here: Vec<Network>,
    link: Link,
    /// Since when nothing is joined.
    since: Instant,
    /// Joined, but not on the card.
    tried: Option<(String, Option<String>)>,
    card: Card,
    guests: usize,
    cable: bool,
    own_ip: Option<IpAddr>,
    silent: bool,
    lazy: bool,
}

pub struct MockAir {
    world: SharedWorld,
    air: Mutex<Air>,
}

impl MockAir {
    /// At home, in a network that it knows.
    pub fn new(world: SharedWorld) -> Self {
        let saved = |name: &str| (name.to_owned(), Some(PASSWORD.to_owned()));
        let card = Card {
            known: vec![saved("Twist Home"), saved("Grandma")],
            own_password: None,
            own_chosen: false,
        };
        let air = MockAir::switched_on(world, card);
        air.air().link = Link::Joined("Twist Home".into());
        air
    }

    /// Right after the power came on, with what is on this card.
    pub fn switched_on(world: SharedWorld, card: Card) -> Self {
        let away = world.lock().away;
        let air = Air {
            away,
            here: if away { elsewhere() } else { at_home() },
            link: Link::Nothing,
            since: Instant::now(),
            tried: None,
            card,
            guests: 0,
            cable: false,
            own_ip: None,
            silent: false,
            lazy: false,
        };
        MockAir { world, air: Mutex::new(air) }
    }

    /// The memory card at this moment, as a power cut leaves it.
    pub fn card(&self) -> Card {
        self.air().card.clone()
    }

    pub fn link(&self) -> Link {
        self.air().link.clone()
    }

    /// Changes what is around. Whoever was in a network that is gone falls out of it.
    pub fn networks(&self, change: impl FnOnce(&mut Vec<Network>)) {
        let mut air = self.air();
        change(&mut air.here);
        if let Link::Joined(name) = &air.link
            && !air.here.iter().any(|n| n.name == *name)
        {
            air.fall_out();
        }
    }

    pub fn plug_cable(&self, cable: bool) {
        self.air().cable = cable;
    }

    /// For tests, as if the machine could be reached in its own network.
    pub fn own_ip(&self, ip: IpAddr) {
        self.air().own_ip = Some(ip);
    }

    /// Whether whatever drives the radio has failed, or isn't there yet.
    pub fn silent(&self, silent: bool) {
        self.air().silent = silent;
    }

    /// Doesn't join anything by itself from now on.
    pub fn lazy(&self) {
        self.air().lazy = true;
    }

    pub fn guests(&self, guests: usize) {
        self.air().guests = guests;
    }

    fn air(&self) -> MutexGuard<'_, Air> {
        let away = self.world.lock().away;
        let mut air = self.air.lock().unwrap_or_else(|e| e.into_inner());
        if air.away != away {
            air.away = away;
            air.here = if away { elsewhere() } else { at_home() };
            air.fall_out();
        }
        air
    }
}

impl Air {
    fn fall_out(&mut self) {
        self.link = Link::Nothing;
        self.since = Instant::now();
        self.guests = 0;
    }

    fn find(&self, name: &str) -> Option<&Network> {
        self.here.iter().find(|n| n.name == name && n.trouble != Some(Trouble::Vanishes))
    }

    /// As NetworkManager does it, whether the program runs or not.
    fn join_by_itself(&mut self) {
        if self.lazy || self.link != Link::Nothing || self.since.elapsed() < BY_ITSELF {
            return;
        }
        if self.card.own_chosen {
            self.link = Link::Own;
            return;
        }
        let fits = |(name, password): &&(String, Option<String>)| {
            self.find(name).is_some_and(|n| {
                n.trouble.is_none() && (n.lock == WifiLock::Open || password.as_deref() == Some(PASSWORD))
            })
        };
        if let Some((name, _)) = self.card.known.iter().find(fits) {
            self.link = Link::Joined(name.clone());
        }
    }
}

/// Falls out of the network if a try is given up.
struct Try<'a>(&'a MockAir);

impl Drop for Try<'_> {
    fn drop(&mut self) {
        let mut air = self.0.air();
        if matches!(air.link, Link::Joining(_)) {
            air.fall_out();
        }
    }
}

#[async_trait]
impl Radio for MockAir {
    async fn look(&self) -> Result<Look, RadioError> {
        let mut air = self.air();
        if air.silent {
            return Err(RadioError("no answer".into()));
        }
        air.join_by_itself();
        let own = air.link == Link::Own;
        let heard = |n: &Network| Heard { name: n.name.clone(), strength: n.strength, lock: n.lock };
        Ok(Look {
            link: air.link.clone(),
            cable: air.cable,
            ip: matches!(air.link, Link::Joined(_)).then_some([192, 168, 1, 23].into()),
            heard: air.here.iter().filter(|n| !n.hidden && !own).map(heard).collect(),
            known: air.card.known.iter().map(|(name, _)| name.clone()).collect(),
            guests: air.guests,
            own_chosen: air.card.own_chosen,
        })
    }

    async fn search(&self) -> Result<(), RadioError> {
        sleep(Duration::from_secs(2)).await;
        Ok(())
    }

    async fn join(&self, wish: &Wish, limit: Duration) -> Result<(), JoinError> {
        let (found, password) = {
            let mut air = self.air();
            air.link = Link::Joining(wish.name.clone());
            let known = air.card.known.iter().find(|(name, _)| *name == wish.name);
            let password = match &wish.password {
                Some(p) => Some(p.0.clone()),
                None => known.and_then(|(_, p)| p.clone()),
            };
            let found = air.find(&wish.name).filter(|n| !n.hidden || wish.hidden || known.is_some()).cloned();
            (found, password)
        };
        let _try = Try(self);
        let Some(network) = found else {
            sleep(limit.min(Duration::from_secs(6))).await;
            return Err(JoinError::OutOfReach);
        };
        if network.lock != WifiLock::Open && password.as_deref() != Some(PASSWORD) {
            sleep(limit.min(Duration::from_secs(4))).await;
            return Err(JoinError::WrongPassword);
        }
        if network.trouble == Some(Trouble::NoAddress) {
            sleep(limit).await;
            return Err(JoinError::NoAddress);
        }
        sleep(Duration::from_millis(2500)).await;
        let mut air = self.air();
        // It may have been switched off, or the machine carried away meanwhile.
        if air.find(&wish.name).is_none() {
            return Err(JoinError::OutOfReach);
        }
        air.link = Link::Joined(wish.name.clone());
        air.tried = Some((wish.name.clone(), password));
        Ok(())
    }

    async fn keep(&self) -> Result<(), RadioError> {
        let Some(new) = self.air().tried.take() else { return Ok(()) };
        // The new one is safe before the old one goes.
        self.air().card.known.insert(0, new.clone());
        sleep(Duration::from_millis(50)).await;
        let mut at = 0;
        self.air().card.known.retain(|(name, _)| {
            at += 1;
            at == 1 || *name != new.0
        });
        Ok(())
    }

    async fn discard(&self) -> Result<(), RadioError> {
        let mut air = self.air();
        if let Some((name, _)) = air.tried.take()
            && air.link == Link::Joined(name)
        {
            air.fall_out();
        }
        Ok(())
    }

    async fn forget(&self, name: &str) -> Result<(), RadioError> {
        let mut air = self.air();
        air.card.known.retain(|(known, _)| known != name);
        if air.link == Link::Joined(name.into()) {
            air.fall_out();
        }
        Ok(())
    }

    async fn open(&self) -> Result<Own, RadioError> {
        sleep(Duration::from_millis(1500)).await;
        self.air().link = Link::Own;
        self.own().await
    }

    async fn choose_own(&self, chosen: bool) -> Result<(), RadioError> {
        self.air().card.own_chosen = chosen;
        Ok(())
    }

    async fn own(&self) -> Result<Own, RadioError> {
        let mut air = self.air();
        let password = air.card.own_password.get_or_insert_with(|| Password::random().0).clone();
        Ok(Own { name: twist_wifi::OWN_NAME.into(), password: Password(password), ip: air.own_ip })
    }

    async fn close(&self) -> Result<(), RadioError> {
        let mut air = self.air();
        if air.link == Link::Own {
            air.fall_out();
        }
        Ok(())
    }
}
