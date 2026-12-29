//! Speaks to the touchscreen while the Raspberry Pi starts and once everything on it has ended, when the
//! `sirtwist` program doesn't run.
//!
//! The scripts that start the Pi leave a note about the present step, see [`note`]. A small static program
//! repeats it to the screen, see [`speaker`]. Nobody waits for either, and a missing port, screen or note
//! changes nothing about the start.

pub mod note;
pub mod port;
pub mod speaker;
