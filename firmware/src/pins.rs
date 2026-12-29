//! The pins as they are wired. `twist_pico::pins` says which is which.

use twist_controller::Outputs;
use twist_pico::pins::*;

use crate::pac;
use crate::pac::io::vals::Gpio0ctrlFuncsel as Function;

const fn bit(pin: usize) -> u32 {
    1 << pin
}

const OUTPUTS: [usize; 8] = [MODE[0], MODE[1], MODE[2], ENABLE, LIGHTS, BLUE, RED, GREEN];

/// Gives a pin its function. Until then it is cut off from the rest of the chip.
pub fn connect(pin: usize, function: Function, set: impl Fn(&mut pac::pads::regs::GpioCtrl)) {
    pac::IO_BANK0.gpio(pin).ctrl().write(|w| w.set_funcsel(function as _));
    pac::PADS_BANK0.gpio(pin).write(|w| {
        w.set_drive(pac::pads::vals::Drive::_4M_A);
        w.set_schmitt(true);
        w.set_ie(true);
        set(w);
    });
}

/// Makes a pin an output of the processor. It starts low.
pub fn output(pin: usize) {
    pac::SIO.gpio_out(0).value_clr().write_value(bit(pin));
    pac::SIO.gpio_oe(0).value_set().write_value(bit(pin));
    connect(pin, Function::SIOB_PROC_0, |_| {});
}

/// Switches the motors off before anything else, and sets the pins that need no clock.
pub fn set_up() {
    pac::SIO.gpio_out(0).value_clr().write_value(OUTPUTS.iter().fold(0, |all, p| all | bit(*p)));
    motors(false);
    for pin in [ENABLE].into_iter().chain(OUTPUTS) {
        // The level is there before the pin is.
        pac::SIO.gpio_oe(0).value_set().write_value(bit(pin));
        connect(pin, Function::SIOB_PROC_0, |w| {
            if pin == ENABLE {
                // The resistors that hold it high take 3.2 mA to pull low, and a driver wants less than 0.7 V.
                w.set_drive(pac::pads::vals::Drive::_12M_A);
            }
        });
    }
    // These have resistors of their own on the board. With the chip's, FAULT would read low all the time.
    for pin in [LOOP, FAULT] {
        connect(pin, Function::SIOB_PROC_0, |_| {});
    }
    connect(START, Function::SIOB_PROC_0, |w| w.set_pue(true));
    // The STEP pins stay low until a state machine drives them. The ADC wants its pin without an input.
    connect(VOLTAGE, Function::NULL, |w| {
        w.set_ie(false);
        w.set_od(true);
    });
}

/// ENABLE of all six drivers, which are off while it's high.
#[inline(always)]
pub fn motors(on: bool) {
    let out = pac::SIO.gpio_out(0);
    if on { out.value_clr() } else { out.value_set() }.write_value(bit(ENABLE));
}

pub fn show(out: &Outputs) {
    write(LIGHTS, out.lights);
    write(RED, out.ring_red);
    write(GREEN, out.ring_green);
    write(BLUE, out.ring_blue);
}

pub fn microsteps(mode: u8) {
    let bits = mode_bits(mode);
    for (i, pin) in MODE.into_iter().enumerate() {
        write(pin, bits >> i & 1 == 1);
    }
}

pub fn write(pin: usize, high: bool) {
    let out = pac::SIO.gpio_out(0);
    if high { out.value_set() } else { out.value_clr() }.write_value(bit(pin));
}

pub fn read(pin: usize) -> bool {
    pac::SIO.gpio_in(0).read() & bit(pin) != 0
}

/// Whether a pin has gone low since the last time somebody asked, however short that was.
pub fn has_fallen(pin: usize) -> bool {
    let edges = pac::IO_BANK0.intr(pin / 8);
    let fallen = edges.read().edge_low(pin % 8);
    if fallen {
        edges.write(|w| w.set_edge_low(pin % 8, true));
    }
    fallen
}
