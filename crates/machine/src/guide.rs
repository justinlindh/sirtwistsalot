//! The guided calibration steps. Each one is a conversation: a prompt, something the user does or
//! chooses, and a check that the machine makes by itself.

use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::Instant;
use twist_api::{
    CalibrationCheck, CalibrationInput, CalibrationSession, CalibrationStep, ChoiceOption, Profile, Settings,
};
use twist_cube::{Amount, Step, Turn};
use twist_motion::Limits;
use twist_protocol::{LogLevel, Speed, ToPico};
use twist_types::{Activity, Face};
use twist_vision::{Picture, ReadingFrames};

use crate::calibration::{name, quad_is_sound};
use crate::owner::{Halt, Owner, POWER_OFF_MV, POWER_ON_MV};
use crate::problem::{self, problem, side};
use crate::run::crooked;

/// A step that nobody goes on with ends by itself, so that the machine can be used again.
const PATIENCE: Duration = Duration::from_secs(600);
/// Within this many degrees a tip counts as square while calibrating.
const SQUARE: f32 = 1.0;
const SQUARE_AFTER_A_TURN: f32 = 2.0;
/// Lens positions to try, in dioptres.
const FOCUS: std::ops::RangeInclusive<u32> = 3..=14;
pub const MEASURED: &str = "Measured";

type Guided = Result<String, Halt>;

fn failed(code: &str, message: impl Into<String>, fix: &str) -> Halt {
    Halt::Failed(problem(code, message, fix))
}

fn option(value: &str, label: &str) -> ChoiceOption {
    ChoiceOption { value: value.into(), label: label.into() }
}

/// How much fine detail a picture has. Sharper is higher.
fn sharpness(picture: &Picture) -> f64 {
    let (pixels, _) = picture.rgb.as_chunks::<3>();
    let gray: Vec<i32> =
        pixels.iter().map(|[r, g, b]| i32::from(*r) + 2 * i32::from(*g) + i32::from(*b)).collect();
    let rows = gray.chunks_exact((picture.width as usize).max(1));
    let steps = rows.flat_map(|row| row.windows(2).map(|w| f64::from(w[1] - w[0]).powi(2)));
    steps.sum::<f64>() / gray.len().max(1) as f64
}

/// The acceleration that goes with a top speed, along the line of the built-in profiles.
fn accel_for(speed: f32) -> f32 {
    8000.0 * (speed / 720.0).powf(1.8)
}

impl Owner {
    pub async fn guide(&mut self, step: CalibrationStep) {
        self.answers.clear();
        self.failures.remove(&step);
        self.session = Some(CalibrationSession {
            step,
            prompt: "One moment.".into(),
            choices: Vec::new(),
            progress: 0.0,
            corners: None,
            checks: Vec::new(),
        });
        self.publish_machine();
        self.note(LogLevel::Info, format!("Calibration: {} started.", name(step)));
        let result = match step {
            CalibrationStep::Cutoffs => self.guide_cutoffs().await,
            CalibrationStep::Directions => self.guide_directions().await,
            CalibrationStep::Square => self.guide_square().await,
            CalibrationStep::Cameras => self.guide_cameras().await,
            CalibrationStep::Colors => self.guide_colors().await,
            CalibrationStep::Speed => self.guide_speed().await,
        };
        self.watch_stops = false;
        self.lights_for(Duration::ZERO);
        match result {
            Ok(text) => {
                self.note(LogLevel::Info, format!("Calibration: {} done. {text}", name(step)));
                let at = (self.clock)();
                self.calibration.finish(step, at, text);
            }
            Err(halt) => {
                // Whatever was moving must not go on without a guide.
                self.post(ToPico::Stop);
                match halt {
                    Halt::Cancelled => {
                        self.note(LogLevel::Info, format!("Calibration: {} cancelled.", name(step)))
                    }
                    Halt::Stopped(p) | Halt::Failed(p) => {
                        self.note(
                            LogLevel::Warn,
                            format!("Calibration: {} failed. {}", name(step), p.message),
                        );
                        self.failures.insert(step, p);
                    }
                }
            }
        }
        self.log.clear();
        self.session = None;
        self.answers.clear();
        self.post(ToPico::Activity(Activity::Idle));
        self.save_calibration();
        self.apply_cameras();
    }

    // The conversation.

    fn session(&mut self, change: impl FnOnce(&mut CalibrationSession)) {
        if let Some(session) = &mut self.session {
            change(session);
        }
        self.publish_calibration();
    }

    fn say(&mut self, prompt: impl Into<String>, choices: Vec<ChoiceOption>) {
        self.answers.clear();
        self.session(|s| (s.prompt, s.choices) = (prompt.into(), choices));
    }

    fn list_checks(&mut self, labels: impl IntoIterator<Item = String>) {
        let checks = labels.into_iter().map(|label| CalibrationCheck { label, passed: None }).collect();
        self.session(|s| s.checks = checks);
    }

    fn passed(&mut self, check: usize) {
        self.session(|s| {
            if let Some(c) = s.checks.get_mut(check) {
                c.passed = Some(true);
            }
            let done = s.checks.iter().filter(|c| c.passed.is_some()).count();
            s.progress = done as f32 / s.checks.len().max(1) as f32;
        });
    }

    fn progress(&mut self, progress: f32) {
        self.session(|s| s.progress = progress);
    }

    /// Waits for something the machine can see for itself.
    async fn until(&mut self, seen: impl Fn(&Owner) -> bool) -> Result<(), Halt> {
        let give_up = Instant::now() + PATIENCE;
        while !seen(self) {
            if Instant::now() >= give_up {
                return Err(failed(
                    "step_abandoned",
                    "Nothing happened for ten minutes.",
                    "Start the step again.",
                ));
            }
            self.pump().await?;
        }
        Ok(())
    }

    async fn answer(&mut self) -> Result<CalibrationInput, Halt> {
        self.until(|o| !o.answers.is_empty()).await?;
        self.answers.pop_front().ok_or(Halt::Cancelled)
    }

    /// Asks until one of the offered choices comes back.
    async fn choose(
        &mut self,
        prompt: impl Into<String>,
        choices: Vec<ChoiceOption>,
    ) -> Result<String, Halt> {
        let values: Vec<String> = choices.iter().map(|c| c.value.clone()).collect();
        self.say(prompt, choices);
        loop {
            if let CalibrationInput::Choose { value } = self.answer().await?
                && values.contains(&value)
            {
                self.session(|s| s.choices.clear());
                return Ok(value);
            }
        }
    }

    /// Makes sure that motors may move. Asks for a press of Start if needed.
    async fn arm(&mut self, prompt: &str) -> Result<(), Halt> {
        if self.tuning().arm_minutes == 0 {
            return Err(failed(
                "arm_too_short",
                "Calibration needs one press of Start to last for several moves.",
                "On the Tune page, set “Time for web starts” to 1 minute or more.",
            ));
        }
        if !self.is_armed() {
            self.watch_stops = false;
            self.say(prompt, Vec::new());
            self.post(ToPico::Activity(Activity::WaitingForStart));
            self.until(Owner::is_armed).await?;
        }
        self.watch_stops = true;
        self.post(ToPico::Activity(Activity::Reading));
        Ok(())
    }

    fn loop_closed(&self) -> bool {
        self.status.is_some_and(|s| s.inputs.loop_closed)
    }

    fn motor_mv(&self) -> u32 {
        self.status.map_or(0, |s| s.inputs.motor_mv)
    }

    fn has_power(&self) -> bool {
        self.motor_mv() >= POWER_ON_MV
    }

    // 1. Cutoffs

    async fn guide_cutoffs(&mut self) -> Guided {
        self.list_checks(["Lid", "Lever", "Heat switch plug", "Red button"].map(String::from));
        let everything = "Take the cube out. Push the lever in, close the lid, plug in the heat switch, \
                          and turn the red button until it pops out.";
        self.say(everything, Vec::new());
        self.until(|o| o.loop_closed() && o.has_power()).await?;
        let parts = [
            ("Open the lid. Leave everything else as it is.", "Close the lid again."),
            ("Pull the lever out. Leave the lid closed if you can.", "Push the lever in and close the lid."),
            ("Pull out the plug of the heat switch.", "Plug the heat switch in again."),
        ];
        for (i, (open, close)) in parts.into_iter().enumerate() {
            self.say(open, Vec::new());
            self.until(|o| !o.loop_closed()).await?;
            // The motor supply takes a moment to run down.
            let since = Instant::now();
            self.until(|o| o.motor_mv() < POWER_OFF_MV || since.elapsed() >= Duration::from_secs(5)).await?;
            if self.motor_mv() >= POWER_OFF_MV {
                return Err(Halt::Failed(problem::switch_stuck()));
            }
            self.say(close, Vec::new());
            self.until(|o| o.loop_closed() && o.has_power()).await?;
            self.passed(i);
        }
        self.say("Press the red button.", Vec::new());
        self.until(|o| o.loop_closed() && o.motor_mv() < POWER_OFF_MV).await?;
        self.say("Turn the red button until it pops out.", Vec::new());
        self.until(|o| o.loop_closed() && o.has_power()).await?;
        self.passed(3);
        Ok("All four cut the motor power.".into())
    }

    // 2. Directions

    async fn guide_directions(&mut self) -> Guided {
        self.list_checks(Face::MOTORS.map(|f| capital(&format!("{} motor", side(f)))));
        let mut flipped = Vec::new();
        for (i, face) in Face::MOTORS.into_iter().enumerate() {
            loop {
                self.arm("Take the cube out and close the lid. Then press Start on the machine.").await?;
                self.say(format!("Watch the {} motor.", side(face)), Vec::new());
                self.jog(face, 90.0).await?;
                let question = format!(
                    "Which way did the {} motor turn, looking at it from the cube's outside on that side?",
                    side(face)
                );
                let choices = vec![
                    option("clockwise", "Clockwise"),
                    option("counterclockwise", "Counterclockwise"),
                    option("again", "Show me again"),
                    option("other", "Another motor turned, or none"),
                ];
                match self.choose(question, choices).await?.as_str() {
                    "again" => continue,
                    "other" => {
                        return Err(failed(
                            "wrong_motor",
                            format!("The {} motor didn't turn.", side(face)),
                            "Unplug the machine, and check that this motor's cable is in the right socket.",
                        ));
                    }
                    "counterclockwise" => {
                        self.calibration.reversed[i] ^= true;
                        flipped.push(side(face));
                        self.configure();
                    }
                    _ => {}
                }
                break;
            }
            self.passed(i);
        }
        Ok(match flipped.len() {
            0 => "All six turn the right way.".into(),
            _ => format!("Turned around in the settings: {}.", flipped.join(", ")),
        })
    }

    // 3. Square

    async fn error_of(&mut self, face: Face) -> Result<f32, Halt> {
        let frames = self.photograph().await?;
        self.tip_errors(&frames).await?[face.motor()].ok_or_else(|| {
            failed(
                "tip_not_seen",
                format!("The cameras can't see the {} tip.", side(face)),
                "Check that the lights come on and nothing is in the way.",
            )
        })
    }

    async fn guide_square(&mut self) -> Guided {
        self.list_checks(Face::MOTORS.map(|f| capital(&format!("{} tip", side(f)))));
        let mut worst: f32 = 0.0;
        for (i, face) in Face::MOTORS.into_iter().enumerate() {
            self.arm("Take the cube out and close the lid. Then press Start on the machine.").await?;
            self.say(format!("Bringing the {} tip to square.", side(face)), Vec::new());
            // Only a tip that its motor holds can be judged.
            self.jog(face, 0.0).await?;
            let mut error = self.error_of(face).await?;
            for _ in 0..8 {
                if error.abs() <= SQUARE {
                    break;
                }
                self.jog(face, -error).await?;
                error = self.error_of(face).await?;
            }
            if error.abs() > SQUARE {
                return Err(failed(
                    "square_not_found",
                    format!("The {} tip doesn't come to square.", side(face)),
                    "Check that the tip sits tight on the motor.",
                ));
            }
            self.send(ToPico::SetSquare { face }).await?;
            for quarter in [90.0, -90.0] {
                self.jog(face, quarter).await?;
                let error = self.error_of(face).await?;
                worst = worst.max(error.abs());
                if error.abs() > SQUARE_AFTER_A_TURN {
                    return Err(failed(
                        "tip_not_square",
                        format!(
                            "After a quarter turn, the {} tip is {:.1}° from square.",
                            side(face),
                            error.abs()
                        ),
                        "Check that the tip sits tight, and that the motor current is set to 0.75 V.",
                    ));
                }
            }
            self.passed(i);
        }
        self.send(ToPico::ConfirmSquare).await?;
        Ok(format!("All six are square, within {worst:.1}°."))
    }

    // 4. Cameras

    fn lights_for(&mut self, time: Duration) {
        self.keep_lights(time);
        self.set_lights();
    }

    async fn sharpest(&mut self) -> Result<[f32; 2], Halt> {
        let mut best = [(f64::MIN, 0.0f32); 2];
        let count = FOCUS.count() as f32;
        for (i, focus) in FOCUS.enumerate() {
            let focus = focus as f32;
            let config = crate::hardware::CameraConfig { focus: [focus; 2], ..self.camera_config() };
            let cameras = self.cameras.clone();
            self.during(async move { cameras.configure(config).await }).await??;
            let frames: std::sync::Arc<ReadingFrames> = self.photograph().await?;
            let sharp =
                self.think(move || [sharpness(&frames.top.long), sharpness(&frames.lower.long)]).await?;
            for (best, sharp) in best.iter_mut().zip(sharp) {
                if sharp > best.0 {
                    *best = (sharp, focus);
                }
            }
            self.progress(0.5 * (i + 1) as f32 / count);
        }
        Ok(best.map(|(_, focus)| focus))
    }

    async fn guide_cameras(&mut self) -> Guided {
        let choices = vec![option("ready", "Ready")];
        self.choose("Put a cube in, push the lever in and close the lid.", choices).await?;
        self.say("Finding the sharpest focus.", Vec::new());
        self.calibration.focus = self.sharpest().await?;
        self.apply_cameras();
        let mut faces = self.calibration.vision.faces;
        self.session(|s| s.corners = Some(faces.to_vec()));
        let ask = "Drag the corners of each face onto the cube in both pictures. Then choose Save.";
        let mut prompt = ask.to_string();
        loop {
            self.lights_for(Duration::from_secs(120));
            self.session(|s| (s.prompt, s.choices) = (prompt.clone(), vec![option("save", "Save")]));
            match self.answer().await? {
                CalibrationInput::Corners { corners } => match <[_; 6]>::try_from(corners) {
                    Ok(new) => {
                        faces = new;
                        self.session(|s| s.corners = Some(faces.to_vec()));
                        prompt = ask.into();
                    }
                    Err(_) => prompt = format!("All six faces are needed. {ask}"),
                },
                CalibrationInput::Choose { value } if value == "save" => {
                    let bad = Face::ALL.into_iter().find(|f| !quad_is_sound(&faces[f.index()]));
                    let Some(face) = bad else { break };
                    prompt = format!(
                        "The corners of the {} face are crossed or too close together. {ask}",
                        side(face)
                    );
                }
                _ => {}
            }
        }
        self.calibration.vision.faces = faces;
        let [top, lower] = self.calibration.focus;
        Ok(format!(
            "Focus at {:.0} cm for the top camera and {:.0} cm for the lower one.",
            100.0 / top,
            100.0 / lower
        ))
    }

    // 5. Colors

    async fn guide_colors(&mut self) -> Guided {
        let orientation = self.tuning().orientation;
        let color = |face| crate::orientation::color_name(orientation.color_at(face));
        let prompt = format!(
            "Put in a solved cube with {} up and {} to the front. Push the lever in and close the lid.",
            color(Face::U),
            color(Face::F)
        );
        self.choose(prompt, vec![option("ready", "Ready")]).await?;
        self.say("Learning the colors.", Vec::new());
        self.progress(0.3);
        let frames = self.photograph().await?;
        let (reader, vision) = (self.reader.clone(), self.vision());
        let (confidence, taken) = (self.tuning().min_confidence, frames.clone());
        let learned = self.think(move || {
            let learned = reader.learn_colors(&taken, &vision)?;
            let cube = reader.read(&taken, &learned, confidence).cube?;
            Ok::<_, twist_vision::Unreadable>((learned, cube))
        });
        let (learned, cube) = learned.await?.map_err(|why| Halt::Failed(problem::unreadable(why, 1)))?;
        if !cube.is_solved() {
            return Err(failed(
                "not_solved",
                "The cube in the machine doesn't look solved.",
                "Put in a solved cube, the right way round, and start again.",
            ));
        }
        self.calibration.learn(learned, &orientation);
        self.set_cube(Some(cube));
        if self.loop_closed() {
            self.seen_loaded();
        }
        Ok("Six colors learned.".into())
    }

    // 6. Speed

    async fn guide_speed(&mut self) -> Guided {
        let tuning = self.tuning();
        let limits = Limits::for_tips(tuning.tips);
        self.watch_stops = false;
        self.say("Put a cube in, push the lever in and close the lid.", Vec::new());
        self.until(|o| o.blocked().is_none()).await?;
        self.arm("Press Start on the machine. The cube will turn faster and faster.").await?;
        if self.status.is_some_and(|s| !s.square_known) {
            self.find_square().await?;
        }
        // Every face there and back, which leaves the cube as it was.
        let there = Face::ALL.map(|f| Turn::new(f, Amount::Cw));
        let back = there.iter().rev().map(|t| t.inverse());
        let test: Vec<Step> = there.iter().copied().chain(back).map(Step::single).collect();

        let (before, _) = self.look_until_clear(None).await?;
        let first = if limits.speed <= 360.0 { 90.0 } else { 360.0 };
        let mut rungs = vec![first];
        while let Some(next) = rungs.last().map(|v| v * 1.25).filter(|v| *v <= limits.speed) {
            rungs.push(next);
        }
        let mut good: Option<f32> = None;
        for (i, speed) in rungs.iter().copied().enumerate() {
            self.arm("Press Start on the machine to go on.").await?;
            self.say(format!("Testing {speed:.0} °/s."), Vec::new());
            self.progress(i as f32 / rungs.len() as f32);
            let asked = Speed {
                speed,
                accel: accel_for(speed).min(limits.accel),
                settle_ms: settle_for(speed),
                backoff_deg: 0.0,
            };
            let moved = self.perform_steps(&test, 0, asked).await;
            self.motion = None;
            moved?;
            let (after, tips) = self.look_until_clear(None).await?;
            if after.is_none() || after != before || crooked(&tips).is_some() {
                self.note(LogLevel::Info, format!("The first miss came at {speed:.0} °/s."));
                self.find_square().await?;
                break;
            }
            good = Some(speed);
        }
        let Some(good) = good else {
            return Err(failed(
                "too_fast",
                "The motors miss steps even at the slowest speed.",
                "Check that the motor current is set to 0.75 V and that the cube turns easily by hand.",
            ));
        };
        let speed = (good * 0.7 / 10.0).round() * 10.0;
        let profile = Profile {
            name: MEASURED.into(),
            builtin: false,
            speed,
            accel: (accel_for(speed).clamp(200.0, limits.accel) / 100.0).round() * 100.0,
            settle_ms: settle_for(speed),
            backoff_deg: 0.0,
        };
        self.watch_stops = false;
        let prompt = format!(
            "The motors were good up to {good:.0} °/s. With a margin, that makes a profile of {speed:.0} °/s, called “{MEASURED}”."
        );
        let choices = vec![
            option("use", "Save and use it"),
            option("save", "Only save it"),
            option("discard", "Don't save it"),
        ];
        let choice = self.choose(prompt, choices).await?;
        if choice != "discard" {
            let mut new = Settings { version: self.settings.version + 1, ..self.settings.clone() };
            new.profiles.retain(|p| p.name != MEASURED);
            new.profiles.push(profile);
            if choice == "use" {
                new.values.insert("motion.profile".into(), MEASURED.into());
            }
            let (reply, saved) = oneshot::channel();
            self.use_settings(new, reply);
            if let Ok(Err(p)) = self.through(saved).await {
                return Err(Halt::Failed(p));
            }
        }
        Ok(format!("Good up to {good:.0} °/s."))
    }
}

fn settle_for(speed: f32) -> u16 {
    (43_000.0 / speed).clamp(8.0, 350.0) as u16
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings;

    #[test]
    fn detail_is_sharper_than_blur() {
        let picture = |f: fn(usize) -> u8| Picture {
            width: 30,
            height: 10,
            rgb: (0..900).map(|i| f(i / 3 % 30)).collect::<Vec<_>>().into(),
        };
        let edge = picture(|x| if x < 15 { 0 } else { 200 });
        let blur = picture(|x| (x * 6) as u8);
        assert!(sharpness(&edge) > sharpness(&blur));
    }

    #[test]
    fn measured_acceleration_follows_the_built_in_profiles() {
        for p in settings::built_in_profiles().iter().filter(|p| p.speed >= 720.0) {
            let a = accel_for(p.speed);
            assert!((a / p.accel - 1.0).abs() < 0.2, "{}: {a}", p.name);
        }
    }
}
