//! The serial port to the touchscreen.

use std::fs::File;
use std::io;
use std::os::fd::AsFd;
use std::path::Path;

use rustix::fs::{CWD, Mode, OFlags};
use rustix::termios::{ControlModes, OptionalActions, tcgetattr, tcsetattr};

/// The Pi's pins 32 and 33.
pub const PATH: &str = "/dev/ttyAMA4";
pub const BAUD: u32 = 921_600;

pub fn open(path: &Path) -> io::Result<File> {
    open_at(CWD, path)
}

/// The same with a path inside the folder `dir`. Neither this nor using the port ever waits.
pub fn open_at(dir: impl AsFd, path: &Path) -> io::Result<File> {
    let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let port = File::from(rustix::fs::openat(dir, path, flags, Mode::empty())?);
    let mut settings = tcgetattr(&port)?;
    settings.make_raw();
    settings.control_modes &= !(ControlModes::CSTOPB | ControlModes::CRTSCTS);
    // Nobody drives the lines of a modem.
    settings.control_modes |= ControlModes::CLOCAL | ControlModes::CREAD;
    settings.set_speed(BAUD)?;
    tcsetattr(&port, OptionalActions::Flush, &settings)?;
    Ok(port)
}
