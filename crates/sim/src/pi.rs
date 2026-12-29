//! The mock machine's Raspberry Pi: it starts when the power comes on, and it ends. What it says goes to the
//! touchscreen, and tells the server when the machine's part of the program runs.

use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{Instant, sleep};
use twist_api::{CameraId, MockFault, MockStartTrouble as Trouble};
use twist_screen::{Progress, Starting};

use crate::world::SharedWorld;

/// What is on the wire to the touchscreen.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // There is one at a time.
pub enum Said {
    /// It has no power.
    Off,
    /// It's on, but hasn't got that far, or got stuck.
    Nothing,
    /// Repeated about once a second.
    Words(Progress),
    /// The program speaks for itself.
    Program,
}

/// How soon it notices. The program shouldn't see much of a world without power.
const LOOK: Duration = Duration::from_millis(10);

/// Milliseconds on the machine's clock. About a third of what a real start takes.
const FIRST_WORD: u32 = 3500;
const CARD: u32 = 1500;
const PROGRAM: u32 = 2000;
/// Added to a step that is slow.
const SLOW: u32 = 12_000;
/// Motors and cameras that come later than the program, but not too late.
const PARTS: u32 = 2000;
const GOES_DOWN: u32 = 3000;
/// Between two tries of a program that fails.
const TRY_AGAIN: u32 = 3000;

/// Changes whenever the Pi has to do something else.
#[derive(Clone, Copy, PartialEq)]
struct Orders {
    power_on: bool,
    pi_on: bool,
    starts: u32,
}

struct Pi {
    world: SharedWorld,
    said: watch::Sender<Said>,
    orders: Orders,
    /// Put in by a start that has motors or cameras missing.
    fault: Option<MockFault>,
}

/// Must be called inside a Tokio runtime. The Pi runs already.
pub fn start(world: SharedWorld) -> watch::Receiver<Said> {
    let (said, wire) = watch::channel(Said::Program);
    let orders = orders(&world);
    tokio::spawn(Pi { world, said, orders, fault: None }.live());
    wire
}

fn orders(world: &SharedWorld) -> Orders {
    let world = world.lock();
    Orders { power_on: world.power_on, pi_on: world.pi_on, starts: world.pi_starts }
}

/// There are new orders.
struct Interrupted;

impl Pi {
    async fn live(mut self) {
        loop {
            while orders(&self.world) == self.orders {
                sleep(LOOK).await;
                if self.said.is_closed() {
                    return;
                }
            }
            let before = std::mem::replace(&mut self.orders, orders(&self.world));
            // Whatever interrupts it is looked at next.
            let _ = self.obey(before).await;
        }
    }

    async fn obey(&mut self, before: Orders) -> Result<(), Interrupted> {
        let was_on = before.power_on && before.pi_on;
        if !self.orders.power_on {
            self.say(Said::Off);
        } else if !self.orders.pi_on {
            self.say(Said::Words(Progress::ShuttingDown));
            self.pass(GOES_DOWN).await?;
            self.say(Said::Words(Progress::SwitchOff));
        } else {
            if was_on {
                self.say(Said::Words(Progress::Restarting));
                self.pass(GOES_DOWN).await?;
            }
            self.start().await?;
        }
        Ok(())
    }

    async fn start(&mut self) -> Result<(), Interrupted> {
        let trouble = self.world.lock().start_trouble;
        let slow = |step| if trouble == Some(step) { SLOW } else { 0 };
        self.set_fault(match trouble {
            Some(Trouble::MotorsSlow | Trouble::MotorsMissing) => Some(MockFault::LinkFrozen),
            Some(Trouble::CamerasSlow | Trouble::CamerasMissing) => {
                Some(MockFault::CameraUnplugged { camera: CameraId::Top })
            }
            _ => None,
        });

        self.say(Said::Nothing);
        if trouble == Some(Trouble::PiSilent) {
            return Ok(());
        }
        self.pass(FIRST_WORD + slow(Trouble::PiSlow)).await?;

        let about = if trouble == Some(Trouble::CardSlow) { "Repairing the data partition." } else { "" };
        self.starting(Starting::card(about));
        self.pass(CARD + slow(Trouble::CardSlow)).await?;
        match trouble {
            Some(Trouble::CardFails) => {
                let fix = "Switch off, and put in another memory card.";
                self.starting(Starting::card("").failed("The memory card can't be written.", fix));
                return Ok(());
            }
            Some(Trouble::CardSilent) => {
                self.say(Said::Nothing);
                return Ok(());
            }
            _ => {}
        }

        self.starting(Starting::program("Loading the solver."));
        self.pass(PROGRAM + slow(Trouble::ProgramSlow)).await?;
        if trouble == Some(Trouble::ProgramSilent) {
            self.say(Said::Nothing);
            return Ok(());
        }
        while trouble == Some(Trouble::ProgramFails) {
            self.starting(Starting::program_failed());
            self.pass(TRY_AGAIN).await?;
            self.starting(Starting::program(""));
            self.pass(PROGRAM).await?;
        }

        self.say(Said::Program);
        if matches!(trouble, Some(Trouble::MotorsSlow | Trouble::CamerasSlow)) {
            let passed = self.pass(PARTS).await;
            self.set_fault(None);
            passed?;
        }
        Ok(())
    }

    fn say(&self, said: Said) {
        self.said.send_replace(said);
    }

    fn starting(&self, starting: Starting) {
        self.say(Said::Words(Progress::Starting(starting)));
    }

    /// Takes the fault of the last start out again, and puts this one in.
    fn set_fault(&mut self, fault: Option<MockFault>) {
        let mut world = self.world.lock();
        if let Some(old) = self.fault.take() {
            world.faults.retain(|f| *f != old);
        }
        if let Some(new) = &fault
            && !world.has(new)
        {
            world.faults.push(new.clone());
            self.fault = fault;
        }
    }

    /// Lets time pass, unless there are new orders.
    async fn pass(&self, ms: u32) -> Result<(), Interrupted> {
        let mut left = Duration::from_millis(ms.into());
        while !left.is_zero() {
            let began = Instant::now();
            sleep(LOOK).await;
            if orders(&self.world) != self.orders {
                return Err(Interrupted);
            }
            let speed = self.world.lock().speed.max(0.0);
            left = left.saturating_sub(began.elapsed().mul_f32(speed));
        }
        Ok(())
    }
}
