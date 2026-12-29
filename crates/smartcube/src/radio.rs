//! What the rest needs of a Bluetooth radio. The real one is in `bluez`, and the mock has its own.

use std::future::pending;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::sleep;

use crate::Address;
use crate::packet::Generation;

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum RadioError {
    /// None is plugged in, it's switched off, or nothing on this computer looks after it.
    #[error("there is no Bluetooth")]
    Missing,
    #[error("the cube didn't answer in time")]
    Timeout,
    #[error("it's no smart cube of a known kind")]
    Unknown,
    #[error("{0}")]
    Failed(String),
}

/// A cube that is awake and near.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub address: Address,
    pub name: String,
    /// How well it was heard, in dBm. Closer to zero is better.
    pub signal: Option<i16>,
    /// This computer is connected to it already: since before this program was started anew, or for another
    /// program. Such a cube doesn't call any more.
    pub connected: bool,
}

/// An open connection. It ends when either side drops its channels.
pub struct Link {
    pub generation: Generation,
    /// The addresses that may have made the cube's key, the likeliest first.
    pub addresses: Vec<Address>,
    /// As they came from the air, in order. Ends with the connection.
    pub packets: mpsc::Receiver<Vec<u8>>,
    pub commands: mpsc::Sender<Vec<u8>>,
    /// Done once everything is put away.
    pub closed: JoinHandle<()>,
}

/// Finds cubes and connects to them. Every call comes back in reasonable time, whatever the radio does.
#[async_trait]
pub trait Radio: Send + Sync {
    /// Looks for cubes until it is dropped, and hands over each one as it's heard, again and again. Ends only
    /// with an error. Says nothing about any other device.
    async fn look(&self, found: mpsc::Sender<Found>) -> RadioError;

    /// Never while looking, since few radios can do both.
    async fn connect(&self, cube: &Found) -> Result<Link, RadioError>;
}

/// A search that goes on for so long without an error has a radio.
const WORKS: Duration = Duration::from_secs(1);

/// Remembers what is wrong with a radio, for whoever asks.
pub struct Watched {
    radio: Arc<dyn Radio>,
    trouble: Mutex<Option<RadioError>>,
}

impl Watched {
    pub fn new(radio: Arc<dyn Radio>) -> Self {
        Watched { radio, trouble: Mutex::default() }
    }

    fn state(&self) -> MutexGuard<'_, Option<RadioError>> {
        self.trouble.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `None` while it works.
    pub fn trouble(&self) -> Option<RadioError> {
        self.state().clone()
    }

    fn is(&self, trouble: Option<RadioError>) {
        let before = std::mem::replace(&mut *self.state(), trouble.clone());
        match trouble {
            Some(e) if before.as_ref() != Some(&e) => tracing::info!("No real smart cubes: {e}."),
            None if before.is_some() => tracing::info!("Real smart cubes can be heard now."),
            _ => {}
        }
    }
}

#[async_trait]
impl Radio for Watched {
    async fn look(&self, found: mpsc::Sender<Found>) -> RadioError {
        let works = async {
            sleep(WORKS).await;
            self.is(None);
            pending().await
        };
        let error = tokio::select! {
            e = self.radio.look(found) => e,
            e = works => e,
        };
        self.is(Some(error.clone()));
        error
    }

    async fn connect(&self, cube: &Found) -> Result<Link, RadioError> {
        self.radio.connect(cube).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use tokio::time::timeout;

    use super::*;

    /// Hears nothing, and says whether it's plugged in.
    struct Fake(AtomicBool);

    #[async_trait]
    impl Radio for Fake {
        async fn look(&self, _: mpsc::Sender<Found>) -> RadioError {
            if self.0.load(Ordering::Relaxed) { pending().await } else { RadioError::Missing }
        }

        async fn connect(&self, _: &Found) -> Result<Link, RadioError> {
            Err(RadioError::Timeout)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_watched_radio_tells_what_is_wrong_until_it_works_again() {
        let radio = Arc::new(Fake(AtomicBool::new(false)));
        let watched = Watched::new(radio.clone());
        let look = || timeout(Duration::from_secs(2), watched.look(mpsc::channel(1).0));
        assert_eq!(look().await, Ok(RadioError::Missing));
        assert_eq!(watched.trouble(), Some(RadioError::Missing));
        radio.0.store(true, Ordering::Relaxed);
        assert!(look().await.is_err(), "it goes on looking");
        assert_eq!(watched.trouble(), None);
    }
}
