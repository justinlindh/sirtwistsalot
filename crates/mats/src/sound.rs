//! Reads the wire through a sound input: samples in, bytes out.
//!
//! A sound input passes no steady voltage, so a level sags back to the middle. The steps between levels
//! stay sharp, though. Some inputs also turn the signal upside down, so whoever uses this runs one
//! [`Listener`] for each way up.

use crate::port::BAUD;

/// Steps smaller than this part of the largest recent one don't count.
const STEP: f32 = 0.4;
/// The largest step is forgotten by half in about this many seconds.
const MEMORY_S: f32 = 0.5;
/// Of the full range. Anything quieter is noise.
const QUIETEST: f32 = 0.01;

#[derive(Clone, Debug)]
pub struct Listener {
    samples_per_bit: f32,
    upside_down: bool,
    /// The last few samples, to measure a step over a quarter of a bit.
    recent: Vec<f32>,
    next: usize,
    largest: f32,
    fade: f32,
    high: bool,
    byte: Option<Byte>,
}

/// One that is arriving.
#[derive(Clone, Copy, Debug)]
struct Byte {
    /// Samples since the start bit began.
    age: f32,
    bits: u32,
    value: u8,
}

impl Listener {
    pub fn new(samples_per_second: u32, upside_down: bool) -> Self {
        let rate = samples_per_second as f32;
        let samples_per_bit = rate / BAUD as f32;
        Listener {
            samples_per_bit,
            upside_down,
            recent: vec![0.0; (samples_per_bit / 4.0).max(1.0) as usize],
            next: 0,
            largest: 0.0,
            fade: 0.5f32.powf(1.0 / (rate * MEMORY_S)),
            high: false,
            byte: None,
        }
    }

    /// Takes one sample from -1 to 1. Gives a byte when its last bit has come.
    pub fn hear(&mut self, sample: f32) -> Option<u8> {
        let sample = if self.upside_down { -sample } else { sample };
        let step = sample - std::mem::replace(&mut self.recent[self.next], sample);
        self.next = (self.next + 1) % self.recent.len();
        self.largest = (self.largest * self.fade).max(step.abs());
        let was_high = self.high;
        if step.abs() > (self.largest * STEP).max(QUIETEST) {
            self.high = step > 0.0;
        }

        // The wire rests low. A start bit and every 0 are high, and a 1 is low.
        let Some(byte) = &mut self.byte else {
            if self.high && !was_high {
                self.byte = Some(Byte { age: 0.0, bits: 0, value: 0 });
            }
            return None;
        };
        byte.age += 1.0;
        if byte.age < (byte.bits as f32 + 0.5) * self.samples_per_bit {
            return None;
        }
        let (bit, value) = (byte.bits, byte.value);
        byte.bits += 1;
        match bit {
            // Too short for a start bit.
            0 if !self.high => self.byte = None,
            0 => {}
            1..=8 => byte.value |= u8::from(!self.high) << (bit - 1),
            _ => {
                self.byte = None;
                return (!self.high).then_some(value);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    use super::*;
    use crate::frame::Decoder;
    use crate::pretend::{EVERY, Kind, Pretend};

    /// What a sound card makes of the wire: no steady voltage, some noise, and a clock of its own.
    fn record(frames: &[Vec<u8>], rate: u32, volume: f32, rng: &mut StdRng) -> Vec<f32> {
        let per_bit = rate as f32 / BAUD as f32 * 1.01;
        let sag = 1.0 - std::f32::consts::TAU * 10.0 / rate as f32;
        let (mut last, mut out) = (0.0, 0.0);
        let mut samples = Vec::new();
        for frame in frames {
            let mut bits = Vec::new();
            for byte in frame {
                bits.push(1.0);
                bits.extend((0..8).map(|i| if byte >> i & 1 == 1 { 0.0 } else { 1.0 }));
                bits.push(0.0);
            }
            for i in 0..(rate as f32 * EVERY.as_secs_f32()) as usize {
                let wire: f32 = bits.get((i as f32 / per_bit) as usize).copied().unwrap_or(0.0);
                out = sag * (out + wire - last);
                last = wire;
                let noise = rng.random_range(-0.05..0.05);
                samples.push(((out + noise) * volume).clamp(-1.0, 1.0));
            }
        }
        samples
    }

    #[test]
    fn frames_come_through_a_sound_input() {
        let seed = rand::random();
        println!("seed {seed}");
        let mut rng = StdRng::seed_from_u64(seed);
        for (rate, volume, upside_down) in
            [(48_000, 0.7, false), (44_100, 0.1, false), (48_000, 3.0, true), (44_100, 0.5, true)]
        {
            let mut mat = Pretend::new(Kind::StartStop, true);
            mat.touch(Duration::ZERO, [true, true]);
            mat.touch(Duration::from_secs(1), [false, false]);
            let sent: Vec<_> = (0..100).map(|i| mat.frame(EVERY * (9 + i))).collect();
            let frames: Vec<_> = sent.iter().map(|f| f.bytes()).collect();
            let turn = if upside_down { -volume } else { volume };
            let mut listener = Listener::new(rate, upside_down);
            let mut decoder = Decoder::new();
            let samples = record(&frames, rate, turn, &mut rng);
            let bytes: Vec<u8> = samples.iter().filter_map(|s| listener.hear(*s)).collect();
            let heard = decoder.frames(&bytes);
            // The first ones may be lost while it finds out how loud the signal is.
            assert!(heard.len() >= 98, "{} at {rate} Hz, volume {volume}", heard.len());
            assert_eq!(heard, sent[sent.len() - heard.len()..]);
        }
    }

    #[test]
    fn silence_and_hiss_make_no_frames() {
        let mut rng = StdRng::seed_from_u64(7);
        for loud in [0.0, 0.004, 0.5] {
            let mut listener = Listener::new(48_000, false);
            let samples = (0..480_000).map(|_| rng.random_range(-1.0..=1.0) * loud);
            let bytes: Vec<u8> = samples.filter_map(|s: f32| listener.hear(s)).collect();
            assert!(loud > 0.1 || bytes.is_empty());
            assert_eq!(Decoder::new().frames(&bytes), []);
        }
    }
}
