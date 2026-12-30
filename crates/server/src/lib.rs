//! The `sirtwist` program: the web page, its API and storage, around the machine.

mod answer;
mod api;
mod bench;
mod clock;
pub mod cubes;
pub mod duel;
pub mod famous;
pub mod flasher;
pub mod hands;
mod live;
pub mod logs;
pub mod mats;
pub mod mock;
mod origin;
pub mod pico;
mod pictures;
pub mod play;
mod practice;
pub mod puppet;
pub mod race;
mod real;
pub mod receivers;
mod report;
pub mod screen;
pub mod serve;
pub mod solves;
pub mod storage;
pub mod store;
pub mod system;
mod systemd;
pub mod time_of_day;
mod web;
mod wifi;

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::watch;
use twist_api::{Mat, MockAction, MockScenario, MockState, Mode, Problem, ScreenInfo, State};
use twist_machine::Machine;

pub use api::router;

/// The person at the mock machine. The real one has no such thing.
#[async_trait]
pub trait Panel: Send + Sync {
    async fn act(&self, action: MockAction) -> Result<(), Problem>;
    fn state(&self) -> watch::Receiver<MockState>;
    fn scenarios(&self) -> Vec<MockScenario>;
}

/// Everything the routes need.
pub struct App {
    pub machine: Machine,
    pub store: Arc<store::SqliteStore>,
    pub famous: Arc<famous::Famous>,
    pub logs: logs::Logs,
    pub mode: Mode,
    pub control: Arc<dyn system::Control>,
    pub vitals: system::Vitals,
    pub storage: storage::Storage,
    /// Where the data is, for the free space.
    pub data: PathBuf,
    pub panel: Option<Arc<dyn Panel>>,
    /// The touchscreen, while one is connected.
    pub screen: watch::Receiver<Option<ScreenInfo>>,
    pub races: race::Races,
    pub duels: duel::Duels,
    /// The speed mats that are plugged in.
    pub mats: watch::Receiver<Vec<Mat>>,
    pub clocks: solves::Clocks,
    /// Whoever looks after the Wi-Fi. `None` on a computer whose Wi-Fi is none of the machine's business.
    pub wifi: Option<twist_wifi::Keeper>,
    /// Where a browser finds the machine.
    pub url: String,
    /// Where the one in the mock panel plugs in.
    pub mock_screen: Option<Arc<screen::socket::SocketPort>>,
    pub cubes: cubes::Cubes,
    pub receivers: receivers::Receivers,
}

impl App {
    fn state_of(&self, now: twist_machine::Snapshot) -> State {
        State {
            mode: self.mode.clone(),
            machine: now.machine,
            cube: now.cube,
            orientation: now.orientation,
            run: now.run,
            last_run: now.last_run,
            reading: now.reading,
            settings: now.settings,
            calibration: now.calibration,
            race: self.races.now(),
            duel: self.duels.now(),
            smart_cubes: self.cubes.describe(),
            smart_clocks: self.clocks.now(),
            mats: self.mats.borrow().clone(),
            mock: self.panel.as_ref().map(|p| p.state().borrow().clone()),
        }
    }
}
