//! All of the hardware, as the main loop sees it.

use twist_controller::Outputs;
use twist_pico::journal::Flash;
use twist_pico::pins::{FAULT, LOOP, START};
use twist_pico::steps::Steppers;
use twist_pico::{Pins, Sensed, Serial};

use crate::flash::Sectors;
use crate::steppers::Motors;
use crate::uart::Line;
use crate::{adc, pins, start};

pub struct Board {
    motors: Motors,
    line: Line,
    flash: Sectors,
}

impl Board {
    /// After `start::chip`.
    pub fn new() -> Self {
        let board = Board { motors: Motors::new(), line: Line::new(), flash: Sectors };
        adc::set_up();
        board
    }
}

impl Default for Board {
    fn default() -> Self {
        Self::new()
    }
}

impl Pins for Board {
    fn now(&mut self) -> u64 {
        start::now()
    }

    fn sense(&mut self) -> Sensed {
        // Whatever falls after this shows in the levels, or next time.
        let (opened, tripped) = (pins::has_fallen(LOOP), pins::has_fallen(FAULT));
        Sensed {
            loop_closed: pins::read(LOOP) && !opened,
            fault: !pins::read(FAULT) || tripped,
            start_pressed: !pins::read(START),
            motor_mv: adc::motor_millivolts(),
        }
    }

    fn motors(&mut self, on: bool) {
        pins::motors(on);
    }

    fn show(&mut self, out: &Outputs) {
        pins::show(out);
    }

    fn microsteps(&mut self, mode: u8) {
        pins::microsteps(mode);
    }

    fn feed_watchdog(&mut self) {
        start::feed(start::WATCHDOG_US);
    }
}

impl Serial for Board {
    fn receive(&mut self) -> Option<u8> {
        self.line.receive()
    }

    fn has_room(&mut self, bytes: usize) -> bool {
        self.line.has_room(bytes)
    }

    fn send(&mut self, bytes: &[u8]) {
        self.line.send(bytes);
    }
}

impl Steppers for Board {
    fn store(&mut self, motor: usize, at: usize, words: &[u32]) {
        self.motors.store(motor, at, words);
    }

    fn start(&mut self, words: [u32; 6]) {
        self.motors.start(words);
    }

    fn halt(&mut self) {
        self.motors.halt();
    }

    fn taken(&mut self, motor: usize) -> u32 {
        self.motors.taken(motor)
    }

    fn risen(&mut self, motor: usize) -> u32 {
        self.motors.risen(motor)
    }
}

impl Flash for Board {
    fn read(&mut self, at: usize, out: &mut [u8]) {
        self.flash.read(at, out);
    }

    fn program(&mut self, at: usize, bytes: &[u8]) {
        self.flash.program(at, bytes);
    }

    fn erase(&mut self, sector: usize) {
        self.flash.erase(sector);
    }

    fn is_busy(&mut self) -> bool {
        self.flash.is_busy()
    }
}
