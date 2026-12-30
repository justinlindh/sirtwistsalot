//! The motor voltage. The ADC measures all the time, into a small ring.

use core::ptr::addr_of_mut;

use twist_pico::pins::VOLTAGE;
use twist_pico::volts::{READINGS, READINGS_PER_S, motor_mv};

use crate::pac::dma::vals::DataSize;
use crate::{dma, pac, start};

const RING_BYTES: usize = READINGS * 2;
const _: () = assert!(RING_BYTES.is_power_of_two());

/// The DMA wants a ring at a multiple of its size.
#[repr(align(64))]
struct Ring([u16; READINGS]);
const _: () = assert!(align_of::<Ring>() >= RING_BYTES);

static mut LATEST: Ring = Ring([0; READINGS]);

/// The ADC's own clock.
pub const ADC_HZ: u32 = 48_000_000;
const FIRST_PIN: usize = 26;

/// Starts to measure, and waits until the first mean is a mean.
pub fn set_up() {
    start::wake(|w| w.set_adc(true));
    let adc = pac::ADC;
    adc.cs().write(|w| w.set_en(true));
    while !adc.cs().read().ready() {}
    adc.div().write(|w| w.set_int((ADC_HZ / READINGS_PER_S - 1) as u16));
    adc.fcs().write(|w| {
        w.set_en(true);
        w.set_dreq_en(true);
        w.set_thresh(1);
    });
    // SAFETY: The ring is static, and only read through volatile reads.
    unsafe {
        let ring = addr_of_mut!(LATEST.0);
        let from = adc.fifo().as_ptr();
        dma::start(
            dma::VOLTAGE,
            from.cast(),
            ring.cast(),
            dma::FOREVER | 1,
            DataSize::SIZE_HALFWORD,
            dma::pace::ADC,
            |w| {
                w.set_incr_write(true);
                w.set_ring_sel(true);
                w.set_ring_size(RING_BYTES.trailing_zeros() as u8);
            },
        );
    }
    adc.cs().modify(|w| {
        w.set_ainsel((VOLTAGE - FIRST_PIN) as u8);
        w.set_start_many(true);
    });
    let until = start::now() + 2 * READINGS as u64 * 1_000_000 / u64::from(READINGS_PER_S);
    while start::now() < until {}
}

pub fn motor_millivolts() -> u32 {
    // SAFETY: Within the ring, which only the DMA changes.
    let readings: [u16; READINGS] =
        core::array::from_fn(|i| unsafe { addr_of_mut!(LATEST.0).cast::<u16>().add(i).read_volatile() });
    motor_mv(&readings)
}
