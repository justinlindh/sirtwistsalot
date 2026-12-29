//! Speed mats that send their display over a wire: finding the frames, and what they mean.
//!
//! [`frame`] turns bytes into frames, [`mat`] turns frames into what a person would say about the mat, and
//! [`sound`] turns the samples of a sound input into bytes. None of them reads anything or looks at a
//! clock. [`port`] opens a serial port, and [`pretend`] is a mat for the mock and for tests.

pub mod frame;
pub mod mat;
pub mod port;
pub mod pretend;
pub mod sound;

pub use frame::{Decoder, Found, Frame, Sign};
pub use mat::{Mat, Phase, Shown, Time};
