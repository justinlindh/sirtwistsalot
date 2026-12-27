//! Joins the real Pico and cameras to the server.

use std::sync::Arc;

use twist_machine::hardware::{CameraSource, MotionLink};

pub fn link() -> anyhow::Result<Arc<dyn MotionLink>> {
    anyhow::bail!("this build can't talk to a real Pico yet. Use --motion mock, or --mock for both halves")
}

pub fn cameras() -> anyhow::Result<Arc<dyn CameraSource>> {
    anyhow::bail!("this build has no real cameras yet. Use --cameras mock, or --mock for both halves")
}
