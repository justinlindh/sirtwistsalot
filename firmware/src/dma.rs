//! DMA channels, each with one job.

use crate::pac;
use crate::pac::dma::regs::CtrlTrig;
use crate::pac::dma::vals::DataSize;

/// One channel for each motor, from this one on.
pub const STEPS: usize = 0;
pub const FROM_PI: usize = 6;
pub const TO_PI: usize = 7;
pub const VOLTAGE: usize = 8;

/// A transfer count that never runs out.
pub const FOREVER: u32 = 0xf << 28;

/// What sets the pace.
pub mod pace {
    pub const PIO0_TX: u8 = 0;
    pub const PIO1_TX: u8 = 8;
    pub const UART0_TX: u8 = 28;
    pub const UART0_RX: u8 = 29;
    pub const ADC: u8 = 48;
}

/// Starts a transfer. `set` says what goes up, and what goes round in a ring.
///
/// # Safety
///
/// The channel must stand still. The memory must be there for as long as the transfer goes on, and nobody may
/// expect it to stay the same.
pub unsafe fn start(
    channel: usize,
    from: *const (),
    to: *mut (),
    count: u32,
    size: DataSize,
    pace: u8,
    set: impl Fn(&mut CtrlTrig),
) {
    let ch = pac::DMA.ch(channel);
    ch.read_addr().write_value(from as u32);
    ch.write_addr().write_value(to as u32);
    ch.trans_count().write_value(pac::dma::regs::ChTransCount(count));
    // The channel must see everything that was stored before.
    cortex_m::asm::dmb();
    ch.ctrl_trig().write(|w| {
        w.set_en(true);
        w.set_data_size(size);
        w.set_treq_sel(pac::dma::vals::TreqSel::from(pace));
        // Without another channel to start afterwards.
        w.set_chain_to(channel as u8);
        set(w);
    });
}

pub fn is_busy(channel: usize) -> bool {
    pac::DMA.ch(channel).ctrl_trig().read().busy()
}

/// How much of the transfer is left.
pub fn left(channel: usize) -> u32 {
    pac::DMA.ch(channel).trans_count().read().count()
}

/// Ends transfers early. Disabled first, or a channel could start again (erratum RP2350-E5).
pub fn abort(channels: core::ops::Range<usize>) {
    let mut bits = 0;
    for channel in channels {
        pac::DMA.ch(channel).ctrl_trig().modify(|w| w.set_en(false));
        bits |= 1 << channel;
    }
    pac::DMA.chan_abort().write_value(pac::dma::regs::ChanAbort(bits));
    while pac::DMA.chan_abort().read().0 & bits != 0 {}
}
