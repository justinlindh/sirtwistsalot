//! How fast the machine goes at the level Even, so that the person wins about half of the races.

/// Without any time to go by.
pub const UNKNOWN_MS: u32 = 60_000;
/// Nobody is faster or slower than this.
const RANGE: std::ops::RangeInclusive<f64> = 1_000.0..=600_000.0;
/// After a win Even takes this share of its time, and after a loss it goes back by the same step. So it settles
/// where half of the races are won.
const QUICKER: f64 = 0.96;
/// A solve is far off if it takes this much more or less, as a natural logarithm. That is a third more.
const FAR: f64 = 0.3;

/// What is known about a person in one session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Even {
    pub ms: u32,
    /// There is a time or a race in this session.
    pub known: bool,
    /// Whether the race before was far off, and on which side. `None` if there was none.
    pub before: Option<Side>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Quicker,
    Near,
    Slower,
}

impl Side {
    /// Where a solve lies from what was expected.
    pub fn of(yours_ms: u32, expected_ms: u32) -> Side {
        match (f64::from(yours_ms.max(1)) / f64::from(expected_ms.max(1))).ln() {
            off if off < -FAR => Side::Quicker,
            off if off > FAR => Side::Slower,
            _ => Side::Near,
        }
    }
}

impl Even {
    /// What Even is after a race at this level. It goes by the person's time against Even itself, which is what
    /// the machine had to beat unless it can't go that fast.
    ///
    /// A single solve that is far off may be a mishap, so only a second one on the same side moves Even half of
    /// the way at once. Without a race before it, the first one does.
    pub fn after(&self, yours_ms: u32) -> u32 {
        let (even, yours) = (f64::from(self.ms), f64::from(yours_ms));
        let side = Side::of(yours_ms, self.ms);
        let next = match side {
            _ if !self.known => yours,
            Side::Quicker | Side::Slower if self.before.is_none_or(|b| b == side) => (even * yours).sqrt(),
            _ if yours < even => even * QUICKER,
            _ => even / QUICKER,
        };
        next.clamp(*RANGE.start(), *RANGE.end()).round() as u32
    }
}

#[cfg(test)]
mod tests {
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    use super::*;

    fn known(ms: u32, before: Option<Side>) -> Even {
        Even { ms, known: true, before }
    }

    #[test]
    fn a_win_makes_it_quicker_and_a_loss_slower_by_the_same_step() {
        let even = known(20_000, Some(Side::Near));
        assert_eq!(even.after(19_000), 19_200);
        assert_eq!(even.after(21_000), 20_833);
        assert_eq!(known(19_200, None).after(19_500), 20_000);
    }

    #[test]
    fn the_first_race_of_a_stranger_is_its_guide() {
        let even = Even { ms: UNKNOWN_MS, known: false, before: None };
        assert_eq!(even.after(14_320), 14_320);
        assert_eq!(even.after(150_000), 150_000);
    }

    #[test]
    fn far_off_it_goes_half_of_the_way_but_not_for_a_single_mishap() {
        assert_eq!(known(40_000, None).after(10_000), 20_000);
        assert_eq!(known(40_000, Some(Side::Quicker)).after(10_000), 20_000);
        assert_eq!(known(10_000, Some(Side::Slower)).after(40_000), 20_000);
        for before in [Side::Near, Side::Slower] {
            assert_eq!(known(40_000, Some(before)).after(10_000), 38_400);
        }
    }

    #[test]
    fn it_stays_within_what_people_can_do() {
        assert_eq!(known(1_020, Some(Side::Near)).after(900), 1_000);
        assert_eq!(known(599_000, Some(Side::Near)).after(700_000), 600_000);
    }

    /// Somebody who races: their time for solve number `n`, in seconds.
    type Person = fn(&mut StdRng, u32) -> f64;

    /// Around `middle`, and about two thirds of the solves within this share of it.
    fn around(rng: &mut StdRng, middle: f64, spread: f64) -> f64 {
        // The sum of many small things, as in a real solve.
        let normal = (0..12).map(|_| rng.random_range(0.0..1.0)).sum::<f64>() - 6.0;
        middle * (normal * spread).exp()
    }

    const PEOPLE: [(&str, Person); 5] = [
        ("a steady beginner", |rng, _| around(rng, 75.0, 0.08)),
        ("an erratic beginner", |rng, _| around(rng, 70.0, 0.25)),
        ("somebody with a mishap in every tenth solve", |rng, _| {
            around(rng, 25.0, 0.12) * if rng.random_bool(0.1) { 1.6 } else { 1.0 }
        }),
        ("somebody fast", |rng, _| around(rng, 12.0, 0.09)),
        ("somebody who learns, from 60 s down to 35 s", |rng, n| {
            around(rng, 60.0 * (35.0f64 / 60.0).powf(f64::from(n) / 200.0), 0.13)
        }),
    ];

    /// The share of 200 races that somebody wins. `warm` starts with an average of 12.
    fn wins(person: Person, seed: u64, warm: bool) -> f64 {
        let rng = &mut StdRng::seed_from_u64(seed);
        let ms = |seconds: f64| (seconds * 1000.0) as u32;
        let mut even = Even { ms: UNKNOWN_MS, known: false, before: None };
        if warm {
            let first: Vec<u32> = (0..12).map(|_| ms(person(rng, 0)) / 10).collect();
            let average = crate::store::averages::now_and_best(&first, 12).unwrap().0;
            even = known(average * 10, None);
        }
        let mut won = 0;
        for n in 0..200 {
            let yours = ms(person(rng, n));
            let to_beat = crate::race::tenths(even.ms);
            won += u32::from(crate::race::beats(yours, to_beat));
            let side = Side::of(yours, even.ms);
            even = known(even.after(yours), Some(side));
        }
        f64::from(won) / 2.0
    }

    #[test]
    fn five_kinds_of_people_win_about_half_of_200_races() {
        for warm in [true, false] {
            for (who, person) in PEOPLE {
                const SEEDS: std::ops::Range<u64> = 0..200;
                let mut shares: Vec<f64> = SEEDS.map(|seed| wins(person, seed, warm)).collect();
                let mean = shares.iter().sum::<f64>() / shares.len() as f64;
                shares.sort_by(f64::total_cmp);
                let (low, high) = (shares[2], shares[shares.len() - 3]);
                println!(
                    "seeds {SEEDS:?}, {who}, average known: {warm}. Won {mean:.1}% on average, and {low:.1} to {high:.1}% in 98 of 100 sets of 200 races"
                );
                assert!((45.0..=55.0).contains(&mean), "{who}: {mean}");
                let outside = shares.iter().filter(|s| !(45.0..=55.0).contains(*s)).count();
                assert!(outside <= shares.len() / 40, "{who}: {outside} of {} sets", shares.len());
            }
        }
    }
}
