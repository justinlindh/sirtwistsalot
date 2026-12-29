//! Joins the real Pico, cameras, touchscreen, speed mats and radio to the server.

use std::sync::Arc;

use twist_machine::hardware::{CameraSource, MatPort, MotionLink, ScreenPort};
use twist_smartcube::radio::Radio;

use crate::mats::serial::SerialMat;
use crate::screen::serial::SerialPort;

pub fn link() -> anyhow::Result<Arc<dyn MotionLink>> {
    anyhow::bail!("this build can't talk to a real Pico yet. Use --motion mock, or --mock for both halves")
}

pub fn cameras() -> anyhow::Result<Arc<dyn CameraSource>> {
    anyhow::bail!("this build has no real cameras yet. Use --cameras mock, or --mock for both halves")
}

/// It may be missing, which is no reason not to start.
#[cfg(all(feature = "bluetooth", target_os = "linux"))]
pub fn radio() -> Arc<dyn Radio> {
    Arc::new(twist_smartcube::bluez::BlueZ::new())
}

#[cfg(not(all(feature = "bluetooth", target_os = "linux")))]
pub fn radio() -> Arc<dyn Radio> {
    tracing::info!("This build can't use Bluetooth, so it finds no smart cubes.");
    Arc::new(crate::cubes::NoRadio)
}

/// It may be missing, which is no reason not to start.
pub fn screen() -> Arc<dyn ScreenPort> {
    Arc::new(SerialPort::new(twist_startup::port::PATH))
}

/// The two jacks on the case, on pins 29 and 21. Either may be empty.
pub fn mats() -> Vec<Arc<dyn MatPort>> {
    ["/dev/ttyAMA2", "/dev/ttyAMA3"].map(|path| Arc::new(SerialMat::new(path)) as _).into()
}
