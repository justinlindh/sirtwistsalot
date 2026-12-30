//! Noticing which tips are on the motors, and changing over to them without asking anybody.
//!
//! Each set of tips has its own slack, speed, calibration and kind of cube. The pictures show which set is
//! fitted, so every picture that is taken anyway is also asked for that.

use twist_api::{CalibrationStep, Problem, Settings};
use twist_protocol::LogLevel;
use twist_types::{Face, Tips};
use twist_vision::{Calibration, ReadingFrames};

use crate::brains::{Angles, Reader};
use crate::calibration::{Done, Slack, TipSets};
use crate::owner::{Halt, Owner};
use crate::problem;
use crate::settings;
use crate::square::FACE_FINE;

/// This many tips must be seen, and all of them alike.
const ENOUGH: usize = 4;
/// One tip that can't be measured may stand between two square positions. So many hardly ever do.
const UNREADABLE: usize = 2;
/// How often a run may start over because other tips were found. More would mean that the pictures contradict
/// each other.
pub(crate) const MOST_CHANGES: u32 = 2;
/// How often fresh tips are looked at before the thorough way of finding square takes over.
const LOOKS: u32 = 4;
/// A tip this close to square needs no correction, and one this close lets its neighbors turn.
const CLOSE: f32 = 0.6;
const GOOD: f32 = 1.2;
/// How far a corner tip can hang back behind its motor, as drawn.
const HUB_SLACK: f32 = 2.0;
/// A tip that had to move at least this far shows if it follows its motor.
const TELLING: f32 = 1.2;
/// A tip further off than this may belong to the next square position of its motor.
const FAR: f32 = 10.0;
/// A motor that lost its place stands a multiple of this off.
const PLACES: f32 = 3.6;
/// Tips and their squares are never further apart than this, so more means that a motor had lost its place.
const APART: f32 = 3.0;

/// What one picture shows of the tips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fitted {
    /// Too few can be seen.
    Unsure,
    All(Tips),
    Odd(OddTip),
}

/// One tip is of another kind than most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OddTip {
    pub face: Face,
    pub kind: Tips,
    pub others: Tips,
}

impl OddTip {
    pub fn problem(self) -> Problem {
        problem::odd_tip(self.face, self.kind, self.others)
    }
}

impl Fitted {
    pub fn new(kinds: &[Option<Tips>; 6]) -> Self {
        let count = |tips: &Tips| kinds.iter().filter(|k| **k == Some(*tips)).count();
        let most = Tips::ALL.into_iter().max_by_key(count).unwrap_or_default();
        if kinds.iter().flatten().count() < ENOUGH {
            return Fitted::Unsure;
        }
        let odd = |face: Face| kinds[face.motor()].filter(|kind| *kind != most).map(|kind| (face, kind));
        match Face::MOTORS.into_iter().find_map(odd) {
            Some((face, kind)) => Fitted::Odd(OddTip { face, kind, others: most }),
            None => Fitted::All(most),
        }
    }
}

/// What is known about the tips since the machine was last opened.
#[derive(Clone, Debug, Default)]
pub(crate) struct TipsSeen {
    /// The pictures have shown that the tips are the ones in use.
    pub sure: bool,
    /// A picture has been asked for them, whatever came of it.
    pub looked: bool,
    pub odd: Option<OddTip>,
    /// What had been learned about the tips before they came into doubt.
    pub before: Option<TipSets>,
}

/// How far a square has moved, without the places that a motor had lost.
fn nearest_place(degrees: f32) -> f32 {
    if degrees.abs() <= APART { degrees } else { degrees - (degrees / PLACES).round() * PLACES }
}

/// Which tips are on the motors. One that seems to be of another kind than the others doesn't count while its side
/// stands between two positions, since from there a tip can look wider or narrower than it is. It's judged again when
/// it's back at square.
pub(crate) fn kinds_at_square(
    reader: &dyn Reader,
    frames: &ReadingFrames,
    calibration: &Calibration,
) -> [Option<Tips>; 6] {
    let mut kinds = reader.kinds(frames, calibration);
    let Fitted::Odd(OddTip { others, .. }) = Fitted::new(&kinds) else { return kinds };
    let angles = reader.angles(frames, &Calibration { tips: others, ..calibration.clone() });
    for (i, kind) in kinds.iter_mut().enumerate() {
        let turning = [angles.tips[i], angles.faces[i]].iter().flatten().any(|a| a.abs() > FAR);
        *kind = kind.filter(|kind| *kind == others || !turning);
    }
    kinds
}

/// The calibration for the tips that a picture shows, or the same one if that isn't clear.
pub(crate) fn with_tips_of(calibration: Calibration, kinds: &[Option<Tips>; 6]) -> Calibration {
    match Fitted::new(kinds) {
        Fitted::All(tips) => Calibration { tips, ..calibration },
        _ => calibration,
    }
}

impl Owner {
    /// Somebody may be swapping the tips from here on.
    pub fn doubt_tips(&mut self) {
        let before = self.seen_tips.before.take().unwrap_or_else(|| self.calibration.sets.clone());
        self.seen_tips = TipsSeen { before: Some(before), ..TipsSeen::default() };
    }

    /// Goes by a picture that was taken while nothing ran.
    pub fn note_kinds(&mut self, kinds: &[Option<Tips>; 6]) {
        self.seen_tips.looked = true;
        match Fitted::new(kinds) {
            Fitted::Unsure => {}
            Fitted::All(tips) => {
                if tips != self.tips() {
                    self.change_tips(tips);
                }
                self.now_known(tips);
                self.seen_tips = TipsSeen { sure: true, looked: true, ..TipsSeen::default() };
            }
            Fitted::Odd(odd) => {
                // While the machine is open, somebody may be in the middle of a swap.
                let closed = self.status.is_some_and(|s| s.inputs.loop_closed);
                self.seen_tips.odd = closed.then_some(odd);
                self.seen_tips.sure = false;
            }
        }
    }

    /// They were only taken for these before.
    fn now_known(&mut self, tips: Tips) {
        if self.calibration.tips.replace(tips).is_none() {
            self.save_calibration();
            if !settings::suits_tips(&self.settings, tips) {
                drop(self.adopt_settings(settings::change_tips(&self.settings, tips, &self.calibration)));
            }
        }
    }

    /// Goes by a picture from a run or a guided step, which must not go on with the wrong tips.
    pub async fn check_tips(&mut self, angles: &Angles, kinds: [Option<Tips>; 6]) -> Result<(), Halt> {
        self.note_ends([Face::U, Face::D].iter().all(|f| kinds[f.motor()].is_some()));
        // They are plainly there, but don't show how they stand.
        let there = |i: &usize| kinds[*i].is_some() && angles.tips[*i].is_none();
        if (0..6).filter(there).count() >= UNREADABLE {
            return Err(Halt::Failed(problem::tips_unreadable()));
        }
        let mut fitted = Fitted::new(&kinds);
        if matches!(fitted, Fitted::Odd(..)) {
            let (reader, frames, calibration) =
                (self.reader.clone(), self.photograph().await?, self.vision());
            fitted =
                Fitted::new(&self.think(move || kinds_at_square(&*reader, &frames, &calibration)).await?);
        }
        match fitted {
            Fitted::Unsure => Ok(()),
            Fitted::All(tips) if tips == self.tips() => {
                self.now_known(tips);
                self.seen_tips = TipsSeen { sure: true, looked: true, ..TipsSeen::default() };
                Ok(())
            }
            Fitted::All(tips) => Err(Halt::OtherTips(tips)),
            Fitted::Odd(odd) => {
                self.seen_tips.odd = Some(odd);
                Err(Halt::Failed(odd.problem()))
            }
        }
    }

    /// Names the color of the tips as the reason why something about them went wrong, if it is.
    pub async fn blame_color(&mut self, problem: Problem) -> Problem {
        let about_tips = ["square_not_found", "tip_not_seen", "loose_tip", "motor_slips", "jam"];
        let frames = self.last_frames.clone();
        let Some(frames) = frames.filter(|_| about_tips.contains(&&*problem.code)) else { return problem };
        let (reader, calibration) = (self.reader.clone(), self.vision());
        let dark = tokio::task::spawn_blocking(move || reader.tips_unmeasurable(&frames, &calibration));
        if self.through(dark).await.unwrap_or(false) { problem::tips_unreadable() } else { problem }
    }

    /// Uses everything that belongs to these tips from here on, and forgets what was learned about the others
    /// while they weren't there.
    pub fn change_tips(&mut self, tips: Tips) {
        if let Some(before) = self.seen_tips.before.take() {
            self.calibration.sets = before;
        }
        let name = problem::tips_name(tips);
        self.note(LogLevel::Info, format!("The pictures show {name} tips. Using what belongs to them."));
        let old = self.calibration.tips;
        // Nobody has chosen a speed for certain tips if they were unknown, or if the settings were lost.
        let chosen_for = old.filter(|_| !self.has_lost_settings());
        if let Some(old) = chosen_for {
            let profile = self.settings.values.get("motion.profile").and_then(|p| p.as_str());
            self.calibration.set_mut(old).profile = profile.map(String::from);
        }
        (self.calibration.tips, self.calibration.fresh_tips) = (Some(tips), true);
        // These tips sit on their motors at other angles.
        self.suspects = None;
        self.failures.remove(&CalibrationStep::Square);
        self.failures.remove(&CalibrationStep::Speed);
        self.seen_tips = TipsSeen { sure: true, looked: true, ..TipsSeen::default() };
        // First, since the choice of speeds depends on them. If the power goes in between, the next start chooses
        // a speed that suits them.
        self.publish_machine();
        self.save_calibration();
        let keeps_speed = chosen_for.is_none() && settings::suits_tips(&self.settings, tips);
        let new = match keeps_speed {
            true => Settings { version: self.settings.version + 1, ..self.settings.clone() },
            false => settings::change_tips(&self.settings, tips, &self.calibration),
        };
        drop(self.adopt_settings(new));
        self.configure();
    }

    /// Notes that the Pico has stored the present place of this motor as square.
    pub fn note_stored(&mut self, face: Face) {
        let i = face.motor();
        let moved = self.moved.as_mut().map_or(0, |moved| std::mem::take(&mut moved[i]));
        self.calibration.stored_at[i] += nearest_place(self.degrees(moved));
        self.remember_places();
    }

    /// Notes that every motor stands square, and that the Pico knows. If the tips were swapped, it has stored
    /// the present places.
    pub fn note_square(&mut self) {
        if std::mem::take(&mut self.calibration.fresh_tips) {
            if self.moved.is_none() {
                // Nobody knows how these places relate to the ones before.
                self.calibration.sets.claw.square_at = None;
                self.calibration.sets.corner.square_at = None;
            }
            Face::MOTORS.into_iter().for_each(|face| self.note_stored(face));
            self.found_by_itself();
        }
        self.moved = Some([0; 6]);
        self.remember_places();
    }

    /// Both sets sit on the same motors, so where one of them was square says where the other will be.
    fn remember_places(&mut self) {
        let (tips, places) = (self.tips(), self.calibration.stored_at);
        self.calibration.set_mut(tips).square_at = Some(places);
    }

    /// Brings all motors to the square of tips that were just put on, and says if that worked.
    ///
    /// Tips that click onto a motor stand nearly square already, and so does every face of a cube that went in
    /// since. So one look at all of them says how little each has to move.
    pub async fn square_fresh_tips(&mut self) -> Result<bool, Halt> {
        self.jog(Face::U, 0).await?;
        let known = self.calibration.set(self.tips()).square_at;
        if let Some(to) = known {
            for face in Face::MOTORS {
                let by = to[face.motor()] - self.calibration.stored_at[face.motor()];
                self.jog_if_worth_it(face, nearest_place(by)).await?;
            }
        }
        // How each tip stood before its motor was moved to where the tip should be, and which were pushed since.
        let mut before = [known.map(|_| 0.0); 6];
        let mut pushed = [false; 6];
        for look in 1..=LOOKS {
            let angles = self.angles_now().await?;
            let far = angles.tips.iter().any(|t| t.is_none_or(|t| t.abs() > FAR));
            let loose = angles.faces.iter().flatten().any(|f| f.abs() > FACE_FINE);
            if far || loose {
                return Ok(false);
            }
            let tips = angles.tips.map(|t| t.unwrap_or(0.0));
            if look == 2 && known.is_none() {
                self.note_rings(&before, &tips);
            }
            if tips.iter().all(|t| t.abs() <= GOOD) {
                self.confirm_square().await?;
                self.jog(Face::U, 0).await?;
                return Ok(true);
            }
            for face in Face::MOTORS {
                let (i, tip) = (face.motor(), tips[face.motor()]);
                let first = look == 1 && known.is_none();
                if tip.abs() <= if first { CLOSE } else { GOOD } {
                    continue;
                }
                if before[i].is_none() || pushed[i] {
                    before[i] = Some(tip);
                    self.jog(face, self.microsteps(-tip)).await?;
                }
                if !first {
                    // Nothing carries this tip along, so its hub has to push it. The motor ends where it was.
                    pushed[i] = true;
                    let push = self.microsteps(HUB_SLACK * -tip.signum());
                    self.jog(face, push).await?;
                    self.jog(face, -push).await?;
                }
            }
        }
        Ok(false)
    }

    /// With rubber rings, tips follow their motors at once. Otherwise they hang back, and need another return.
    fn note_rings(&mut self, before: &[Option<f32>; 6], after: &[f32; 6]) {
        let share = |(before, after): (&Option<f32>, &f32)| {
            before.filter(|b| b.abs() >= TELLING).map(|b| (b - after) / b)
        };
        let shares: Vec<f32> = before.iter().zip(after).filter_map(share).collect();
        let tips = self.tips();
        let set = self.calibration.set_mut(tips);
        if tips == Tips::Claw || shares.len() < 2 || set.slack.is_some() {
            return;
        }
        if shares.iter().all(|s| *s > 0.7) {
            set.carried = Some(true);
        } else if shares.iter().all(|s| *s < 0.3) {
            let usual = Slack::usual(tips);
            let slack = Slack { return_deg: usual.overshoot_deg + HUB_SLACK, ..usual };
            (set.carried, set.slack) = (Some(false), Some(slack));
        }
    }

    async fn jog_if_worth_it(&mut self, face: Face, degrees: f32) -> Result<(), Halt> {
        if degrees.abs() <= CLOSE { Ok(()) } else { self.jog(face, self.microsteps(degrees)).await }
    }

    /// A set of tips that went on for the first time needs no guided step, since the other one has shown that
    /// everything else is set up.
    fn found_by_itself(&mut self) {
        let (tips, at) = (self.tips(), (self.clock)());
        let result = "The machine found square by itself.".into();
        self.calibration.set_mut(tips).square.get_or_insert(Done { at, result });
        self.save_calibration();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_six_count_together() {
        let (claw, corner) = (Some(Tips::Claw), Some(Tips::Corner));
        assert_eq!(Fitted::new(&[claw; 6]), Fitted::All(Tips::Claw));
        assert_eq!(Fitted::new(&[corner, corner, None, corner, None, corner]), Fitted::All(Tips::Corner));
        assert_eq!(Fitted::new(&[None, corner, None, corner, None, corner]), Fitted::Unsure);
        let mut kinds = [corner; 6];
        kinds[Face::L.motor()] = claw;
        assert_eq!(
            Fitted::new(&kinds),
            Fitted::Odd(OddTip { face: Face::L, kind: Tips::Claw, others: Tips::Corner })
        );
    }
}
