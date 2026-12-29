//! The flash chip, spoken to directly.
//!
//! The program runs from RAM and never reads the flash as memory again after its start. So a write or an erase
//! goes on by itself, while the main loop asks from time to time if it's done.

use embassy_rp::rom_data;
use twist_pico::journal::{Flash, SECTOR, SECTORS};

use crate::pac;

/// Where the journal's two sectors are, from the start of the flash. The linker script keeps the program below.
const JOURNAL: usize = 0x10_0000;
const _: () = assert!(JOURNAL.is_multiple_of(SECTOR));

/// The chip's clock is the processor's divided by this, which makes 25 MHz.
const CLOCK_DIVISOR: u8 = 6;

const WRITE_ENABLE: u8 = 0x06;
const READ: u8 = 0x03;
const READ_STATUS: u8 = 0x05;
const PROGRAM_PAGE: u8 = 0x02;
const ERASE_SECTOR: u8 = 0x20;
const BUSY: u8 = 1;

/// Ends the use of the flash as memory. Nothing may read from there any more.
pub fn take_over() {
    // SAFETY: Code and constants are in RAM. The two functions of the chip's own program leave the flash ready
    // for plain commands.
    unsafe {
        rom_data::connect_internal_flash();
        rom_data::flash_exit_xip();
    }
    pac::QMI.direct_csr().write(|w| {
        w.set_clkdiv(CLOCK_DIVISOR);
        w.set_en(true);
    });
    while pac::QMI.direct_csr().read().busy() {}
}

/// Sends a command, and gives each byte that is to be sent after it and each that comes back to `more`.
fn command(bytes: &[u8], more: impl FnOnce(&dyn Fn(u8) -> u8)) {
    let qmi = pac::QMI;
    let swap = |byte: u8| {
        qmi.direct_tx().write(|w| w.set_data(byte.into()));
        while qmi.direct_csr().read().rxempty() {}
        qmi.direct_rx().read().direct_rx() as u8
    };
    qmi.direct_csr().modify(|w| w.set_assert_cs0n(true));
    for byte in bytes {
        swap(*byte);
    }
    more(&swap);
    while qmi.direct_csr().read().busy() {}
    qmi.direct_csr().modify(|w| w.set_assert_cs0n(false));
    // The chip wants 50 ns between two commands.
    cortex_m::asm::delay(15);
}

fn with_address(code: u8, at: usize) -> [u8; 4] {
    let [_, high, middle, low] = ((JOURNAL + at) as u32).to_be_bytes();
    [code, high, middle, low]
}

pub fn is_busy() -> bool {
    let mut status = 0;
    command(&[READ_STATUS], |swap| status = swap(0));
    status & BUSY != 0
}

pub fn read(at: usize, out: &mut [u8]) {
    command(&with_address(READ, at), |swap| out.iter_mut().for_each(|byte| *byte = swap(0)));
}

pub fn program(at: usize, bytes: &[u8]) {
    assert!(at + bytes.len() <= SECTORS * SECTOR);
    command(&[WRITE_ENABLE], |_| {});
    command(&with_address(PROGRAM_PAGE, at), |swap| {
        for byte in bytes {
            swap(*byte);
        }
    });
}

pub fn erase(sector: usize) {
    assert!(sector < SECTORS);
    command(&[WRITE_ENABLE], |_| {});
    command(&with_address(ERASE_SECTOR, sector * SECTOR), |_| {});
}

/// The journal's part of the flash.
pub struct Sectors;

impl Flash for Sectors {
    fn read(&mut self, at: usize, out: &mut [u8]) {
        read(at, out);
    }

    fn program(&mut self, at: usize, bytes: &[u8]) {
        program(at, bytes);
    }

    fn erase(&mut self, sector: usize) {
        erase(sector);
    }

    fn is_busy(&mut self) -> bool {
        is_busy()
    }
}
