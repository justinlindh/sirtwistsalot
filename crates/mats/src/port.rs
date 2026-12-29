//! The serial port that a mat's wire ends in. Nothing is ever sent to it.

use std::fs::File;
use std::io;
use std::path::Path;

use rustix::fs::{Mode, OFlags};
use rustix::termios::{ControlModes, OptionalActions, tcgetattr, tcsetattr};

pub const BAUD: u32 = 1200;

/// Neither this nor reading from the port ever waits.
pub fn open(path: &Path) -> io::Result<File> {
    let flags = OFlags::RDONLY | OFlags::NOCTTY | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let port = File::from(rustix::fs::open(path, flags, Mode::empty())?);
    let mut settings = tcgetattr(&port)?;
    settings.make_raw();
    settings.control_modes &= !(ControlModes::CSTOPB | ControlModes::CRTSCTS);
    // Nobody drives the lines of a modem.
    settings.control_modes |= ControlModes::CLOCAL | ControlModes::CREAD;
    settings.set_speed(BAUD)?;
    tcsetattr(&port, OptionalActions::Flush, &settings)?;
    Ok(port)
}
