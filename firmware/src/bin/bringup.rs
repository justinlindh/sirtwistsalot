//! For the first evening with a new board: tries each wire on its own, from a terminal over USB.
//!
//! `twist_pico::bringup` decides everything. See README.md for the order of the steps.
#![no_std]
#![no_main]

use core::fmt::Write;

use cortex_m_rt::entry;
use embassy_futures::block_on;
use embassy_futures::join::join;
use embassy_rp::bind_interrupts;
use embassy_rp::peripherals::USB;
use embassy_rp::usb::{Driver, InterruptHandler};
use embassy_time::{Duration, Instant, with_timeout};
use embassy_usb::class::cdc_acm::{CdcAcmClass, State};
use embassy_usb::driver::EndpointError;
use sirtwist_pico::uart::Line;
use sirtwist_pico::{adc, last_words, pac, pins, start};
use twist_pico::bringup::{Bench, Bringup, HELP};
use twist_pico::pins::{DIR, STEP};
use twist_protocol::ResetReason;

bind_interrupts!(struct Interrupts {
    USBCTRL_IRQ => InterruptHandler<USB>;
});

/// Bytes in one USB packet.
const PACKET: usize = 64;
/// A stuck program is over after this long, and the motors are off then.
const WATCHDOG_US: u32 = 200_000;

struct Board {
    line: Line,
    /// What goes to the terminal next. Whatever doesn't fit is lost.
    text: heapless::Deque<u8, 4096>,
}

impl Write for Board {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        s.bytes().try_for_each(|b| self.text.push_back(b).map_err(|_| core::fmt::Error))
    }
}

impl Bench for Board {
    fn now(&mut self) -> u64 {
        Instant::now().as_millis()
    }

    fn write(&mut self, pin: usize, high: bool) {
        pins::write(pin, high);
    }

    fn read(&mut self, pin: usize) -> bool {
        pins::read(pin)
    }

    fn release(&mut self, pin: usize, released: bool) {
        let oe = pac::SIO.gpio_oe(0);
        if released { oe.value_clr() } else { oe.value_set() }.write_value(1 << pin);
    }

    fn has_fallen(&mut self, pin: usize) -> bool {
        pins::has_fallen(pin)
    }

    fn motor_mv(&mut self) -> u32 {
        adc::motor_millivolts()
    }

    fn send_to_pi(&mut self, byte: u8) {
        if self.line.has_room(1) {
            self.line.send(&[byte]);
        }
    }

    fn receive_from_pi(&mut self) -> Option<u8> {
        self.line.receive()
    }
}

#[entry]
fn main() -> ! {
    let (traces, chip) = start::chip();
    let words = last_words::take();
    start::wake(|w| w.set_dma(true));
    let mut board = Board { line: Line::new(), text: heapless::Deque::new() };
    adc::set_up();
    // No state machines here. Everything is slow enough to do by hand.
    for pin in STEP.into_iter().chain(DIR) {
        pins::output(pin);
    }

    let reason = traces.reason();
    let why = match reason {
        ResetReason::PowerUp => "It has just got power.",
        ResetReason::Watchdog => "The watchdog has restarted it.",
        ResetReason::Requested => "RUN, a debugger or something else has restarted it.",
    };
    let _ = write!(
        board,
        "\r\nThe bring-up program of Sir Twists-a-Lot. {why} CHIP_RESET is {:#010x}.\r\n",
        traces.chip_reset
    );
    if let Some(words) = words {
        let _ = write!(board, "{words}\r\n");
    }
    let _ = write!(board, "{HELP}> ");

    // The computer may ask as soon as it sees the plug, so from here on nothing takes long.
    let mut config = embassy_usb::Config::new(0x2e8a, 0x000a);
    config.manufacturer = Some("Sir Twists-a-Lot");
    config.product = Some("Bring-up");
    let (mut descriptors, mut bos, mut control) = ([0; 256], [0; 64], [0; 64]);
    let mut state = State::new();
    let driver = Driver::new(chip.USB, Interrupts);
    let mut builder =
        embassy_usb::Builder::new(driver, config, &mut descriptors, &mut bos, &mut [], &mut control);
    let class = CdcAcmClass::new(&mut builder, &mut state, PACKET as u16);
    let mut usb = builder.build();
    start::watchdog();
    start::feed(WATCHDOG_US);

    block_on(join(usb.run(), talk(class, board, reason))).0
}

async fn talk<'d>(class: CdcAcmClass<'d, Driver<'d, USB>>, mut board: Board, reason: ResetReason) -> ! {
    let (mut sender, mut receiver) = class.split();
    let mut bringup = Bringup::new(reason);
    let mut alone = false;
    let mut packet = [0; PACKET];
    loop {
        start::feed(WATCHDOG_US);
        bringup.poll(&mut board, alone);
        // Reading waits for a millisecond at most, which is also the pace of everything here.
        let read = with_timeout(Duration::from_micros(500), receiver.read_packet(&mut packet)).await;
        // Without a computer at the plug this fails at once.
        alone = matches!(read, Ok(Err(EndpointError::Disabled)));
        match read {
            Ok(Ok(count)) => packet[..count].iter().for_each(|key| bringup.key(&mut board, *key)),
            Ok(Err(EndpointError::Disabled)) => embassy_time::Timer::after_micros(500).await,
            Ok(Err(EndpointError::BufferOverflow)) | Err(_) => {}
        }
        if board.text.is_empty() || !sender.dtr() {
            continue;
        }
        let mut count = 0;
        while count < PACKET - 1
            && let Some(byte) = board.text.pop_front()
        {
            packet[count] = byte;
            count += 1;
        }
        let _ = with_timeout(Duration::from_millis(1), sender.write_packet(&packet[..count])).await;
    }
}
