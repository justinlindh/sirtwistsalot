//! Joins the mock machine from `twist-sim` to the server. This is the only place that knows it.

use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::watch;
use twist_api::{MockAction, MockScenario, MockState, Problem, Tips};
use twist_machine::hardware::{CameraSource, MatPort, MotionLink};
use twist_sim::air::MockAir;
use twist_sim::cameras::{self, MockCameras};
use twist_sim::machine::MockMachine;
use twist_sim::pi::{self, Said};
use twist_sim::pico::MockPico;
use twist_sim::world::{SharedWorld, World};
use twist_smartcube::radio::Radio;
use twist_vision::Calibration;

use crate::Panel;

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
