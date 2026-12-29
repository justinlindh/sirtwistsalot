//! Spreads the steps of a run evenly over a given time.

/// One step of a run that ends at a given time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beat {
    /// Which of the evenly spread places it belongs to. Steps that make up one turn as a person writes it, such
    /// as the two of a middle turn, share a place and follow each other at once. A place may be empty. Never
    /// lower than that of the step before.
    pub place: u32,
    /// How long it takes, with the wait until everything has settled.
    pub lasts_us: u64,
}

/// How a run turns out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spread {
    /// From the start of the run to the last movement, without the wait after it.
    pub total_us: u64,
    /// That is more than there was time for.
    pub limited: bool,
}

/// Finds when each step has to begin, so that the last one stops moving after `total_us`. That counts from the
/// start of the run, and so does the first step, unless there is only one place. That one comes last.
///
/// The places begin at equal distances. A step that isn't done when the next place begins holds that one up, and
/// the ones after it catch up as soon as there is room. If the time is too short for all steps, they follow each
/// other at once. `settle_us` is the wait after the last step.
pub fn spread(beats: &[Beat], settle_us: u64, total_us: u64, starts_us: &mut [u64]) -> Spread {
    let (Some(first), Some(last)) = (beats.first(), beats.last()) else {
        return Spread { total_us: 0, limited: false };
    };
    let places = u64::from(last.place - first.place);
    // Lays out the steps with this much time from one place to the next, and says when the last one stops.
    let mut lay_out = |gap_us: u64| {
        let mut free = 0;
        for (beat, start) in beats.iter().zip(starts_us.iter_mut()) {
            *start = free.max(u64::from(beat.place - first.place) * gap_us);
            free = *start + beat.lasts_us;
        }
        free.saturating_sub(settle_us)
    };
    let shortest = lay_out(0);
    if shortest >= total_us {
        return Spread { total_us: shortest, limited: shortest > total_us };
    }
    if places == 0 {
        starts_us.iter_mut().for_each(|start| *start += total_us - shortest);
        return Spread { total_us, limited: false };
    }
    // The widest gap that isn't too wide.
    let (mut fits, mut too_wide) = (0, total_us / places + 1);
    while too_wide - fits > 1 {
        let gap = fits + (too_wide - fits) / 2;
        *(if lay_out(gap) <= total_us { &mut fits } else { &mut too_wide }) = gap;
    }
    Spread { total_us: lay_out(fits), limited: false }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::{vec, vec::Vec};

    use super::*;

    fn beats(places: &[(u32, u64)]) -> Vec<Beat> {
        places.iter().map(|(place, ms)| Beat { place: *place, lasts_us: ms * 1000 }).collect()
    }

    fn starts(places: &[(u32, u64)], settle_ms: u64, total_ms: u64) -> (Vec<u64>, u64, bool) {
        let mut starts = vec![0; places.len()];
        let spread = spread(&beats(places), settle_ms * 1000, total_ms * 1000, &mut starts);
        let ms = |us: &u64| (us + 500) / 1000;
        (starts.iter().map(ms).collect(), ms(&spread.total_us), spread.limited)
    }

    #[test]
    fn turns_begin_at_equal_distances_and_the_last_one_ends_in_time() {
        // The last one moves for 200 of its 250 ms.
        let turns = [(0, 250), (1, 250), (2, 400), (3, 250)];
        assert_eq!(starts(&turns, 50, 3200), (vec![0, 1000, 2000, 3000], 3200, false));
        assert_eq!(starts(&turns, 50, 600_200), (vec![0, 200_000, 400_000, 600_000], 600_200, false));
    }

    #[test]
    fn without_enough_time_they_follow_at_once() {
        let turns = [(0, 250), (1, 250), (2, 400)];
        assert_eq!(starts(&turns, 50, 100), (vec![0, 250, 500], 850, true));
        assert_eq!(starts(&turns, 50, 850), (vec![0, 250, 500], 850, false));
    }

    #[test]
    fn a_long_turn_holds_up_the_next_and_the_others_catch_up() {
        // With 300 ms from place to place.
        let turns = [(0, 100), (1, 500), (2, 100), (3, 100), (4, 100)];
        assert_eq!(starts(&turns, 0, 1300), (vec![0, 300, 800, 900, 1200], 1300, false));
    }

    #[test]
    fn steps_of_one_place_stay_together_and_empty_places_are_pauses() {
        let turns = [(3, 100), (4, 100), (4, 100), (6, 100)];
        assert_eq!(starts(&turns, 0, 3100), (vec![0, 1000, 1100, 3000], 3100, false));
    }

    #[test]
    fn a_single_turn_comes_last() {
        assert_eq!(starts(&[(0, 300)], 100, 5000), (vec![4800], 5000, false));
        assert_eq!(starts(&[(2, 300), (2, 300)], 100, 5000), (vec![4500, 4800], 5000, false));
        assert_eq!(starts(&[], 100, 5000), (vec![], 0, false));
    }
}
