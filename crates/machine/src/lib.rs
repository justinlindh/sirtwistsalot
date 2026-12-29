//! Runs, settings and calibration, on top of the hardware traits.

mod actions;
pub mod bench;
pub mod brains;
mod cables;
pub mod calibration;
pub mod drift;
#[cfg(feature = "fakes")]
pub mod fakes;
mod guide;
mod handle;
pub mod hardware;
mod heal;
pub mod memory;
mod movement;
pub mod orientation;
mod owner;
mod pacing;
pub mod problem;
mod puppet;
mod run;
mod selftest;
pub mod settings;
mod slack;
mod square;
pub mod store;
mod tips;
mod white;
mod writer;

pub use handle::{Backup, Clock, Health, Machine, Parts, Snapshot, wall_clock};
pub use pacing::LONGEST as LONGEST_RUN;
pub use puppet::{Hand, HandNews};
pub use run::{Armed, Early};
