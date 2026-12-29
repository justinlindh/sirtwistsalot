//! The Pi's end of the touchscreen: greets it, keeps it up to date, and does what is chosen on it.
//!
//! All of this is a task of its own, next to the web page's. The machine never waits for it, and it never
//! waits for the screen: what can't be sent now is made afresh later, or dropped.

mod again;
mod contest;
mod duel;
mod famous;
pub mod gadgets;
pub mod herald;
mod link;
mod lists;
mod practice;
mod puppet;
pub mod serial;
pub mod socket;
#[cfg(test)]
mod tests;
mod text;
mod update;
mod view;
mod wifi;
mod yours;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::sleep;
use twist_api::ScreenInfo;
use twist_machine::Machine;
use twist_machine::hardware::{ScreenPort, Wire};
use twist_screen::{Clock, Gadgets};
use twist_wifi::Keeper;

use crate::cubes::Cubes;
use crate::duel::Duels;
use crate::famous::Famous;
use crate::race::Races;
use crate::solves::Clocks;
use crate::store::SqliteStore;
use crate::system::Vitals;
use herald::{Ending, Herald};
use link::{Link, Memory};

/// A port that fails at once isn't tried again without a pause.
const PAUSE: Duration = Duration::from_millis(200);

/// What the screen is told besides the state of the machine.
pub struct About {
    pub version: String,
    /// Where a browser finds the machine.
    pub url: String,
    pub mock: bool,
    /// The time on the wall, while it's known.
    pub time_of_day: Arc<dyn Fn() -> Option<Clock> + Send + Sync>,
    /// The mats and smart cubes.
    pub gadgets: watch::Receiver<Gadgets>,
    pub famous: Arc<Famous>,
    pub races: Races,
    /// Of the smart cubes.
    pub clocks: Clocks,
    pub cubes: Cubes,
    pub duels: Duels,
    /// `None` where the network isn't the program's business.
    pub wifi: Option<Keeper>,
    pub vitals: Vitals,
    /// Where the data is, for the free space.
    pub data: PathBuf,
    /// The folder with programs for the screen. `None` if this one takes no updates.
    pub programs: Option<PathBuf>,
}

/// Looks after the touchscreen from now on. The answer says whether there is one.
pub fn start(
    machine: Machine,
    store: Arc<SqliteStore>,
    port: Arc<dyn ScreenPort>,
    about: About,
) -> watch::Receiver<Option<ScreenInfo>> {
    Herald::start(port).hand_over(machine, store, about)
}

/// Goes on with `wire`, if there is one already.
async fn look_after(
    machine: Machine,
    store: Arc<SqliteStore>,
    port: Arc<dyn ScreenPort>,
    about: About,
    mut wire: Option<Box<dyn Wire>>,
    ending: watch::Receiver<Ending>,
    told: watch::Sender<Option<ScreenInfo>>,
) {
    let requests = link::requests(machine.clone(), store.clone(), &about);
    let mut memory = Memory::new(&machine, ending.clone(), &requests);
    let mut restarts = machine.restarts();
    loop {
        let wire = match wire.take() {
            Some(wire) => wire,
            None => port.open().await,
        };
        if std::mem::replace(&mut restarts, machine.restarts()) != machine.restarts() {
            requests.forget();
            memory = Memory::new(&machine, ending.clone(), &requests);
        }
        Link::new(&machine, &store, &about, &told, &requests, &mut memory).talk(wire).await;
        told.send_replace(None);
        sleep(PAUSE).await;
    }
}
