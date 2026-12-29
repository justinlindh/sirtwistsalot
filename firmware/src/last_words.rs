//! When the program breaks: motors off first, then a note for the next start, then a reset.

use core::fmt::Write;
use core::panic::PanicInfo;
use core::ptr::{addr_of, addr_of_mut};

use cortex_m_rt::{ExceptionFrame, exception};
use heapless::String;
use twist_protocol::frame::checksum;

use crate::{flash, pac, pins, start, steppers};

const ROOM: usize = 96;

#[derive(Clone, Copy)]
struct Note {
    length: u32,
    text: [u8; ROOM],
    crc: u32,
}

/// Survives a reset, but not a loss of power.
#[unsafe(link_section = ".uninit.NOTE")]
static mut NOTE: Note = Note { length: 0, text: [0; ROOM], crc: 0 };

/// What the program said before the last reset, if it broke. Only once.
pub fn take() -> Option<String<ROOM>> {
    // SAFETY: Only one processor runs, without interrupts here. Any bits are valid, and the checksum tells
    // whether they mean anything.
    let note = unsafe {
        let note = addr_of!(NOTE).read_volatile();
        addr_of_mut!(NOTE.length).write_volatile(0);
        note
    };
    let text = note.text.get(..note.length as usize).filter(|t| !t.is_empty())?;
    if checksum(text) != note.crc {
        return None;
    }
    String::try_from(core::str::from_utf8(text).ok()?).ok()
}

#[inline(always)]
fn everything_off() {
    pins::motors(false);
    steppers::halt();
    pins::show(&Default::default());
}

fn end(text: &str) -> ! {
    let mut note = Note { length: text.len() as u32, text: [0; ROOM], crc: checksum(text.as_bytes()) };
    note.text[..text.len()].copy_from_slice(text.as_bytes());
    // SAFETY: Nothing else runs any more.
    unsafe { addr_of_mut!(NOTE).write_volatile(note) };
    // The chip can't start from flash that is still being erased.
    start::watchdog();
    start::feed(1_000_000);
    while flash::is_busy() {}
    pac::WATCHDOG.ctrl().modify(|w| w.set_trigger(true));
    loop {
        cortex_m::asm::nop();
    }
}

/// Cuts off what doesn't fit.
struct Short(String<ROOM>);

impl Write for Short {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for c in s.chars() {
            self.0.push(c).map_err(|_| core::fmt::Error)?;
        }
        Ok(())
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    everything_off();
    let mut text = Short(String::new());
    let _ = match info.location() {
        // The end of the path says enough.
        Some(at) => {
            let from = at.file().len().saturating_sub(24);
            let file = at.file().get(from..).unwrap_or_default();
            write!(text, "Panic in {file}:{}: {}", at.line(), info.message())
        }
        None => write!(text, "Panic: {}", info.message()),
    };
    end(&text.0)
}

/// Also a stack that has grown too long.
#[exception]
unsafe fn HardFault(frame: &ExceptionFrame) -> ! {
    everything_off();
    let mut text = Short(String::new());
    let _ = write!(text, "Fault at {:#010x}, called from {:#010x}.", frame.pc(), frame.lr());
    end(&text.0)
}
