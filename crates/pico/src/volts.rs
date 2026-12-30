//! The motor voltage, as the ADC sees it.

/// Resistors of 120 kΩ and 10 kΩ.
pub const DIVIDER: u32 = 13;
/// The ADC compares with the Pico's own supply.
const FULL_SCALE_MV: u32 = 3300;
const FULL_SCALE: u32 = 4096;

/// How many readings make one value.
///
/// The drivers cut their current off and on some 30 000 times a second, which shows on the supply. At
/// [`READINGS_PER_S`] these cover several such periods, and still less time than the main loop may take for a round.
pub const READINGS: usize = 32;
pub const READINGS_PER_S: u32 = 100_000;

/// The mean of the latest readings, in millivolts at the motors.
pub fn motor_mv(readings: &[u16]) -> u32 {
    let sum: u32 = readings.iter().map(|r| u32::from(r & 0xfff)).sum();
    let steps = FULL_SCALE * readings.len().max(1) as u32;
    (u64::from(sum) * u64::from(FULL_SCALE_MV * DIVIDER) / u64::from(steps)) as u32
}
