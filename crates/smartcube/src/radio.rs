//! What the rest needs of a Bluetooth radio. The real one is in `bluez`, and the mock has its own.

use async_trait::async_trait;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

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
