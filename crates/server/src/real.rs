//! Joins the real Pico, cameras and touchscreen to the server.

use std::sync::Arc;

use twist_machine::hardware::{CameraSource, MotionLink, ScreenPort};

use crate::screen::serial::SerialPort;

/// The Pi's pins 32 and 33.
const SCREEN: &str = "/dev/ttyAMA4";

pub fn link() -> anyhow::Result<Arc<dyn MotionLink>> {
    anyhow::bail!("this build can't talk to a real Pico yet. Use --motion mock, or --mock for both halves")
}

pub fn cameras() -> anyhow::Result<Arc<dyn CameraSource>> {
    anyhow::bail!("this build has no real cameras yet. Use --cameras mock, or --mock for both halves")
}

/// It may be missing, which is no reason not to start.
pub fn screen() -> Arc<dyn ScreenPort> {
    Arc::new(SerialPort::new(SCREEN))
}
