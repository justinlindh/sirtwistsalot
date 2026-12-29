//! From the reset to the main loop.

use core::ptr::{addr_of, addr_of_mut};

use embassy_rp::Peripherals;
use embassy_rp::clocks::{ClockConfig, clk_adc_freq, clk_peri_freq, clk_sys_freq};
use embassy_rp::config::Config;
use twist_pico::start::{Traces, reason};
use twist_protocol::ResetReason;

use crate::adc::ADC_HZ;
use crate::{SYSTEM_HZ, flash, pac, pins};

/// A stuck main loop is over after this long. One round of it takes well under half a millisecond.
pub const WATCHDOG_US: u32 = 10_000;

/// In a register that only a loss of power, or RUN, clears.
const RAN_BEFORE: u32 = 0x5143_7a4c;

/// The first code that runs, and the only code in flash. Copies the program to RAM, and goes on there.
#[unsafe(naked)]
#[unsafe(no_mangle)]
#[unsafe(link_section = ".boot")]
extern "C" fn boot() -> ! {
    core::arch::naked_asm!(
        // Whoever ran before may have left a limit for a stack of its own.
        "movs r0, #0",
        "msr msplim, r0",
        "movw r0, :lower16:__sprogram",
        "movt r0, :upper16:__sprogram",
        "movw r1, :lower16:__eprogram",
        "movt r1, :upper16:__eprogram",
        "movw r2, :lower16:__lprogram",
        "movt r2, :upper16:__lprogram",
        "2:",
        "cmp r0, r1",
        "beq 3f",
        "ldr r3, [r2], #4",
        "str r3, [r0], #4",
        "b 2b",
        "3:",
        "dsb",
        "isb",
        "movw r0, :lower16:Reset",
        "movt r0, :upper16:Reset",
        "bx r0",
    )
}

const VECTORS: usize = 16 + 52;

/// The chip wants a table of this size at a multiple of 512.
#[repr(align(512))]
struct Vectors([u32; VECTORS]);

#[unsafe(link_section = ".uninit.VECTORS")]
static mut VECTORS_IN_RAM: Vectors = Vectors([0; VECTORS]);

/// Gets the chip going. The motors are off from the first moment, since resistors hold ENABLE high until then.
pub fn chip() -> (ResetReason, Peripherals) {
    // A debugger may have reset the processor alone, in the middle of anything.
    pins::motors(false);
    move_vectors();

    let watchdog = pac::WATCHDOG;
    let reason = {
        let why = watchdog.reason().read();
        reason(Traces {
            had_no_power: pac::POWMAN.chip_reset().read().had_por(),
            watchdog: why.timer() || why.force(),
            ran_before: watchdog.scratch0().read() == RAN_BEFORE,
        })
    };
    watchdog.scratch0().write_value(RAN_BEFORE);

    let mut config = Config::default();
    config.clocks = ClockConfig::system_freq(SYSTEM_HZ).unwrap();
    // This also resets all pins.
    let peripherals = embassy_rp::init(config);
    pins::set_up();
    // The serial line and the ADC count on these.
    assert_eq!((clk_sys_freq(), clk_peri_freq(), clk_adc_freq()), (SYSTEM_HZ, SYSTEM_HZ, ADC_HZ));
    flash::take_over();
    (reason, peripherals)
}

/// The flash can't be read while it's written, and a fault may come then as well.
fn move_vectors() {
    unsafe extern "C" {
        static __vector_table: [u32; VECTORS];
    }
    // SAFETY: Nothing else uses the table in RAM, and no interrupt is on yet.
    unsafe {
        addr_of_mut!(VECTORS_IN_RAM.0).write(addr_of!(__vector_table).read());
        (*cortex_m::peripheral::SCB::PTR).vtor.write(addr_of!(VECTORS_IN_RAM) as u32);
    }
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

/// From here on, somebody has to call [`feed`] all the time.
pub fn watchdog() {
    // Resets everything but the two oscillators, so that all pins float.
    let mut all = pac::psm::regs::Wdsel(0x01ff_ffff);
    all.set_rosc(false);
    all.set_xosc(false);
    pac::PSM.wdsel().write_value(all);
    feed(WATCHDOG_US);
    pac::WATCHDOG.ctrl().modify(|w| w.set_enable(true));
}

pub fn feed(us: u32) {
    pac::WATCHDOG.load().write_value(pac::watchdog::regs::Load(us));
}

/// Microseconds since the start.
pub fn now() -> u64 {
    let timer = pac::TIMER0;
    loop {
        let high = timer.timerawh().read();
        let low = timer.timerawl().read();
        if timer.timerawh().read() == high {
            return u64::from(high) << 32 | u64::from(low);
        }
    }
}

/// Lets part of the chip out of its reset.
pub fn wake(set: impl Fn(&mut pac::resets::regs::Peripherals)) {
    let mut parts = pac::resets::regs::Peripherals(0);
    set(&mut parts);
    pac::RESETS.reset().modify(|w| w.0 |= parts.0);
    pac::RESETS.reset().modify(|w| w.0 &= !parts.0);
    while !pac::RESETS.reset_done().read().0 & parts.0 != 0 {}
}
