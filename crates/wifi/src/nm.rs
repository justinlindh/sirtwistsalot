//! The real Wi-Fi, through NetworkManager on the system's D-Bus.
//!
//! NetworkManager saves the networks itself, passwords included, in files that only root can read. A polkit
//! rule lets the program ask it for that, and for nothing beyond networks.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use futures_util::StreamExt;
use tokio::process::Command;
use tokio::sync::OnceCell;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use zbus::Connection;
use zbus::fdo::ObjectManagerProxy;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use crate::OWN_NAME;
use crate::radio::{Heard, JoinError, Link, Look, Own, Password, Radio, RadioError, WifiLock, Wish};

const SERVICE: &str = "org.freedesktop.NetworkManager";
const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
/// By this the profile of the machine's own network is found again.
const OWN_ID: &str = "7c1f0a52-3d0e-4c5b-9a86-54776973747a";
/// The configuration of the package names it as well, for the names that phones look up.
pub const OWN_IP: Ipv4Addr = Ipv4Addr::new(10, 42, 0, 1);
/// Tells a network that was only tried from one that somebody else has added for a while.
const TRIAL: &str = "sirtwist.trial";
/// Of the machine's own network, if it was chosen. NetworkManager knows no higher one.
const OWN_PRIORITY: i32 = 999;
const HIGHEST_PRIORITY: i32 = OWN_PRIORITY - 1;
const ANSWER: Duration = Duration::from_secs(20);

// Numbers from NetworkManager's D-Bus documentation.
const ETHERNET: u32 = 1;
const WIFI: u32 = 2;
const TO_DISK: u32 = 0x1;
const IN_MEMORY: u32 = 0x2;
const NO_REAPPLY: u32 = 0x40;
const UNSAVED: u32 = 0x1;
const UNMANAGED: u32 = 10;
const DISCONNECTED: u32 = 30;
const NEED_AUTH: u32 = 60;
const IP_CONFIG: u32 = 70;
const ACTIVATED: u32 = 100;
const FAILED: u32 = 120;

type Section = HashMap<String, OwnedValue>;
type Settings = HashMap<String, Section>;
type NewSettings<'a> = HashMap<&'a str, HashMap<&'a str, Value<'a>>>;

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager",
    gen_blocking = false
)]
trait Manager {
    fn activate_connection(
        &self,
        profile: &ObjectPath<'_>,
        device: &ObjectPath<'_>,
        specific: &ObjectPath<'_>,
    ) -> zbus::Result<OwnedObjectPath>;
    fn deactivate_connection(&self, active: &ObjectPath<'_>) -> zbus::Result<()>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn wireless_enabled(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn set_wireless_enabled(&self, on: bool) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Settings",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager/Settings",
    gen_blocking = false
)]
trait Profiles {
    fn add_connection2(
        &self,
        settings: NewSettings<'_>,
        flags: u32,
        more: HashMap<&str, Value<'_>>,
    ) -> zbus::Result<(OwnedObjectPath, HashMap<String, OwnedValue>)>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Settings.Connection",
    default_service = "org.freedesktop.NetworkManager",
    gen_blocking = false
)]
trait Profile {
    fn get_settings(&self) -> zbus::Result<Settings>;
    fn get_secrets(&self, section: &str) -> zbus::Result<Settings>;
    fn update2(
        &self,
        settings: &Settings,
        flags: u32,
        more: HashMap<&str, Value<'_>>,
    ) -> zbus::Result<HashMap<String, OwnedValue>>;
    fn save(&self) -> zbus::Result<()>;
    fn delete(&self) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Device",
    default_service = "org.freedesktop.NetworkManager",
    gen_blocking = false
)]
trait Device {
    #[zbus(signal)]
    fn state_changed(&self, new: u32, old: u32, reason: u32) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Device.Wireless",
    default_service = "org.freedesktop.NetworkManager",
    gen_blocking = false
)]
trait Wireless {
    fn request_scan(&self, options: HashMap<&str, Value<'_>>) -> zbus::Result<()>;
}

impl From<zbus::Error> for RadioError {
    fn from(e: zbus::Error) -> Self {
        RadioError(e.to_string())
    }
}

/// A saved network, or one that is being tried.
#[derive(Clone, Debug)]
struct Saved {
    path: OwnedObjectPath,
    name: String,
    priority: i32,
    hidden: bool,
    trial: bool,
}

/// The Wi-Fi of this computer.
#[derive(Clone, Debug)]
struct Antenna {
    path: OwnedObjectPath,
    interface: String,
    state: u32,
    last_scan: i64,
    /// The active connection, its profile and its state.
    active: Option<(OwnedObjectPath, OwnedObjectPath, u32)>,
    ip: Option<IpAddr>,
}

/// Everything that NetworkManager tells.
#[derive(Debug, Default)]
struct Seen {
    antenna: Option<Antenna>,
    cable: Option<Option<IpAddr>>,
    heard: Vec<Heard>,
    /// The latest choice first.
    saved: Vec<Saved>,
    own: Option<OwnedObjectPath>,
    own_chosen: bool,
}

pub struct NetworkManager {
    bus: OnceCell<Connection>,
    /// What the last successful try has joined.
    joined: Mutex<Option<OwnedObjectPath>>,
}

fn get<T: TryFrom<OwnedValue>>(section: &Section, name: &str) -> Option<T> {
    section.get(name)?.try_clone().ok()?.try_into().ok()
}

fn name_of(bytes: Vec<u8>) -> Option<String> {
    // Without a name, or with one that isn't text, nobody could pick it from the list.
    String::from_utf8(bytes).ok().filter(|n| !n.is_empty() && !n.contains('\0'))
}

/// From the flags of an access point: privacy, and what it offers under WPA and WPA2 or later.
fn lock(flags: u32, wpa: u32, rsn: u32) -> WifiLock {
    const PRIVACY: u32 = 0x1;
    const PASSWORDS: u32 = 0x100 | 0x400;
    if (wpa | rsn) & PASSWORDS != 0 {
        WifiLock::Password
    } else if wpa == 0 && rsn == 0 && flags & PRIVACY == 0 {
        WifiLock::Open
    } else {
        WifiLock::Other
    }
}

/// Why a try ended, from the reason that NetworkManager gives.
fn why(reason: u32) -> JoinError {
    match reason {
        7 => JoinError::WrongPassword,
        5 | 6 | 15 | 16 | 17 => JoinError::NoAddress,
        53 => JoinError::OutOfReach,
        _ => JoinError::Refused,
    }
}

/// The same for a try that has taken too long, from how far it got.
fn why_late(state: u32) -> JoinError {
    match state {
        NEED_AUTH => JoinError::WrongPassword,
        IP_CONFIG..ACTIVATED => JoinError::NoAddress,
        _ => JoinError::OutOfReach,
    }
}

fn own(password: Password) -> Own {
    Own { name: OWN_NAME.into(), password, ip: Some(OWN_IP.into()) }
}

fn root() -> ObjectPath<'static> {
    ObjectPath::from_static_str_unchecked("/")
}

/// Everything that was written is on the memory card afterwards.
async fn settle() {
    let _ = tokio::task::spawn_blocking(rustix::fs::sync).await;
}

impl Default for NetworkManager {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkManager {
    /// Of this very computer. Only for the machine's own Raspberry Pi, or a computer that is made for tests.
    pub fn new() -> Self {
        NetworkManager { bus: OnceCell::new(), joined: Mutex::default() }
    }

    async fn bus(&self) -> Result<&Connection, RadioError> {
        let connect = || async { zbus::connection::Builder::system()?.method_timeout(ANSWER).build().await };
        Ok(self.bus.get_or_try_init(connect).await?)
    }

    async fn see(&self) -> Result<Seen, RadioError> {
        let bus = self.bus().await?;
        let manager = ObjectManagerProxy::new(bus, SERVICE, "/org/freedesktop").await?;
        let objects = manager.get_managed_objects().await.map_err(|e| RadioError(e.to_string()))?;
        let part = |path: &OwnedObjectPath, interface: &str| {
            let found = objects.get(path)?.iter().find(|(name, _)| name.as_str() == interface);
            found.map(|(_, properties)| properties)
        };
        let named = |name: &str| format!("{SERVICE}.{name}");
        let (device, wireless) = (named("Device"), named("Device.Wireless"));
        let (active, addresses, access_point) =
            (named("Connection.Active"), named("IP4Config"), named("AccessPoint"));
        let ip = |of: &Section| -> Option<IpAddr> {
            let data = part(&get(of, "Ip4Config")?, &addresses)?;
            let list: Vec<HashMap<String, OwnedValue>> = get(data, "AddressData")?;
            get::<String>(list.first()?, "address")?.parse().ok()
        };

        let mut seen = Seen::default();
        let mut paths: Vec<_> = objects.keys().collect();
        paths.sort_by_key(|p| p.as_str());
        for path in paths {
            if let Some(d) = part(path, &device) {
                let state = get(d, "State").unwrap_or(0);
                let kind = get(d, "DeviceType").unwrap_or(0u32);
                if kind == ETHERNET && state == ACTIVATED {
                    seen.cable = Some(ip(d));
                }
                let Some(w) = part(path, &wireless).filter(|_| kind == WIFI && state != UNMANAGED) else {
                    continue;
                };
                if seen.antenna.is_some() {
                    continue;
                }
                let current: Option<OwnedObjectPath> = get(d, "ActiveConnection");
                seen.antenna = Some(Antenna {
                    path: path.clone(),
                    interface: get(d, "Interface").unwrap_or_default(),
                    state,
                    last_scan: get(w, "LastScan").unwrap_or(-1),
                    active: current.and_then(|c| {
                        let a = part(&c, &active)?;
                        Some((c.clone(), get(a, "Connection")?, get(a, "State")?))
                    }),
                    ip: ip(d),
                });
                let points: Vec<OwnedObjectPath> = get(w, "AccessPoints").unwrap_or_default();
                seen.heard = points
                    .iter()
                    .filter_map(|p| part(p, &access_point))
                    .filter_map(|p| {
                        let flags = |name| get(p, name).unwrap_or(0);
                        Some(Heard {
                            name: name_of(get(p, "Ssid")?)?,
                            strength: get(p, "Strength")?,
                            lock: lock(flags("Flags"), flags("WpaFlags"), flags("RsnFlags")),
                        })
                    })
                    .collect();
            }
            if let Some(properties) = part(path, PROFILE) {
                // It may have been deleted since.
                let Ok(settings) = self.profile(path).await?.get_settings().await else { continue };
                let unsaved = get(properties, "Flags").unwrap_or(0u32) & UNSAVED != 0;
                let text = |section: &str, name| settings.get(section).and_then(|s| get::<String>(s, name));
                if text("connection", "uuid").as_deref() == Some(OWN_ID) {
                    seen.own = Some(path.clone());
                    // NetworkManager leaves the default out, which is true.
                    seen.own_chosen = get(&settings["connection"], "autoconnect").unwrap_or(true);
                    continue;
                }
                let Some(wifi) = settings.get("802-11-wireless") else { continue };
                if get::<String>(wifi, "mode").is_some_and(|m| m != "infrastructure") {
                    continue;
                }
                let Some(name) = get(wifi, "ssid").and_then(name_of) else { continue };
                let notes: Option<HashMap<String, String>> =
                    settings.get("user").and_then(|u| get(u, "data"));
                seen.saved.push(Saved {
                    path: path.clone(),
                    name,
                    priority: get(&settings["connection"], "autoconnect-priority").unwrap_or(0),
                    hidden: get(wifi, "hidden").unwrap_or(false),
                    trial: unsaved && notes.is_some_and(|n| n.contains_key(TRIAL)),
                });
            }
        }
        seen.saved.sort_by_key(|s| std::cmp::Reverse(s.priority));
        Ok(seen)
    }

    async fn profile<'a>(&'a self, path: &'a OwnedObjectPath) -> Result<ProfileProxy<'a>, RadioError> {
        Ok(ProfileProxy::builder(self.bus().await?)
            .path(path)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?)
    }

    async fn manager(&self) -> Result<ManagerProxy<'_>, RadioError> {
        Ok(ManagerProxy::builder(self.bus().await?)
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?)
    }

    async fn antenna(&self) -> Result<Antenna, RadioError> {
        self.see().await?.antenna.ok_or_else(|| RadioError("there is no Wi-Fi device".into()))
    }

    /// Activates a profile and waits until it works or fails.
    async fn activate(&self, profile: &OwnedObjectPath, limit: Duration) -> Result<(), JoinError> {
        let lost = |e: RadioError| {
            tracing::warn!("NetworkManager failed: {e}");
            JoinError::Refused
        };
        let deadline = Instant::now() + limit;
        let antenna = self.antenna().await.map_err(lost)?;
        let bus = self.bus().await.map_err(lost)?;
        let device = DeviceProxy::builder(bus)
            .path(&antenna.path)
            .map_err(|e| lost(e.into()))?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
            .map_err(|e| lost(e.into()))?;
        // Before it begins, so that nothing is missed.
        let mut changes = device.receive_state_changed().await.map_err(|e| lost(e.into()))?;
        let manager = self.manager().await.map_err(lost)?;
        manager.activate_connection(profile, &antenna.path, &root()).await.map_err(|e| lost(e.into()))?;
        let mut state = 0;
        loop {
            let now = self.antenna().await.map_err(lost)?;
            if now.active.is_some_and(|(_, p, s)| p == *profile && s == 2) {
                return Ok(());
            }
            let look = Instant::now() + Duration::from_secs(1);
            while let Ok(Some(change)) = timeout_at(look.min(deadline), changes.next()).await {
                let Ok(change) = change.args() else { continue };
                state = change.new;
                if state == FAILED {
                    tracing::info!("NetworkManager gave up, reason {}", change.reason);
                    return Err(why(change.reason));
                }
                if state == ACTIVATED {
                    break;
                }
            }
            if Instant::now() >= deadline {
                tracing::info!("NetworkManager took too long, in state {state}");
                if let Ok(Antenna { active: Some((active, p, _)), .. }) = self.antenna().await
                    && p == *profile
                {
                    let _ = manager.deactivate_connection(&active).await;
                }
                return Err(why_late(state));
            }
        }
    }

    /// Adds a network that is gone after a power cut, until it is saved.
    async fn add_trial(&self, wish: &Wish, seen: &Seen) -> Result<OwnedObjectPath, RadioError> {
        let priority = seen.saved.iter().map(|s| s.priority).max().unwrap_or(0).saturating_add(1);
        let id = uuid::Uuid::new_v4().to_string();
        let mut settings: NewSettings = HashMap::from([
            (
                "connection",
                HashMap::from([
                    ("id", Value::from(wish.name.as_str())),
                    ("uuid", Value::from(id)),
                    ("type", Value::from("802-11-wireless")),
                    ("autoconnect-priority", Value::from(priority.min(HIGHEST_PRIORITY))),
                ]),
            ),
            (
                "802-11-wireless",
                HashMap::from([
                    ("ssid", Value::from(wish.name.as_bytes())),
                    ("mode", Value::from("infrastructure")),
                    ("hidden", Value::from(wish.hidden)),
                ]),
            ),
            ("user", HashMap::from([("data", Value::from(HashMap::from([(TRIAL, "yes")])))])),
            ("ipv4", HashMap::from([("method", Value::from("auto"))])),
            ("ipv6", HashMap::from([("method", Value::from("auto"))])),
        ]);
        if let Some(password) = &wish.password {
            // This stands for WPA3 as well, where the network has nothing else.
            let security = HashMap::from([
                ("key-mgmt", Value::from("wpa-psk")),
                ("psk", Value::from(password.0.as_str())),
            ]);
            settings.insert("802-11-wireless-security", security);
        }
        let bus = self.bus().await?;
        let profiles = ProfilesProxy::new(bus).await?;
        Ok(profiles.add_connection2(settings, IN_MEMORY, HashMap::new()).await?.0)
    }

    /// Finds the profile of the machine's own network, or makes it, and reads its password.
    async fn own_profile(&self) -> Result<(OwnedObjectPath, Password), RadioError> {
        const SECURITY: &str = "802-11-wireless-security";
        if let Some(path) = self.see().await?.own {
            let secrets = self.profile(&path).await?.get_secrets(SECURITY).await?;
            if let Some(password) = secrets.get(SECURITY).and_then(|s| get(s, "psk")) {
                return Ok((path, Password(password)));
            }
            self.profile(&path).await?.delete().await?;
        }
        let password = Password::random();
        let address =
            HashMap::from([("address", Value::from(OWN_IP.to_string())), ("prefix", Value::from(24u32))]);
        let settings: NewSettings = HashMap::from([
            (
                "connection",
                HashMap::from([
                    ("id", Value::from(OWN_NAME)),
                    ("uuid", Value::from(OWN_ID)),
                    ("type", Value::from("802-11-wireless")),
                    // Only if somebody chooses it, NetworkManager opens it by itself.
                    ("autoconnect", Value::from(false)),
                ]),
            ),
            (
                "802-11-wireless",
                HashMap::from([
                    ("ssid", Value::from(OWN_NAME.as_bytes())),
                    ("mode", Value::from("ap")),
                    ("band", Value::from("bg")),
                ]),
            ),
            (
                SECURITY,
                HashMap::from([
                    ("key-mgmt", Value::from("wpa-psk")),
                    ("proto", Value::from(vec!["rsn"])),
                    ("pairwise", Value::from(vec!["ccmp"])),
                    ("group", Value::from(vec!["ccmp"])),
                    // Off, since some phones don't get along with it here.
                    ("pmf", Value::from(1i32)),
                    ("psk", Value::from(password.0.as_str())),
                ]),
            ),
            (
                "ipv4",
                HashMap::from([
                    ("method", Value::from("shared")),
                    ("address-data", Value::from(vec![address])),
                ]),
            ),
            ("ipv6", HashMap::from([("method", Value::from("disabled"))])),
        ]);
        let bus = self.bus().await?;
        let profiles = ProfilesProxy::new(bus).await?;
        let path = profiles.add_connection2(settings, TO_DISK, HashMap::new()).await?.0;
        settle().await;
        Ok((path, password))
    }

    fn joined(&self) -> std::sync::MutexGuard<'_, Option<OwnedObjectPath>> {
        self.joined.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// How many devices are in the network of this interface. NetworkManager doesn't tell.
async fn guests(interface: &str) -> usize {
    let output = Command::new("iw").args(["dev", interface, "station", "dump"]).kill_on_drop(true).output();
    match timeout(Duration::from_secs(5), output).await {
        Ok(Ok(output)) => {
            String::from_utf8_lossy(&output.stdout).lines().filter(|l| l.starts_with("Station ")).count()
        }
        _ => 0,
    }
}

#[async_trait]
impl Radio for NetworkManager {
    async fn look(&self) -> Result<Look, RadioError> {
        let seen = self.see().await?;
        // Raspberry Pi OS leaves the Wi-Fi off until somebody has chosen a country.
        let manager = self.manager().await?;
        if !manager.wireless_enabled().await? {
            tracing::info!("Switching the Wi-Fi on.");
            manager.set_wireless_enabled(true).await?;
        }
        let mut look = Look {
            cable: seen.cable.is_some(),
            ip: seen.cable.flatten(),
            known: seen.saved.iter().filter(|s| !s.trial).map(|s| s.name.clone()).collect(),
            heard: seen.heard,
            own_chosen: seen.own_chosen,
            ..Look::default()
        };
        // The same name again would come from older profiles.
        let mut names = HashSet::new();
        look.known.retain(|n| names.insert(n.clone()));
        let Some(antenna) = seen.antenna else {
            look.link = Link::Missing;
            return Ok(look);
        };
        look.link = match antenna.active {
            Some((_, profile, 2)) if seen.own.as_ref() == Some(&profile) => {
                look.guests = guests(&antenna.interface).await;
                look.ip = look.ip.or(Some(OWN_IP.into()));
                Link::Own
            }
            Some((_, profile, state @ (1 | 2))) => match seen.saved.iter().find(|s| s.path == profile) {
                Some(s) if state == 2 => {
                    look.ip = antenna.ip.or(look.ip);
                    Link::Joined(s.name.clone())
                }
                Some(s) => Link::Joining(s.name.clone()),
                None => Link::Nothing,
            },
            _ => Link::Nothing,
        };
        Ok(look)
    }

    async fn search(&self) -> Result<(), RadioError> {
        let mut seen = self.see().await?;
        // Right after the machine's own network has ended, the radio needs a moment.
        for _ in 0..20 {
            match &seen.antenna {
                Some(a) if a.state >= DISCONNECTED => break,
                _ => sleep(Duration::from_millis(250)).await,
            }
            seen = self.see().await?;
        }
        let Some(antenna) = seen.antenna else { return Ok(()) };
        // Networks that don't tell their names answer only when asked by name.
        let hidden: Vec<&[u8]> = seen.saved.iter().filter(|s| s.hidden).map(|s| s.name.as_bytes()).collect();
        let options = if hidden.is_empty() {
            HashMap::new()
        } else {
            HashMap::from([("ssids", Value::from([vec![&b""[..]], hidden].concat()))])
        };
        let wireless = WirelessProxy::builder(self.bus().await?)
            .path(&antenna.path)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        // Refused if it has just been done, and then the list is fresh anyway.
        wireless.request_scan(options).await?;
        for _ in 0..20 {
            sleep(Duration::from_millis(500)).await;
            if self.antenna().await?.last_scan != antenna.last_scan {
                break;
            }
        }
        Ok(())
    }

    async fn join(&self, wish: &Wish, limit: Duration) -> Result<(), JoinError> {
        let lost = |e: RadioError| {
            tracing::warn!("NetworkManager failed: {e}");
            JoinError::Refused
        };
        *self.joined() = None;
        let seen = self.see().await.map_err(lost)?;
        let known = seen.saved.iter().find(|s| s.name == wish.name && !s.trial);
        let profile = match known {
            Some(known) if wish.password.is_none() => known.path.clone(),
            _ => self.add_trial(wish, &seen).await.map_err(lost)?,
        };
        self.activate(&profile, limit).await?;
        *self.joined() = Some(profile);
        Ok(())
    }

    async fn keep(&self) -> Result<(), RadioError> {
        let Some(path) = self.joined().take() else { return Ok(()) };
        let seen = self.see().await?;
        let Some(new) = seen.saved.iter().find(|s| s.path == path) else {
            return Err(RadioError("the network is gone".into()));
        };
        let profile = self.profile(&path).await?;
        let highest = seen.saved.iter().filter(|s| s.path != path).map(|s| s.priority).max();
        if new.trial {
            profile.save().await?;
        } else if highest.is_some_and(|h| h >= new.priority) {
            let mut settings = profile.get_settings().await?;
            let priority = highest.unwrap_or(0).saturating_add(1).min(HIGHEST_PRIORITY);
            if let Some(connection) = settings.get_mut("connection") {
                connection.insert("autoconnect-priority".into(), priority.into());
            }
            // The password isn't in the settings. NetworkManager keeps the one that it has.
            profile.update2(&settings, TO_DISK | NO_REAPPLY, HashMap::new()).await?;
        }
        // The new one is safe before the old one goes.
        settle().await;
        let others: Vec<_> = seen.saved.iter().filter(|s| s.path != path && s.name == new.name).collect();
        for other in &others {
            self.profile(&other.path).await?.delete().await?;
        }
        if !others.is_empty() {
            settle().await;
        }
        Ok(())
    }

    async fn discard(&self) -> Result<(), RadioError> {
        *self.joined() = None;
        for trial in self.see().await?.saved.iter().filter(|s| s.trial) {
            self.profile(&trial.path).await?.delete().await?;
        }
        Ok(())
    }

    async fn forget(&self, name: &str) -> Result<(), RadioError> {
        for saved in self.see().await?.saved.iter().filter(|s| s.name == name) {
            self.profile(&saved.path).await?.delete().await?;
        }
        settle().await;
        Ok(())
    }

    async fn own(&self) -> Result<Own, RadioError> {
        Ok(own(self.own_profile().await?.1))
    }

    async fn choose_own(&self, chosen: bool) -> Result<(), RadioError> {
        let (path, _) = self.own_profile().await?;
        let profile = self.profile(&path).await?;
        let mut settings = profile.get_settings().await?;
        if let Some(connection) = settings.get_mut("connection") {
            connection.insert("autoconnect".into(), chosen.into());
            connection.insert("autoconnect-priority".into(), if chosen { OWN_PRIORITY } else { 0 }.into());
        }
        // The password isn't in the settings. NetworkManager keeps the one that it has.
        profile.update2(&settings, TO_DISK | NO_REAPPLY, HashMap::new()).await?;
        settle().await;
        Ok(())
    }

    async fn open(&self) -> Result<Own, RadioError> {
        let (profile, password) = self.own_profile().await?;
        let is_open = self.antenna().await?.active.is_some_and(|(_, p, s)| p == profile && s == 2);
        if !is_open {
            self.activate(&profile, ANSWER).await.map_err(|e| RadioError(e.to_string()))?;
        }
        Ok(own(password))
    }

    async fn close(&self) -> Result<(), RadioError> {
        let seen = self.see().await?;
        if let Some((active, profile, _)) = seen.antenna.and_then(|a| a.active)
            && seen.own == Some(profile)
        {
            self.manager().await?.deactivate_connection(&active).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_network_wants() {
        assert_eq!(lock(0, 0, 0), WifiLock::Open);
        // WPA2 with a password, WPA and WPA2, WPA2 and WPA3, WPA3 alone
        for (wpa, rsn) in [(0, 0x188), (0x144, 0x188), (0, 0x588), (0, 0x488)] {
            assert_eq!(lock(1, wpa, rsn), WifiLock::Password);
        }
        // A user name, WEP, and encryption without a password
        for (flags, wpa, rsn) in [(1, 0, 0x288), (1, 0, 0), (0, 0, 0x888)] {
            assert_eq!(lock(flags, wpa, rsn), WifiLock::Other);
        }
    }

    #[test]
    fn why_a_try_failed() {
        assert_eq!(
            (why(7), why(53), why(17), why(8)),
            (JoinError::WrongPassword, JoinError::OutOfReach, JoinError::NoAddress, JoinError::Refused,)
        );
        assert_eq!(
            (why_late(50), why_late(60), why_late(70), why_late(0)),
            (JoinError::OutOfReach, JoinError::WrongPassword, JoinError::NoAddress, JoinError::OutOfReach,)
        );
    }

    #[test]
    fn names_that_nobody_could_pick_are_left_out() {
        assert_eq!(name_of("Café".into()), Some("Café".into()));
        assert_eq!((name_of(vec![]), name_of(vec![0; 8]), name_of(vec![0xff, 0x41])), (None, None, None));
    }
}
