//! What the machine checks by itself when it starts. It says nothing when all is well, and gives way to
//! everything.
//!
//! - **Light and cameras:** the first loading photo is compared with one that was taken just before the lights
//!   went on.
//! - **Motors:** right after a power-up, each motor goes a little way off square and back, while the cameras
//!   look at its tip. The Pico decides whether that may happen, and how far.
//! - **Start:** a button that stays down.

use std::time::Duration;

use tokio::time::Instant;
use twist_api::{CameraId, Problem};
use twist_protocol::{LogLevel, ToPico};
use twist_types::{Face, SafetyState, Tips};
use twist_vision::{Glow, partner};

use crate::owner::{Halt, Owner};
use crate::problem;
use crate::square::TIP_LIMIT;

/// The lights wait this long for a picture without them, in case the cameras are still starting.
const DARK_WAIT: Duration = Duration::from_secs(3);
/// How much brighter a picture gets at least when the lights come on, as a share of the brightest possible.
const BRIGHTER: f32 = 0.03;
/// In a picture that is brighter than this, daylight may hide what the lights do.
const DAYLIGHT: f32 = 0.5;
/// A picture whose parts differ by less than this shows nothing.
const BLANK: f32 = 0.03;

/// A tip that went this far followed its motor, in degrees. Half of what the Pico does.
const FOLLOWED: f32 = 1.1;
/// When the Pico starts, both sides may greet each other twice. Another greeting would end the test.
const GREETED: Duration = Duration::from_millis(200);
/// Longer than a nudge takes.
const NUDGE_LATE: Duration = Duration::from_millis(500);

/// The light in the pictures of both cameras.
pub(crate) struct Light {
    /// Without the machine's own, and when that was over.
    pub dark: Option<([Glow; 2], Instant)>,
    pub lit: [Glow; 2],
}

#[derive(Clone, Debug, PartialEq)]
struct Motors {
    still: Vec<Face>,
    backwards: Vec<Face>,
}

impl Motors {
    fn problem(&self) -> Option<Problem> {
        match (&self.still[..], &self.backwards[..]) {
            ([], []) => None,
            ([], [face, ..]) => Some(problem::motor_backwards(*face)),
            (still, _) => Some(problem::motors_still(still)),
        }
    }
}

pub(crate) struct SelfTest {
    /// The lights wait until then for a picture without them.
    dark_until: Option<Instant>,
    dark: Option<[Glow; 2]>,
    lights_dead: bool,
    blind: Option<CameraId>,
    /// A camera whose last picture was blank. A hand can do that, so the next one decides.
    blank: Option<CameraId>,
    motors: Option<Motors>,
    /// The motors have had their turn since the power came on.
    tried: bool,
    trying: bool,
    /// The motor that stands off square now, as the Pico says.
    pub nudged: Option<Face>,
    /// A motor may have been cut off on its way.
    pub cut_off: bool,
    start_down: Option<Instant>,
    greeted_at: Option<Instant>,
}

impl SelfTest {
    pub fn new() -> Self {
        SelfTest {
            dark_until: Some(Instant::now() + DARK_WAIT),
            dark: None,
            lights_dead: false,
            blind: None,
            blank: None,
            motors: None,
            tried: false,
            trying: false,
            nudged: None,
            cut_off: false,
            start_down: None,
            greeted_at: None,
        }
    }

    /// The power has come on again under a program that went on.
    pub fn begin_again(&mut self) {
        self.dark_until = Some(Instant::now() + DARK_WAIT);
    }

    pub fn note_greeting(&mut self) {
        self.greeted_at = Some(Instant::now());
    }

    pub fn is_trying(&self) -> bool {
        self.trying
    }

    /// The lights should stay off until there is a picture without them.
    pub fn waits_for_dark(&self) -> bool {
        self.dark_until.is_some()
    }

    /// True once, if that picture didn't come in time.
    pub fn dark_is_late(&mut self) -> bool {
        self.dark_until.take_if(|until| Instant::now() >= *until).is_some()
    }

    /// A run came out as planned, or somebody may have put right what was wrong with a motor.
    pub fn forget_motors(&mut self) {
        self.motors = None;
    }

    /// The cube was read, so whatever was wrong with the light is over.
    pub fn sees_well(&mut self) {
        (self.lights_dead, self.blind) = (false, None);
    }

    pub fn note_start(&mut self, down: bool) {
        self.start_down = down.then(|| self.start_down.unwrap_or_else(Instant::now));
    }

    /// Finds lights that don't light and cameras that show nothing. `lit_since` is when the lights went on.
    /// Says what is new.
    pub fn judge_light(&mut self, light: &Light, lit_since: Option<Instant>) -> Option<Problem> {
        self.dark_until = None;
        let told = self.light();
        let fresh = light.dark.filter(|(_, taken)| lit_since.is_some_and(|since| since >= *taken));
        self.dark = fresh.map(|(glow, _)| glow).or(self.dark);
        let brighter = |dark: &[Glow; 2]| {
            light.lit.iter().zip(dark).any(|(l, d)| l.level >= d.level + BRIGHTER || l.level > DAYLIGHT)
        };
        let blank = light.lit.map(|l| l.contrast < BLANK);
        if self.dark.as_ref().is_some_and(brighter) {
            self.lights_dead = false;
        } else if fresh.is_some() {
            self.lights_dead = true;
        }
        let blank = match blank {
            [true, false] => Some(CameraId::Top),
            [false, true] => Some(CameraId::Lower),
            _ => None,
        };
        let before = std::mem::replace(&mut self.blank, blank);
        self.blind = blank.filter(|_| fresh.is_some() || blank == before || blank == self.blind);
        self.light().filter(|now| told.is_none_or(|t| t.code != now.code))
    }

    /// Why the pictures show nothing.
    pub fn light(&self) -> Option<Problem> {
        match self.blind {
            _ if self.lights_dead => Some(problem::lights_dead()),
            Some(camera) => Some(problem::camera_blank(camera)),
            None => None,
        }
    }
}

/// What one picture shows while a motor stands off square.
#[derive(Clone, Copy, Debug)]
struct Look {
    face: Face,
    clockwise: bool,
    tips: [Option<f32>; 6],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Follows,
    Still,
    Backwards,
    Unseen,
}

/// Only for the log.
fn cut_short() -> Problem {
    problem::problem("cut_short", "The motor controller ended the test.", "")
}

/// Where the tip at a place stands while other motors than that of `moved` are off square.
fn rest(looks: &[Look], moved: Face, place: Face) -> Option<f32> {
    let others = looks.iter().filter(|l| l.face != moved);
    let mut seen: Vec<f32> = others.filter_map(|l| l.tips[place.motor()]).collect();
    seen.sort_by(f32::total_cmp);
    seen.get(seen.len() / 2).copied()
}

/// Whether the tip went where its motor did. It's compared with itself, so it may stand crooked.
fn judge(looks: &[Look], face: Face) -> Verdict {
    judge_at(looks, face, face)
}

/// Whether the tips move where swapped cameras would show them, and not where they should.
fn cables_are_swapped(looks: &[Look]) -> bool {
    let there = |face: Face| judge_at(looks, face, partner(face)) == Verdict::Follows;
    let here = |face: Face| judge(looks, face) == Verdict::Follows;
    let count = |of: &dyn Fn(Face) -> bool| Face::MOTORS.into_iter().filter(|f| of(*f)).count();
    count(&there) >= 4 && count(&here) == 0
}

/// The same for the tip that is seen at another place, while the motor of `moved` turns.
fn judge_at(looks: &[Look], moved: Face, place: Face) -> Verdict {
    let at = |clockwise: bool| {
        let own = looks.iter().find(|l| l.face == moved && l.clockwise == clockwise);
        own.and_then(|l| l.tips[place.motor()])
    };
    let went = match (at(true), at(false)) {
        (Some(there), Some(back)) => Some((there - back) / 2.0),
        (Some(there), None) => rest(looks, moved, place).map(|r| there - r),
        (None, Some(back)) => rest(looks, moved, place).map(|r| r - back),
        (None, None) => None,
    };
    match went {
        None => Verdict::Unseen,
        Some(w) if w >= FOLLOWED => Verdict::Follows,
        Some(w) if w <= -FOLLOWED => Verdict::Backwards,
        Some(_) => Verdict::Still,
    }
}

impl Owner {
    /// What the self-test has to say, unless it's what keeps the machine from running anyway.
    pub fn found(&self) -> Option<Problem> {
        let test = &self.self_test;
        let stuck = self.tuning().stuck_ms;
        let is_stuck = |since: Instant| since.elapsed() >= Duration::from_millis(stuck.into());
        let stuck = test.start_down.is_some_and(is_stuck).then(problem::start_stuck);
        let motors = test.motors.as_ref().and_then(Motors::problem);
        let found = motors.or_else(|| test.light()).or(stuck)?;
        let told = !self.busy && self.blocked().is_some_and(|p| p.code == found.code);
        (!told).then_some(found)
    }

    /// Whether this is the moment to try the motors. A picture has to show first which tips are on them, so this
    /// takes one if there was none.
    pub fn motors_are_due(&mut self) -> bool {
        let Some(status) = self.status else { return false };
        if !status.may_nudge {
            self.self_test.tried = false;
            return false;
        }
        let due = !self.self_test.tried
            && self.self_test.greeted_at.is_some_and(|t| t.elapsed() >= GREETED)
            && status.safety == SafetyState::Ready
            && !status.inputs.start_pressed
            && !self.is_wanted()
            && self.is_free_to_look()
            && self.calibration.may_run(self.tips())
            && !self.calibration.fresh_tips;
        if due && !self.seen_tips.looked {
            self.take_photo();
            return false;
        }
        due
    }

    /// Whoever wants something comes first.
    pub fn gave_way(&self) -> bool {
        let ready = self.status.is_some_and(|s| s.safety == SafetyState::Ready && !s.inputs.start_pressed);
        self.self_test.trying && (!ready || self.is_wanted())
    }

    /// Moves every motor a little way and back, and looks if its tip follows.
    pub async fn try_motors(&mut self) {
        let began = Instant::now();
        (self.self_test.tried, self.self_test.trying) = (true, true);
        self.self_test.motors = None;
        self.light_run(true);
        let result = self.look_at_motors().await;
        self.post(ToPico::EndNudges);
        self.self_test.trying = false;
        self.until_back().await;
        self.lit_for_run = false;
        if !self.is_occupied() {
            self.set_lights();
        }
        if self.status.is_none_or(|s| s.safety != SafetyState::Ready) {
            self.self_test.cut_off = true;
        }
        match result {
            Ok(looks) => self.judge_motors(&looks, began.elapsed()),
            Err(Halt::Cancelled | Halt::Skipped | Halt::OtherTips(_)) => {
                tracing::info!("Self-test: the motors weren't tried to the end.")
            }
            Err(Halt::Stopped(p) | Halt::Failed(p)) => {
                tracing::warn!("Self-test: the motors couldn't be tried. {}", p.message);
            }
        }
    }

    async fn look_at_motors(&mut self) -> Result<Vec<Look>, Halt> {
        let mut looks = self.look_at(&Face::MOTORS, true).await?;
        let doubtful: Vec<Face> = Face::MOTORS
            .into_iter()
            .filter(|f| matches!(judge(&looks, *f), Verdict::Still | Verdict::Backwards))
            .collect();
        if doubtful.is_empty() || (doubtful.len() > 1 && !self.tips_must_follow()) {
            return Ok(looks);
        }
        // The other way as well, so that one odd picture means nothing.
        match self.look_at(&doubtful, false).await {
            Ok(more) => looks.extend(more),
            Err(Halt::Cancelled) => return Err(Halt::Cancelled),
            Err(_) => tracing::debug!("the Pico didn't wait for a second look"),
        }
        Ok(looks)
    }

    async fn look_at(&mut self, faces: &[Face], clockwise: bool) -> Result<Vec<Look>, Halt> {
        let mut looking = Vec::new();
        for face in faces.iter().copied() {
            self.self_test.nudged = None;
            self.send(ToPico::Nudge { face, clockwise }).await?;
            let since = Instant::now();
            while self.self_test.nudged != Some(face) {
                if since.elapsed() >= NUDGE_LATE {
                    return Err(Halt::Failed(cut_short()));
                }
                self.pump().await?;
            }
            let frames = self.photograph().await?;
            if self.status.is_none_or(|s| !s.may_nudge) {
                // The Pico has brought it back in the meantime.
                return Err(Halt::Failed(cut_short()));
            }
            // The next motor moves while this picture is being measured.
            let (reader, calibration) = (self.reader.clone(), self.vision());
            looking.push((face, tokio::task::spawn_blocking(move || reader.tips(&frames, &calibration))));
        }
        let mut looks = Vec::new();
        for (face, tips) in looking {
            let tips = self.during(tips).await?.map_err(|_| Halt::Failed(problem::internal()))?;
            looks.push(Look { face, clockwise, tips });
        }
        Ok(looks)
    }

    /// Whatever comes next needs the motors at square.
    async fn until_back(&mut self) {
        let until = Instant::now() + NUDGE_LATE;
        while self.status.is_some_and(|s| s.motors_on || s.may_nudge) && Instant::now() < until {
            // Nothing can stop this, and what was asked for comes right after.
            let _ = self.pump().await;
        }
    }

    /// Without a ring, a corner tip has more room on its motor than a nudge uses up.
    fn tips_must_follow(&self) -> bool {
        let tips = self.tips();
        tips == Tips::Claw || self.calibration.set(tips).carried == Some(true)
    }

    fn judge_motors(&mut self, looks: &[Look], took: Duration) {
        if cables_are_swapped(looks) {
            return self.exchange_cameras(false);
        }
        let which = |verdict| Face::MOTORS.into_iter().filter(|f| judge(looks, *f) == verdict).collect();
        let (still, backwards): (Vec<Face>, Vec<Face>) = (which(Verdict::Still), which(Verdict::Backwards));
        let unseen: Vec<Face> = which(Verdict::Unseen);
        let took = took.as_secs_f32();
        for face in unseen.iter().copied() {
            tracing::warn!("Self-test: the {} tip can't be seen.", problem::side(face));
        }
        for face in Face::MOTORS {
            if let Some(off) = rest(looks, face, face).filter(|r| r.abs() > TIP_LIMIT) {
                let side = problem::side(face);
                tracing::info!(
                    "Self-test: the {side} tip stands {off:.1}° from square. The next run corrects it."
                );
            }
        }
        if still.len() > 1 && !self.tips_must_follow() {
            tracing::info!("Self-test: the tips sit loosely on their motors, so nudges show nothing.");
            return;
        }
        let motors = Motors { still, backwards };
        match motors.problem() {
            Some(p) => {
                self.note(LogLevel::Warn, format!("Self-test: {}", p.message));
                self.self_test.motors = Some(motors);
            }
            None if unseen.is_empty() => {
                self.note(LogLevel::Info, format!("Self-test: every motor turns its tip. {took:.1} s."));
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(face: Face, clockwise: bool, tip: f32) -> Look {
        let mut tips = [Some(0.2); 6];
        tips[face.motor()] = Some(tip);
        Look { face, clockwise, tips }
    }

    #[test]
    fn a_tip_is_compared_with_itself() {
        let looks: Vec<Look> = Face::MOTORS.into_iter().map(|f| look(f, true, 2.4)).collect();
        assert!(Face::MOTORS.into_iter().all(|f| judge(&looks, f) == Verdict::Follows));

        let with = |own: Look| Face::MOTORS.map(|f| if f == own.face { own } else { look(f, true, 2.4) });
        assert_eq!(judge(&with(look(Face::U, true, 0.6)), Face::U), Verdict::Still);
        assert_eq!(judge(&with(look(Face::U, true, -2.1)), Face::U), Verdict::Backwards);
        let mut unseen = look(Face::U, true, 0.0);
        unseen.tips[Face::U.motor()] = None;
        assert_eq!(judge(&with(unseen), Face::U), Verdict::Unseen);

        // It stands crooked, but follows.
        let mut crooked = looks.clone();
        crooked.iter_mut().for_each(|l| l.tips[Face::R.motor()] = l.tips[Face::R.motor()].map(|t| t - 6.0));
        assert_eq!(judge(&crooked, Face::R), Verdict::Follows);

        // Each tip moves where the other camera should see it.
        let swapped = |l: &Look| Look { tips: Face::MOTORS.map(|f| l.tips[partner(f).motor()]), ..*l };
        assert!(cables_are_swapped(&looks.iter().map(swapped).collect::<Vec<_>>()));
        assert!(!cables_are_swapped(&looks));
        let dead: Vec<Look> = Face::MOTORS.into_iter().map(|f| look(f, true, 0.2)).collect();
        assert!(!cables_are_swapped(&dead));

        // A second look outweighs an odd first one.
        let mut twice = with(look(Face::U, true, 1.0)).to_vec();
        assert_eq!(judge(&twice, Face::U), Verdict::Still);
        twice.push(look(Face::U, false, -2.3));
        assert_eq!(judge(&twice, Face::U), Verdict::Follows);
    }

    #[test]
    fn the_light_is_judged_against_a_fresh_picture_without_it() {
        let glow = |level, contrast| [Glow { level, contrast }; 2];
        let begin = Instant::now();
        let later = begin + Duration::from_millis(50);
        let judge = |dark, lit, since| {
            let mut test = SelfTest::new();
            test.judge_light(&Light { dark: Some((dark, begin)), lit }, since).map(|p| p.code)
        };
        let (black, full) = (glow(0.01, 0.01), glow(0.3, 0.6));
        assert_eq!(judge(black, full, Some(later)), None);
        assert_eq!(judge(black, black, Some(later)).as_deref(), Some("lights_dead"));
        // By the light of the room.
        assert_eq!(judge(full, full, Some(later)).as_deref(), Some("lights_dead"));
        assert_eq!(judge(glow(0.8, 0.5), glow(0.81, 0.5), Some(later)), None, "too bright to tell");
        assert_eq!(judge(black, [black[0], full[1]], Some(later)).as_deref(), Some("camera_blank"));
        // One blank picture in between may be a hand.
        let mut test = SelfTest::new();
        let mut see = |lit| test.judge_light(&Light { dark: None, lit }, Some(later)).map(|p| p.code);
        assert_eq!((see([black[0], full[1]]), see(full)), (None, None));
        assert_eq!(see([black[0], full[1]]), None);
        assert_eq!(see([black[0], full[1]]).as_deref(), Some("camera_blank"));
        // The lights were on before that picture was over, or never.
        assert_eq!(judge(full, full, Some(begin - Duration::from_millis(1))), None);
        assert_eq!(judge(full, full, None), None);

        // A later photo takes it back, but never finds it anew.
        let mut test = SelfTest::new();
        test.judge_light(&Light { dark: Some((black, begin)), lit: black }, Some(later)).unwrap();
        assert!(test.light().is_some());
        assert!(test.judge_light(&Light { dark: None, lit: full }, Some(later)).is_none());
        assert!(test.light().is_none());
        assert!(test.judge_light(&Light { dark: None, lit: black }, Some(later)).is_none());
    }
}
