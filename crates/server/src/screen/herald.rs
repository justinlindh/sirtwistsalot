//! Speaks to the touchscreen from the program's first moment, before there is a machine to show.
//!
//! None of this ever waits for the screen, except [`Herald::fail`] for the blink of an eye.

use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};
use twist_api::{Problem, ScreenInfo};
use twist_machine::Machine;
use twist_machine::hardware::{ScreenPort, Wire};
use twist_protocol::frame::encode;
use twist_screen::{Progress, Starting, ToScreen, VIEW_EVERY_MS};

use super::{About, PAUSE, look_after};
use crate::store::SqliteStore;
use crate::system::{Control, Order};

const EVERY: Duration = Duration::from_millis(VIEW_EVERY_MS as u64);
/// A wire that takes nothing for this long counts as gone.
const STUCK: Duration = Duration::from_secs(1);
/// Enough for a few words to leave.
const LAST_WORDS: Duration = Duration::from_millis(100);

/// The way the machine or the program is about to end, and when that was decided.
pub type Ending = Option<(Progress, Instant)>;

pub struct Herald {
    port: Arc<dyn ScreenPort>,
    /// `None` once somebody else speaks.
    words: watch::Sender<Option<Starting>>,
    task: JoinHandle<Option<Box<dyn Wire>>>,
    ending: watch::Sender<Ending>,
}

impl Herald {
    /// Must be called inside a Tokio runtime.
    pub fn start(port: Arc<dyn ScreenPort>) -> Self {
        let (words, heard) = watch::channel(Some(Starting::program("")));
        let task = tokio::spawn(speak(port.clone(), heard));
        Herald { port, words, task, ending: watch::channel(None).0 }
    }

    pub fn say(&self, about: &str) {
        self.words.send_replace(Some(Starting::program(about)));
    }

    /// The program is about to end, because it can't start.
    pub async fn fail(self) {
        self.words.send_replace(Some(Starting::program_failed()));
        sleep(LAST_WORDS).await;
    }

    /// Lets the screen know when the Pi restarts or shuts down.
    pub fn announcing(&self, control: Arc<dyn Control>) -> Arc<dyn Control> {
        Arc::new(Announcing { control, ending: self.ending.clone() })
    }

    /// From now on the screen shows the machine. The answer says whether there is a screen.
    pub fn hand_over(
        self,
        machine: Machine,
        store: Arc<SqliteStore>,
        about: About,
    ) -> watch::Receiver<Option<ScreenInfo>> {
        let (told, info) = watch::channel(None);
        self.words.send_replace(None);
        let ending = self.ending.subscribe();
        tokio::spawn(async move {
            // Keeps `ending` open.
            let _ending = self.ending;
            let wire = self.task.await.ok().flatten();
            look_after(machine, store, self.port, about, wire, ending, told).await;
        });
        info
    }
}

/// Ends with the wire, if there is one by then.
async fn speak(
    port: Arc<dyn ScreenPort>,
    mut words: watch::Receiver<Option<Starting>>,
) -> Option<Box<dyn Wire>> {
    let mut seq = 0u16;
    loop {
        let mut wire = tokio::select! {
            wire = port.open() => wire,
            _ = words.wait_for(Option::is_none) => return None,
        };
        loop {
            let Some(starting) = words.borrow_and_update().clone() else { return Some(wire) };
            seq = seq.wrapping_add(1);
            let Ok(frame) = encode(seq, &ToScreen::Progress(Progress::Starting(starting))) else { break };
            if !matches!(timeout(STUCK, wire.write_all(&frame)).await, Ok(Ok(()))) {
                break;
            }
            tokio::select! {
                changed = words.changed() => if changed.is_err() { return None },
                () = sleep(EVERY) => {}
                // It gets an answer to its greeting once there is something to show.
                () = gone(&mut wire) => break,
            }
        }
        sleep(PAUSE).await;
    }
}

/// Reads and drops everything, until the wire is gone.
pub(super) async fn gone(wire: &mut (impl tokio::io::AsyncRead + Unpin)) {
    let mut bytes = [0; 256];
    while matches!(wire.read(&mut bytes).await, Ok(1..)) {}
}

struct Announcing {
    control: Arc<dyn Control>,
    ending: watch::Sender<Ending>,
}

impl Control for Announcing {
    fn order(&self, order: Order) -> Result<(), Problem> {
        self.control.order(order)?;
        // The program goes on for long enough to pass this on.
        let words = match order {
            Order::Restart => Progress::Starting(Starting::program("Starting the program again.")),
            Order::Reboot => Progress::Restarting,
            Order::Shutdown => Progress::ShuttingDown,
            Order::Flash => return Ok(()),
        };
        self.ending.send_replace(Some((words, Instant::now())));
        Ok(())
    }
}

/// Waits for the next change, or forever if there can't be one.
pub(super) async fn next(ending: &mut watch::Receiver<Ending>) {
    if ending.changed().await.is_err() {
        pending().await
    }
}
