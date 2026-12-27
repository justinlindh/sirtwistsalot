//! What happens in a run: read, plan, turn, check, and again if the result is wrong.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;
use twist_api::{
    Action, CameraId, Event, Outcome, Plan, Problem, Reading, RunDetail, RunProgress, RunSummary, Stage,
    StageTimes, StickerReading,
};
use twist_cube::{Cube, Step};
use twist_protocol::{LogLevel, MAX_STEPS, Speed, ToPico};
use twist_types::{Activity, Face};
use twist_vision::{ReadingFrames, Unreadable};

use crate::actions::{self, Aim, Prepared, step_text};
use crate::handle::lock;
use crate::owner::{Halt, Motion, Owner};
use crate::problem::{self, problem};
use crate::settings::{Tuning, estimate};

/// The ring blinks this long before a run from the web page moves anything.
const WARNING: Duration = Duration::from_secs(1);
/// Longer than any picture takes. The Pico turns the lights off by itself after this.
const LIGHTS_FOR_PICTURE: u32 = 5000;
/// A tip further from square than this can't be trusted to turn its face cleanly.
pub(crate) const TIP_TOLERANCE: f32 = 3.0;

pub(crate) type TipErrors = [Option<f32>; 6];

/// One run as it will be stored.
struct Record {
    detail: RunDetail,
    began: Instant,
    /// Nothing may move before this.
    not_before: Option<Instant>,
    turning: Duration,
    tuning: Tuning,
}

fn ms(time: Duration) -> u32 {
    time.as_millis().min(u128::from(u32::MAX)) as u32
}

fn add(total: &mut Option<u32>, time: Duration) {
    *total = Some(total.unwrap_or(0).saturating_add(ms(time)));
}

/// The first tip that stands too far from square, and by how much.
pub(crate) fn crooked(errors: &TipErrors) -> Option<(Face, f32)> {
    let known = Face::MOTORS.into_iter().zip(errors).filter_map(|(f, e)| e.map(|e| (f, e)));
    known.filter(|(_, e)| e.abs() > TIP_TOLERANCE).max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
}

fn camera_of(face: Face) -> CameraId {
    match face {
        Face::U | Face::L | Face::B => CameraId::Top,
        Face::D | Face::R | Face::F => CameraId::Lower,
    }
}

impl Owner {
    pub async fn run(&mut self, prepared: Prepared, web: bool) {
        self.watch_stops = true;
        let summary = match prepared.aim {
            Aim::Endurance { rounds, minutes } => self.endurance(prepared, rounds, minutes, web).await,
            _ => self.one_run(prepared, None, web).await,
        };
        self.shared.publish(Event::RunEnded(summary));
    }

    fn begin(&mut self, prepared: &Prepared, part_of: Option<i64>) -> Record {
        let tuning = self.tuning();
        let id = self.next_run;
        self.next_run += 1;
        let detail = RunDetail {
            summary: RunSummary {
                id,
                started_at: (self.clock)(),
                action: prepared.action.clone(),
                outcome: Outcome::Failed,
                turns: 0,
                times: StageTimes::default(),
                profile: tuning.profile.name.clone(),
                problem: None,
                part_of,
            },
            start: None,
            goal: None,
            steps: Vec::new(),
            step_ms: Vec::new(),
            reading: None,
            pictures: Vec::new(),
            settings: self.settings.values.clone(),
            log: Vec::new(),
        };
        let started = detail.clone();
        self.writer.write(move |store| store.begin_run(&started));
        Record { detail, began: Instant::now(), not_before: None, turning: Duration::ZERO, tuning }
    }

    /// Stores the run, then hands over what happened.
    async fn finish(&mut self, mut rec: Record, result: Result<Option<Problem>, Halt>) -> RunSummary {
        let (outcome, problem) = match result {
            Ok(notice) => (Outcome::Done, notice),
            Err(Halt::Stopped(p)) => (Outcome::Stopped, Some(p)),
            Err(Halt::Failed(p)) if p.code == "wrong_result" => (Outcome::Wrong, Some(p)),
            Err(Halt::Failed(p)) => (Outcome::Failed, Some(p)),
            Err(Halt::Cancelled) => (Outcome::Stopped, Some(problem::stopped_by_user())),
        };
        match (&outcome, &problem) {
            (Outcome::Done, None) => self.note(LogLevel::Info, "Done."),
            (Outcome::Done, Some(p)) => self.note(LogLevel::Warn, format!("Done, but: {}", p.message)),
            (_, Some(p)) => self.note(LogLevel::Error, p.message.clone()),
            (_, None) => {}
        }
        let solved = matches!(rec.detail.summary.action, Action::Solve);
        self.post(ToPico::Activity(match outcome {
            Outcome::Done if solved => Activity::Solved,
            Outcome::Done => Activity::Idle,
            _ => Activity::Failed,
        }));
        rec.detail.summary.outcome = outcome;
        rec.detail.summary.problem = problem;
        rec.detail.log = std::mem::take(&mut self.log);
        let (summary, keep) = (rec.detail.summary.clone(), rec.tuning.keep);
        let written = self.writer.write(move |store| store.finish_run(&rec.detail));
        self.picture_writer.write(move |store| store.prune_pictures(keep));
        let _ = self.through(written).await;
        summary
    }

    async fn endurance(
        &mut self,
        prepared: Prepared,
        rounds: Option<u32>,
        minutes: Option<u32>,
        web: bool,
    ) -> RunSummary {
        let mut rec = self.begin(&prepared, None);
        self.progress = Some(first_progress(&rec, Some(1)));
        let until = minutes.map(|m| rec.began + Duration::from_secs(u64::from(m) * 60));
        let mut done = 0;
        let result = loop {
            if rounds.is_some_and(|n| done >= n) || until.is_some_and(|t| done > 0 && Instant::now() >= t) {
                break Ok(());
            }
            if let Some(p) = &mut self.progress {
                p.round = Some(done + 1);
            }
            if let Err(halt) = self.round(&mut rec, web || done > 0).await {
                break Err(halt);
            }
            done += 1;
            if rounds.is_none_or(|n| done < n) {
                self.stage(&rec, Stage::Rest);
                if let Err(halt) = self.during(tokio::time::sleep(rec.tuning.rest)).await {
                    break Err(halt);
                }
            }
        };
        rec.detail.summary.times.total_ms = Some(ms(rec.began.elapsed()));
        let result = result.map(|()| {
            let rounds = if done == 1 { "one round".to_string() } else { format!("{done} rounds") };
            Some(problem(
                "heat_check",
                format!("Endurance finished {rounds} without a mistake."),
                "Do the heat check now: open the lid and feel the motors and drivers.",
            ))
        });
        // The children have already filled the log.
        self.finish(rec, result).await
    }

    /// Scrambles and solves once, as two runs of their own.
    async fn round(&mut self, parent: &mut Record, warn: bool) -> Result<(), Halt> {
        for (action, warn) in [(Action::Scramble { cube: None }, warn), (Action::Solve, true)] {
            let prepared = actions::prepare(action, &*self.planner, &parent.tuning).map_err(Halt::Failed)?;
            let id = parent.detail.summary.id;
            let run = self.one_run(prepared, Some(id), warn).await;
            parent.detail.summary.turns += run.turns;
            let problem = run.problem.unwrap_or_else(problem::internal);
            match run.outcome {
                Outcome::Done => {}
                Outcome::Stopped => return Err(Halt::Stopped(problem)),
                Outcome::Wrong | Outcome::Failed => return Err(Halt::Failed(problem)),
            }
        }
        Ok(())
    }

    async fn one_run(&mut self, prepared: Prepared, part_of: Option<i64>, warn: bool) -> RunSummary {
        let mut rec = self.begin(&prepared, part_of);
        if part_of.is_none() {
            self.progress = Some(first_progress(&rec, None));
        }
        if warn {
            self.post(ToPico::Activity(Activity::AboutToMove));
            rec.not_before = Some(Instant::now() + WARNING);
        } else {
            self.post(ToPico::Activity(Activity::Reading));
        }
        let result = self.pipeline(&mut rec, &prepared).await;
        self.finish(rec, result).await
    }

    /// Returns something the user should know, if there is anything.
    async fn pipeline(&mut self, rec: &mut Record, prepared: &Prepared) -> Result<Option<Problem>, Halt> {
        let tuning = rec.tuning.clone();
        if !self.calibration.can_see() {
            return self.turn_blind(rec, prepared).await;
        }
        let mut goal = match prepared.aim {
            Aim::Goal(goal) => Some(goal),
            _ => None,
        };
        let attempts = tuning.retries + 1;
        for attempt in 1..=attempts {
            if let Some(p) = &mut self.progress {
                (p.attempt, p.plan, p.steps_done) = (attempt, None, 0);
            }
            self.stage(rec, Stage::Read);
            let began = Instant::now();
            let read = self.starting_cube(rec, attempt == 1).await;
            add(&mut rec.detail.summary.times.read_ms, began.elapsed());
            let start = read?;
            if attempt == 1 {
                rec.detail.start = Some(start.to_string());
                rec.detail.reading = self.reading.clone();
            }

            let literal = match &prepared.aim {
                Aim::Turns(steps) if attempt == 1 => Some(steps.clone()),
                _ => None,
            };
            let goal = *goal
                .get_or_insert_with(|| start.turned(literal.iter().flatten().flat_map(|step| step.turns())));
            rec.detail.goal = Some(goal.to_string());

            let speed = if attempt == 1 { tuning.speed() } else { tuning.half_speed() };
            self.stage(rec, Stage::Plan);
            let began = Instant::now();
            let (steps, time) = match literal {
                Some(steps) => {
                    let time = estimate(&steps, &speed);
                    (steps, time)
                }
                None => self.plan(start, goal, &tuning, &speed).await?,
            };
            add(&mut rec.detail.summary.times.plan_ms, began.elapsed());
            if steps.is_empty() {
                rec.detail.summary.times.total_ms = Some(ms(rec.began.elapsed()));
                return Ok(None);
            }
            self.show_plan(rec, prepared, Some(start), Some(goal), &steps, time);

            self.stage(rec, Stage::Turn);
            self.turn(rec, &steps, speed).await?;

            self.stage(rec, Stage::Check);
            let began = Instant::now();
            let seen = self.look_until_clear(Some(rec.detail.summary.id)).await;
            add(&mut rec.detail.summary.times.check_ms, began.elapsed());
            let (cube, tips) = seen.map_err(|halt| match halt {
                Halt::Failed(p) => Halt::Failed(problem(
                    &p.code,
                    format!("The turns are done, but the result couldn't be checked. {}", p.message),
                    p.fix.unwrap_or_default(),
                )),
                other => other,
            })?;
            if cube == Some(goal) {
                return Ok(crooked(&tips).map(|(face, error)| {
                    problem(
                        "tip_not_square",
                        format!(
                            "The cube is right, but the {} tip stopped {:.0}° away from square.",
                            problem::side(face),
                            error.abs()
                        ),
                        "Choose a slower speed. If it happens there too, check that the tip sits tight.",
                    )
                }));
            }
            self.note(LogLevel::Warn, format!("The result of try {attempt} is wrong."));
        }
        Err(Halt::Failed(problem::wrong_result(attempts)))
    }

    /// Turns without reading, before the cameras are set up.
    async fn turn_blind(&mut self, rec: &mut Record, prepared: &Prepared) -> Result<Option<Problem>, Halt> {
        let Aim::Turns(steps) = &prepared.aim else { return Err(Halt::Failed(problem::cannot_see())) };
        if self.status.is_some_and(|s| !s.square_known) {
            self.find_square().await?;
        }
        let speed = rec.tuning.speed();
        self.show_plan(rec, prepared, None, None, steps, estimate(steps, &speed));
        self.stage(rec, Stage::Turn);
        self.turn(rec, steps, speed).await?;
        Ok(None)
    }

    fn show_plan(
        &mut self,
        rec: &mut Record,
        prepared: &Prepared,
        start: Option<Cube>,
        goal: Option<Cube>,
        steps: &[Step],
        time: Duration,
    ) {
        let text = step_text(steps);
        rec.detail.steps.extend(text.iter().cloned());
        let plan = Plan {
            action: prepared.action.clone(),
            start: start.map(|c| c.to_string()),
            goal: goal.map(|c| c.to_string()),
            steps: text,
            scramble: None,
            estimated_ms: Some(ms(time)),
            note: prepared.note.clone(),
        };
        if let Some(progress) = &mut self.progress {
            progress.plan = Some(plan);
        }
    }

    fn stage(&mut self, rec: &Record, stage: Stage) {
        if let Some(progress) = &mut self.progress {
            progress.stage = stage;
            progress.times = rec.detail.summary.times.clone();
            self.shared.publish(Event::Run(progress.clone()));
        }
    }

    /// The cube before the first turn, with every tip square.
    async fn starting_cube(&mut self, rec: &Record, first: bool) -> Result<Cube, Halt> {
        let square_known = self.status.is_none_or(|s| s.square_known);
        if let Some(cube) = self.corrected.take().filter(|_| first && square_known) {
            self.note(LogLevel::Info, "Using the reading that you corrected.");
            return Ok(cube);
        }
        if !square_known {
            self.note(LogLevel::Info, "Looking for square after the last stop.");
            self.find_square().await?;
        }
        let run = Some(rec.detail.summary.id);
        let (cube, tips) = self.look_until_clear(run).await?;
        let cube = match crooked(&tips) {
            None => cube,
            Some((face, error)) => {
                let side = problem::side(face);
                self.note(
                    LogLevel::Warn,
                    format!("The {side} tip stands {error:.1}° from square. Correcting it."),
                );
                self.find_square().await?;
                self.look_until_clear(run).await?.0
            }
        };
        cube.ok_or_else(|| Halt::Failed(problem::square_not_found()))
    }

    async fn plan(
        &mut self,
        start: Cube,
        goal: Cube,
        tuning: &Tuning,
        speed: &Speed,
    ) -> Result<(Vec<Step>, Duration), Halt> {
        let (planner, options) = (self.planner.clone(), actions::options(tuning, speed));
        let plan = self.think(move || planner.plan(&start, &goal, &options)).await?;
        let plan = plan.map_err(|e| {
            tracing::error!("planning failed: {e}");
            Halt::Failed(problem::internal())
        })?;
        Ok((plan.steps, plan.time))
    }

    /// Sends the turns to the Pico and waits until it has done them all.
    async fn turn(&mut self, rec: &mut Record, steps: &[Step], speed: Speed) -> Result<(), Halt> {
        if let Some(until) = rec.not_before.take() {
            self.during(tokio::time::sleep_until(until)).await?;
        }
        self.post(ToPico::Activity(Activity::Reading));
        for (n, part) in steps.chunks(MAX_STEPS).enumerate() {
            let result = self.perform_steps(part, (n * MAX_STEPS) as u32, speed).await;
            let motion = self.motion.take();
            if result.is_err() {
                self.post(ToPico::Stop);
            }
            if let Some(m) = motion {
                let before = ms(rec.turning);
                rec.detail.step_ms.extend(m.done_us.iter().map(|us| before + (us / 1000) as u32));
                let turned = m.steps[..m.done_us.len()].iter().map(|s| s.turns().count() as u32);
                rec.detail.summary.turns += turned.sum::<u32>();
                let last = if m.finished { m.ended_us.saturating_sub(m.started_us) } else { 0 };
                rec.turning += Duration::from_micros(last.max(m.done_us.last().copied().unwrap_or(0)));
            }
            rec.detail.summary.times.turn_ms = Some(ms(rec.turning));
            rec.detail.summary.times.total_ms = Some(ms(rec.began.elapsed()));
            result?;
        }
        Ok(())
    }

    /// The Pico's word is final: this returns well only if it says that the run finished.
    pub async fn perform_steps(&mut self, steps: &[Step], offset: u32, speed: Speed) -> Result<(), Halt> {
        self.next_pico_run = self.next_pico_run.wrapping_add(1);
        let run = self.next_pico_run;
        self.motion = Some(Motion {
            pico_run: run,
            steps: steps.to_vec(),
            offset,
            accepted: false,
            finished: false,
            started_us: 0,
            done_us: Vec::new(),
            ended_us: 0,
        });
        let steps = steps.iter().copied().take(MAX_STEPS).collect();
        self.send(ToPico::LoadRun { run, speed, steps }).await?;
        self.send(ToPico::StartRun { run }).await?;
        self.started_moving();
        while !self.motion.as_ref().is_some_and(|m| m.finished) {
            self.pump().await?;
        }
        Ok(())
    }

    // Pictures.

    /// Takes one set of pictures with the lights on.
    pub async fn photograph(&mut self) -> Result<Arc<ReadingFrames>, Halt> {
        self.send(ToPico::Lights { ms: LIGHTS_FOR_PICTURE }).await?;
        let cameras = self.cameras.clone();
        let frames = self.during(async move { cameras.read().await }).await;
        self.set_lights();
        Ok(Arc::new(frames??))
    }

    pub async fn tip_errors(&mut self, frames: &Arc<ReadingFrames>) -> Result<TipErrors, Halt> {
        let (reader, frames, calibration) = (self.reader.clone(), frames.clone(), self.vision());
        self.think(move || reader.tip_errors(&frames, &calibration)).await
    }

    /// Takes one reading, stores it and shows it.
    async fn look(&mut self, run: Option<i64>) -> Result<(Reading, TipErrors), Halt> {
        let frames = self.photograph().await?;
        let (reader, taken, calibration) = (self.reader.clone(), frames.clone(), self.vision());
        let confidence = self.tuning().min_confidence;
        let tips = {
            let (reader, taken, calibration) = (reader.clone(), taken.clone(), calibration.clone());
            tokio::task::spawn_blocking(move || reader.tip_errors(&taken, &calibration))
        };
        let seen = self.think(move || reader.read(&taken, &calibration, confidence)).await?;
        let tips = self.during(tips).await?.map_err(|_| Halt::Failed(problem::internal()))?;

        let id = self.next_reading;
        self.next_reading += 1;
        let reading = to_api(&seen, id, (self.clock)(), confidence);
        self.reading = Some(reading.clone());
        self.reading_fresh = true;
        self.corrected = None;
        *lock(&self.shared.frames) = Some(frames.clone());
        self.shared.publish(Event::Reading(reading.clone()));
        if let Ok(cube) = seen.cube {
            self.set_cube(Some(cube));
        }
        let stored = reading.clone();
        self.writer.write(move |store| store.save_reading(run, &stored));
        if let Some(run) = run {
            self.picture_writer.write(move |store| store.save_pictures(run, id, &frames));
        }
        Ok((reading, tips))
    }

    /// Reads the cube, with new pictures once if the first ones aren't clear. There is no cube only if
    /// a tip is so far from square that its face stands between two positions.
    pub async fn look_until_clear(&mut self, run: Option<i64>) -> Result<(Option<Cube>, TipErrors), Halt> {
        let mut again = true;
        loop {
            let (reading, tips) = self.look(run).await?;
            let cube = reading.cube.as_deref().and_then(|c| c.parse().ok());
            if cube.is_some() || crooked(&tips).is_some() {
                return Ok((cube, tips));
            }
            if !std::mem::take(&mut again) {
                return Err(Halt::Failed(reading.problem.unwrap_or_else(problem::internal)));
            }
            self.note(LogLevel::Warn, "The pictures weren't clear. Taking new ones.");
        }
    }

    /// Reads for the web page. An unclear reading is an answer too, since it can be corrected.
    pub async fn read_only(&mut self) -> Result<Reading, Problem> {
        self.post(ToPico::Activity(Activity::Reading));
        let result = self.look(None).await;
        self.post(ToPico::Activity(Activity::Idle));
        result.map(|(reading, _)| reading).map_err(|halt| match halt {
            Halt::Stopped(p) | Halt::Failed(p) => p,
            Halt::Cancelled => problem::stopped_by_user(),
        })
    }
}

fn first_progress(rec: &Record, round: Option<u32>) -> RunProgress {
    RunProgress {
        id: rec.detail.summary.id,
        action: rec.detail.summary.action.clone(),
        stage: Stage::Read,
        attempt: 1,
        round,
        plan: None,
        steps_done: 0,
        times: StageTimes::default(),
    }
}

fn to_api(seen: &twist_vision::Reading, id: i64, at: i64, min_confidence: f32) -> Reading {
    let stickers: Vec<StickerReading> = seen
        .stickers
        .iter()
        .enumerate()
        .map(|(i, s)| StickerReading {
            color: s.color,
            rgb: s.rgb,
            distances: s.distances,
            confidence: s.confidence,
            hidden: s.hidden,
            corrected: false,
            camera: camera_of(Face::ALL[(i / 9).min(5)]),
            outline: s.outline,
        })
        .collect();
    let doubtful = stickers.iter().filter(|s| s.color.is_none() || s.confidence < min_confidence).count();
    let problem = seen.cube.as_ref().err().map(|why| match why {
        Unreadable::Unsure => problem::unreadable(*why, doubtful.max(1)),
        _ => problem::unreadable(*why, doubtful),
    });
    Reading { id, at, stickers, cube: seen.cube.as_ref().ok().map(|c| c.to_string()), problem }
}
