//! What the rest needs of a Bluetooth radio. The real one is in `bluez`, and the mock has its own.

use std::collections::HashSet;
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

/// Two radios as one, such as the real one beside that of the mock. If one is missing, the other goes on.
pub struct Both {
    one: Arc<dyn Radio>,
    other: Arc<dyn Radio>,
    /// The cubes that `other` has heard last.
    of_other: Mutex<HashSet<Address>>,
}

impl Both {
    pub fn new(one: Arc<dyn Radio>, other: Arc<dyn Radio>) -> Self {
        Both { one, other, of_other: Mutex::default() }
    }

    fn of_other(&self) -> MutexGuard<'_, HashSet<Address>> {
        self.of_other.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[async_trait]
impl Radio for Both {
    async fn look(&self, found: mpsc::Sender<Found>) -> RadioError {
        let ((to_one, mut from_one), (to_other, mut from_other)) = (mpsc::channel(16), mpsc::channel(16));
        let (mut one, mut other) = (self.one.look(to_one), self.other.look(to_other));
        let mut errors = [None, None];
        loop {
            let cube = tokio::select! {
                e = &mut one, if errors[0].is_none() => {
                    errors[0] = Some(e);
                    None
                }
                e = &mut other, if errors[1].is_none() => {
                    errors[1] = Some(e);
                    None
                }
                Some(cube) = from_one.recv() => {
                    self.of_other().remove(&cube.address);
                    Some(cube)
                }
                Some(cube) = from_other.recv() => {
                    self.of_other().insert(cube.address);
                    Some(cube)
                }
            };
            if let Some(cube) = cube
                && found.send(cube).await.is_err()
            {
                return RadioError::Failed("nobody listens".into());
            }
            if let [Some(one), Some(other)] = &errors {
                // Only without any radio is there none.
                return if *one == RadioError::Missing { other.clone() } else { one.clone() };
            }
        }
    }

    async fn connect(&self, cube: &Found) -> Result<Link, RadioError> {
        let of_other = self.of_other().contains(&cube.address);
        if of_other { self.other.connect(cube).await } else { self.one.connect(cube).await }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use tokio::time::timeout;

    use super::*;

    /// Hears one cube all the time, unless it's unplugged.
    struct Fake {
        cube: u8,
        plugged: AtomicBool,
    }

    impl Fake {
        fn new(cube: u8, plugged: bool) -> Arc<Self> {
            Arc::new(Fake { cube, plugged: AtomicBool::new(plugged) })
        }

        fn plug(&self, plugged: bool) {
            self.plugged.store(plugged, Ordering::Relaxed);
        }
    }

    fn cube(n: u8) -> Found {
        Found { address: Address([n; 6]), name: "GAN".into(), signal: None, connected: false }
    }

    #[async_trait]
    impl Radio for Fake {
        async fn look(&self, found: mpsc::Sender<Found>) -> RadioError {
            while self.plugged.load(Ordering::Relaxed) {
                let _ = found.send(cube(self.cube)).await;
                sleep(Duration::from_millis(100)).await;
            }
            RadioError::Missing
        }

        /// Its error tells which one was asked.
        async fn connect(&self, _: &Found) -> Result<Link, RadioError> {
            Err(RadioError::Failed(self.cube.to_string()))
        }
    }

    /// The cubes that are heard within two seconds, and the error if there was one.
    async fn look(radio: &dyn Radio) -> (HashSet<u8>, Option<RadioError>) {
        let (tx, mut rx) = mpsc::channel(1000);
        let error = timeout(Duration::from_secs(2), radio.look(tx)).await.ok();
        let mut heard = HashSet::new();
        while let Ok(found) = rx.try_recv() {
            heard.insert(found.address.0[0]);
        }
        (heard, error)
    }

    #[tokio::test(start_paused = true)]
    async fn both_radios_are_heard_and_each_cube_is_connected_by_its_own() {
        let both = Both::new(Fake::new(1, true), Fake::new(2, true));
        assert_eq!(look(&both).await, (HashSet::from([1, 2]), None));
        for n in [1, 2] {
            let asked = both.connect(&cube(n)).await.err();
            assert_eq!(asked, Some(RadioError::Failed(n.to_string())));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_missing_radio_leaves_the_other_one_alone() {
        let (one, other) = (Fake::new(1, false), Fake::new(2, true));
        let both = Both::new(one.clone(), other.clone());
        assert_eq!(look(&both).await, (HashSet::from([2]), None));
        one.plug(true);
        other.plug(false);
        assert_eq!(look(&both).await, (HashSet::from([1]), None));
        one.plug(false);
        assert_eq!(look(&both).await, (HashSet::new(), Some(RadioError::Missing)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_watched_radio_tells_what_is_wrong_until_it_works_again() {
        let radio = Fake::new(1, false);
        let watched = Watched::new(radio.clone());
        look(&watched).await;
        assert_eq!(watched.trouble(), Some(RadioError::Missing));
        radio.plug(true);
        look(&watched).await;
        assert_eq!(watched.trouble(), None);
    }
}
