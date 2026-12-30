//! Joins the real Pico, cameras, touchscreen, speed mats and radio to the server.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use twist_camera::{RealCameras, Setup};
use twist_machine::hardware::{CameraSource, MotionLink, ScreenPort};
use twist_smartcube::radio::Radio;
use twist_wifi::nm::NetworkManager;

use crate::pico::{self, SerialPico};
use crate::screen::serial::SerialPort;
use crate::system::PiControl;

/// It may be missing, or silent. Then the page says so.
pub fn link(port: Option<PathBuf>) -> Arc<dyn MotionLink> {
    SerialPico::start(port.unwrap_or_else(|| pico::PATH.into()))
}

/// They may be missing, which is no reason not to start. `data` is where they keep what they remember.
pub fn cameras(data: &Path) -> Arc<dyn CameraSource> {
    Arc::new(RealCameras::start(Setup::here(data)))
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
pub fn mats() -> Vec<PathBuf> {
    vec!["/dev/ttyAMA2".into(), "/dev/ttyAMA3".into()]
}

/// Only with somebody who may control this Raspberry Pi. So the network settings of any other computer are
/// never touched.
pub fn wifi(_: &PiControl) -> Arc<dyn twist_wifi::Radio> {
    Arc::new(NetworkManager::new())
}
