//! From a movement to the levels of the STEP and DIR pins.

#[path = "bench/limit.rs"]
mod limit;

use pio::{InstructionOperands as Op, JmpCondition, OutDestination, SetDestination, SideSet};
use twist_motion::{Drive, Limits, MIN_PERIOD_NS, Movement, PULSE_HIGH_NS, Rate};
use twist_pico::machine::{HZ, before_rise, program};
use twist_pico::steps::{GUARD, HIGH_TICKS, Player, ROOM, SHORTEST_TICKS, Steppers, TICK_NS, risen};
use twist_types::Tips;

/// Runs the program one instruction at a time, as the RP2350's datasheet describes it.
struct StateMachine {
    code: Vec<u16>,
    side: SideSet,
    wrap: (u8, u8),
    at: u8,
    delay: u8,
    x: u32,
    y: u32,
    osr: u32,
    fifo: std::collections::VecDeque<u32>,
    step: bool,
    dir: bool,
}

impl StateMachine {
    fn new() -> Self {
        limit::minutes(3);
        let p = program();
        StateMachine {
            code: p.code.to_vec(),
            side: p.side_set,
            wrap: (p.wrap.target, p.wrap.source),
            at: p.wrap.target,
            delay: 0,
            x: 0,
            y: 0,
            osr: 0,
            fifo: Default::default(),
            step: false,
            dir: false,
        }
    }

    fn tick(&mut self) {
        if self.delay > 0 {
            self.delay -= 1;
            return;
        }
        let i = pio::Instruction::decode(self.code[self.at as usize], self.side).unwrap();
        // The side-set pin changes even if the instruction waits.
        self.step = i.side_set.unwrap() == 1;
        let mut next = if self.at == self.wrap.1 { self.wrap.0 } else { self.at + 1 };
        match i.operands {
            Op::PULL { if_empty: false, block: true } => match self.fifo.pop_front() {
                Some(word) => self.osr = word,
                None => return,
            },
            // Shifts to the right.
            Op::OUT { destination: OutDestination::PINS, bit_count: 1 } => {
                self.dir = self.osr & 1 == 1;
                self.osr >>= 1;
            }
            Op::OUT { destination: OutDestination::X, bit_count: 31 } => self.x = self.osr & (u32::MAX >> 1),
            Op::SET { destination: SetDestination::Y, data } => self.y = data.into(),
            Op::JMP { condition, address } => {
                let count = match condition {
                    JmpCondition::XDecNonZero => &mut self.x,
                    JmpCondition::YDecNonZero => &mut self.y,
                    other => panic!("{other:?}"),
                };
                if *count != 0 {
                    next = address;
                }
                *count = count.wrapping_sub(1);
            }
            other => panic!("{other:?}"),
        }
        self.at = next;
        self.delay = i.delay;
    }
}

/// Keeps every word, and moves nothing.
struct Paper {
    words: Vec<Vec<u32>>,
    started: [u32; 6],
    taken: [u32; 6],
}

impl Paper {
    fn new() -> Self {
        Paper { words: vec![vec![0xdead_beef; ROOM]; 6], started: [0; 6], taken: [0; 6] }
    }
}

impl Steppers for Paper {
    fn store(&mut self, motor: usize, at: usize, words: &[u32]) {
        self.words[motor][at..at + words.len()].copy_from_slice(words);
    }
    fn start(&mut self, words: [u32; 6]) {
        self.started = words;
    }
    fn halt(&mut self) {}
    fn taken(&mut self, motor: usize) -> u32 {
        self.taken[motor]
    }
    fn risen(&mut self, motor: usize) -> u32 {
        self.taken[motor]
    }
}

/// All words of a movement, worked out without any hurry.
fn words(movement: &Movement) -> Vec<Vec<u32>> {
    let (mut paper, mut player) = (Paper::new(), Player::default());
    player.prepare(&mut paper, movement.clone());
    player.start(&mut paper);
    for _ in 0..ROOM {
        assert!(player.keep_ahead(&mut paper));
    }
    let Paper { mut words, started, .. } = paper;
    for (w, n) in words.iter_mut().zip(started) {
        assert!(n == 0 || w[n as usize] == GUARD, "nothing old may come after the last word");
        w.truncate(n as usize);
    }
    words
}

fn some_movements() -> Vec<Movement> {
    let claw = Limits::for_tips(Tips::Claw);
    let mut all = vec![Movement::align([64, -64, 1, -1, 0, 33], 2000)];
    for (speed, accel) in [(2400.0, 3e5), (2400.0, 6e4), (4500.0, 2.2e5), (9000.0, 3e5)] {
        for mode in [8, 16, 32] {
            let d = |m, q| Drive::quarters(m, q, mode).past(mode, 3.5, 5.0);
            all.push(Movement::turn(mode, &[d(0, -1), d(2, 2)], claw.hold(speed, accel), 0));
        }
    }
    all
}

#[test]
fn the_pins_do_what_the_movement_says() {
    for movement in some_movements() {
        for (track, words) in movement.tracks().iter().zip(words(&movement)) {
            let mut machine = StateMachine::new();
            machine.fifo.extend(words);
            let mut pulses = track.clone();
            let (mut rose, mut fell, mut turned) = (None::<u64>, None::<u64>, 0);
            let end = movement.lasts_ns() / TICK_NS + 1000;
            for tick in 0..end {
                let (step, dir) = (machine.step, machine.dir);
                machine.tick();
                if dir != machine.dir {
                    turned = tick;
                    assert!(rose.is_none_or(|r| (tick - r) * TICK_NS >= 650), "DIR changes too early");
                }
                if machine.step && !step {
                    let pulse = pulses.next().expect("no more pulses than there are");
                    assert_eq!(tick, pulse.at_ns / TICK_NS);
                    assert_eq!(machine.dir, pulse.dir_high);
                    assert!((tick - turned) * TICK_NS >= 650 || turned == 0, "DIR changes too late");
                    assert!(fell.is_none_or(|f| (tick - f) * TICK_NS >= 1900), "STEP is low for too short");
                    rose = Some(tick);
                }
                if !machine.step && step {
                    assert!((tick - rose.unwrap()) * TICK_NS >= 1900, "STEP is high for too short");
                    assert_eq!(tick - rose.unwrap(), HIGH_TICKS);
                    fell = Some(tick);
                }
            }
            assert_eq!(pulses.next(), None, "every pulse came");
        }
    }
}

#[test]
fn a_halted_state_machine_tells_how_many_pulses_came() {
    let movement = Movement::align([5, -3, 0, 0, 0, 0], 0);
    for words in words(&movement).into_iter().filter(|w| !w.is_empty()) {
        let end = movement.lasts_ns() / TICK_NS + 500;
        for halt in 0..end {
            let mut machine = StateMachine::new();
            machine.fifo.extend(&words);
            let mut rises = 0;
            for _ in 0..halt {
                let step = machine.step;
                machine.tick();
                rises += u32::from(machine.step && !step);
            }
            let waiting = machine.fifo.len() as u32;
            let told = risen(words.len() as u32, waiting, before_rise(machine.at, machine.step));
            assert_eq!(told, rises, "halted after {halt} ticks, at {}", machine.at);
        }
    }
}

#[test]
fn the_numbers_agree() {
    assert_eq!(u64::from(HZ) * TICK_NS, 1_000_000_000);
    assert_eq!(HIGH_TICKS * TICK_NS, PULSE_HIGH_NS);
    const { assert!(SHORTEST_TICKS * TICK_NS <= MIN_PERIOD_NS, "the PIO can do the shortest period") };
    assert_eq!(MIN_PERIOD_NS % TICK_NS, 0, "rounding shortens no period");
    const { assert!((GUARD >> 1) as u64 * TICK_NS > 40_000_000_000) };
}

/// The longest that the controller can ask for: a half turn, with 20° for the overshoot and the return at most.
/// A calibration move is a half turn without either.
#[test]
fn the_longest_movement_has_room() {
    let mut longest = 0;
    for mode in [1, 2, 4, 8, 16, 32] {
        for quarters in [-1, 1, 2] {
            for (over, back) in [(0.0, 0.0), (20.0, 0.0), (0.0, 20.0), (20.0, 20.0), (10.0, 20.0)] {
                let d = Drive::quarters(3, quarters, mode).past(mode, over, back);
                let movement = Movement::turn(mode, &[d], Rate::SLOWEST, 0);
                longest = longest.max(movement.tracks()[3].pulses());
                assert_eq!(words(&movement)[3].len(), movement.tracks()[3].pulses() as usize);
            }
        }
    }
    println!("{longest} pulses");
    assert!((longest as usize) < ROOM);
}

#[test]
fn a_motor_that_catches_up_meets_the_guard_and_is_noticed() {
    let rate = Limits::for_tips(Tips::Claw).hold(9000.0, 3e5);
    let movement = Movement::turn(32, &[Drive::quarters(1, 2, 32)], rate, 0);
    let (mut paper, mut player) = (Paper::new(), Player::default());
    player.prepare(&mut paper, movement);
    player.start(&mut paper);
    let ready = paper.words[1].iter().position(|w| *w == GUARD).unwrap();
    paper.taken[1] = ready as u32 - 13;
    assert!(player.keep_ahead(&mut paper));
    let ready = paper.words[1].iter().position(|w| *w == GUARD).unwrap();
    paper.taken[1] = ready as u32 - 11;
    assert!(!player.keep_ahead(&mut paper));
    assert_eq!(paper.words[1][ready], GUARD, "it stays");
}
