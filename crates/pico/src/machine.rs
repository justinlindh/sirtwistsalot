//! The program of the PIO state machines that make the STEP pulses.
//!
//! One runs per motor. STEP is its side-set pin and DIR its output pin. It runs at 50 MHz, so that one tick is
//! [`TICK_NS`](crate::steps::TICK_NS).
//!
//! It takes each word by itself instead of ahead of time, so that where it stands always tells how many pulses
//! have come.

use pio::{Program, pio_asm};

/// What the state machines' clock is divided to.
pub const HZ: u32 = 50_000_000;

pub fn program() -> Program<32> {
    pio_asm!(
        ".side_set 1",
        ".wrap_target",
        "    pull block        side 0",
        "    out pins, 1       side 0",
        "    out x, 31         side 0",
        "low:",
        "    jmp x-- low       side 0",
        "    set y, 5          side 1 [3]",
        "high:",
        "    jmp y-- high      side 1 [15]",
        ".wrap",
    )
    .program
}

/// Whether a halted state machine has taken a word whose pulse hasn't come yet. `at` is its next instruction, from
/// the start of the program, and `step_high` the level of its STEP pin.
pub const fn before_rise(at: u8, step_high: bool) -> bool {
    !step_high && at >= 1 && at <= 4
}
