//! Why the Pico has started.

use twist_protocol::ResetReason;

/// What the chip still knows after a reset.
#[derive(Clone, Copy, Debug, Default)]
pub struct Traces {
    /// The chip had no power. This stays set through every reset that doesn't touch the power manager, such as one
    /// from a debugger or the watchdog.
    pub had_no_power: bool,
    pub watchdog: bool,
    /// This program has run before, since the chip got power or RUN was low.
    pub ran_before: bool,
}

/// `PowerUp` lets the controller move the motors a little without being asked, and take the drivers' phase for
/// known. So it has to be certain.
pub const fn reason(traces: Traces) -> ResetReason {
    match traces {
        Traces { watchdog: true, ran_before: true, .. } => ResetReason::Watchdog,
        Traces { had_no_power: true, watchdog: false, ran_before: false } => ResetReason::PowerUp,
        _ => ResetReason::Requested,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_start_with_power_is_a_power_up() {
        let at = |had_no_power, watchdog, ran_before| reason(Traces { had_no_power, watchdog, ran_before });
        assert_eq!(at(true, false, false), ResetReason::PowerUp);
        assert_eq!(at(true, true, true), ResetReason::Watchdog);
        // A debugger has reset the core, after flashing it for example.
        assert_eq!(at(true, false, true), ResetReason::Requested);
        // The boot program has restarted the chip after a first flashing over USB.
        assert_eq!(at(true, true, false), ResetReason::Requested);
        // The RUN pin, or a dip of the supply.
        assert_eq!(at(false, false, false), ResetReason::Requested);
    }
}
