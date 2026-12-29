//! The real cameras, through libcamera.
//!
//! Each camera has a worker, a small program of its own. So whatever goes wrong with a camera or its library
//! ends there, and the worker is started again.
//!
//! - [`RealCameras`] is what the machine sees. It starts the workers and asks them for pictures.
//! - The worker keeps its camera running, with a short and a long exposure by turns. [`shots`] says which frame
//!   may answer which question.
//! - Only the worker, `src/bin`, needs libcamera. The rest builds and is tested without it.

pub mod mount;
mod pixels;
mod real;
pub mod shots;
pub mod tuning;
pub mod wire;
pub mod worker;

pub use real::{RealCameras, Setup, Steps, Trace};
