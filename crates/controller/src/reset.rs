//! Why the Pico has started, and what that says about the drivers.

use twist_protocol::ResetReason;

/// Bits of the RP2350's register `POWMAN_CHIP_RESET`, by their names in the datasheet.
const HAD_POR: u32 = 1 << 16;
const HAD_BOR: u32 = 1 << 17;
/// All bits that name a reason.
const HAD_ANY: u32 = 0x1fff_0000;

/// What the chip still knows after a reset. The wrapper passes it on as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Traces {
    /// The register `POWMAN_CHIP_RESET`.
    pub chip_reset: u32,
    /// The register `WATCHDOG_REASON` isn't zero.
    pub watchdog: bool,
    /// The program has left a mark in a register that only a loss of power or RUN clears.
    pub ran_before: bool,
}

impl Traces {
    /// The power has come on.
    pub const POWER_ON: Traces = Traces { chip_reset: HAD_POR, watchdog: false, ran_before: false };
    /// The program hung, or restarted itself after a panic.
    pub const WATCHDOG: Traces = Traces { chip_reset: HAD_POR, watchdog: true, ran_before: true };

    /// Only a chip whose own supply was gone gives `PowerUp`. That is evidence about the drivers as well: the 5 V
    /// that feed the Pico also hold their RESET high.
    ///
    /// - After a short time without power the chip names a brown-out, since its power-on reset only fires once.
    /// - `HAD_POR` outlasts every reset of the processor alone, such as one by a debugger. The mark tells those.
    /// - Whatever is unclear isn't a `PowerUp`.
    pub const fn reason(self) -> ResetReason {
        let had = self.chip_reset & HAD_ANY;
        let only_power = had != 0 && had & !(HAD_POR | HAD_BOR) == 0;
        match self {
            Traces { watchdog: true, ran_before: true, .. } => ResetReason::Watchdog,
            Traces { watchdog: false, ran_before: false, .. } if only_power => ResetReason::PowerUp,
            _ => ResetReason::Requested,
        }
    }
}
