//! Pretend hardware: the pins, the six state machines with their DMA, the drivers, the motors and the flash.

use std::collections::VecDeque;

use rand::{Rng, SeedableRng, rngs::StdRng};
use twist_controller::Outputs;
use twist_pico::journal::{Flash, PAGE, SECTOR, SECTORS};
use twist_pico::steps::{BEFORE_RISE_TICKS, HIGH_TICKS, ROOM, Steppers, TICK_NS};
use twist_pico::{Pins, Sensed, Serial};
use twist_types::Inputs;

/// The phase at which each tip is square, a fact about how it sits on its shaft.
pub const PHASES: [i32; 6] = [20, 96, 4, 64, 120, 36];

const FIFO: usize = 8;

#[derive(Clone, Copy, Default)]
pub struct Motor {
    /// The driver's place in the electrical cycle, 0 to 127. Zero is home.
    pub driver: i32,
    /// Where the tip stands. Square is every 1600.
    pub tip: i32,
}

/// One state machine, with the DMA channel that feeds it.
#[derive(Clone)]
struct Machine {
    words: Vec<u32>,
    total: usize,
    taken: usize,
    fifo: VecDeque<u32>,
    /// When STEP rises next, and the level of DIR then.
    next: Option<(u64, bool)>,
    /// When it can take the next word.
    free_ns: u64,
    risen: u32,
}

impl Machine {
    fn fill(&mut self) {
        while self.fifo.len() < FIFO && self.taken < self.total {
            self.fifo.push_back(self.words[self.taken]);
            self.taken += 1;
        }
    }
}

pub struct Hardware {
    pub now: u64,
    pub inputs: Inputs,
    /// The loop or FAULT was low for a moment.
    pub blip: (bool, bool),
    pub motors: [Motor; 6],
    pub stalled: [bool; 6],
    pub on: bool,
    pub on_at: u64,
    pub off_at: u64,
    pub shown: Outputs,
    mode: i32,
    machines: [Machine; 6],
    playing: bool,
    began: u64,
    settled: bool,
    pub movements: u32,
    pub fastest: f32,
    /// When each motor's STEP rose last, and the pulses since the start of the movement.
    pub rises: [Vec<u64>; 6],
    pub from_pi: VecDeque<u8>,
    pub to_pi: Vec<u8>,
    /// Nothing leaves towards the Pi.
    pub line_blocked: bool,
    pub flash: Chip,
    pub fed_at: u64,
}

impl Hardware {
    pub fn new(inputs: Inputs, flash: Chip) -> Self {
        let machine = Machine {
            words: vec![0; ROOM],
            total: 0,
            taken: 0,
            fifo: VecDeque::new(),
            next: None,
            free_ns: 0,
            risen: 0,
        };
        Hardware {
            now: 0,
            inputs,
            blip: (false, false),
            motors: [Motor::default(); 6],
            stalled: [false; 6],
            on: false,
            on_at: 0,
            off_at: 0,
            shown: Outputs::default(),
            mode: 1,
            machines: std::array::from_fn(|_| machine.clone()),
            playing: false,
            began: 0,
            settled: false,
            movements: 0,
            fastest: 0.0,
            rises: Default::default(),
            from_pi: VecDeque::new(),
            to_pi: Vec::new(),
            line_blocked: false,
            flash,
            fed_at: 0,
        }
    }

    /// The same after the Pico has started anew.
    pub fn restarted(mut self) -> Self {
        // Its pins float, and that switches the motors off.
        self.playing = false;
        self.on = false;
        self.shown = Outputs::default();
        self.from_pi.clear();
        self.to_pi.clear();
        self
    }

    pub fn pass(&mut self, us: u64) {
        let end = self.now + us;
        if self.on && !self.settled && end >= self.on_at + 300 {
            self.play(self.on_at + 300);
            self.settled = true;
            self.settle();
        }
        self.play(end);
        self.now = end;
        self.flash.pass(end);
    }

    fn play(&mut self, until: u64) {
        if !self.playing {
            return;
        }
        for (i, m) in self.machines.iter_mut().enumerate() {
            loop {
                m.fill();
                if m.next.is_none()
                    && let Some(word) = m.fifo.pop_front()
                {
                    let ticks = BEFORE_RISE_TICKS + u64::from(word >> 1);
                    m.next = Some((m.free_ns + ticks * TICK_NS, word & 1 == 1));
                }
                let Some((rise, dir_high)) = m.next.take_if(|(at, _)| *at <= until * 1000) else { break };
                m.free_ns = rise + HIGH_TICKS * TICK_NS;
                m.risen += 1;
                assert!(self.on, "a pulse while the motors are off");
                let units = 32 / self.mode * if dir_high { 1 } else { -1 };
                let motor = &mut self.motors[i];
                motor.driver = (motor.driver + units).rem_euclid(128);
                // Too heavy to follow in the first 0.3 ms.
                let turning = self.began >= self.on_at + 300;
                if turning && !self.stalled[i] {
                    motor.tip += units;
                }
                if let Some(last) = self.rises[i].last() {
                    let gap = rise - last;
                    assert!(gap >= 2 * HIGH_TICKS * TICK_NS, "{gap} ns between two pulses");
                    if turning {
                        let speed = 1.8 / self.mode as f32 / (gap as f32 / 1e9);
                        self.fastest = self.fastest.max(speed);
                    }
                }
                self.rises[i].push(rise);
            }
        }
    }

    /// Every motor stands where its driver's field is nearest.
    fn settle(&mut self) {
        for (m, phase) in self.motors.iter_mut().zip(PHASES) {
            let away = (m.driver - phase - m.tip + 64).rem_euclid(128) - 64;
            m.tip += away;
        }
    }
}

impl Pins for Hardware {
    fn now(&mut self) -> u64 {
        // Whoever waits for a dead chip needs a clock that goes on.
        self.now += u64::from(self.flash.dead);
        self.now
    }

    fn sense(&mut self) -> Sensed {
        let Inputs { loop_closed, motor_mv, fault, start_pressed } = self.inputs;
        let (opened, tripped) = std::mem::take(&mut self.blip);
        Sensed { loop_closed: loop_closed && !opened, fault: fault || tripped, start_pressed, motor_mv }
    }

    fn motors(&mut self, on: bool) {
        if on != self.on {
            *(if on { &mut self.on_at } else { &mut self.off_at }) = self.now;
            self.settled = false;
        }
        assert!(on || !self.playing, "the pulses go on without the motors");
        self.on = on;
    }

    fn show(&mut self, out: &Outputs) {
        self.shown = *out;
    }

    fn microsteps(&mut self, mode: u8) {
        assert!(!self.playing, "another mode in the middle of a movement");
        self.mode = mode.into();
    }

    fn feed_watchdog(&mut self) {
        self.fed_at = self.now;
    }
}

impl Steppers for Hardware {
    fn store(&mut self, motor: usize, at: usize, words: &[u32]) {
        self.machines[motor].words[at..at + words.len()].copy_from_slice(words);
    }

    fn start(&mut self, words: [u32; 6]) {
        assert!(!self.playing, "two movements at once");
        self.movements += 1;
        self.began = self.now;
        self.playing = true;
        for (m, total) in self.machines.iter_mut().zip(words) {
            let words = std::mem::take(&mut m.words);
            let (total, free_ns) = (total as usize, self.now * 1000);
            *m = Machine { words, total, taken: 0, fifo: VecDeque::new(), next: None, free_ns, risen: 0 };
            m.fill();
        }
        self.rises.iter_mut().for_each(Vec::clear);
        if self.now >= self.on_at + 300 {
            let active: Vec<usize> = (0..6).filter(|i| words[*i] > 0).collect();
            match active[..] {
                [] | [_] => {}
                // Right and left, back and front, up and down.
                [a, b] => assert!([(0, 2), (1, 3), (4, 5)].contains(&(a, b)), "{a} and {b}"),
                _ => panic!("{active:?} at once"),
            }
        }
    }

    fn halt(&mut self) {
        if self.playing && self.on {
            self.settle();
        }
        self.playing = false;
    }

    fn taken(&mut self, motor: usize) -> u32 {
        self.machines[motor].taken as u32
    }

    fn risen(&mut self, motor: usize) -> u32 {
        assert!(!self.playing);
        self.machines[motor].risen
    }
}

impl Serial for Hardware {
    fn receive(&mut self) -> Option<u8> {
        self.from_pi.pop_front()
    }

    fn has_room(&mut self, _: usize) -> bool {
        !self.line_blocked
    }

    fn send(&mut self, bytes: &[u8]) {
        self.to_pi.extend_from_slice(bytes);
    }
}

impl Flash for Hardware {
    fn read(&mut self, at: usize, out: &mut [u8]) {
        self.flash.read(at, out);
    }

    fn program(&mut self, at: usize, bytes: &[u8]) {
        assert!(!self.on, "flash written while the motors are on");
        self.flash.program(at, bytes);
    }

    fn erase(&mut self, sector: usize) {
        assert!(!self.on, "flash erased while the motors are on");
        self.flash.erase(sector);
    }

    fn is_busy(&mut self) -> bool {
        self.flash.is_busy()
    }
}

/// The flash chip. Cells that were being changed when the power went read differently from one start to the next.
#[derive(Clone)]
pub struct Chip {
    cells: Vec<u8>,
    now: u64,
    busy_until: u64,
    /// What is being changed: a place, and what it held before.
    changing: Vec<(usize, u8)>,
    /// Places that can't be relied on, with what they may show.
    weak: Vec<(usize, u8, u8)>,
    rng: StdRng,
    /// Something was written since somebody last looked.
    pub changed: bool,
    pub writes: u32,
    pub erased: [u32; SECTORS],
    /// It never gets anything done.
    pub dead: bool,
    /// So many of the next writes fail.
    pub broken: u32,
}

const WRITE_US: u64 = 3_000;
const ERASE_US: u64 = 45_000;

impl Chip {
    pub fn new(seed: u64) -> Self {
        let mut rng = StdRng::seed_from_u64(seed);
        Chip {
            // Whatever was there before.
            cells: (0..SECTOR * SECTORS).map(|_| rng.random()).collect(),
            now: 0,
            busy_until: 0,
            changing: Vec::new(),
            weak: Vec::new(),
            rng,
            changed: false,
            writes: 0,
            erased: [0; SECTORS],
            dead: false,
            broken: 0,
        }
    }

    pub fn pass(&mut self, now: u64) {
        self.now = now;
        if !self.is_busy() {
            self.changing.clear();
        }
    }

    /// Whatever it does is done, and its clock begins anew.
    pub fn rest(&mut self) {
        (self.now, self.busy_until) = (0, 0);
        self.changing.clear();
    }

    pub fn power_cut(&mut self) {
        self.changed = true;
        for (at, before) in std::mem::take(&mut self.changing) {
            self.weak.push((at, before, self.cells[at]));
        }
        self.busy_until = self.now;
        for (at, a, b) in &self.weak {
            // Each bit shows one or the other.
            let mask: u8 = match self.rng.random_range(0..4) {
                0 => 0,
                1 => 0xff,
                _ => self.rng.random(),
            };
            self.cells[*at] = a & mask | b & !mask;
        }
    }

    pub fn read(&mut self, at: usize, out: &mut [u8]) {
        if self.dead {
            return out.fill(0xff);
        }
        assert!(!self.is_busy());
        out.copy_from_slice(&self.cells[at..at + out.len()]);
    }

    pub fn program(&mut self, at: usize, bytes: &[u8]) {
        assert!(!self.is_busy());
        assert_eq!(at / PAGE, (at + bytes.len() - 1) / PAGE, "one page at a time");
        self.writes += 1;
        self.changed = true;
        self.busy_until = self.now + WRITE_US;
        let fails = self.broken > 0;
        self.broken = self.broken.saturating_sub(1);
        for (i, byte) in bytes.iter().enumerate() {
            let old = self.cells[at + i];
            assert_eq!(old, 0xff, "written without being erased");
            self.changing.push((at + i, old));
            self.cells[at + i] = if fails { byte | 0x10 } else { *byte };
        }
    }

    pub fn erase(&mut self, sector: usize) {
        assert!(!self.is_busy());
        self.erased[sector] += 1;
        self.busy_until = self.now + ERASE_US;
        let range = sector * SECTOR..(sector + 1) * SECTOR;
        self.weak.retain(|(at, ..)| !range.contains(at));
        for at in range {
            self.changing.push((at, self.cells[at]));
            self.cells[at] = 0xff;
        }
    }

    pub fn is_busy(&mut self) -> bool {
        self.dead || self.now < self.busy_until
    }
}

impl Flash for Chip {
    fn read(&mut self, at: usize, out: &mut [u8]) {
        self.read(at, out);
    }
    fn program(&mut self, at: usize, bytes: &[u8]) {
        self.program(at, bytes);
    }
    fn erase(&mut self, sector: usize) {
        self.erase(sector);
    }
    fn is_busy(&mut self) -> bool {
        self.is_busy()
    }
}
