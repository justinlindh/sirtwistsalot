//! The guided calibration steps. Each one is a conversation: a prompt, something the user does or
//! chooses, and a check that the machine makes by itself.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::Instant;
use twist_api::{
    CalibrationCheck, CalibrationInput, CalibrationSession, CalibrationStep, ChoiceOption, Profile, Settings,
};
use twist_cube::{Amount, Cube, Step, Turn};
use twist_motion::Limits;
use twist_protocol::{LogLevel, ToPico};
use twist_types::{Activity, Face, Tips};
use twist_vision::{Picture, ReadingFrames, Unreadable};

use crate::brains::Seen;
use crate::calibration::{name, quad_is_sound};
use crate::orientation::Orientation;
use crate::owner::{Halt, Owner, POWER_OFF_MV, POWER_ON_MV};
use crate::problem::{self, problem, side};
use crate::settings::{MEASURED_STANDARD, Pace, accel_share};
use crate::square::{Verdict, judge};
use crate::tips::MOST_CHANGES;
use crate::white;

/// The choice that a press of Start makes as well.
pub(crate) const GO: &str = "go";
/// A step that nobody goes on with ends by itself, so that the machine can be used again.
const PATIENCE: Duration = Duration::from_secs(600);
/// Lens positions to try, in dioptres.
const FOCUS: std::ops::RangeInclusive<u32> = 3..=14;
const MEASURED: &str = "Measured";
/// Tries at the white balance.
const BALANCED_WITHIN: u32 = 3;

type Learned = (twist_vision::Calibration, Option<(Orientation, Cube)>);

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
    8000.0 * accel_share(speed / 720.0)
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
        let mut result = self.take_step(step).await;
        for _ in 0..MOST_CHANGES {
            let Err(Halt::OtherTips(tips)) = result else { break };
            self.change_tips(tips);
            result = self.take_step(step).await;
        }
        self.watch_stops = false;
        self.lights_for(Duration::ZERO);
        if let Err(Halt::Failed(p)) = result {
            result = Err(Halt::Failed(self.blame_color(p).await));
        }
        match result {
            Ok(text) => {
                self.note(LogLevel::Info, format!("Calibration: {} done. {text}", name(step)));
                let at = (self.clock)();
                let tips = self.tips();
                self.calibration.finish(step, tips, at, text);
            }
            Err(halt) => {
                // Whatever was moving must not go on without a guide.
                self.post(ToPico::Stop);
                match halt {
                    Halt::Cancelled | Halt::Skipped => {
                        self.note(LogLevel::Info, format!("Calibration: {} cancelled.", name(step)))
                    }
                    Halt::OtherTips(_) => drop(self.failures.insert(step, problem::tips_unclear())),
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

    async fn take_step(&mut self, step: CalibrationStep) -> Guided {
        match step {
            CalibrationStep::Cutoffs => self.guide_cutoffs().await,
            CalibrationStep::Directions => self.guide_directions().await,
            CalibrationStep::Square => self.guide_square().await,
            CalibrationStep::Cameras => self.guide_cameras().await,
            CalibrationStep::Colors => self.guide_colors().await,
            CalibrationStep::Speed => self.guide_speed().await,
        }
    }

    // The conversation.

    fn session(&mut self, change: impl FnOnce(&mut CalibrationSession)) {
        if let Some(session) = &mut self.session {
            change(session);
        }
        self.publish_calibration();
    }

    pub fn say(&mut self, prompt: impl Into<String>, choices: Vec<ChoiceOption>) {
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
    pub async fn choose(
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

    /// Asks if the motors may move. Whoever is at the machine can press Start instead of choosing Go.
    async fn ask_to_go(&mut self, prompt: &str) -> Result<(), Halt> {
        self.watch_stops = false;
        let mut why = None;
        loop {
            self.post(ToPico::Activity(Activity::WaitingForStart));
            let prompt = why.iter().map(String::as_str).chain([prompt]).collect::<Vec<_>>().join(" ");
            self.choose(prompt, vec![option(GO, "Go")]).await?;
            match self.go_on().await {
                Err(Halt::Failed(p)) if p.code == "not_ready" => why = self.blocked().map(|p| p.message),
                result => return result,
            }
        }
    }

    /// Lets the motors move, now that somebody has asked for this step.
    pub async fn go_on(&mut self) -> Result<(), Halt> {
        self.go().await?;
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

    /// Every one of these opens the same loop, so only the user knows which it was.
    async fn guide_cutoffs(&mut self) -> Guided {
        self.list_checks(["Lid", "Lever", "Heat switch plug"].map(String::from));
        let everything = "Take the cube out. Push the lever in, close the lid, and plug in the heat switch.";
        self.say(everything, Vec::new());
        self.until(|o| o.loop_closed() && o.has_power()).await?;
        self.cuts_power(0, "Open the lid. Leave the lever in.", "Close the lid again.").await?;
        self.cuts_power(1, "Pull the lever out. Leave the lid closed.", "Push the lever in again.").await?;
        self.cuts_power(2, "Pull out the plug of the heat switch.", "Plug the heat switch in again.").await?;
        Ok("All three cut the motor power.".into())
    }

    /// Waits for the user to open something, and sees to it that the motors lose their power.
    async fn cuts_power(&mut self, check: usize, open: &str, close: &str) -> Result<(), Halt> {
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
        self.passed(check);
        Ok(())
    }

    // 2. Directions

    async fn guide_directions(&mut self) -> Guided {
        self.list_checks(Face::MOTORS.map(|f| capital(&format!("{} motor", side(f)))));
        let mut flipped = Vec::new();
        self.ask_to_go("Take the cube out and close the lid. Then choose Go, or press Start on the machine.")
            .await?;
        for (i, face) in Face::MOTORS.into_iter().enumerate() {
            loop {
                self.go_on().await?;
                self.say(format!("Watch the {} motor.", side(face)), Vec::new());
                self.jog(face, self.microsteps(90.0)).await?;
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

    async fn guide_square(&mut self) -> Guided {
        self.ask_for_a_cube().await?;
        let tips = self.tips();
        // What was measured before may no longer be true, so begin with the usual values.
        let before = self.calibration.set_mut(tips).slack.take();
        let result = self.find_every_square(tips).await;
        if result.is_err() {
            self.calibration.set_mut(tips).slack = before;
        }
        result
    }

    /// Waits until a cube is inside and the motors may move, and looks which tips are on them.
    async fn ask_for_a_cube(&mut self) -> Result<(), Halt> {
        let labels = Face::MOTORS.map(|f| capital(&format!("{} tip", side(f))));
        self.list_checks(labels.into_iter().chain(["Slack".into()]));
        self.watch_stops = false;
        let cube = match self.calibration.tips {
            Some(tips) => problem::matching_cube(tips),
            None => "a cube, with robot caps for robot tips and without for standard tips",
        };
        self.say(
            format!("Put in {cube}. Any way round will do. Push the lever in and close the lid."),
            Vec::new(),
        );
        self.until(|o| o.blocked().is_none()).await?;
        self.ask_to_go("Choose Go, or press Start on the machine.").await?;
        match self.angles_now().await {
            Err(Halt::OtherTips(tips)) => self.change_tips(tips),
            result => drop(result?),
        }
        Ok(())
    }

    /// With the cube inside, since only the cube pushes a tip over on its motor, and that is what shows
    /// where the motor stands.
    async fn find_every_square(&mut self, tips: Tips) -> Guided {
        // First roughly, so that no face blocks its neighbors.
        self.jog(Face::U, 0).await?;
        for face in Face::MOTORS {
            let tip = self.tip_of(face).await?;
            self.jog(face, self.microsteps(-tip)).await?;
        }
        for (i, face) in Face::MOTORS.into_iter().enumerate() {
            self.go_on().await?;
            self.say(format!("Bringing the {} tip to square.", side(face)), Vec::new());
            self.center_exactly(face).await?;
            self.send(ToPico::SetSquare { face }).await?;
            self.note_stored(face);
            self.settle(face).await?;
            self.passed(i);
        }
        self.confirm_square().await?;
        let slack = if self.calibration.can_see() {
            self.measure_slack(tips).await?
        } else {
            let usual = self.try_usual_slack().await?;
            format!("{usual} The machine measures it by itself if they don't fit.")
        };
        self.passed(Face::MOTORS.len());
        Ok(format!("All six are square. {slack}"))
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
            let frames: Arc<ReadingFrames> = self.photograph().await?;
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
        // If the cables turn out to be swapped after this, they were so already.
        self.calibration.cables_right &= self.cables.is_settled();
        let [top, lower] = self.calibration.focus;
        Ok(format!(
            "Focus at {:.0} cm for the top camera and {:.0} cm for the lower one.",
            100.0 / top,
            100.0 / lower
        ))
    }

    // 5. Colors

    /// The colors in these pictures of a solved cube, and the cube itself if it can be read with them.
    async fn learn_from(&mut self, frames: &Arc<ReadingFrames>) -> Result<Result<Learned, Unreadable>, Halt> {
        let (reader, frames, vision) = (self.reader.clone(), frames.clone(), self.vision());
        let confidence = self.tuning().min_confidence;
        self.think(move || {
            let learned = reader.learn_colors(&frames, &vision)?;
            let mut watch = reader.watch();
            watch.add(&frames, &learned);
            let Seen::Cube(way) = watch.result() else { return Ok((learned, None)) };
            let cube = reader.read(&frames, &learned, &way, confidence).cube?;
            Ok((learned, Some((way, cube))))
        })
        .await
    }

    /// The same from new pictures with another white balance.
    async fn learn_with(&mut self, balance: [f32; 2]) -> Result<Result<Learned, Unreadable>, Halt> {
        self.calibration.white_balance = balance;
        let (cameras, config) = (self.cameras.clone(), self.camera_config());
        self.during(async move { cameras.configure(config).await }).await??;
        let frames = self.photograph().await?;
        self.learn_from(&frames).await
    }

    /// Learns the colors, and finds the white balance on the way.
    async fn learn_balanced(
        &mut self,
        frames: &Arc<ReadingFrames>,
    ) -> Result<Result<Learned, Unreadable>, Halt> {
        let mut found = self.learn_from(frames).await?;
        // In a light that is far from white, the first try may fail.
        if matches!(found, Err(Unreadable::Unsure | Unreadable::Impossible(_)))
            && let Some(balance) = white::guess(self.calibration.white_balance, frames)
        {
            found = self.learn_with(balance).await?;
        }
        // The white stickers say how to make it better.
        for _ in 0..BALANCED_WITHIN {
            let before = self.calibration.white_balance;
            let Ok((learned, _)) = &found else { break };
            let Some(balance) = white::better(before, learned.references[Face::U.index()]) else { break };
            let next = self.learn_with(balance).await?;
            if next.is_err() {
                self.calibration.white_balance = before;
                self.apply_cameras();
                break;
            }
            found = next;
        }
        Ok(found)
    }

    async fn guide_colors(&mut self) -> Guided {
        let prompt = "Put in a solved cube, any way round. Push the lever in and close the lid.";
        self.choose(prompt, vec![option("ready", "Ready")]).await?;
        self.say("Learning the colors.", Vec::new());
        self.progress(0.3);
        let frames = self.photograph().await?;
        match self.angles_in(&frames).await {
            Err(Halt::OtherTips(tips)) => self.change_tips(tips),
            result => drop(result?),
        }
        let before = self.calibration.white_balance;
        let learned = self.learn_balanced(&frames).await;
        if !matches!(learned, Ok(Ok(_))) {
            // What was learned earlier belongs to that one.
            self.calibration.white_balance = before;
            self.apply_cameras();
        }
        let unsolved = || {
            failed(
                "not_solved",
                "The cube in the machine doesn't look solved.",
                "Put in a solved cube and start again.",
            )
        };
        let (learned, seen) = learned?.map_err(|why| match why {
            Unreadable::TooDark => Halt::Failed(problem::unreadable(why, 1)),
            _ => unsolved(),
        })?;
        if seen.is_some_and(|(_, cube)| !cube.is_solved()) {
            return Err(unsolved());
        }
        self.calibration.vision = learned;
        if let Some((way, cube)) = seen.filter(|_| self.loop_closed()) {
            self.seen_loaded(way);
            self.set_cube(Some(cube));
        }
        Ok("Six colors learned.".into())
    }

    // 6. Speed

    async fn guide_speed(&mut self) -> Guided {
        let tuning = self.tuning();
        let limits = Limits::for_tips(tuning.tips);
        self.watch_stops = false;
        let prompt = format!(
            "Put in {}, any way round. Push the lever in and close the lid.",
            problem::matching_cube(tuning.tips)
        );
        self.say(prompt, Vec::new());
        self.until(|o| o.blocked().is_none()).await?;
        self.ask_to_go("The cube will turn faster and faster. Choose Go, or press Start on the machine.")
            .await?;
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
            self.go_on().await?;
            self.say(format!("Testing {speed:.0} °/s."), Vec::new());
            self.progress(i as f32 / rungs.len() as f32);
            let pace = Pace {
                speed,
                accel: accel_for(speed).clamp(200.0, limits.accel),
                settle_ms: settle_for(speed, tuning.tips),
                slack: tuning.pace().slack,
            };
            match self.is_good_speed(&test, pace, before, tuning.tips).await {
                Ok(true) => good = Some(speed),
                Ok(false) => {
                    self.note(LogLevel::Info, format!("The first miss came at {speed:.0} °/s."));
                    self.find_square().await?;
                    break;
                }
                // It showed what the limit is, so what was good before still counts.
                Err(Halt::Failed(p)) if good.is_some() && p.code == "jam" => {
                    self.note(LogLevel::Warn, p.message);
                    break;
                }
                Err(halt) => return Err(halt),
            }
        }
        let Some(good) = good else {
            return Err(failed(
                "too_fast",
                "The motors miss steps even at the slowest speed.",
                "Check that the motor current is set to 0.75 V and that the cube turns easily by hand.",
            ));
        };
        let speed = (good * 0.7 / 10.0).round() * 10.0;
        let name = match tuning.tips {
            Tips::Claw => MEASURED,
            Tips::Corner => MEASURED_STANDARD,
        };
        let profile = Profile {
            name: name.into(),
            builtin: false,
            speed,
            accel: (accel_for(speed).clamp(200.0, limits.accel) / 100.0).round() * 100.0,
            settle_ms: settle_for(speed, tuning.tips),
            overshoot_deg: 0.0,
            return_deg: 0.0,
        };
        self.watch_stops = false;
        let prompt = format!(
            "The motors were good up to {good:.0} °/s. With a margin, that makes a profile of {speed:.0} °/s, called “{name}”."
        );
        let choices = vec![
            option("use", "Save and use it"),
            option("save", "Only save it"),
            option("discard", "Don't save it"),
        ];
        let choice = self.choose(prompt, choices).await?;
        if choice != "discard" {
            let mut new = Settings { version: self.settings.version + 1, ..self.settings.clone() };
            new.profiles.retain(|p| p.name != name);
            new.profiles.push(profile);
            if choice == "use" {
                new.values.insert("motion.profile".into(), name.into());
            }
            let (reply, saved) = oneshot::channel();
            self.use_settings(new, reply);
            if let Ok(Err(p)) = self.through(saved).await {
                return Err(Halt::Failed(p));
            }
        }
        Ok(format!("Good up to {good:.0} °/s."))
    }

    /// Turns every face there and back, and looks if everything ended where it should.
    async fn is_good_speed(
        &mut self,
        test: &[Step],
        pace: Pace,
        before: Option<Cube>,
        tips: Tips,
    ) -> Result<bool, Halt> {
        // A jammed face can break a finger of a corner tip, so look after each turn.
        let size = if tips == Tips::Corner { 1 } else { test.len() };
        for part in test.chunks(size) {
            let moved = self.perform_steps(part, 0, pace, Vec::new()).await;
            self.motion = None;
            moved?;
            if tips == Tips::Corner && self.check_step(&part[0]).await?.is_some() {
                return Ok(false);
            }
        }
        let (after, angles) = self.look_until_clear(None).await?;
        Ok(after.is_some() && after == before && matches!(judge(&angles, None), Verdict::Fine))
    }
}

fn settle_for(speed: f32, tips: Tips) -> u16 {
    let most = if tips == Tips::Corner { 80.0 } else { 350.0 };
    (43_000.0 / speed).clamp(8.0, most) as u16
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
