//! Which pin does what. The build guide is the authority.

/// The Pi's pin 10 listens here.
pub const TX: usize = 0;
/// The Pi's pin 8 talks here.
pub const RX: usize = 1;
/// STEP of the six motors, in the order of `Face::MOTORS`.
pub const STEP: [usize; 6] = [2, 3, 4, 5, 6, 7];
pub const DIR: [usize; 6] = [8, 9, 10, 11, 12, 13];
/// M0, M1 and M2 of all six drivers.
pub const MODE: [usize; 3] = [14, 15, 16];
/// High is off.
pub const ENABLE: usize = 17;
/// Low is pressed.
pub const START: usize = 18;
pub const LIGHTS: usize = 19;
/// Low if a driver has tripped, or the loop is open.
pub const FAULT: usize = 20;
pub const BLUE: usize = 21;
/// High while lid, lever and heat switch are closed.
pub const LOOP: usize = 22;
/// The motor voltage, divided by [`DIVIDER`](crate::volts::DIVIDER).
pub const VOLTAGE: usize = 26;
pub const RED: usize = 27;
pub const GREEN: usize = 28;

/// The levels of M0, M1 and M2, as the lowest three bits. Nonsense gives the finest steps, which are the slowest.
pub const fn mode_bits(microsteps: u8) -> u8 {
    match microsteps {
        1 => 0b000,
        2 => 0b001,
        4 => 0b010,
        8 => 0b011,
        16 => 0b100,
        _ => 0b101,
    }
}
