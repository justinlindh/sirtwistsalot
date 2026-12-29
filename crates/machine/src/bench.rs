//! Pictures for people who set up the cameras, whatever is calibrated so far. Moves nothing.

use std::sync::Arc;
use std::time::Duration;

use twist_api::{CalibrationStep, Problem};
use twist_protocol::ToPico;
use twist_types::Activity;
use twist_vision::{Calibration, ReadingFrames, design};

use crate::hardware::Shutters;
use crate::owner::{Halt, Owner};
use crate::problem;

/// The lights have really gone out by then.
const FADED: Duration = Duration::from_millis(300);

/// Pictures in one light, and how they were taken.
#[derive(Clone, Debug)]
pub struct Taken {
    pub frames: Arc<ReadingFrames>,
    pub shutters: Shutters,
}

/// The same scene without and with the lights.
#[derive(Clone, Debug)]
pub struct PhotoSet {
    /// Only if it was asked for.
    pub dark: Option<Taken>,
    pub lit: Taken,
    /// What to look at them with.
    pub calibration: Calibration,
    /// The corners come from the design, since nobody has placed them yet.
    pub as_designed: bool,
}

impl Owner {
    pub async fn photo_set(&mut self, dark: bool) -> Result<PhotoSet, Problem> {
        self.post(ToPico::Activity(Activity::Reading));
        let result = self.take_set(dark).await;
        self.post(ToPico::Activity(Activity::Idle));
        self.set_lights();
        result.map_err(|halt| match halt {
            Halt::Stopped(p) | Halt::Failed(p) => p,
            Halt::Cancelled | Halt::Skipped => problem::stopped_by_user(),
            Halt::OtherTips(_) => problem::internal(),
        })
    }

    async fn take_set(&mut self, dark: bool) -> Result<PhotoSet, Halt> {
        self.take_cameras().await?;
        let dark = if dark {
            self.send(ToPico::Lights { ms: 0 }).await?;
            self.during(tokio::time::sleep(FADED)).await?;
            let cameras = self.cameras.clone();
            let frames = self.during(async move { cameras.read().await }).await??;
            Some(Taken { frames: Arc::new(frames), shutters: self.cameras.shutters() })
        } else {
            None
        };
        let frames = self.photograph().await?;
        let lit = Taken { frames, shutters: self.cameras.shutters() };
        let mut calibration = self.vision();
        let as_designed = !self.calibration.done.contains_key(&CalibrationStep::Cameras);
        if as_designed {
            calibration.faces = design::faces();
        }
        Ok(PhotoSet { dark, lit, calibration, as_designed })
    }
}
