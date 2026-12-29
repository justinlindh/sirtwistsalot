//! The traits that the real machine and the mock both implement.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{broadcast, watch};
pub use twist_api::CameraId;
use twist_protocol::{FromPico, Refusal, ToPico};
pub use twist_vision::{Picture, ReadingFrames, Shots};

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum LinkError {
    #[error("the Pico doesn't answer")]
    Silent,
    #[error("the Pico refused: {0:?}")]
    Refused(Refusal),
    #[error("the Pico's program doesn't match this version")]
    Mismatch,
}

#[async_trait]
pub trait MotionLink: Send + Sync {
    /// Returns once the Pico has accepted or refused the command.
    async fn send(&self, command: ToPico) -> Result<(), LinkError>;
    fn events(&self) -> broadcast::Receiver<FromPico>;
    /// False while the Pico is silent.
    fn is_up(&self) -> watch::Receiver<bool>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraConfig {
    pub short_us: u32,
    pub long_us: u32,
    pub gain: f32,
    /// Fixed red and blue gains, as shares of the ones that suit plain white light.
    pub white_balance: [f32; 2],
    /// Lens positions in dioptres, top then lower.
    pub focus: [f32; 2],
}

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum CameraError {
    #[error("the {0:?} camera isn't answering")]
    Missing(CameraId),
    #[error("the cameras took too long")]
    Timeout,
}

/// How a picture was taken, as the camera itself says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shutter {
    pub exposure_us: u32,
    pub gain: f32,
    /// In dioptres.
    pub focus: Option<f32>,
    /// How much fine detail there is. Sharper is higher.
    pub sharpness: Option<f32>,
}

/// For people to look at. Nothing is decided by it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shutters {
    /// The latest picture of the top and the lower camera.
    pub live: [Option<Shutter>; 2],
    /// The latest pictures that were read, short and long, and how long that took from the question on.
    pub read: Option<([[Shutter; 2]; 2], Duration)>,
}

#[async_trait]
pub trait CameraSource: Send + Sync {
    /// Counts for every picture that is asked for from now on.
    async fn configure(&self, config: CameraConfig) -> Result<(), CameraError>;
    /// Short and long exposures from both cameras. The caller has switched the lights on.
    ///
    /// No light from before this call is in any row of the pictures, and none from after it returns. So whoever
    /// leaves the lights alone meanwhile knows what the pictures saw.
    async fn read(&self) -> Result<ReadingFrames, CameraError>;
    /// The live picture as JPEG, at a modest rate and size. `None` until there is one.
    fn preview(&self, camera: CameraId) -> watch::Receiver<Option<Arc<[u8]>>>;
    /// False while this camera is missing.
    fn is_up(&self, camera: CameraId) -> watch::Receiver<bool>;
    /// The pictures have shown that the cameras' cables are swapped. From now on each camera counts as the
    /// other, also after a restart.
    fn swap(&self);
    fn shutters(&self) -> Shutters {
        Shutters::default()
    }
}

/// A wire to the touchscreen, for the bytes of the frames that `twist-screen` describes.
pub trait Wire: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Wire for T {}

/// Where the touchscreen is plugged in, if there is one.
#[async_trait]
pub trait ScreenPort: Send + Sync {
    /// Waits until there is a wire, for as long as that takes. It is gone once reading ends or fails, or
    /// writing fails, and then this gives the next one.
    async fn open(&self) -> Box<dyn Wire>;
}

/// A jack for a speed mat. The mat only talks, so its wire is only read.
#[async_trait]
pub trait MatPort: Send + Sync {
    /// Waits until there is a wire, for as long as that takes, whether or not a mat is at its end. The wire
    /// is gone once reading ends or fails, and then this gives the next one.
    async fn open(&self) -> Box<dyn AsyncRead + Send + Unpin>;
}
