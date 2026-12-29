//! STEP and DIR of the six motors, from a state machine each.

use core::ptr::addr_of_mut;

use twist_pico::machine::{HZ, before_rise, program};
use twist_pico::pins::{DIR, STEP};
use twist_pico::steps::{ROOM, Steppers, risen};

use crate::pac::dma::vals::DataSize;
use crate::pac::io::vals::Gpio0ctrlFuncsel as Function;
use crate::{SYSTEM_HZ, dma, pac, pins, start};

type Pio = pac::pio::Pio;

/// The words of each motor.
#[unsafe(link_section = ".uninit.WORDS")]
static mut WORDS: [[u32; ROOM]; 6] = [[0; ROOM]; 6];

/// Four motors on the first PIO, and two on the second.
fn machine(motor: usize) -> (Pio, usize) {
    if motor < 4 { (pac::PIO0, motor) } else { (pac::PIO1, motor - 4) }
}

const PIOS: [(Pio, usize); 2] = [(pac::PIO0, 4), (pac::PIO1, 2)];
const FIFO: u32 = 8;

pub struct Motors {
    words: [u32; 6],
}

impl Motors {
    pub fn new() -> Self {
        start::wake(|w| {
            w.set_pio0(true);
            w.set_pio1(true);
            w.set_dma(true);
        });
        let program = program();
        const { assert!(SYSTEM_HZ.is_multiple_of(HZ), "a clock that isn't divided evenly makes pulses jitter") };
        for (pio, _) in PIOS {
            for (i, code) in program.code.iter().enumerate() {
                pio.instr_mem(i).write(|w| w.set_instr_mem(*code));
            }
        }
        for motor in 0..6 {
            let (pio, n) = machine(motor);
            let sm = pio.sm(n);
            sm.clkdiv().write(|w| w.set_int((SYSTEM_HZ / HZ) as u16));
            sm.execctrl().write(|w| {
                w.set_wrap_bottom(program.wrap.target);
                w.set_wrap_top(program.wrap.source);
            });
            sm.pinctrl().write(|w| {
                w.set_sideset_count(1);
                w.set_sideset_base(STEP[motor] as u8);
                w.set_out_count(1);
                w.set_out_base(DIR[motor] as u8);
                w.set_set_count(1);
            });
            // Makes both pins outputs, low, before the pins are connected.
            for pin in [DIR[motor], STEP[motor]] {
                sm.pinctrl().modify(|w| w.set_set_base(pin as u8));
                sm.instr().write(|w| w.set_instr(SET_PINS_LOW));
                sm.instr().write(|w| w.set_instr(SET_PINDIRS_OUT));
            }
            let function = if motor < 4 { Function::PIO0_0 } else { Function::PIO1_0 };
            pins::connect(DIR[motor], function, |_| {});
            pins::connect(STEP[motor], function, |_| {});
        }
        Motors { words: [0; 6] }
    }
}

impl Default for Motors {
    fn default() -> Self {
        Self::new()
    }
}

/// `set pins, 0 side 0`, `set pindirs, 1 side 0` and `jmp 0 side 0`
const SET_PINS_LOW: u16 = 0xe000;
const SET_PINDIRS_OUT: u16 = 0xe081;
const JUMP_TO_START: u16 = 0x0000;

/// How many words wait in a state machine's FIFO.
fn waiting(pio: Pio, n: usize) -> u32 {
    pio.flevel().read().0 >> (8 * n) & 0xf
}

/// Stops every pulse, in two writes.
#[inline(always)]
pub fn halt() {
    for (pio, _) in PIOS {
        pio.ctrl().write_value(pac::pio::regs::Ctrl(0));
    }
}

impl Steppers for Motors {
    fn store(&mut self, motor: usize, at: usize, words: &[u32]) {
        assert!(motor < 6 && at + words.len() <= ROOM);
        // SAFETY: The places are within the motor's part. Only its DMA channel reads there, one whole word at a
        // time, and each is either the old or the new one.
        unsafe {
            let place = addr_of_mut!(WORDS).cast::<u32>().add(motor * ROOM + at);
            for (i, word) in words.iter().enumerate().rev() {
                place.add(i).write_volatile(*word);
            }
        }
        cortex_m::asm::dmb();
    }

    fn start(&mut self, words: [u32; 6]) {
        halt();
        self.words = words;
        dma::abort(dma::STEPS..dma::STEPS + 6);
        for (motor, count) in words.into_iter().enumerate() {
            let (pio, n) = machine(motor);
            let sm = pio.sm(n);
            // A change of this setting empties the FIFO.
            sm.shiftctrl().write(|w| w.set_out_shiftdir(true));
            sm.shiftctrl().write(|w| {
                w.set_out_shiftdir(true);
                w.set_fjoin_tx(true);
            });
            sm.instr().write(|w| w.set_instr(JUMP_TO_START));
            if count == 0 {
                continue;
            }
            let pace = if motor < 4 { dma::pace::PIO0_TX } else { dma::pace::PIO1_TX } + n as u8;
            // SAFETY: The channel was aborted, and there are at least `count` words, the last one a guard or the
            // end of the movement.
            unsafe {
                let from = addr_of_mut!(WORDS).cast::<u32>().add(motor * ROOM);
                let to = pio.txf(n).as_ptr();
                dma::start(
                    dma::STEPS + motor,
                    from.cast(),
                    to.cast(),
                    count,
                    DataSize::SIZE_WORD,
                    pace,
                    |w| {
                        w.set_incr_read(true);
                        w.set_high_priority(true);
                    },
                );
            }
        }
        // The first words are on their way. A motor without one would start late.
        for (motor, count) in words.into_iter().enumerate() {
            let (pio, n) = machine(motor);
            while count > 0 && waiting(pio, n) == 0 {}
        }
        let bits = |first: usize, count: usize| {
            (0..count).filter(|n| words[first + n] > 0).fold(0u8, |all, n| all | 1 << n)
        };
        let all = [bits(0, 4), bits(4, 2)];
        for ((pio, _), bits) in PIOS.into_iter().zip(all) {
            pio.ctrl().write(|w| {
                w.set_sm_enable(bits);
                w.set_sm_restart(bits);
                w.set_clkdiv_restart(bits);
            });
        }
    }

    fn halt(&mut self) {
        halt();
    }

    fn taken(&mut self, motor: usize) -> u32 {
        self.words[motor] - dma::left(dma::STEPS + motor).min(self.words[motor])
    }

    fn risen(&mut self, motor: usize) -> u32 {
        if self.words[motor] == 0 {
            return 0;
        }
        let (pio, n) = machine(motor);
        // The FIFO is full again within a few cycles, unless there is nothing left.
        while waiting(pio, n) != FIFO && dma::is_busy(dma::STEPS + motor) {}
        let step_high = pio.dbg_padout().read() >> STEP[motor] & 1 == 1;
        let at = pio.sm(n).addr().read().addr();
        risen(self.taken(motor), waiting(pio, n), before_rise(at, step_high))
    }
}
