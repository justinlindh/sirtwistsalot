//! Keeping tips and faces square: judging what the cameras measure, nudging a face that lags, and
//! finding square again after a slip.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;
use twist_cube::Step;
use twist_protocol::{LogLevel, ToPico};
use twist_types::{Face, Tips};
use twist_vision::ReadingFrames;

use crate::brains::Angles;
use crate::owner::{Halt, Owner};
use crate::problem::{self, problem};
use crate::tips::kinds_at_square;

const DEGREES_PER_FULL_STEP: f32 = 1.8;
/// A tip further off than this may touch the next face that turns.
pub(crate) const TIP_LIMIT: f32 = 1.5;
/// A face this far off still lets its neighbors turn.
pub(crate) const FACE_FINE: f32 = 3.0;
/// Beyond this a face has lost its place, and a nudge won't do.
const FACE_LOST: f32 = 5.0;
/// A motor that loses its place jumps by whole electrical cycles, which are larger than this.
const JAMMED: f32 = 5.0;
/// While finding square, a motor this close is good.
const CLOSE: f32 = 0.6;
const MOST_ROUNDS: u32 = 6;
const LONGEST_JOG: Duration = Duration::from_secs(20);
/// Coming from this much further away than the overshoot uses up all of the slack.
const RUN_UP: f32 = 4.0;
/// Enough for any slack that the parts allow.
const LONGEST_RUN_UP: f32 = 12.0;
/// A motor found further off than this is measured again after it was moved.
const DOUBTFUL: f32 = 3.0;

/// How often to look for square before giving up.
const TRIES: u32 = 3;

/// With fewer faces measured than this, the cameras can't measure them at all.
const FEW: usize = 3;
const MOST_LOOKS: u32 = 3;
/// How closely a tip must stand a full step off square, and then at square, to show where its motor is. Less than
/// half a step, so that it can't be the other phase.
const A_STEP_OFF: f32 = 0.9;
const CAME_BACK: f32 = 0.8;
/// A step turns two faces at most.
const AT_REST: usize = 4;

/// What the angles after a turn mean for the next one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Verdict {
    Fine,
    /// This face lags, and a push brings it to square.
    Nudge(Face, f32),
    /// This face is too far off for a push.
    Lost(Face),
    /// This tip would block its neighbors.
    Crooked(Face, f32),
    /// The face that just turned didn't follow its motor.
    Jam(Face),
}

fn worst(angles: &[Option<f32>; 6]) -> Option<(Face, f32)> {
    let known = Face::MOTORS.into_iter().zip(angles).filter_map(|(f, e)| e.map(|e| (f, e)));
    known.max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
}

/// `turned` is the step that was just done, if there was one.
pub(crate) fn judge(angles: &Angles, turned: Option<&Step>) -> Verdict {
    for turn in turned.into_iter().flat_map(|s| s.turns()) {
        if angles.tips[turn.face.motor()].is_none_or(|e| e.abs() > JAMMED) {
            return Verdict::Jam(turn.face);
        }
    }
    // The faces are measured, but not the one that turned, so it's far off.
    let measured = angles.faces.iter().flatten().count() >= FEW;
    let missing = |s: &Step| s.turns().map(|t| t.face).find(|f| angles.faces[f.motor()].is_none());
    let lost = turned.filter(|_| measured).and_then(missing);
    if let Some((face, error)) = worst(&angles.tips).filter(|(_, e)| e.abs() > TIP_LIMIT) {
        return Verdict::Crooked(face, error);
    }
    if let Some(face) = lost {
        return Verdict::Lost(face);
    }
    match worst(&angles.faces) {
        Some((face, error)) if error.abs() > FACE_LOST => Verdict::Lost(face),
        Some((face, error)) if error.abs() > FACE_FINE => Verdict::Nudge(face, error),
        _ => Verdict::Fine,
    }
}

impl Owner {
    pub fn microsteps(&self, degrees: f32) -> i32 {
        (degrees / DEGREES_PER_FULL_STEP * f32::from(self.tuning().microsteps)).round() as i32
    }

    pub fn degrees(&self, microsteps: i32) -> f32 {
        microsteps as f32 * DEGREES_PER_FULL_STEP / f32::from(self.tuning().microsteps)
    }

    /// Turns one motor slowly, clockwise positive. Zero only switches the motors on, which pulls every
    /// tip to where its motor holds it.
    pub async fn jog(&mut self, face: Face, microsteps: i32) -> Result<(), Halt> {
        self.jogged = None;
        let moved = self.moved.take();
        self.reading_fresh = false;
        self.corrected = None;
        self.send(ToPico::Jog { face, microsteps }).await?;
        // Until it's done, nobody knows where it is.
        let before = self.suspects.clone();
        self.suspect([face]);
        let until = Instant::now() + LONGEST_JOG;
        while self.jogged != Some(face) {
            if Instant::now() >= until {
                self.post(ToPico::Stop);
                return Err(Halt::Failed(problem::went_quiet()));
            }
            self.pump().await?;
        }
        self.suspects = before;
        self.moved = moved;
        if let Some(moved) = &mut self.moved {
            moved[face.motor()] += microsteps;
        }
        Ok(())
    }

    pub async fn angles_in(&mut self, frames: &Arc<ReadingFrames>) -> Result<Angles, Halt> {
        let (reader, frames, calibration) = (self.reader.clone(), frames.clone(), self.vision());
        let look =
            move || (reader.angles(&frames, &calibration), kinds_at_square(&*reader, &frames, &calibration));
        let (angles, kinds) = self.think(look).await?;
        self.check_tips(&angles, kinds).await?;
        Ok(angles)
    }

    /// Takes new pictures if only some faces could be measured, since the next ones often show the rest.
    pub async fn angles_now(&mut self) -> Result<Angles, Halt> {
        let mut looks = 0;
        loop {
            let frames = self.photograph().await?;
            let angles = self.angles_in(&frames).await?;
            looks += 1;
            let seen = angles.faces.iter().flatten().count();
            if seen < FEW || seen == 6 || looks == MOST_LOOKS {
                return Ok(angles);
            }
        }
    }

    /// How far this tip stands from square.
    pub async fn tip_of(&mut self, face: Face) -> Result<f32, Halt> {
        self.angles_now().await?.tips[face.motor()].ok_or_else(|| Halt::Failed(tip_not_seen(face)))
    }

    /// Pushes a face that is this far off to square, like the end of a turn does. The motor ends where
    /// it began.
    pub async fn nudge(&mut self, face: Face, error: f32) -> Result<(), Halt> {
        let slack = self.tuning().pace().slack;
        let way = if error > 0.0 { -1 } else { 1 };
        let over = way * self.microsteps(slack.overshoot_deg);
        let back = way * self.microsteps(slack.return_deg.max(slack.overshoot_deg));
        for part in [over, -back, back - over] {
            if part != 0 {
                self.jog(face, part).await?;
            }
        }
        Ok(())
    }

    pub fn run_up(&self) -> i32 {
        let far = self.tuning().pace().slack.overshoot_deg + RUN_UP;
        self.microsteps(far.min(LONGEST_RUN_UP))
    }

    /// How far a motor stands from square. Its tip follows with some slack, so the tip is looked at
    /// after coming from either side, and the motor is halfway between.
    pub async fn motor_error(&mut self, face: Face) -> Result<f32, Halt> {
        let reach = self.run_up();
        // One push without a look, so that the first look doesn't come before all the slack is used up.
        self.jog(face, -reach).await?;
        self.jog(face, reach).await?;
        let mut sum = 0.0;
        for way in [reach, -reach] {
            self.jog(face, way).await?;
            self.jog(face, -way).await?;
            sum += self.tip_of(face).await?;
        }
        Ok(sum / 2.0)
    }

    /// Brings a motor to square, as far as the cameras can tell. A tip can look square with its motor
    /// further off than half the way to the next phase that could be meant. Says how far it was moved, in
    /// microsteps.
    pub async fn center(&mut self, face: Face) -> Result<i32, Halt> {
        let tip = self.tip_of(face).await?;
        let mut moved = self.microsteps(-tip);
        self.jog(face, moved).await?;
        for _ in 0..MOST_ROUNDS {
            let error = self.motor_error(face).await?;
            let back = self.microsteps(-error);
            self.jog(face, back).await?;
            moved += back;
            if error.abs() <= DOUBTFUL {
                return Ok(moved);
            }
        }
        Err(Halt::Failed(problem::square_not_found()))
    }

    /// The same, checked again after every correction. For storing where square is.
    pub async fn center_exactly(&mut self, face: Face) -> Result<(), Halt> {
        self.center(face).await?;
        for _ in 0..MOST_ROUNDS {
            let error = self.motor_error(face).await?;
            if error.abs() <= CLOSE {
                return Ok(());
            }
            self.jog(face, self.microsteps(-error)).await?;
        }
        Err(Halt::Failed(problem::square_not_found()))
    }

    /// Brings a motor and its face to square, once its tip is about there. The same as [`Self::center`] and
    /// then [`Self::settle`], but with moves put together where nobody looks in between.
    async fn square_up(&mut self, face: Face) -> Result<(), Halt> {
        let reach = self.run_up();
        for part in [-reach, 2 * reach, -reach] {
            self.jog(face, part).await?;
        }
        let from_above = self.tip_of(face).await?;
        for part in [-reach, reach] {
            self.jog(face, part).await?;
        }
        let error = (from_above + self.tip_of(face).await?) / 2.0;
        if error.abs() > DOUBTFUL {
            self.jog(face, self.microsteps(-error)).await?;
            self.center(face).await?;
            return self.settle(face).await;
        }
        let slack = self.tuning().pace().slack;
        let past = self.microsteps(slack.overshoot_deg);
        let ret = self.microsteps(slack.return_deg).max(past);
        for part in [self.microsteps(-error) - past, 2 * past, -ret, ret - past] {
            self.jog(face, part).await?;
        }
        Ok(())
    }

    /// Puts a face in the middle of its slack from both sides, and frees its tip, as after a turn.
    pub async fn settle(&mut self, face: Face) -> Result<(), Halt> {
        let slack = self.tuning().pace().slack;
        let past = self.microsteps(slack.overshoot_deg);
        let ret = self.microsteps(slack.return_deg).max(past);
        for part in [-past, 2 * past, -ret, ret - past] {
            self.jog(face, part).await?;
        }
        Ok(())
    }

    /// Notes that these faces may have stopped anywhere.
    pub fn suspect(&mut self, faces: impl IntoIterator<Item = Face>) {
        if let Some(known) = &mut self.suspects {
            known.extend(faces);
        }
    }

    /// Brings every motor, tip and face to square, checked with the cameras, and tells the Pico so. It
    /// takes a few seconds for each face in doubt, so the page says what is going on. Afterwards the motors
    /// hold every tip where a run would, so that the next look shows if that's square.
    pub async fn find_square(&mut self) -> Result<(), Halt> {
        if self.calibration.fresh_tips {
            self.note(LogLevel::Info, "Finding square for the tips that were put on.");
            if self.square_fresh_tips().await? {
                return Ok(());
            }
        }
        let all = self.suspects.is_none();
        self.note(
            LogLevel::Info,
            if all { "Finding square for all six motors." } else { "Finding square again." },
        );
        self.finding_square = Some(problem::finding_square(all));
        self.publish_machine();
        let result = self.find_square_somehow().await;
        self.finding_square = None;
        self.publish_machine();
        result
    }

    async fn find_square_somehow(&mut self) -> Result<(), Halt> {
        for _ in 1..TRIES {
            let why = match self.find_square_quietly().await {
                Ok(None) => return Ok(()),
                // Its motor stands right by now, so the overshoot or the return doesn't fit its slack.
                Ok(Some(face)) => {
                    self.measure_again(face).await?;
                    self.suspect([face]);
                    continue;
                }
                Err(Halt::Failed(p)) if matches!(&*p.code, "square_not_found" | "tip_not_seen") => p.message,
                Err(halt) => return Err(halt),
            };
            self.note(LogLevel::Warn, format!("{why} Trying again."));
            self.suspects = None;
        }
        match self.find_square_quietly().await? {
            None => Ok(()),
            Some(_) => Err(Halt::Failed(problem::square_not_found())),
        }
    }

    /// Brings the tips in question to about square before any face is pushed past square, and returns their faces,
    /// the one that was furthest off first.
    ///
    /// A tip that its motor holds off square would catch the layers that turn beside it, or keep its own layer in
    /// their way. So the ones that are least off come first. They move within their slack, which turns no face. A
    /// layer that was stopped in the middle of a turn comes last, when all others are out of its way.
    async fn clear_the_way(&mut self) -> Result<(Vec<Face>, Angles), Halt> {
        let mut first = None;
        for _ in 0..MOST_LOOKS {
            let angles = self.angles_now().await?;
            let mut stand = [0.0; 6];
            for face in Face::MOTORS {
                let i = face.motor();
                // A tip that can't be measured stands about where its face does.
                stand[i] = angles.tips[i]
                    .or(angles.faces[i])
                    .ok_or_else(|| Halt::Failed(problem::stands_anywhere(face)))?;
            }
            let off = |f: &Face| stand[f.motor()].abs().max(angles.faces[f.motor()].unwrap_or(0.0).abs());
            let (faces, _) = first.get_or_insert_with(|| {
                let doubtful = |f: &Face| {
                    let lost = angles.faces[f.motor()].is_some_and(|e| e.abs() > FACE_FINE);
                    let suspected = self.suspects.as_ref().is_none_or(|s| s.contains(f));
                    lost || suspected || stand[f.motor()].abs() > TIP_LIMIT
                };
                let mut faces: Vec<Face> = Face::MOTORS.into_iter().filter(doubtful).collect();
                faces.sort_by(|a, b| off(b).total_cmp(&off(a)));
                (faces, angles)
            });
            for face in faces.clone().into_iter().rev() {
                let by = stand[face.motor()];
                if by.abs() > CLOSE {
                    self.jog(face, self.microsteps(-by)).await?;
                }
            }
            if angles.tips.iter().all(Option::is_some) {
                break;
            }
        }
        Ok(first.unwrap_or_default())
    }

    /// The faces whose motors were at rest when the power went, now that their tips are back at square.
    ///
    /// The Pico then holds each motor a full step to one side of square, since it can't know which of two phases
    /// is right. A tip that stood that far off and came back with its motor shows which one it is, and
    /// `ConfirmSquare` goes by that. If fewer do than one step of a run leaves alone, something else has happened,
    /// and none counts.
    async fn were_at_rest(&mut self, before: &Angles) -> Result<Vec<Face>, Halt> {
        let now = self.angles_now().await?;
        let rested = |f: &Face| {
            let i = f.motor();
            before.tips[i].is_some_and(|t| (t.abs() - DEGREES_PER_FULL_STEP).abs() <= A_STEP_OFF)
                && before.faces[i].is_some_and(|e| e.abs() <= FACE_FINE)
                && now.tips[i].is_some_and(|t| t.abs() <= CAME_BACK)
        };
        let faces: Vec<Face> = Face::MOTORS.into_iter().filter(rested).collect();
        Ok(if faces.len() >= AT_REST { faces } else { Vec::new() })
    }

    /// Returns a face that still isn't square in the end.
    async fn find_square_quietly(&mut self) -> Result<Option<Face>, Halt> {
        if let Some(camera) = self.missing_camera() {
            return Err(Halt::Failed(problem::camera_missing(camera)));
        }
        // The cameras can only judge tips that the motors have held.
        self.jog(Face::U, 0).await?;
        let (mut faces, before) = self.clear_the_way().await?;
        if self.suspects.is_none() {
            let rested = self.were_at_rest(&before).await?;
            faces.retain(|f| !rested.contains(f));
        }
        for face in faces {
            self.square_up(face).await?;
        }
        match judge(&self.angles_now().await?, None) {
            Verdict::Fine | Verdict::Nudge(..) => {}
            Verdict::Crooked(face, _) | Verdict::Lost(face) | Verdict::Jam(face) => {
                self.note(LogLevel::Warn, format!("The {} face didn't come to square.", problem::side(face)));
                return Ok(Some(face));
            }
        }
        self.confirm_square().await?;
        self.jog(Face::U, 0).await?;
        self.note(LogLevel::Info, "Every tip is square.");
        Ok(None)
    }

    pub async fn confirm_square(&mut self) -> Result<(), Halt> {
        self.send(ToPico::ConfirmSquare).await?;
        self.suspects = Some(BTreeSet::new());
        self.note_square();
        Ok(())
    }

    /// Looks at every tip and face after a step, before the next one turns. Returns what must be put right
    /// first.
    pub async fn check_step(&mut self, step: &Step) -> Result<Option<Verdict>, Halt> {
        for n in 0..3 {
            let angles = self.angles_now().await?;
            if n == 0 {
                self.note_angles(&angles, &[*step]);
            }
            match self.judge_turn(&angles, step) {
                Verdict::Fine => return Ok(None),
                Verdict::Nudge(face, error) => {
                    let side = problem::side(face);
                    self.note(LogLevel::Info, format!("Nudging the {side} face by {:.1}°.", error.abs()));
                    self.nudge(face, error).await?;
                }
                verdict @ (Verdict::Lost(_) | Verdict::Crooked(..)) => return Ok(Some(verdict)),
                Verdict::Jam(face) => return Err(self.jam(face)),
            }
        }
        // It doesn't follow the nudges.
        let angles = self.angles_now().await?;
        Ok(worst(&angles.faces).filter(|(_, e)| e.abs() > FACE_FINE).map(|(f, _)| Verdict::Lost(f)))
    }

    /// The same as [`judge`] after a turn, but tells a motor that missed steps from a jam. If every face of the
    /// cube stands at a quarter turn, nothing is stuck in the middle of one. Fingers of corner tips can break,
    /// so there every doubt counts as a jam.
    pub fn judge_turn(&self, angles: &Angles, step: &Step) -> Verdict {
        match judge(angles, Some(step)) {
            Verdict::Jam(face) if self.tips() == Tips::Claw => {
                let square = angles.faces.iter().all(|f| f.is_some_and(|e| e.abs() <= FACE_LOST));
                match angles.tips[face.motor()].filter(|_| square) {
                    Some(tip) => Verdict::Crooked(face, tip),
                    None => Verdict::Jam(face),
                }
            }
            verdict => verdict,
        }
    }

    /// Nothing moves again until somebody has looked inside.
    pub fn jam(&mut self, face: Face) -> Halt {
        self.jammed = true;
        // Otherwise switching off and on would do instead of looking inside.
        self.forget_cube();
        self.suspect([face]);
        Halt::Failed(problem::jam(face))
    }
}

pub(crate) fn tip_not_seen(face: Face) -> twist_api::Problem {
    problem(
        "tip_not_seen",
        format!("The cameras can't see if the {} tip is square.", problem::side(face)),
        "Check that nothing is in the way and the lights come on, then press Start again.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use twist_types::{Amount, Turn};

    #[test]
    fn small_errors_pass_and_larger_ones_get_the_right_remedy() {
        let with = |tip: Option<f32>, face: Option<f32>| {
            let mut a = Angles { tips: [Some(0.0); 6], faces: [Some(0.0); 6] };
            (a.tips[Face::R.motor()], a.faces[Face::R.motor()]) = (tip, face);
            a
        };
        let step = Step::single(Turn::new(Face::R, Amount::Cw));
        let after = |tip, face| judge(&with(tip, face), Some(&step));
        assert_eq!(after(Some(1.4), Some(2.9)), Verdict::Fine);
        assert_eq!(after(Some(0.0), None), Verdict::Lost(Face::R));
        let blind = Angles { tips: [Some(0.0); 6], faces: [None; 6] };
        assert_eq!(judge(&blind, Some(&step)), Verdict::Fine);
        assert_eq!(after(Some(0.0), Some(-4.0)), Verdict::Nudge(Face::R, -4.0));
        assert_eq!(after(Some(0.0), Some(5.5)), Verdict::Lost(Face::R));
        assert_eq!(after(Some(-1.6), Some(4.0)), Verdict::Crooked(Face::R, -1.6));
        assert_eq!(after(Some(7.2), Some(0.0)), Verdict::Jam(Face::R));
        assert_eq!(after(None, Some(0.0)), Verdict::Jam(Face::R));
        // Without a turn, a tip far off is only something to put right.
        assert_eq!(judge(&with(Some(7.2), None), None), Verdict::Crooked(Face::R, 7.2));
    }
}
