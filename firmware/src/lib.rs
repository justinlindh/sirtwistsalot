//! The Pico's hardware, behind the traits of `twist-pico`.
//!
//! Everything here talks to the chip's registers. Decisions belong in the crates `controller`, `motion` and `pico`,
//! where tests can reach them.
#![no_std]

pub mod adc;
pub mod board;
pub mod dma;
pub mod flash;
pub mod last_words;
pub mod pins;
pub mod start;
pub mod steppers;
pub mod uart;

pub use embassy_rp::pac;

/// Tells which program this is. The package sets it, so that the Pi can see if the Pico has the right one.
pub const VERSION: &str = match option_env!("PICO_VERSION") {
    Some(version) => version,
    None => concat!(env!("CARGO_PKG_VERSION"), " development"),
};
const _: () = assert!(VERSION.len() <= 32, "the version doesn't fit into its message");

/// The speed of the processor, and of most else in the chip.
pub const SYSTEM_HZ: u32 = 150_000_000;
