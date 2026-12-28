//! What must survive a power cut, kept by whoever starts the machine.

use twist_api::{Problem, Reading, RunDetail, RunSummary, Settings};
use twist_vision::ReadingFrames;

use crate::calibration::CalibrationData;
use crate::memory::KnownCube;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct StoreError(pub String);

pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Default)]
pub struct Saved {
    pub settings: Option<Settings>,
    pub calibration: Option<CalibrationData>,
    pub last_run: Option<RunSummary>,
    /// The cube that was inside when the machine was last closed.
    pub cube: Option<KnownCube>,
    /// Numbers that haven't been used yet.
    pub next_run: i64,
    pub next_reading: i64,
    /// What the user should know about the stored data, such as that a part of it was lost.
    pub notice: Option<Problem>,
}

/// These block, and are called away from the machine's own task.
pub trait Store: Send + Sync {
    fn load(&self) -> Result<Saved>;
    fn save_settings(&self, settings: &Settings, at: i64, changed: &[String]) -> Result<()>;
    fn settings_version(&self, version: i64) -> Result<Option<Settings>>;
    fn save_calibration(&self, calibration: &CalibrationData, at: i64) -> Result<()>;
    fn save_cube(&self, cube: Option<&KnownCube>) -> Result<()>;
    /// Notes that a run has begun, so that a power cut leaves a trace.
    fn begin_run(&self, run: &RunDetail) -> Result<()>;
    fn finish_run(&self, run: &RunDetail) -> Result<()>;
    fn save_reading(&self, run: Option<i64>, reading: &Reading) -> Result<()>;
    fn update_reading(&self, reading: &Reading) -> Result<()>;
    fn save_pictures(&self, run: i64, reading: i64, frames: &ReadingFrames) -> Result<()>;
    /// Deletes the pictures of all but the latest `keep` runs that have any.
    fn prune_pictures(&self, keep: u32) -> Result<()>;
}
