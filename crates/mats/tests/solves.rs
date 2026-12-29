//! Whole solves on every kind of mat, over a wire that may be cut, noisy or slow to be read.

use std::ops::Range;
use std::time::Duration;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use twist_mats::frame::{Decoder, Frame, Sign};
use twist_mats::mat::{GONE, Mat, Phase, Shown, Time};
use twist_mats::pretend::{EVERY, HOLD, Kind, Pretend};

fn seeded() -> StdRng {
    let seed = rand::random();
    println!("seed {seed}");
    StdRng::seed_from_u64(seed)
}

/// A time, and whether it's in thousandths.
type Shows = (u32, bool);
type Wire = Box<dyn FnMut(&mut Vec<u8>)>;

/// A mat, its wire, and whoever follows it.
struct Bench {
    mat: Pretend,
    at: Duration,
    next_frame: Duration,
    decoder: Decoder,
    follower: Mat,
    times: Vec<Shows>,
    /// Every phase, without repeats.
    phases: Vec<Option<Phase>>,
    /// Does to the bytes what the wire does.
    wire: Wire,
}

impl Bench {
    fn new(kind: Kind, thousandths: bool) -> Self {
        Bench {
            mat: Pretend::new(kind, thousandths),
            at: Duration::ZERO,
            next_frame: Duration::ZERO,
            decoder: Decoder::new(),
            follower: Mat::new(),
            times: Vec::new(),
            phases: Vec::new(),
            wire: Box::new(|_| {}),
        }
    }

    fn wait(&mut self, time: Duration) {
        let end = self.at + time;
        while self.next_frame <= end {
            self.at = self.next_frame;
            self.next_frame += EVERY;
            let mut bytes = self.mat.frame(self.at).bytes();
            (self.wire)(&mut bytes);
            self.receive(&bytes);
        }
        self.at = end;
    }

    fn receive(&mut self, bytes: &[u8]) {
        for frame in self.decoder.frames(bytes) {
            let time: Option<Time> = self.follower.hear(self.at, frame);
            self.times.extend(time.map(|t| (t.ms, t.thousandths)));
        }
        self.follower.pass(self.at);
        let phase = self.follower.shown().map(|s| s.phase);
        if self.phases.last() != Some(&phase) {
            self.phases.push(phase);
        }
    }

    fn touch(&mut self, left: bool, right: bool) {
        self.mat.touch(self.at, [left, right]);
    }

    /// Everything from the reset to a second after the hands came down. Gives what the display shows.
    fn solve(&mut self, rng: &mut StdRng, ms: Range<u64>) -> Shows {
        let some = |rng: &mut StdRng, from, to| Duration::from_millis(rng.random_range(from..to));
        self.mat.reset(self.at);
        self.wait(some(rng, 300, 900));
        // One hand rarely comes down or goes up exactly with the other.
        self.touch(true, false);
        self.wait(some(rng, 0, 80));
        self.touch(true, true);
        self.wait(HOLD + some(rng, 120, 900));
        self.touch(false, true);
        self.wait(some(rng, 0, 60));
        self.touch(false, false);
        self.wait(some(rng, ms.start, ms.end));
        self.touch(false, true);
        self.wait(some(rng, 0, 150));
        self.touch(true, true);
        self.wait(some(rng, 100, 700));
        self.touch(true, false);
        self.wait(some(rng, 0, 80));
        self.touch(false, false);
        self.wait(Duration::from_secs(1));
        (self.mat.ms(self.at), self.mat.thousandths)
    }
}

fn every_mat() -> impl Iterator<Item = (Kind, bool)> {
    Kind::ALL.into_iter().flat_map(|kind| [(kind, false), (kind, true)])
}

#[test]
fn a_hundred_solves_arrive_exactly_as_shown() {
    let mut rng = seeded();
    for (kind, thousandths) in every_mat() {
        let mut bench = Bench::new(kind, thousandths);
        let shown: Vec<Shows> = (0..100).map(|_| bench.solve(&mut rng, 400..90_000)).collect();
        assert_eq!(bench.times, shown, "{kind:?}");
    }
}

#[test]
fn a_hundred_solves_arrive_over_a_noisy_wire() {
    let mut rng = seeded();
    for (kind, thousandths) in every_mat() {
        let mut bench = Bench::new(kind, thousandths);
        let mut noise = StdRng::seed_from_u64(rng.random());
        let mut in_a_row = 0;
        bench.wire = Box::new(move |bytes| {
            in_a_row = if in_a_row < 3 && noise.random_bool(0.2) { in_a_row + 1 } else { 0 };
            if in_a_row > 0 {
                match noise.random_range(0..3) {
                    0 => drop(bytes.remove(noise.random_range(0..bytes.len()))),
                    1 => bytes.insert(noise.random_range(0..=bytes.len()), noise.random()),
                    _ => {
                        let at = noise.random_range(0..bytes.len());
                        bytes[at] ^= 1 << noise.random_range(0..8);
                    }
                }
            }
        });
        let shown: Vec<Shows> = (0..100).map(|_| bench.solve(&mut rng, 1000..20_000)).collect();
        assert_eq!(bench.times, shown, "{kind:?}");
    }
}

/// A lost zero leaves the checksum as it was, so 0:02.263 passes for 0:22.63.
#[test]
fn a_lost_zero_never_costs_a_time() {
    for kind in Kind::ALL {
        let mut bench = Bench::new(kind, true);
        bench.touch(true, true);
        bench.wait(Duration::from_secs(1));
        bench.touch(false, false);
        bench.wait(Duration::from_millis(2300));
        bench.touch(true, true);
        let mut lost = 3;
        bench.wire = Box::new(move |bytes| {
            if lost > 0 {
                lost -= 1;
                assert_eq!(bytes.remove(1), b'0');
            }
        });
        bench.wait(Duration::from_secs(1));
        assert_eq!(bench.times, [(bench.mat.ms(bench.at), true)], "{kind:?}");
    }
}

#[test]
fn a_lost_zero_in_the_first_frame_is_soon_forgotten() {
    let mut bench = Bench::new(Kind::TimeOnly, true);
    bench.touch(true, true);
    bench.wait(Duration::from_secs(1));
    bench.touch(false, false);
    bench.wait(Duration::from_millis(2300));
    bench.follower = Mat::new();
    let mut lost = 1;
    bench.wire = Box::new(move |bytes| {
        if lost > 0 {
            lost -= 1;
            assert_eq!(bytes.remove(1), b'0');
        }
    });
    bench.wait(3 * EVERY);
    let shown = bench.follower.shown().unwrap();
    assert!(shown.thousandths && shown.ms < 3000, "{shown:?}");
}

/// The checksum doesn't cover the letter.
#[test]
fn a_damaged_letter_never_makes_a_finished_time_look_ready() {
    let mut bench = Bench::new(Kind::StartStop, true);
    bench.solve(&mut seeded(), 1000..2000);
    bench.wire = Box::new(|bytes| bytes[0] = Sign::Ready.letter());
    bench.wait(EVERY);
    assert_eq!(bench.follower.shown().unwrap().phase, Phase::Stopped);
}

#[test]
fn each_kind_shows_what_it_can() {
    let mut rng = seeded();
    for (kind, thousandths) in every_mat() {
        let mut bench = Bench::new(kind, thousandths);
        bench.solve(&mut rng, 400..9000);
        let mut expected = vec![Phase::Reset];
        if kind == Kind::Full {
            expected.extend([Phase::Hands, Phase::Ready]);
        }
        expected.extend([Phase::Running, Phase::Stopped]);
        assert_eq!(bench.phases, expected.into_iter().map(Some).collect::<Vec<_>>(), "{kind:?}");
    }
}

#[test]
fn the_clock_shows_soon_after_the_start_and_stands_soon_after_the_stop() {
    for (kind, thousandths) in every_mat() {
        let mut bench = Bench::new(kind, thousandths);
        bench.touch(true, true);
        bench.wait(Duration::from_secs(1));
        bench.touch(false, false);
        bench.wait(Duration::from_millis(240));
        assert_eq!(bench.phases.last(), Some(&Some(Phase::Running)), "{kind:?}");
        bench.wait(Duration::from_secs(5));
        bench.touch(true, true);
        bench.wait(Duration::from_millis(340));
        assert_eq!(bench.phases.last(), Some(&Some(Phase::Stopped)), "{kind:?}");
        assert_eq!(bench.times.len(), 1, "{kind:?}");
    }
}

#[test]
fn an_old_time_on_the_display_counts_for_nothing() {
    let mut rng = seeded();
    for (kind, thousandths) in every_mat() {
        let mut bench = Bench::new(kind, thousandths);
        let shown = bench.solve(&mut rng, 400..9000);
        assert_eq!(bench.times, [shown]);

        // The program starts anew.
        (bench.follower, bench.decoder) = (Mat::new(), Decoder::new());
        bench.wait(Duration::from_secs(20));
        // The mat is unplugged and plugged in again, for a moment and for longer.
        for ms in [300, 900, 1500, 60_000] {
            bench.at += Duration::from_millis(ms);
            bench.next_frame = bench.at;
            bench.wait(Duration::from_secs(5));
        }
        assert_eq!(bench.times, [shown], "{kind:?}");
        let stands = Shown { phase: Phase::Stopped, ms: shown.0, thousandths };
        assert_eq!(bench.follower.shown(), Some(stands));
    }
}

#[test]
fn leafing_through_old_times_counts_for_nothing() {
    let mut rng = seeded();
    for sign in [Sign::Stopped, Sign::Reset, Sign::Running] {
        let (mut follower, mut at) = (Mat::new(), Duration::ZERO);
        for i in 0..2000 {
            // Some are a little longer than the one before, as if a clock had gone on.
            let ms = if i % 3 == 0 { 0 } else { 12_340 + 100 * (i % 50) + rng.random_range(0..90) };
            for _ in 0..rng.random_range(3..8) {
                at += EVERY;
                let counted = follower.hear(at, Frame { sign, ms, thousandths: true });
                // A mat that says "running" and moves on is believed.
                assert!(counted.is_none() || sign == Sign::Running, "{ms} counted");
            }
        }
    }
}

#[test]
fn plugging_in_during_a_solve_still_gets_the_time() {
    for (kind, thousandths) in every_mat() {
        let mut bench = Bench::new(kind, thousandths);
        bench.touch(true, true);
        bench.at += Duration::from_secs(1);
        bench.touch(false, false);
        bench.at += Duration::from_secs(7);
        bench.next_frame = bench.at;
        bench.wait(Duration::from_secs(2));
        bench.touch(true, true);
        bench.wait(Duration::from_secs(1));
        assert_eq!(bench.times, [(9000, thousandths)], "{kind:?}");
    }
}

#[test]
fn a_silent_mat_is_gone_after_a_second() {
    let mut mat = Mat::new();
    mat.hear(Duration::ZERO, Frame { sign: Sign::Reset, ms: 0, thousandths: true });
    mat.pass(GONE - Duration::from_millis(1));
    assert!(mat.shown().is_some());
    mat.pass(GONE);
    assert_eq!(mat.shown(), None);
}

/// A busy computer gets many frames at once, long after they were sent.
#[test]
fn frames_that_are_read_late_change_nothing() {
    for (kind, thousandths) in every_mat() {
        for late_ms in [400, 900, 5000] {
            let mut bench = Bench::new(kind, thousandths);
            bench.touch(true, true);
            bench.wait(Duration::from_secs(1));
            bench.touch(false, false);
            bench.wait(Duration::from_secs(4));
            let mut bytes = Vec::new();
            let end = bench.at + Duration::from_millis(late_ms);
            while bench.next_frame < end {
                let at = bench.next_frame;
                if at >= end - Duration::from_millis(200) && bench.mat.is_running() {
                    bench.mat.touch(at, [true, true]);
                }
                bytes.extend(bench.mat.frame(at).bytes());
                bench.next_frame += EVERY;
            }
            bench.at = end;
            bench.receive(&bytes);
            bench.wait(Duration::from_secs(1));
            let shown = (bench.mat.ms(bench.at), thousandths);
            assert_eq!(bench.times, [shown], "{kind:?} {late_ms}");
        }
    }
}

#[test]
fn frames_cut_anywhere_are_skipped_and_the_next_one_is_read() {
    let mut rng = seeded();
    for thousandths in [false, true] {
        for _ in 0..200 {
            let mut some = || Frame {
                sign: Sign::ALL[rng.random_range(0..7)],
                ms: rng.random_range(0..60_000) * 10,
                thousandths,
            };
            let (cut, whole) = (some(), some());
            let length = cut.bytes().len();
            for from in 0..length {
                for to in from..length {
                    let mut bytes = cut.bytes()[from..to].to_vec();
                    bytes.extend(whole.bytes());
                    let whole_too = (from, to) == (0, length);
                    assert_eq!(Decoder::new().frames(&bytes), [whole], "{cut:?} {from}..{to} {whole_too}");
                }
            }
        }
    }
}

#[test]
fn long_noise_makes_no_time() {
    let mut rng = seeded();
    let (mut decoder, mut mat) = (Decoder::new(), Mat::new());
    // Half of it consists of bytes that do occur in frames, which is much harder.
    let likely = b"ILRCA S0123456789@AJP\n\r";
    let mut frames = 0;
    for i in 0..5_000_000u64 {
        let byte =
            if rng.random_bool(0.5) { rng.random() } else { likely[rng.random_range(0..likely.len())] };
        let at = Duration::from_micros(8_333 * i);
        for frame in decoder.frames(&[byte]) {
            frames += 1;
            assert_eq!(mat.hear(at, frame), None);
        }
    }
    // Hours of it may contain a frame by chance, but never a solve.
    assert!(frames < 200, "{frames}");
}

#[test]
fn a_time_ends_when_the_hands_came_down() {
    for (kind, thousandths) in every_mat() {
        let (mut mat, mut follower, mut times) = (Pretend::new(kind, thousandths), Mat::new(), Vec::new());
        mat.touch(Duration::ZERO, [true, true]);
        mat.touch(Duration::from_secs(1), [false, false]);
        for at in (10..70).map(|i| EVERY * i) {
            if at >= Duration::from_secs(5) {
                mat.touch(at, [true, true]);
            }
            times.extend(follower.hear(at, mat.frame(at)));
        }
        let [time] = times[..] else { panic!("{times:?}") };
        // The first frame at or after 5 s.
        assert_eq!(time.at, EVERY * 45, "{kind:?}");
    }
}
