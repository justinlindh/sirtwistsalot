//! Putting right what has drifted, without asking anybody: tips that stand crooked, slack that has changed,
//! a speed that is too much, and colors that have faded. What it did goes to the log and the history.

use twist_cube::Step;
use twist_protocol::{LogLevel, ToPico};
use twist_types::Face;

use crate::brains::Angles;
use crate::calibration::Slack;
use crate::drift::{Easing, Off};
use crate::owner::{Halt, Owner};
use crate::problem::side;
use crate::run::Seen;
use crate::settings::Tuning;
use crate::square::TIP_LIMIT;

/// A tip that stands this close to square once its motor holds it was only pushed by hand.
const HELD: f32 = 1.0;
/// A tip that turned on its shaft by less than this hasn't.
const CREPT: f32 = 0.45;
/// A tip that turned on its shaft once may be loose, and do it again in the middle of a run. So this many runs
/// look at the tips now and then.
const UNEASY: u32 = 50;
/// How far off square the return may leave the tip that was measured. The other five may need the slack that
/// was used before, so this goes no further from it than necessary.
const COMPROMISE: f32 = 0.5;

/// The brightest sticker should fill the short exposure's range by no more and no less than these shares.
const BRIGHT: f32 = 0.85;
const DIM: f32 = 0.5;
/// How much to change the exposure after one run, and in all.
const EXPOSURE_STEP: f32 = 1.05;
const MOST_EXPOSURE: f32 = 3.0;

/// Why a tip stood crooked. It's square again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    /// It was only pushed while the motors were off.
    Pushed,
    /// The motor lost its place.
    Slipped,
    /// It had turned on its shaft.
    Crept,
    /// The motor stood right, so the return didn't fit the slack.
    Slack,
}

impl Owner {
    /// Brings a crooked tip back to square, finds out why it was crooked, and changes what is stored to
    /// match. Square must be known to the Pico, so that it's clear where the motor should stand.
    pub async fn straighten(&mut self, face: Face) -> Result<Cause, Halt> {
        self.jog(face, 0).await?;
        if self.tip_of(face).await?.abs() <= HELD {
            return Ok(Cause::Pushed);
        }
        let moved = self.center(face).await?;
        let off = Off::new(-self.degrees(moved));
        let crept = off.crept.abs() >= CREPT;
        if crept {
            self.center_exactly(face).await?;
            self.send(ToPico::SetSquare { face }).await?;
            self.note_stored(face);
            let tips = self.tips();
            let set = self.calibration.set_mut(tips);
            set.drift.restart(face.motor());
            set.uneasy_runs = UNEASY;
        }
        self.settle(face).await?;
        self.confirm_square().await?;
        let side = side(face);
        if off.slipped {
            self.note(LogLevel::Warn, format!("The {side} motor had lost its place. Found square again."));
            return Ok(Cause::Slipped);
        }
        if crept {
            let by = off.crept.abs();
            self.note(
                LogLevel::Warn,
                format!("The {side} tip had turned by {by:.1}° on its motor. Found square again."),
            );
            return Ok(Cause::Crept);
        }
        if !self.measure_again(face).await? {
            self.suspect([face]);
            self.find_square().await?;
        }
        Ok(Cause::Slack)
    }

    /// Measures the slack of one face whose motor stands square, and uses what was found from here on. False if
    /// nothing was found.
    pub async fn measure_again(&mut self, face: Face) -> Result<bool, Halt> {
        let (side, tips) = (side(face), self.tips());
        let tuning = self.tuning();
        let now = tuning.pace().slack;
        if tuning.own_slack {
            // Somebody typed these numbers, and they don't fit.
            self.calibration.set_mut(tips).misfit = Some(now);
            self.note(
                LogLevel::Warn,
                "The speed profile's own overshoot and return don't fit. Using the measured ones.",
            );
            return Ok(true);
        }
        let Some((need, carried)) = self.slack_here(face).await? else {
            self.note(LogLevel::Warn, format!("The slack of the {side} face couldn't be measured."));
            return Ok(false);
        };
        let far = now.return_deg - need.return_deg;
        let new = Slack {
            overshoot_deg: need.overshoot_deg,
            return_deg: need.return_deg + far.clamp(-COMPROMISE, COMPROMISE),
        }
        .within_reason(tips);
        let set = self.calibration.set_mut(tips);
        (set.slack, set.carried) = (Some(new), carried.or(set.carried));
        self.note_slack(now, new);
        Ok(true)
    }

    fn note_slack(&mut self, old: Slack, new: Slack) {
        self.note(
            LogLevel::Info,
            format!(
                "The slack has changed. Overshoot {:.1}° instead of {:.1}°, return {:.1}° instead of {:.1}°.",
                new.overshoot_deg, old.overshoot_deg, new.return_deg, old.return_deg
            ),
        );
    }

    /// Notes how the tips and faces stood after these steps, to notice what drifts slowly.
    pub fn note_angles(&mut self, angles: &Angles, steps: &[Step]) {
        let tips = self.tips();
        let drift = &mut self.calibration.set_mut(tips).drift;
        let mut seen = [false; 6];
        for (n, step) in steps.iter().rev().enumerate() {
            for turn in step.turns() {
                let (i, clockwise) = (turn.face.motor(), turn.amount.quarters() > 0);
                if std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                if let Some(tip) = angles.tips[i].filter(|t| t.abs() <= TIP_LIMIT) {
                    drift.note_tip(i, clockwise, tip);
                }
                // Any later turn beside a face brings it into line.
                if let Some(face) = angles.faces[i].filter(|_| n == 0) {
                    drift.note_face(clockwise, face);
                }
            }
        }
    }

    /// After a good run: corrects a little of what was off in the same way for several runs.
    pub async fn correct_drift(&mut self) {
        let tips = self.tips();
        let tuning = self.tuning();
        let set = self.calibration.set_mut(tips);
        set.drift.end_run();
        if !tuning.own_slack
            && let now = tuning.pace().slack
            && let Some(new) = set.drift.take_slack(now, set.carried, tips)
        {
            set.slack = Some(new);
            self.note_slack(now, new);
        }
        for face in Face::MOTORS {
            let Some(crept) = self.calibration.set_mut(tips).drift.take_creep(face.motor()) else { continue };
            let back = self.microsteps(-crept);
            // With coarse microsteps the smallest move may be too much.
            if back == 0 || (self.degrees(back) + crept).abs() >= crept.abs() {
                continue;
            }
            match self.move_square(face, back).await {
                Ok(()) => {
                    let (side, by) = (side(face), crept.abs());
                    self.note(
                        LogLevel::Info,
                        format!("The {side} tip had crept by {by:.1}°. Moved its square."),
                    );
                }
                Err(halt) => {
                    // The run is over. Whatever comes after it has to hear of this.
                    self.stop_job(halt);
                    return;
                }
            }
        }
    }

    async fn move_square(&mut self, face: Face, microsteps: i32) -> Result<(), Halt> {
        self.jog(face, microsteps).await?;
        self.send(ToPico::SetSquare { face }).await?;
        self.note_stored(face);
        Ok(())
    }

    /// Goes slower after a miss, and carefully faster again after good runs.
    pub fn adjust_speed(&mut self, missed: &[f32], tuning: &Tuning, good: bool) {
        let tips = tuning.tips;
        let old = self.calibration.set(tips).easing;
        let new = if missed.is_empty() {
            old.and_then(|e| if good { e.after_good_run(tuning.full_speed) } else { Some(e) })
        } else {
            missed.iter().fold(old, |e, speed| Easing::after_miss(e, *speed))
        };
        let set = self.calibration.set_mut(tips);
        set.easing = new;
        if let (false, Some(e)) = (missed.is_empty(), new) {
            set.good_speed = set.good_speed.min(e.limit);
        }
        let limit = |e: Option<Easing>| e.map_or(tuning.full_speed, |e| e.limit.min(tuning.full_speed));
        let (was, is) = (limit(old), limit(new));
        if is < was {
            self.note(
                LogLevel::Warn,
                format!("Motors missed steps. Turning at {is:.0} °/s from the next run on."),
            );
        } else if is > was {
            self.note(LogLevel::Info, format!("All went well. Trying {is:.0} °/s in the next run."));
        }
    }

    /// Keeps the brightest sticker well within what a picture can show, a little at a time.
    fn adjust_exposure(&mut self, brightest: f32) {
        let old = self.calibration.exposure;
        let new = match brightest {
            b if b > BRIGHT => old / EXPOSURE_STEP,
            b if b < DIM => old * EXPOSURE_STEP,
            _ => old,
        };
        self.calibration.exposure = new.clamp(1.0 / MOST_EXPOSURE, MOST_EXPOSURE);
        if self.calibration.exposure != old {
            self.apply_cameras();
        }
    }

    /// Lets the colors follow the cube and the light, from pictures whose cube is known because the run came
    /// out as planned.
    pub async fn follow_colors(&mut self, proven: Vec<Seen>) {
        if proven.is_empty() {
            return;
        }
        let (reader, mut vision) = (self.reader.clone(), self.vision());
        let work = move || {
            let mut brightest = 0.0f32;
            for Seen { frames, known } in proven {
                vision = reader.follow_colors(&frames, &vision, &known);
                brightest = brightest.max(reader.brightest(&frames, &vision));
            }
            (vision.references, brightest)
        };
        match self.through(tokio::task::spawn_blocking(work)).await {
            Ok((references, brightest)) => {
                self.calibration.vision.references = references;
                self.adjust_exposure(brightest);
            }
            Err(e) => tracing::error!("following the colors crashed: {e}"),
        }
    }
}
