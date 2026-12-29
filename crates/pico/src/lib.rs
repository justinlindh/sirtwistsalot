//! The Pico's main loop, without its pins.
//!
//! [`Program`] does what [`Controller`] asks of whatever wraps it. It knows the hardware only through the traits
//! here, so the same loop runs on the Pico and against pretend hardware in the tests.
//!
//! - **No interrupts.** One loop does everything in turn, and never waits. The pulses and the bytes of the serial
//!   line move by themselves, through DMA.
//! - **The pulses** of a movement lie in memory as [words](steps) that say when each one comes. The loop only has to
//!   stay ahead of them.
#![no_std]

use core::fmt::Write;

use heapless::String;
use twist_controller::{Controller, Outputs};
use twist_protocol::frame::{self, Decoder, MAX_FRAME};
use twist_protocol::{FromPico, LogLevel, ResetReason, ToPico};
use twist_types::{Inputs, SafetyState};

pub mod bringup;
pub mod journal;
pub mod machine;
pub mod pins;
pub mod start;
pub mod steps;
pub mod volts;

use journal::{Flash, Journal};
use steps::{Player, Steppers};

/// The input pins, as they are and as they were.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sensed {
    /// False also if the loop was open for a moment since the last time.
    pub loop_closed: bool,
    /// True also if FAULT was low for a moment since the last time.
    pub fault: bool,
    pub start_pressed: bool,
    pub motor_mv: u32,
}

pub trait Pins {
    /// Microseconds since the start.
    fn now(&mut self) -> u64;
    fn sense(&mut self) -> Sensed;
    /// ENABLE of all six drivers.
    fn motors(&mut self, on: bool);
    /// Lights and ring.
    fn show(&mut self, out: &Outputs);
    /// Microsteps per full step, on the mode pins.
    fn microsteps(&mut self, mode: u8);
    /// Keeps the watchdog quiet for a moment.
    fn feed_watchdog(&mut self);
}

/// The wire to the Pi. Bytes that come are kept until they are asked for, and bytes to send go out by themselves.
pub trait Serial {
    fn receive(&mut self) -> Option<u8>;
    /// Whether so many bytes can be sent now.
    fn has_room(&mut self, bytes: usize) -> bool;
    /// Only after [`has_room`](Self::has_room) has said yes.
    fn send(&mut self, bytes: &[u8]);
}

pub trait Hardware: Pins + Serial + Steppers + Flash {}

impl<T: Pins + Serial + Steppers + Flash> Hardware for T {}

/// The controller wants to be called at least this often.
const ROUND_US: u64 = 500;
/// An erase from before a restart is over after this long. A flash chip that is busy for longer is broken.
const FLASH_US: u64 = 1_000_000;
/// Bytes from the Pi that one round of the loop takes at most. More than can arrive meanwhile.
const BYTES_A_ROUND: usize = 128;
/// Messages to the Pi that one round of the loop sends at most.
const EVENTS_A_ROUND: usize = 4;

pub struct Program<H> {
    pub hardware: H,
    controller: Controller,
    decoder: Decoder,
    player: Player,
    journal: Journal,
    motors_on: bool,
    /// When the present movement is over. `None` without one.
    ends_at: Option<u64>,
    /// The longest round that was too long. The log tells of each one that is longer still.
    slowest_us: u64,
    seq: u16,
}

impl<H: Hardware> Program<H> {
    /// `last_words` is what the program said before the watchdog restarted it, if anything.
    pub fn new(mut hardware: H, reset: ResetReason, firmware: &str, last_words: Option<&str>) -> Self {
        hardware.motors(false);
        let until = hardware.now() + FLASH_US;
        while hardware.is_busy() && hardware.now() < until {}
        let broken = hardware.is_busy();
        let (journal, saved) = Journal::open(&mut hardware);
        let (now, inputs) = (hardware.now(), read(&mut hardware));
        let mut program = Program {
            controller: Controller::new(now, inputs, saved, reset, firmware),
            hardware,
            decoder: Decoder::new(),
            player: Player::default(),
            journal,
            motors_on: false,
            ends_at: None,
            slowest_us: ROUND_US,
            seq: 0,
        };
        if let Some(words) = last_words {
            let text = words.chars().filter(char::is_ascii).take(96).collect();
            program.send(&FromPico::Log { level: LogLevel::Error, text });
        }
        if broken {
            // Without a mark in flash the controller never switches the motors on.
            let text = String::try_from("The flash chip doesn't answer, so nothing can move.");
            program.send(&FromPico::Log { level: LogLevel::Error, text: text.unwrap_or_default() });
        }
        program.apply();
        program
    }

    pub fn controller(&self) -> &Controller {
        &self.controller
    }

    /// One round of the main loop.
    pub fn round(&mut self) {
        let began = self.hardware.now();
        self.keep_ahead();
        self.listen();

        let (now, inputs) = (self.hardware.now(), read(&mut self.hardware));
        self.controller.update(now, inputs);
        self.apply();
        if self.ends_at.is_some_and(|at| now >= at) {
            self.ends_at = None;
            self.player.stop(&mut self.hardware);
            self.controller.movement_finished(now);
            self.apply();
        }

        let resting = !self.motors_on && self.controller.status().safety != SafetyState::Moving;
        if let Some(worked) = self.journal.poll(&mut self.hardware, resting) {
            let now = self.hardware.now();
            self.controller.saved(now, worked);
            self.apply();
        }
        self.speak();
        self.watch(began);
        self.hardware.feed_watchdog();
    }

    fn watch(&mut self, began: u64) {
        let took = self.hardware.now() - began;
        if took > self.slowest_us && self.hardware.has_room(MAX_FRAME) {
            self.slowest_us = took;
            let mut text = String::new();
            let _ = write!(text, "A round of the main loop took {took} µs.");
            self.send(&FromPico::Log { level: LogLevel::Warn, text });
        }
    }

    /// Works out the next pulses. If that comes too late, the movement is over.
    fn keep_ahead(&mut self) {
        if self.ends_at.is_some() && !self.player.keep_ahead(&mut self.hardware) {
            let pulses = self.player.stop(&mut self.hardware);
            self.ends_at = None;
            let now = self.hardware.now();
            self.controller.movement_cut(now, pulses);
            self.apply();
        }
    }

    fn listen(&mut self) {
        for _ in 0..BYTES_A_ROUND {
            let Some(byte) = self.hardware.receive() else { return };
            // A damaged frame gets no answer, so the Pi repeats it.
            if let Some(Ok(frame)) = self.decoder.push::<ToPico>(byte) {
                let now = self.hardware.now();
                self.controller.command(now, frame.seq, frame.message);
                self.apply();
                return;
            }
        }
    }

    /// Does what the controller wants after each call to it.
    fn apply(&mut self) {
        let mut out = self.controller.outputs();
        if !out.motors_on {
            // Halted first, so that no pulse counts that a driver has ignored.
            self.hardware.halt();
            self.switch(false);
            if self.ends_at.take().is_some() {
                let pulses = self.player.stop(&mut self.hardware);
                let now = self.hardware.now();
                self.controller.movement_cut(now, pulses);
                out = self.controller.outputs();
            }
        }
        if let Some(movement) = self.controller.next_movement() {
            self.hardware.microsteps(movement.microsteps());
            let ns = movement.lasts_ns();
            // All that can take time comes before the motors go on.
            self.player.prepare(&mut self.hardware, movement);
            self.switch(out.motors_on);
            self.player.start(&mut self.hardware);
            self.ends_at = Some(self.hardware.now() + ns.div_ceil(1000));
        } else {
            self.switch(out.motors_on);
        }
        self.hardware.show(&out);
        if let Some(saved) = self.controller.next_save() {
            self.journal.save(saved);
        }
    }

    fn switch(&mut self, on: bool) {
        self.hardware.motors(on);
        self.motors_on = on;
    }

    /// Whatever doesn't fit stays with the controller, which drops the oldest when it has too much.
    fn speak(&mut self) {
        for _ in 0..EVENTS_A_ROUND {
            if !self.hardware.has_room(MAX_FRAME) {
                return;
            }
            let Some(event) = self.controller.next_event() else { return };
            self.send(&event);
        }
    }

    fn send(&mut self, event: &FromPico) {
        if let Ok(bytes) = frame::encode(self.seq, event) {
            self.hardware.send(&bytes);
        }
        self.seq = self.seq.wrapping_add(1);
    }
}

fn read(hardware: &mut impl Hardware) -> Inputs {
    let Sensed { loop_closed, fault, start_pressed, motor_mv } = hardware.sense();
    Inputs { loop_closed, motor_mv, fault, start_pressed }
}
