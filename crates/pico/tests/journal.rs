//! The record of where the motors stand, through failing writes and power cuts at any moment.

#[path = "bench/hardware.rs"]
#[allow(dead_code)]
mod hardware;
#[path = "bench/limit.rs"]
mod limit;

use hardware::Chip;
use rand::{Rng, SeedableRng, rngs::StdRng};
use twist_controller::Saved;
use twist_pico::journal::{Journal, PAGES, RECORD};
use twist_types::Tips;

fn some_saved(rng: &mut StdRng) -> Saved {
    Saved {
        phase: std::array::from_fn(|_| rng.random_range(0..128)),
        stored: rng.random(),
        odd: rng.random(),
        square: rng.random(),
        tips: if rng.random() { Tips::Claw } else { Tips::Corner },
    }
}

struct Bench {
    now: u64,
    chip: Chip,
    journal: Journal,
}

impl Bench {
    fn new(chip: Chip) -> (Self, Option<Saved>) {
        limit::minutes(3);
        let mut chip = chip;
        chip.rest();
        let (journal, saved) = Journal::open(&mut chip);
        (Bench { now: 0, chip, journal }, saved)
    }

    /// Gives how the save ended, if it did within this time.
    fn pass(&mut self, us: u64, resting: bool) -> Option<bool> {
        let end = self.now + us;
        while self.now < end {
            self.now = (self.now + 100).min(end);
            self.chip.pass(self.now);
            if let Some(worked) = self.journal.poll(&mut self.chip, resting) {
                return Some(worked);
            }
        }
        None
    }

    /// Gives how long it took.
    fn save(&mut self, saved: Saved) -> (bool, u64) {
        let began = self.now;
        self.journal.save(saved);
        let worked = self.pass(1_000_000, false).expect("every save ends");
        (worked, self.now - began)
    }
}

#[test]
fn a_new_chip_holds_nothing_and_takes_the_first_record() {
    let mut rng = StdRng::seed_from_u64(1);
    let (mut b, found) = Bench::new(Chip::new(1));
    assert_eq!(found, None);
    let saved = some_saved(&mut rng);
    assert!(b.save(saved).0);
    assert_eq!(Bench::new(b.chip).1, Some(saved));
}

#[test]
fn a_run_never_waits_for_an_erase() {
    let mut rng = StdRng::seed_from_u64(2);
    let (mut b, _) = Bench::new(Chip::new(2));
    b.save(some_saved(&mut rng));
    b.pass(200_000, true);
    let (writes, erased) = (b.chip.writes, b.chip.erased);
    for _ in 0..1000 {
        // The mark before a run, and the counts after it.
        for _ in 0..2 {
            let saved = some_saved(&mut rng);
            let (worked, us) = b.save(saved);
            assert!(worked && us < 4000, "{us} µs");
            assert_eq!(Journal::open(&mut b.chip.clone()).1, Some(saved));
        }
        // Then the machine rests for a moment.
        b.pass(100_000, true);
    }
    assert_eq!(b.chip.writes - writes, 2000);
    let erased = std::array::from_fn::<u32, 2, _>(|i| b.chip.erased[i] - erased[i]);
    println!("2000 writes erased the sectors {erased:?} times");
    assert!(erased.iter().all(|n| *n as usize <= 2000 / PAGES / 2 + 1), "{erased:?}");
}

#[test]
fn without_any_rest_it_still_works() {
    let mut rng = StdRng::seed_from_u64(3);
    let (mut b, _) = Bench::new(Chip::new(3));
    for _ in 0..200 {
        let saved = some_saved(&mut rng);
        assert!(b.save(saved).0);
        assert_eq!(Journal::open(&mut b.chip.clone()).1, Some(saved));
    }
}

#[test]
fn a_page_that_fails_is_left_out_and_a_chip_that_fails_is_told() {
    let mut rng = StdRng::seed_from_u64(4);
    let (mut b, _) = Bench::new(Chip::new(4));
    let good = some_saved(&mut rng);
    b.save(good);
    b.chip.broken = 2;
    let saved = some_saved(&mut rng);
    assert!(b.save(saved).0);
    assert_eq!(Journal::open(&mut b.chip.clone()).1, Some(saved));

    // However long it fails, the last good one stays.
    b.chip.broken = u32::MAX;
    for _ in 0..50 {
        assert!(!b.save(some_saved(&mut rng)).0);
        b.pass(100_000, true);
        assert_eq!(Journal::open(&mut b.chip.clone()).1, Some(saved));
    }
    b.chip.broken = 0;
    assert!(b.save(good).0);
    assert_eq!(Journal::open(&mut b.chip.clone()).1, Some(good));
}

#[test]
fn a_power_cut_at_any_moment_leaves_the_new_record_or_the_one_before() {
    for seed in 0..300 {
        let mut rng = StdRng::seed_from_u64(seed);
        let (mut b, _) = Bench::new(Chip::new(seed));
        // What the next start may find: the last one that was reported as written, or any that came after it.
        let mut may_find: Vec<Option<Saved>> = vec![None];
        for _ in 0..60 {
            for _ in 0..rng.random_range(0..6) {
                if rng.random_bool(0.4) {
                    b.pass(rng.random_range(0..60_000), true);
                }
                let saved = some_saved(&mut rng);
                may_find.push(Some(saved));
                b.journal.save(saved);
                let time = if rng.random() { 12_000 } else { 200_000 };
                if b.pass(rng.random_range(0..time), false) == Some(true) {
                    may_find = vec![Some(saved)];
                } else {
                    break;
                }
            }
            b.pass(rng.random_range(0..60_000), rng.random());
            b.chip.power_cut();
            let found;
            (b, found) = Bench::new(b.chip);
            assert!(may_find.contains(&found), "seed {seed}: {found:?}");
        }
    }
}

#[test]
fn a_record_fits_well_into_its_page() {
    assert_eq!(RECORD, 22);
}
