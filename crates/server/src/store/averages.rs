//! Averages the way cubers count them.
//!
//! Every time counts in whole hundredths, cut and not rounded, and an average is rounded to the nearest one. So
//! whoever adds up the times that they see gets the same result.

use twist_api::Penalty;

/// Stands for a solve that didn't count. It's worse than any other.
const DNF: u32 = u32::MAX;

/// What a time counts in a list of them, in hundredths.
pub fn counted(ms: u32, penalty: Option<Penalty>) -> u32 {
    match penalty {
        None => ms / 10,
        Some(Penalty::PlusTwo) => ms / 10 + 200,
        Some(Penalty::Dnf) => DNF,
    }
}

/// `None` for a solve that didn't count.
pub fn to_ms(hundredths: u32) -> Option<u32> {
    (hundredths != DNF).then(|| hundredths * 10)
}

/// Of as many times as there are in `sorted`.
fn middle(sorted: &[u32]) -> u32 {
    let cut = sorted.len().div_ceil(20);
    let kept = &sorted[cut..sorted.len() - cut];
    if kept.last() == Some(&DNF) {
        return DNF;
    }
    let (sum, n) = (kept.iter().map(|t| u64::from(*t)).sum::<u64>(), kept.len() as u64);
    ((sum + n / 2) / n) as u32
}

/// The average of each time and those right before it, `of` in all. So the first one belongs to the time with
/// number `of`, counted from 1. `of` is at least 3.
pub fn averages(times: &[u32], of: usize) -> Vec<u32> {
    let Some(first) = times.get(..of) else { return Vec::new() };
    let mut sorted = first.to_vec();
    sorted.sort_unstable();
    let mut all = vec![middle(&sorted)];
    for (gone, new) in times.iter().zip(&times[of..]) {
        sorted.remove(sorted.partition_point(|t| t < gone));
        sorted.insert(sorted.partition_point(|t| t < new), *new);
        all.push(middle(&sorted));
    }
    all
}

/// The one now, and the best.
pub fn now_and_best(times: &[u32], of: usize) -> Option<(u32, u32)> {
    let all = averages(times, of);
    Some((*all.last()?, *all.iter().min()?))
}

#[cfg(test)]
mod tests {
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    use super::*;

    #[test]
    fn of_5_leaves_out_the_best_and_the_worst() {
        // 18.42 and 25.10 go. 20.33 + 21.90 + 19.71 = 61.94, and a third of that is 20.6467.
        assert_eq!(averages(&[2033, 2190, 1842, 2510, 1971], 5), [2065]);
        // 10.00 + 10.00 + 10.01 = 30.01, and a third of that is 10.0033.
        assert_eq!(averages(&[1000, 1000, 1000, 1001, 1001], 5), [1000]);
        assert!(averages(&[1, 2, 3, 4], 5).is_empty());
    }

    #[test]
    fn of_12_leaves_out_one_at_each_end() {
        // 10.00 and 60.00 go. 11 + 12 + ... + 20 = 155, and a tenth of that is 15.50.
        let times = [1100, 6000, 1200, 1300, 1400, 1500, 1000, 1600, 1700, 1800, 1900, 2000];
        assert_eq!(averages(&times, 12), [1550]);
    }

    #[test]
    fn of_50_and_100_leave_out_5_percent_rounded_up() {
        // 1 to 47 and three that are far off. Without 3 at each end that's 4 to 47, with 25.5 in the middle.
        let mut times: Vec<u32> = (1..=47).map(|t| t * 100).collect();
        times.extend([90_000; 3]);
        assert_eq!(averages(&times, 50), [2550]);
        // With a fourth one, 4 to 46 and one of 900 are left: 1075 + 900 = 1975, over 44 is 44.8864.
        times[46] = 90_000;
        assert_eq!(averages(&times, 50), [4489]);
        // 1 to 95 and five far off. Without 5 at each end that's 6 to 95, with 50.5 in the middle.
        let mut times: Vec<u32> = (1..=95).map(|t| t * 100).collect();
        times.extend([90_000; 5]);
        assert_eq!(averages(&times, 100), [5050]);
    }

    #[test]
    fn one_solve_that_did_not_count_is_the_worst_and_two_spoil_it() {
        let dnf = counted(1000, Some(Penalty::Dnf));
        assert_eq!(averages(&[1000, 2000, dnf, 3000, 4000], 5), [3000]);
        assert_eq!(averages(&[1000, 2000, dnf, dnf, 4000], 5), [DNF]);
        assert_eq!(to_ms(DNF), None);
        assert_eq!(now_and_best(&[1000, 2000, dnf, 3000, 4000, dnf], 5), Some((DNF, 3000)));
    }

    #[test]
    fn times_are_cut_and_a_penalty_adds_two_seconds() {
        assert_eq!(counted(18_429, None), 1842);
        assert_eq!(counted(18_429, Some(Penalty::PlusTwo)), 2042);
    }

    #[test]
    fn sliding_along_gives_the_same_as_starting_over() {
        let seed = rand::random::<u64>();
        println!("seed {seed}");
        let mut rng = StdRng::seed_from_u64(seed);
        let mut one = || if rng.random_ratio(1, 30) { DNF } else { rng.random_range(900..960) };
        let times: Vec<u32> = (0..400).map(|_| one()).collect();
        for of in [5, 12, 50, 100] {
            let slow: Vec<u32> = times.windows(of).flat_map(|w| averages(w, of)).collect();
            assert_eq!(averages(&times, of), slow);
        }
    }
}
