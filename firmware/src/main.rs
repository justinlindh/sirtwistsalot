//! The program of the machine's Pico 2.
//!
//! The main loop is `twist_pico::Program`. This only gets the chip ready for it.
#![no_std]
#![no_main]

use core::mem::MaybeUninit;

use cortex_m_rt::entry;
use sirtwist_pico::board::Board;
use sirtwist_pico::{VERSION, last_words, start};
use twist_pico::Program;

#[entry]
fn main() -> ! {
    static mut PROGRAM: MaybeUninit<Program<Board>> = MaybeUninit::uninit();

    let program = set_up(PROGRAM);
    start::watchdog();
    loop {
        program.round();
    }
}

/// Takes a lot of stack for a moment, which is free again before the main loop begins.
#[inline(never)]
fn set_up(place: &mut MaybeUninit<Program<Board>>) -> &mut Program<Board> {
    let (traces, _) = start::chip();
    let last_words = last_words::take();
    place.write(Program::new(Board::new(), traces, VERSION, last_words.as_deref()))
}
