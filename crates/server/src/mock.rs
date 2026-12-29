//! Joins the mock machine from `twist-sim` to the server. This is the only place that knows it.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::watch;
use tokio::time::timeout;
use twist_api::{MockAction, MockScenario, MockState, Problem, Tips};
use twist_machine::hardware::{CameraSource, MatPort, MotionLink};
use twist_machine::{Machine, problem};
use twist_screen::Progress;
use twist_sim::air::MockAir;
use twist_sim::cameras::{self, MockCameras};
use twist_sim::machine::MockMachine;
use twist_sim::pi::{self, Said};
use twist_sim::pico::MockPico;
use twist_sim::world::{SharedWorld, World};
use twist_smartcube::radio::Radio;
use twist_vision::Calibration;

use crate::Panel;
use crate::duel::Duels;
use crate::race::Races;
use crate::serve::end_tidily;
use crate::store::SqliteStore;

/// As long as the real program gets to end by itself.
const LONGEST_END: Duration = Duration::from_secs(5);

/// The parts of a mock machine. Either half may stay unused.
pub struct Mock {
    pub link: Arc<dyn MotionLink>,
    pub cameras: Arc<dyn CameraSource>,
    pub panel: Arc<dyn Panel>,
    pub mat: Arc<dyn MatPort>,
    pub wifi: Arc<dyn twist_wifi::Radio>,
    /// Hears the smart cubes of the mock panel.
    pub radio: Arc<dyn Radio>,
    /// What the mock touchscreen hears of its Raspberry Pi.
    pub pi: watch::Receiver<Said>,
    /// What the guided steps would have found out about the mock cameras.
    pub vision: Calibration,
    pub focus: [f32; 2],
    pub white_balance: [f32; 2],
}

struct Hands(Arc<MockMachine>);

#[async_trait]
impl Panel for Hands {
    async fn act(&self, action: MockAction) -> Result<(), Problem> {
        self.0.act(action)
    }

    fn state(&self) -> watch::Receiver<MockState> {
        self.0.state()
    }

    fn scenarios(&self) -> Vec<MockScenario> {
        MockMachine::scenarios()
    }
}

/// On the real machine the program ends with the power, and starts with it. Here the server goes on, for the page
/// with the mock panel in it. So only the machine's part of the program lives as long as the mock's Raspberry Pi
/// has it running: it begins anew from what is stored, and knows nothing of what was before.
pub async fn live_by(
    mut pi: watch::Receiver<Said>,
    machine: Machine,
    store: Arc<SqliteStore>,
    races: Races,
    duels: Duels,
) {
    let mut runs = true;
    loop {
        let said = pi.borrow_and_update().clone();
        let why = match &said {
            Said::Program => None,
            Said::Off => Some(problem::switched_off()),
            Said::Words(Progress::ShuttingDown | Progress::SwitchOff) => Some(problem::shut_down()),
            Said::Nothing | Said::Words(_) => Some(problem::starting()),
        };
        match why {
            Some(why) => {
                if runs && matches!(said, Said::Words(_)) {
                    // It was told to end.
                    let _ = timeout(LONGEST_END, end_tidily(&machine)).await;
                }
                machine.halt(why).await;
                if std::mem::take(&mut runs) {
                    races.begin_anew();
                    duels.leave();
                }
            }
            None if !runs => {
                machine.flush().await;
                let begun = match store.begin_anew() {
                    Ok(()) => machine.begin_anew().await.map_err(anyhow::Error::from),
                    Err(e) => Err(e),
                };
                match begun {
                    Ok(()) => runs = true,
                    Err(e) => tracing::error!("the mock machine couldn't begin anew: {e}"),
                }
                races.begin_anew();
            }
            None => {}
        }
        if pi.changed().await.is_err() {
            return;
        }
    }
}

/// Must be called inside a Tokio runtime.
pub fn start(speed: f32) -> anyhow::Result<Mock> {
    let world = SharedWorld::new(World { speed, ..World::default() });
    let link = MockPico::start(world.clone());
    let machine = MockMachine::start(world.clone(), link.clone());
    let config = cameras::default_config();
    Ok(Mock {
        mat: machine.mat(),
        radio: Arc::new(machine.smart()),
        panel: Arc::new(Hands(machine)),
        link,
        pi: pi::start(world.clone()),
        wifi: Arc::new(MockAir::new(world.clone())),
        cameras: Arc::new(MockCameras::new(world)),
        vision: cameras::calibration(Tips::Claw),
        focus: config.focus,
        white_balance: config.white_balance,
    })
}
