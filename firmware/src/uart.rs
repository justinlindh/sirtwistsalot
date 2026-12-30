//! The serial line to the Pi. Both ways go through rings in memory.

use core::ptr::addr_of_mut;

use twist_pico::pins::{RX, TX};

use crate::pac::dma::vals::DataSize;
use crate::pac::io::vals::Gpio0ctrlFuncsel as Function;
use crate::{SYSTEM_HZ, dma, pac, pins, start};

pub const BAUD: u32 = 921_600;

/// 44 ms of bytes without a pause.
const RX_BITS: u8 = 12;
const RX_ROOM: usize = 1 << RX_BITS;
const TX_ROOM: usize = 4096;

/// The DMA wants a ring at a multiple of its size.
#[repr(align(4096))]
struct RxRing([u8; RX_ROOM]);

static mut FROM_PI: RxRing = RxRing([0; RX_ROOM]);
static mut TO_PI: [u8; TX_ROOM] = [0; TX_ROOM];

pub struct Line {
    /// The next byte to read.
    read: usize,
    /// What waits to be sent is from `sent` to `written`. `sending` bytes of that are on their way.
    sent: usize,
    written: usize,
    sending: usize,
}

impl Line {
    pub fn new() -> Self {
        start::wake(|w| w.set_uart0(true));
        let uart = pac::UART0;
        // In 64ths, to the nearest.
        let divisor = (SYSTEM_HZ * 4 + BAUD / 2) / BAUD;
        uart.uartibrd().write(|w| w.set_baud_divint((divisor >> 6) as u16));
        uart.uartfbrd().write(|w| w.set_baud_divfrac((divisor & 63) as u8));
        uart.uartlcr_h().write(|w| {
            w.set_wlen(3); // 8 bits
            w.set_fen(true);
        });
        uart.uartdmacr().write(|w| {
            w.set_rxdmae(true);
            w.set_txdmae(true);
        });
        uart.uartcr().write(|w| {
            w.set_uarten(true);
            w.set_rxe(true);
            w.set_txe(true);
        });
        pins::connect(TX, Function::UART0_TX, |_| {});
        // Keeps the line quiet while the Pi's end is loose or has no power.
        pins::connect(RX, Function::UART0_TX, |w| w.set_pue(true));
        // SAFETY: The ring is static, and only read through volatile reads.
        unsafe {
            let ring = addr_of_mut!(FROM_PI.0);
            let from = uart.uartdr().as_ptr();
            dma::start(
                dma::FROM_PI,
                from.cast(),
                ring.cast(),
                dma::FOREVER | 1,
                DataSize::SIZE_BYTE,
                dma::pace::UART0_RX,
                |w| {
                    w.set_incr_write(true);
                    w.set_ring_sel(true);
                    w.set_ring_size(RX_BITS);
                },
            );
        }
        Line { read: 0, sent: 0, written: 0, sending: 0 }
    }

    pub fn receive(&mut self) -> Option<u8> {
        let written = pac::DMA.ch(dma::FROM_PI).write_addr().read() as usize % RX_ROOM;
        if self.read == written {
            return None;
        }
        // SAFETY: Within the ring, which only the DMA changes.
        let byte = unsafe { addr_of_mut!(FROM_PI.0).cast::<u8>().add(self.read).read_volatile() };
        self.read = (self.read + 1) % RX_ROOM;
        Some(byte)
    }

    fn waiting(&self) -> usize {
        (self.written + TX_ROOM - self.sent) % TX_ROOM
    }

    pub fn has_room(&mut self, bytes: usize) -> bool {
        self.go_on();
        self.waiting() + bytes < TX_ROOM
    }

    pub fn send(&mut self, bytes: &[u8]) {
        debug_assert!(self.waiting() + bytes.len() < TX_ROOM);
        for byte in bytes {
            // SAFETY: Within the ring, and past what is being sent.
            unsafe { addr_of_mut!(TO_PI).cast::<u8>().add(self.written).write_volatile(*byte) };
            self.written = (self.written + 1) % TX_ROOM;
        }
        self.go_on();
    }

    /// Sends the next piece once the one before is gone.
    fn go_on(&mut self) {
        if dma::is_busy(dma::TO_PI) {
            return;
        }
        self.sent = (self.sent + self.sending) % TX_ROOM;
        self.sending = self.waiting().min(TX_ROOM - self.sent);
        if self.sending == 0 {
            return;
        }
        // SAFETY: The channel stands still, and nothing writes to this piece until it's gone.
        unsafe {
            let from = addr_of_mut!(TO_PI).cast::<u8>().add(self.sent);
            let to = pac::UART0.uartdr().as_ptr();
            let count = self.sending as u32;
            dma::start(
                dma::TO_PI,
                from.cast(),
                to.cast(),
                count,
                DataSize::SIZE_BYTE,
                dma::pace::UART0_TX,
                |w| w.set_incr_read(true),
            );
        }
    }
}

impl Default for Line {
    fn default() -> Self {
        Self::new()
    }
}
