//! The machine's Wi-Fi: getting it into a network without a command line, and never losing it.
//!
//! [`Radio`] is what the real Wi-Fi and the mock have in common. [`Keeper`] decides what to do with it: it
//! goes back when a new network doesn't work, and opens a network of its own where it knows none. The
//! machine works without any of this, and nothing waits for it.

mod keeper;
pub mod nm;
mod radio;
mod words;

pub use keeper::{Keeper, Status, Times};
pub use radio::{Heard, JoinError, Link, Look, Own, Password, Radio, RadioError, Wish};

/// The name of the network that the machine opens itself.
pub const OWN_NAME: &str = "Sir Twists-a-Lot";
