//! The time of day, on a computer that may not know it.
//!
//! The Pi's clock stops while it has no power, and is set right only once there's a network. Until
//! then it can be months behind, and new runs would seem older than earlier ones.

use std::time::Instant;

use twist_machine::{Clock, wall_clock};

/// A clock that goes on from `latest`, the last time that's stored, while the computer's own is
/// behind it.
pub fn going_on_from(latest: Option<i64>) -> Clock {
    from(latest, wall_clock())
}

fn from(latest: Option<i64>, clock: Clock) -> Clock {
    let Some(latest) = latest else { return clock };
    let started = Instant::now();
    std::sync::Arc::new(move || clock().max(latest + 1 + started.elapsed().as_millis() as i64))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

    use super::*;

    #[test]
    fn never_goes_back_behind_the_history() {
        let computer = Arc::new(AtomicI64::new(5));
        let own = computer.clone();
        let clock = from(Some(1000), Arc::new(move || own.load(Relaxed)));
        let first = clock();
        assert!((1001..60_000).contains(&first), "{first}");
        assert!(clock() >= first);
        // The network has set it right.
        computer.store(1_000_000, Relaxed);
        assert_eq!(clock(), 1_000_000);
    }
}
