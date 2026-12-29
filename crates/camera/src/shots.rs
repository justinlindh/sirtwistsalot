//! Which frame shows what: matches the frames of a running camera to the settings and the light they were
//! asked for.
//!
//! Settings count some frames after they were asked for, and frames can be late, lost or doubled. So nothing is
//! counted here. A frame is known only by what came with it: the settings that the sensor itself wrote into it,
//! and the time.

use serde::{Deserialize, Serialize};

/// The sensor sends a picture's rows one after the other, which takes this long. Each row's exposure ends just
/// before it is sent.
pub const READOUT_US: u32 = 17_400;
/// The shortest time from one frame to the next.
const FASTEST_US: u32 = 18_000;
/// A frame is at least this much longer than its exposure.
const BESIDES_US: u32 = 1000;
/// How far the time of a frame may be off.
const TIME_OFF_US: u32 = 300;
/// The sensor can't do with less gain. Asked for less, the library quietly takes this.
const LOWEST_GAIN: f32 = 1024.0 / 912.0;
/// The lens has come to rest by then.
const LENS_US: u32 = 100_000;

/// What one camera is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub short_us: u32,
    pub long_us: u32,
    pub gain: f32,
    /// Red and blue, 1 for plain white light.
    pub white_balance: [f32; 2],
    /// In dioptres.
    pub focus: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Exposure {
    Short,
    Long,
}

impl Exposure {
    pub const BOTH: [Exposure; 2] = [Exposure::Short, Exposure::Long];

    pub fn other(self) -> Self {
        match self {
            Exposure::Short => Exposure::Long,
            Exposure::Long => Exposure::Short,
        }
    }
}

impl Settings {
    pub fn time_us(&self, exposure: Exposure) -> u32 {
        match exposure {
            Exposure::Short => self.short_us,
            Exposure::Long => self.long_us,
        }
    }

    /// The gain that the sensor can do and that comes closest.
    pub fn real_gain(&self) -> f32 {
        self.gain.max(LOWEST_GAIN)
    }

    /// From one frame to the next, the same for both exposures. If it changed from frame to frame, the sensor's
    /// driver would cut a long exposure short while it's still going on.
    pub fn frame_us(&self) -> u32 {
        (self.short_us.max(self.long_us) + BESIDES_US).max(FASTEST_US)
    }

    /// Whether a frame was taken with this exposure.
    fn made(&self, taken: &Taken, exposure: Exposure) -> bool {
        let wanted = self.time_us(exposure) as f32;
        // The sensor counts in rows of 13 us.
        let time_fits = (taken.exposure_us as f32 - wanted).abs() <= 30.0 + wanted * 0.01;
        time_fits && (taken.gain / self.real_gain() - 1.0).abs() <= 0.03
    }
}

/// How a frame was taken, as the sensor says.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Taken {
    /// When the sensor began to send it, on the system's monotonic clock.
    pub sent_ns: u64,
    pub exposure_us: u32,
    /// All of it, whether the sensor or the image processor added it.
    pub gain: f32,
    /// Where the lens was told to be. Not every camera says.
    pub focus: Option<f32>,
}

impl Taken {
    /// No row saw any light from before this.
    pub fn began_ns(&self) -> u64 {
        self.sent_ns.saturating_sub(u64::from(self.exposure_us + TIME_OFF_US) * 1000)
    }

    /// No row saw any light from after this.
    pub fn ended_ns(&self) -> u64 {
        self.sent_ns + u64::from(READOUT_US) * 1000
    }
}

/// Which exposure to ask for next. By turns, so that both are always on their way.
#[derive(Debug)]
pub struct Turns(Exposure);

impl Default for Turns {
    fn default() -> Self {
        Turns(Exposure::Short)
    }
}

impl Turns {
    pub fn take(&mut self) -> Exposure {
        let now = self.0;
        self.0 = now.other();
        now
    }
}

#[derive(Clone, Copy, Debug)]
struct Wish {
    id: u64,
    since_ns: u64,
    missing: [bool; 2],
}

/// Picks the frames for one question after the other.
#[derive(Debug)]
pub struct Picker {
    settings: Settings,
    /// Since when the lens has been where it should be.
    in_focus_ns: Option<u64>,
    wish: Option<Wish>,
    latest_ns: u64,
}

impl Picker {
    pub fn new(settings: Settings) -> Self {
        Picker { settings, in_focus_ns: None, wish: None, latest_ns: 0 }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// From now on, only frames with these settings count. A question that is still open is dropped, since half of
    /// its answer may have other settings.
    pub fn set(&mut self, settings: Settings) {
        if settings.focus != self.settings.focus {
            self.in_focus_ns = None;
        }
        self.wish = None;
        self.settings = settings;
    }

    /// Asks for both exposures, with no light in them from before `since_ns`. A question that is still open is
    /// dropped.
    pub fn ask(&mut self, id: u64, since_ns: u64) {
        self.wish = Some(Wish { id, since_ns, missing: [true; 2] });
    }

    /// The exposure as which a frame shows the machine with the present settings, whenever it was taken.
    ///
    /// Must hear of every frame, in the order they arrive.
    pub fn look(&mut self, taken: &Taken) -> Option<Exposure> {
        let news = taken.sent_ns > self.latest_ns;
        if !news {
            return None;
        }
        self.latest_ns = taken.sent_ns;
        let there = taken.focus.is_none_or(|focus| (focus - self.settings.focus).abs() < 0.05);
        if !there {
            self.in_focus_ns = None;
            return None;
        }
        let since = *self.in_focus_ns.get_or_insert(taken.sent_ns);
        if taken.began_ns() < since + u64::from(LENS_US) * 1000 {
            return None;
        }
        Exposure::BOTH.into_iter().find(|e| self.settings.made(taken, *e))
    }

    /// The question that a frame answers, and as which exposure. `seen` is what [`Self::look`] said.
    pub fn take(&mut self, taken: &Taken, seen: Exposure) -> Option<(u64, Exposure)> {
        let wish = self.wish.as_mut()?;
        if taken.began_ns() < wish.since_ns {
            return None;
        }
        // If both exposures are the same, any two frames will do.
        let fits = [seen, seen.other()]
            .into_iter()
            .find(|e| wish.missing[*e as usize] && self.settings.made(taken, *e))?;
        wish.missing[fits as usize] = false;
        let id = wish.id;
        if wish.missing == [false; 2] {
            self.wish = None;
        }
        Some((id, fits))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::seq::SliceRandom;
    use rand::{Rng, SeedableRng};
    use std::collections::VecDeque;

    const MS: u64 = 1_000_000;

    fn settings() -> Settings {
        Settings { short_us: 4000, long_us: 32_000, gain: 1.0, white_balance: [1.0; 2], focus: 6.0 }
    }

    /// A sensor whose settings count three frames after they were asked for, as on the Pi.
    struct Sensor {
        turns: Turns,
        lag: VecDeque<(u32, f32, f32)>,
        now_ns: u64,
    }

    impl Sensor {
        fn new() -> Self {
            Sensor {
                turns: Turns::default(),
                lag: VecDeque::from([(20_000, 1.0, 1.0); 3]),
                now_ns: 5_000 * MS,
            }
        }

        fn next(&mut self, s: &Settings) -> Taken {
            self.lag.push_back((s.time_us(self.turns.take()), s.real_gain(), s.focus));
            let (exposure_us, gain, focus) = self.lag.pop_front().unwrap();
            self.now_ns += u64::from(s.frame_us()) * 1000;
            // Whole rows.
            let exposure_us = (exposure_us as f32 / 13.36).floor() * 13.36;
            Taken { sent_ns: self.now_ns, exposure_us: exposure_us as u32, gain, focus: Some(focus) }
        }
    }

    fn offer(picker: &mut Picker, taken: &Taken) -> Option<(u64, Exposure)> {
        let seen = picker.look(taken)?;
        picker.take(taken, seen)
    }

    /// Runs until the lens rests.
    fn running(settings: Settings) -> (Sensor, Picker) {
        let (mut sensor, mut picker) = (Sensor::new(), Picker::new(settings));
        while picker.look(&sensor.next(&settings)).is_none() {}
        (sensor, picker)
    }

    #[test]
    fn a_question_gets_one_of_each_exposure() {
        let (mut sensor, mut picker) = running(settings());
        let asked = sensor.now_ns + 3 * MS;
        picker.ask(7, asked);
        let mut got = Vec::new();
        for _ in 0..6 {
            let taken = sensor.next(&settings());
            if let Some((id, exposure)) = offer(&mut picker, &taken) {
                assert_eq!(id, 7);
                assert!(taken.began_ns() >= asked);
                let us = settings().time_us(exposure);
                assert!(taken.exposure_us.abs_diff(us) < 30, "{taken:?} isn't {exposure:?}");
                got.push(exposure);
            }
        }
        got.sort_by_key(|e| *e as usize);
        assert_eq!(got, Exposure::BOTH);
    }

    #[test]
    fn light_from_before_the_question_is_never_in_a_frame() {
        let (mut sensor, mut picker) = running(settings());
        // Asked in the middle of the next frame's exposure, whichever that is.
        let next = sensor.next(&settings());
        picker.ask(1, next.sent_ns - 2 * MS);
        assert_eq!(offer(&mut picker, &next), None);
        // Just before a short exposure begins, that frame counts, although the sensor was busy with it already.
        let mut frame = sensor.next(&settings());
        while frame.exposure_us > 5000 {
            frame = sensor.next(&settings());
        }
        picker.ask(2, frame.began_ns());
        assert_eq!(offer(&mut picker, &frame), Some((2, Exposure::Short)));
    }

    #[test]
    fn new_settings_count_only_once_the_sensor_has_them() {
        let (mut sensor, mut picker) = running(settings());
        let brighter = Settings { short_us: 6000, long_us: 48_000, gain: 2.0, ..settings() };
        picker.set(brighter);
        picker.ask(1, sensor.now_ns);
        let mut waited = 0;
        loop {
            let taken = sensor.next(&brighter);
            if let Some((_, exposure)) = offer(&mut picker, &taken) {
                assert_eq!(taken.gain, 2.0);
                assert!(taken.exposure_us.abs_diff(brighter.time_us(exposure)) < 30);
                break;
            }
            waited += 1;
        }
        assert_eq!(waited, 3);
    }

    #[test]
    fn a_moving_lens_is_waited_for() {
        let (mut sensor, mut picker) = running(settings());
        let nearer = Settings { focus: 9.0, ..settings() };
        picker.set(nearer);
        picker.ask(1, sensor.now_ns);
        let mut there = None;
        loop {
            let taken = sensor.next(&nearer);
            if taken.focus == Some(9.0) {
                there.get_or_insert(taken.sent_ns);
            }
            if offer(&mut picker, &taken).is_some() {
                assert!(taken.began_ns() >= there.unwrap() + 100 * MS);
                break;
            }
        }
    }

    #[test]
    fn equal_exposures_take_two_frames() {
        let same = Settings { long_us: 4000, ..settings() };
        let (mut sensor, mut picker) = running(same);
        picker.ask(1, sensor.now_ns);
        let taken = sensor.next(&same);
        assert_eq!(offer(&mut picker, &taken), Some((1, Exposure::Short)));
        assert_eq!(offer(&mut picker, &taken), None, "the same frame again");
        assert_eq!(offer(&mut picker, &sensor.next(&same)), Some((1, Exposure::Long)));
        assert_eq!(offer(&mut picker, &sensor.next(&same)), None, "both are there");
    }

    /// Whatever happens to the frames on their way, no wrong one is taken.
    #[test]
    fn lost_late_and_mixed_up_frames_do_no_harm() {
        let seed = rand::random();
        println!("seed {seed}");
        let mut rng = StdRng::seed_from_u64(seed);
        let (mut answered, mut asked) = (0, 0);
        for _ in 0..300 {
            let mut now = settings();
            let (mut sensor, mut picker) = running(now);
            let mut wish = None;
            let mut missing = [true; 2];
            let mut way: Vec<Taken> = Vec::new();
            for step in 0..120 {
                if rng.random_bool(0.1) {
                    now.short_us = rng.random_range(50..20_000);
                    now.long_us = rng.random_range(now.short_us..60_000);
                    now.gain = rng.random_range(1.0..8.0);
                    picker.set(now);
                    // What was half answered with other settings is asked again.
                    wish = None;
                }
                if wish.is_none() {
                    let since = sensor.now_ns + rng.random_range(0..40 * MS);
                    picker.ask(step, since);
                    (wish, missing) = (Some((step, since)), [true; 2]);
                    asked += 1;
                }
                let taken = sensor.next(&now);
                match rng.random_range(0..20) {
                    0 | 1 => {}                      // Lost.
                    2 => way.extend([taken, taken]), // Doubled.
                    3 => way.insert(0, taken),       // Overtook the ones before it.
                    _ => way.push(taken),
                }
                if rng.random_bool(0.02) {
                    way.shuffle(&mut rng);
                }
                // Now and then nothing arrives, and then several at once.
                if rng.random_bool(0.2) {
                    continue;
                }
                for taken in way.drain(..) {
                    let Some((id, exposure)) = offer(&mut picker, &taken) else { continue };
                    let (wished, since) = wish.expect("nothing was asked");
                    assert_eq!(id, wished);
                    assert!(taken.sent_ns >= since + u64::from(taken.exposure_us) * 1000, "old light");
                    let off = taken.exposure_us.abs_diff(now.time_us(exposure));
                    assert!(off <= 30 + now.time_us(exposure) / 100, "{taken:?} for {exposure:?} of {now:?}");
                    assert!((taken.gain / now.gain.max(1.123) - 1.0).abs() < 0.04);
                    assert!(std::mem::take(&mut missing[exposure as usize]), "twice the same");
                    if missing == [false; 2] {
                        answered += 1;
                        wish = None;
                    }
                }
            }
        }
        assert!(answered * 3 > asked, "{answered} of {asked}");
    }

    /// From the question to the last row of the later exposure, at any moment. The Pi adds a few milliseconds.
    #[test]
    fn both_exposures_are_there_within_an_eighth_of_a_second() {
        let mut waits = Vec::new();
        for ms in 0..67 {
            let (mut sensor, mut picker) = running(settings());
            let asked = sensor.now_ns + ms * MS;
            picker.ask(1, asked);
            let (mut left, mut last) = (2, 0);
            while left > 0 {
                let taken = sensor.next(&settings());
                if offer(&mut picker, &taken).is_some() {
                    (left, last) = (left - 1, taken.ended_ns());
                }
            }
            waits.push((last - asked) / MS);
        }
        let mean = waits.iter().sum::<u64>() / waits.len() as u64;
        let most = *waits.iter().max().unwrap();
        println!("{mean} ms on average, {most} ms at most");
        assert!(mean <= 90 && most <= 120, "{mean} {most}");
    }
}
