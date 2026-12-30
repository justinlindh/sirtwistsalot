//! What happens in a run: read, plan, turn, check, and again if the result is wrong.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;
use twist_api::{
    Action, CameraId, Clocked, Event, Outcome, Plan, Problem, Reading, RunDetail, RunProgress, RunSummary,
    Settings, Stage, StageTimes, StickerReading,
};
use twist_cube::{Cube, Step};
use twist_protocol::{LogLevel, MAX_STEPS, ToPico};
use twist_solver::{Options, SolveError};
use twist_types::{Activity, Face, Tips};
use twist_vision::{ReadingFrames, Unreadable};

use crate::actions::{self, Aim, Prepared, Repeat, step_text};
use crate::brains::{Angles, Planner};
use crate::calibration::{PROVEN, TipSets};
use crate::handle::lock;
use crate::heal::Cause;
use crate::owner::{Halt, LIGHT_RISE, Motion, Owner};
use crate::pacing::{CLOSE, Schedule, rounded_ms};
use crate::problem::{self, problem};
use crate::settings::{Pace, Tuning, estimate};
use crate::square::{TIP_LIMIT, Verdict, judge};
use crate::tips::{MOST_CHANGES, kinds_at_square};

/// Longer than any picture takes. The Pico turns the lights off by itself after this.
const LIGHTS_FOR_PICTURE: u32 = 5000;
/// Shorter runs prove nothing.
const TURNS_TO_PROVE: u32 = 6;
/// At a speed that is new to these tips, the first steps get a look. If it's too much, that shows before the
/// rest of the run can run into it.
const FIRST_STEPS: usize = 3;
/// Steps between two looks while a tip may be loose. A face turns at most twice in so many.
const FEW_STEPS: usize = 4;
/// A motor that has lost this many turns in at least two tries, and none of another motor's, doesn't turn at
/// all.
const IDLE: usize = 4;
/// How often one face, and all of them together, may be put right in one run. After that something is broken.
const MOST_REPAIRS: u32 = 4;
const MOST_IN_ALL: u32 = 10;

/// What must be put right before a run can go on.
enum Snag {
    /// This tip would block its neighbors.
    Tip(Face),
    /// This face is too far off.
    Face(Face),
    /// Everything is square, but the cube isn't as it should be by now.
    Cube,
}

/// How a run that turns is ended before its last step. The step under way is finished either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Early {
    /// Leave out what is left.
    Skip,
    /// Do what is left as fast as it goes.
    Hurry,
}

/// The time that a run takes which waits to be begun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Armed {
    pub total: Duration,
    /// It can't be as fast as it was asked for.
    pub limited: bool,
}

/// The turns of one try.
struct Turns {
    start: Cube,
    goal: Cube,
    steps: Vec<Step>,
    pace: Pace,
    /// Only for a run with a clock.
    schedule: Option<Schedule>,
    first_look: Option<Arc<ReadingFrames>>,
    /// For everybody to see. `None` if there is nothing to turn.
    plan: Option<Plan>,
}

/// A run that has read the cube, found its turns, and waits to be begun.
pub(crate) struct Waiting {
    rec: Record,
    prepared: Prepared,
    turns: Turns,
    /// The number under which the Pico has them already.
    sent: Option<u32>,
    pub since: Instant,
}

/// Pictures of a cube that is known, given by color.
pub(crate) struct Seen {
    pub frames: Arc<ReadingFrames>,
    pub known: Cube,
}

/// One run as it will be stored.
pub(crate) struct Record {
    pub detail: RunDetail,
    pub began: Instant,
    pub turning: Duration,
    /// When the first step began, for a run with a clock.
    clock: Option<Instant>,
    /// It turned slower than the speed profile, so it says little about that.
    pub gentle: bool,
    /// Something went wrong on the way, even if the run ended well.
    troubled: bool,
    /// How often each face was put right, in `Face::MOTORS` order.
    repairs: [u32; 6],
    /// How many of these were because its motor had lost its place.
    slips: [u32; 6],
    /// Speeds at which motors missed steps.
    pub missed: Vec<f32>,
    /// The first and the last pictures, once the result has proven them right.
    proven: Vec<Seen>,
    pub tuning: Tuning,
    /// As they were when the run began.
    pub settings: Settings,
    sets: TipSets,
}

impl Record {
    /// Counts a repair, and refuses one too many.
    fn repair(&mut self, face: Face) -> Result<(), Halt> {
        self.troubled = true;
        let (before, slips) = (self.repairs[face.motor()], self.slips[face.motor()]);
        if before == MOST_REPAIRS || self.repairs.iter().sum::<u32>() == MOST_IN_ALL {
            let slipping = 2 * slips >= before;
            return Err(Halt::Failed(if slipping {
                problem::motor_slips(face)
            } else {
                problem::loose_tip(face)
            }));
        }
        self.repairs[face.motor()] += 1;
        Ok(())
    }
}

pub(crate) fn ms(time: Duration) -> u32 {
    time.as_millis().min(u128::from(u32::MAX)) as u32
}

pub(crate) fn add(total: &mut Option<u32>, time: Duration) {
    *total = Some(total.unwrap_or(0).saturating_add(ms(time)));
}

fn camera_of(face: Face) -> CameraId {
    match face {
        Face::U | Face::L | Face::B => CameraId::Top,
        Face::D | Face::R | Face::F => CameraId::Lower,
    }
}

impl Owner {
    pub async fn run(&mut self, prepared: Prepared, ask: bool) {
        self.watch_stops = true;
        let summary = match prepared.aim {
            Aim::Endurance { rounds, minutes } => self.endurance(prepared, rounds, minutes, ask).await,
            Aim::Repeat(ref repeat) => self.repeat(&prepared, repeat, ask).await,
            Aim::Hand => self.puppet(prepared, ask).await,
            _ => self.one_run(prepared, None, ask).await,
        };
        self.shared.publish(Event::RunEnded(summary));
    }

    pub fn begin(&mut self, prepared: &Prepared, part_of: Option<i64>) -> Record {
        let rec = self.record(prepared, part_of);
        let started = rec.detail.clone();
        self.writer.write(move |store| store.begin_run(&started));
        rec
    }

    /// A run that isn't stored yet.
    fn record(&mut self, prepared: &Prepared, part_of: Option<i64>) -> Record {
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
                profile: profile_name(&tuning),
                problem: None,
                part_of,
            },
            orientation: None,
            start: None,
            goal: None,
            steps: Vec::new(),
            step_ms: Vec::new(),
            reading: None,
            pictures: Vec::new(),
            settings: self.settings_used(),
            log: Vec::new(),
        };
        Record {
            detail,
            began: Instant::now(),
            turning: Duration::ZERO,
            clock: None,
            gentle: false,
            troubled: false,
            repairs: [0; 6],
            slips: [0; 6],
            missed: Vec::new(),
            proven: Vec::new(),
            tuning,
            settings: self.settings.clone(),
            sets: self.calibration.sets.clone(),
        }
    }

    /// For the history, where the tips matter as much as any setting.
    fn settings_used(&self) -> BTreeMap<String, Value> {
        let mut values = self.settings.values.clone();
        values.insert("tips".into(), json!(self.tips()));
        values
    }

    /// Stores the run, then hands over what happened.
    async fn finish(&mut self, mut rec: Record, result: Result<Option<Problem>, Halt>) -> RunSummary {
        let (outcome, problem) = match result {
            Ok(notice) => (Outcome::Done, notice),
            Err(Halt::Stopped(p)) => (Outcome::Stopped, Some(p)),
            Err(Halt::Failed(p)) if p.code == "wrong_result" => (Outcome::Wrong, Some(p)),
            Err(Halt::Failed(p)) => (Outcome::Failed, Some(p)),
            Err(Halt::Cancelled) => (Outcome::Stopped, Some(problem::stopped_by_user())),
            Err(Halt::Skipped) => (Outcome::Stopped, None),
            Err(Halt::OtherTips(_)) => (Outcome::Failed, Some(problem::tips_unclear())),
        };
        match (&outcome, &problem) {
            (Outcome::Done, None) => self.note(LogLevel::Info, "Done."),
            (Outcome::Done, Some(p)) => self.note(LogLevel::Warn, format!("Done, but: {}", p.message)),
            (_, Some(p)) => self.note(LogLevel::Error, p.message.clone()),
            (_, None) => self.note(LogLevel::Info, "Somebody skipped the rest."),
        }
        let solved = match rec.detail.summary.action {
            Action::Solve | Action::SolveIn { .. } => true,
            Action::Repeat { .. } => rec.detail.goal.as_deref() == Some(&*Cube::solved().to_string()),
            _ => false,
        };
        self.post(ToPico::Activity(match outcome {
            Outcome::Done if solved => Activity::Solved,
            Outcome::Done => Activity::Idle,
            Outcome::Stopped if problem.is_none() => Activity::Idle,
            _ => Activity::Failed,
        }));
        rec.detail.summary.outcome = outcome;
        rec.detail.summary.problem = problem;
        if self.calibration.can_see() {
            // The ring shows the result by now, so nobody waits for this.
            self.follow_colors(std::mem::take(&mut rec.proven)).await;
            self.save_calibration();
        }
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
        ask: bool,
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
            self.light_run(true);
            let round = self.round(&mut rec, ask && done == 0).await;
            self.light_run(false);
            if let Err(halt) = round {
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
    async fn round(&mut self, parent: &mut Record, ask: bool) -> Result<(), Halt> {
        for (action, ask) in [(Action::Scramble { cube: None }, ask), (Action::Solve, false)] {
            let prepared = actions::prepare(action, &*self.planner, &self.way()).map_err(Halt::Failed)?;
            let id = parent.detail.summary.id;
            let run = self.one_run(prepared, Some(id), ask).await;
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

    async fn one_run(&mut self, prepared: Prepared, part_of: Option<i64>, ask: bool) -> RunSummary {
        let mut rec = self.begin(&prepared, part_of);
        if part_of.is_none() {
            self.progress = Some(first_progress(&rec, None));
        }
        self.post(ToPico::Activity(Activity::Reading));
        if part_of.is_none() {
            self.light_run(true);
        }
        let result = match if ask { self.go().await } else { Ok(()) } {
            Ok(()) => self.pipeline(&mut rec, &prepared, None).await,
            Err(halt) => Err(halt),
        };
        if part_of.is_none() {
            self.light_run(false);
        }
        self.conclude(rec, result).await
    }

    /// Brings the cube to somebody's scramble, and then does what they did.
    async fn repeat(&mut self, prepared: &Prepared, repeat: &Repeat, ask: bool) -> RunSummary {
        let mut rec = self.begin(prepared, None);
        self.progress = Some(RunProgress { preparing: true, ..first_progress(&rec, None) });
        self.light_run(true);
        let scramble = Prepared {
            action: Action::SetScramble { text: repeat.text.clone() },
            aim: Aim::Goal(repeat.scramble),
            note: None,
            timed: None,
        };
        let first = self.one_run(scramble, Some(rec.detail.summary.id), ask).await;
        let problem = first.problem.unwrap_or_else(problem::internal);
        let result = match first.outcome {
            Outcome::Done => {
                if let Some(progress) = &mut self.progress {
                    progress.preparing = false;
                }
                // The first half may have learned something, or found other tips.
                (rec.tuning, rec.settings) = (self.tuning(), self.settings.clone());
                rec.detail.settings = self.settings_used();
                rec.detail.summary.profile = profile_name(&rec.tuning);
                rec.sets = self.calibration.sets.clone();
                self.post(ToPico::Activity(Activity::Reading));
                let then = Prepared { aim: repeat.aim(&self.way()), ..prepared.clone() };
                self.pipeline(&mut rec, &then, None).await
            }
            Outcome::Stopped => Err(Halt::Stopped(problem)),
            Outcome::Wrong | Outcome::Failed => Err(Halt::Failed(problem)),
        };
        self.light_run(false);
        self.conclude(rec, result).await
    }

    /// Reads the cube and finds the turns, but leaves it to [`begin_waiting`](Self::begin_waiting) to do them.
    pub async fn arm(&mut self, prepared: Prepared) -> Result<Armed, Problem> {
        self.watch_stops = true;
        let mut rec = self.record(&prepared, None);
        self.post(ToPico::Activity(Activity::Reading));
        self.light_run(true);
        let found = self.get_ready(&mut rec, &prepared).await;
        self.light_run(false);
        self.post(ToPico::Activity(Activity::Idle));
        let (turns, sent) = found.map_err(|halt| match halt {
            Halt::Stopped(p) | Halt::Failed(p) => p,
            Halt::Cancelled | Halt::Skipped => problem::stopped_by_user(),
            Halt::OtherTips(_) => problem::tips_unclear(),
        })?;
        let armed = turns.schedule.as_ref().map_or_else(
            || Armed { total: Duration::ZERO, limited: false },
            |s| Armed { total: s.total, limited: s.to_api().limited },
        );
        self.wait_to_begin(Waiting { rec, prepared, turns, sent, since: Instant::now() }, armed);
        Ok(armed)
    }

    async fn get_ready(
        &mut self,
        rec: &mut Record,
        prepared: &Prepared,
    ) -> Result<(Turns, Option<u32>), Halt> {
        self.go().await?;
        let mut goal = match prepared.aim {
            Aim::Goal(goal) => Some(self.way().load(&goal)),
            _ => None,
        };
        let mut first = self.starting_cube(rec, true).await;
        if let Err(Halt::OtherTips(tips)) = first {
            self.start_over(rec, tips);
            first = self.starting_cube(rec, true).await;
        }
        let turns = self.find_turns(rec, prepared, &mut goal, first?, 0).await?;
        // Unless it has to look on the way, the Pico can have them all now.
        let sent = if self.looks(rec, &turns).0 == 0 && !self.is_uneasy(rec) && !turns.steps.is_empty() {
            let part = &turns.steps[..turns.steps.len().min(MAX_STEPS)];
            let starts = turns.schedule.as_ref().map(|s| s.starts_ms(0, part.len(), Duration::ZERO));
            Some(self.load(part, turns.pace, starts.unwrap_or_default()).await?)
        } else {
            None
        };
        Ok((turns, sent))
    }

    /// Does the turns that were found before.
    /// Its time counts from `since`.
    pub async fn begin_waiting(&mut self, waiting: Waiting, since: Instant) {
        let Waiting { mut rec, prepared, turns, sent, .. } = waiting;
        self.watch_stops = true;
        (self.loaded_run, self.due_since) = (sent, Some(since));
        rec.began = Instant::now();
        rec.detail.summary.started_at = (self.clock)();
        let started = rec.detail.clone();
        self.writer.write(move |store| store.begin_run(&started));
        self.progress = Some(first_progress(&rec, None));
        self.post(ToPico::Activity(Activity::Reading));
        self.light_run(true);
        let result = self.pipeline(&mut rec, &prepared, Some(turns)).await;
        (self.loaded_run, self.due_since) = (None, None);
        self.light_run(false);
        let summary = self.conclude(rec, result).await;
        self.shared.publish(Event::RunEnded(summary));
    }

    /// Learns from a run and stores it.
    pub async fn conclude(&mut self, mut rec: Record, result: Result<Option<Problem>, Halt>) -> RunSummary {
        self.early = None;
        let result = match result {
            Err(Halt::Failed(p)) => Err(Halt::Failed(self.blame_color(p).await)),
            result => result,
        };
        self.learn(&mut rec, &result).await;
        self.finish(rec, result).await
    }

    /// Takes from a run what it says about the tips, their slack and the speed.
    async fn learn(&mut self, rec: &mut Record, result: &Result<Option<Problem>, Halt>) {
        if !self.calibration.can_see() {
            return;
        }
        if !self.seen_tips.sure {
            // It may have been the other tips that did this.
            self.forget_run(rec);
            return;
        }
        let trouble = match result {
            Ok(_) => rec.troubled,
            Err(Halt::Failed(p)) => matches!(&*p.code, "jam" | "loose_tip" | "wrong_result"),
            // Somebody stopped it, which says nothing about the tips.
            Err(_) => false,
        };
        // Slow turns go well at any speed profile, and a miss among them has another reason than the speed.
        let proof = result.is_ok() && !trouble && !rec.gentle && rec.detail.summary.turns >= TURNS_TO_PROVE;
        if rec.gentle {
            rec.missed.clear();
        }
        let set = self.calibration.set_mut(rec.tuning.tips);
        if trouble {
            set.good_runs = 0;
        } else if proof {
            set.uneasy_runs = set.uneasy_runs.saturating_sub(1);
            set.good_runs = (set.good_runs + 1).min(PROVEN);
            set.good_speed = set.good_speed.max(rec.tuning.profile.speed);
        }
        self.adjust_speed(&rec.missed, &rec.tuning, proof);
        if result.is_ok() && rec.detail.summary.turns > 0 && !rec.gentle {
            self.correct_drift().await;
        }
    }

    /// Returns something the user should know, if there is anything.
    /// Without `ready`, the turns have yet to be found.
    async fn pipeline(
        &mut self,
        rec: &mut Record,
        prepared: &Prepared,
        mut ready: Option<Turns>,
    ) -> Result<Option<Problem>, Halt> {
        if !self.calibration.can_see() {
            return self.turn_blind(rec, prepared).await;
        }
        let way = self.way();
        rec.detail.orientation = Some(way.to_api());
        let mut goal = match prepared.aim {
            Aim::Goal(goal) => Some(way.load(&goal)),
            _ => None,
        };
        for _ in 0..MOST_CHANGES {
            match self.with_these_tips(rec, prepared, &mut goal, ready.take()).await {
                Err(Halt::OtherTips(tips)) => self.start_over(rec, tips),
                result => return result,
            }
        }
        self.with_these_tips(rec, prepared, &mut goal, None).await
    }

    /// Other tips were on the motors all the time, so what this run has shown so far was about them.
    pub fn start_over(&mut self, rec: &mut Record, tips: Tips) {
        self.forget_run(rec);
        self.change_tips(tips);
        rec.troubled = false;
        (rec.repairs, rec.slips) = ([0; 6], [0; 6]);
        rec.settings = self.settings.clone();
        rec.detail.settings = self.settings_used();
        rec.tuning = self.tuning();
        rec.detail.summary.profile = profile_name(&rec.tuning);
        rec.sets = self.calibration.sets.clone();
    }

    /// Learns nothing from a run whose tips weren't the ones in use, or may not have been.
    fn forget_run(&mut self, rec: &mut Record) {
        self.calibration.sets = rec.sets.clone();
        rec.missed.clear();
        rec.proven.clear();
    }

    async fn with_these_tips(
        &mut self,
        rec: &mut Record,
        prepared: &Prepared,
        goal: &mut Option<Cube>,
        mut ready: Option<Turns>,
    ) -> Result<Option<Problem>, Halt> {
        let way = self.way();
        // Wrong results, and how often the speed was halved.
        let (mut wrong, mut halved) = (0, 0);
        // A motor whose turns were all missing from the last wrong results, and how many that were.
        let mut idle: Option<(Face, usize)> = None;
        for attempt in 1.. {
            if let Some(p) = &mut self.progress {
                (p.attempt, p.plan, p.steps_done) = (attempt, None, 0);
            }
            rec.troubled |= attempt > 1;
            let turns = match ready.take() {
                Some(turns) => turns,
                None => {
                    self.stage(rec, Stage::Read);
                    let began = Instant::now();
                    let read = self.starting_cube(rec, attempt == 1).await;
                    add(&mut rec.detail.summary.times.read_ms, began.elapsed());
                    self.find_turns(rec, prepared, goal, read?, halved).await?
                }
            };
            if attempt == 1 && rec.detail.start.is_none() {
                rec.detail.start = Some(way.unload(&turns.start).to_string());
                rec.detail.reading = self.reading.clone();
            }
            let (looks, watched) = self.looks(rec, &turns);
            let Turns { start, goal, steps, pace, schedule, first_look, plan } = turns;
            if let Some(progress) = &mut self.progress {
                progress.plan = plan;
            }
            let tuning = rec.tuning.clone();
            if steps.is_empty() {
                rec.detail.summary.times.total_ms = Some(ms(rec.began.elapsed()));
                return Ok(None);
            }
            if attempt == 1 && prepared.timed.as_ref().is_some_and(|t| t.countdown) {
                self.count_down(rec).await?;
            }

            self.stage(rec, Stage::Turn);
            let turned = self.turn(rec, &steps, pace, looks, Some(start), schedule.as_ref()).await;
            if matches!(&turned, Err(Halt::Failed(p)) if p.code == "jam") {
                rec.missed.push(pace.speed);
            }
            let turned = turned?;
            let done = if turned.is_some() { looks.min(steps.len()) } else { steps.len() };
            match turned {
                Some(Snag::Tip(face)) => {
                    let cause = self.put_right(rec, face).await?;
                    if cause == Cause::Slipped {
                        rec.slips[face.motor()] += 1;
                        rec.missed.push(pace.speed);
                    }
                    if cause == Cause::Slipped || rec.repairs.iter().sum::<u32>() > 1 {
                        halved += 1;
                    }
                    continue;
                }
                Some(Snag::Face(face)) => {
                    self.catch_up(rec, face).await?;
                    halved += 1;
                    continue;
                }
                Some(Snag::Cube) => {}
                None => {
                    self.stage(rec, Stage::Check);
                    let began = Instant::now();
                    let seen = self.look_until_clear(Some(rec.detail.summary.id)).await;
                    add(&mut rec.detail.summary.times.check_ms, began.elapsed());
                    let (cube, angles) = seen.map_err(|halt| match halt {
                        Halt::Failed(p) => Halt::Failed(problem(
                            &p.code,
                            format!("The turns are done, but the result couldn't be checked. {}", p.message),
                            p.fix.unwrap_or_default(),
                        )),
                        other => other,
                    })?;
                    let verdict = self.judge_turn(&angles, &steps[steps.len() - 1]);
                    if let Verdict::Jam(face) = verdict {
                        rec.missed.push(pace.speed);
                        return Err(self.jam(face));
                    }
                    if cube == Some(goal) {
                        self.self_test.forget_motors();
                        if !rec.gentle {
                            self.note_angles(
                                &angles,
                                if watched { &steps[steps.len() - 1..] } else { &steps },
                            );
                        }
                        if let Some(clock) = &mut rec.detail.summary.times.clock {
                            // More tries take longer.
                            clock.limited = clock.wanted_ms.is_some_and(|w| clock.ms > w + rounded_ms(CLOSE));
                        }
                        rec.proven = [(first_look, start), (self.last_look(), goal)]
                            .into_iter()
                            .filter_map(|(frames, cube)| {
                                Some(Seen {
                                    frames: frames?,
                                    known: Cube(cube.0.map(|side| way.color_at(side))),
                                })
                            })
                            .collect();
                        if let Verdict::Crooked(face, error) = verdict {
                            // The next run puts it right before it turns anything.
                            rec.troubled = true;
                            let (side, by) = (problem::side(face), error.abs());
                            self.note(LogLevel::Info, format!("The {side} tip stands {by:.1}° from square."));
                        }
                        return Ok(None);
                    }
                }
            }
            self.note(LogLevel::Warn, format!("The result of try {attempt} is wrong."));
            rec.missed.push(pace.speed);
            halved += 1;
            wrong += 1;
            let missed = self.cube.and_then(|cube| idle_motor(&start, &steps[..done], &cube));
            idle = missed.map(|(face, turns)| match idle {
                Some((before, more)) if before == face => (face, turns + more),
                _ => (face, turns),
            });
            if let Some((face, _)) = idle.filter(|(_, turns)| wrong > 1 && *turns >= IDLE) {
                // It isn't the speed, then.
                rec.missed.clear();
                return Err(Halt::Failed(problem::motors_still(&[face])));
            }
            if wrong > tuning.retries {
                break;
            }
        }
        Err(Halt::Failed(problem::wrong_result(wrong)))
    }

    /// Finds the turns of one try, and how to do them.
    async fn find_turns(
        &mut self,
        rec: &mut Record,
        prepared: &Prepared,
        goal: &mut Option<Cube>,
        start: Cube,
        halved: u32,
    ) -> Result<Turns, Halt> {
        let (first_look, way) = (self.last_look(), self.way());
        let literal = match &prepared.aim {
            Aim::Turns(steps) if goal.is_none() => Some(steps.clone()),
            _ => None,
        };
        // The slack may have been measured again in the meantime.
        rec.tuning = Tuning::new(&rec.settings, &self.calibration);
        let tuning = rec.tuning.clone();
        let mut pace = (0..halved).fold(tuning.pace(), |pace, _| pace.halved());
        self.stage(rec, Stage::Plan);
        let began = Instant::now();
        let mut steps = match (literal, &prepared.aim, *goal) {
            (Some(steps), ..) => steps,
            (None, Aim::UpTo { stage, color }, _) => {
                // The quickest way there may lead somewhere else from here.
                *goal = None;
                let (cross, stage) = (way.side_of(*color), *stage);
                self.plan(&tuning, &pace, move |p, o| p.plan_up_to(&start, cross, stage, o)).await?
            }
            (None, _, goal) => {
                let goal = goal.unwrap_or(start);
                self.plan(&tuning, &pace, move |p, o| p.plan(&start, &goal, o)).await?
            }
        };
        let goal = *goal.get_or_insert_with(|| start.turned(steps.iter().flat_map(|step| step.turns())));
        rec.detail.goal = Some(way.unload(&goal).to_string());
        rec.detail.summary.action = actions::handed_over(prepared, &way.unload(&goal), &way);
        if let Some(progress) = self.progress.as_mut().filter(|p| p.id == rec.detail.summary.id) {
            progress.action = rec.detail.summary.action.clone();
        }
        add(&mut rec.detail.summary.times.plan_ms, began.elapsed());
        // Another try is late already, so it goes as fast as it can.
        let (mut schedule, mut written) = (None, Vec::new());
        if let Some(timed) = prepared.timed.as_ref().filter(|_| rec.clock.is_none() && !steps.is_empty()) {
            let arranged = timed.arrange(steps, tuning.tips);
            let found = timed.schedule(&arranged, &pace, tuning.drives());
            rec.gentle |= found.pace.speed < pace.speed;
            pace = found.pace;
            (steps, written, schedule) = (arranged.steps, arranged.written, Some(found));
        }
        let mut plan = None;
        if !steps.is_empty() {
            let ends = (way.unload(&start).to_string(), way.unload(&goal).to_string());
            let time = schedule.as_ref().map_or_else(|| estimate(&steps, &pace), |s| s.total);
            let timing = schedule.as_ref().map(Schedule::to_api);
            plan = Some(Plan { timing, written, ..plan_of(rec, prepared, Some(ends), &steps, time) });
        }
        Ok(Turns { start, goal, steps, pace, schedule, first_look, plan })
    }

    /// How many of the first steps get a look, and whether that is because the tips are new or have just made
    /// trouble.
    fn looks(&self, rec: &Record, turns: &Turns) -> (usize, bool) {
        let set = self.calibration.set(rec.tuning.tips);
        let watched = rec.troubled || set.good_runs < PROVEN;
        let looks = match (watched, turns.pace.speed > set.good_speed) {
            (true, _) => turns.steps.len(),
            (false, true) => FIRST_STEPS,
            (false, false) => 0,
        };
        (looks, watched)
    }

    /// A tip may be loose.
    fn is_uneasy(&self, rec: &Record) -> bool {
        self.calibration.can_see() && self.calibration.set(rec.tuning.tips).uneasy_runs > 0
    }

    /// Counts to the first turn where everybody can see it.
    async fn count_down(&mut self, rec: &Record) -> Result<(), Halt> {
        for left in (1..=3).rev() {
            if let Some(progress) = &mut self.progress {
                progress.countdown = Some(left);
            }
            self.stage(rec, Stage::Countdown);
            self.during(tokio::time::sleep(Duration::from_secs(1))).await?;
        }
        if let Some(progress) = &mut self.progress {
            progress.countdown = None;
        }
        Ok(())
    }

    /// The pictures of the last reading, unless somebody corrected it by hand.
    fn last_look(&self) -> Option<Arc<ReadingFrames>> {
        let corrected = self.reading.as_ref().is_some_and(|r| r.stickers.iter().any(|s| s.corrected));
        lock(&self.shared.frames).clone().filter(|_| !corrected)
    }

    /// Brings a crooked tip back to square.
    async fn put_right(&mut self, rec: &mut Record, face: Face) -> Result<Cause, Halt> {
        rec.repair(face)?;
        self.note(LogLevel::Warn, format!("The {} tip isn't square. Correcting it.", problem::side(face)));
        match self.straighten(face).await {
            Err(Halt::Failed(p)) if matches!(&*p.code, "square_not_found" | "tip_not_seen") => {
                // From here on nobody knows where that motor is, which needs the thorough way.
                self.suspect([face]);
                self.find_square().await?;
                Ok(Cause::Pushed)
            }
            result => result,
        }
    }

    /// Brings a face that fell behind back to square. If that happens again, the slack must have changed.
    async fn catch_up(&mut self, rec: &mut Record, face: Face) -> Result<(), Halt> {
        rec.repair(face)?;
        let side = problem::side(face);
        self.note(LogLevel::Warn, format!("The {side} face fell behind. Finding square again."));
        self.suspect([face]);
        self.find_square().await?;
        if rec.repairs[face.motor()] > 1 {
            self.measure_again(face).await?;
            self.settle(face).await?;
            self.confirm_square().await?;
        }
        Ok(())
    }

    /// Turns without reading, before the cameras are set up.
    async fn turn_blind(&mut self, rec: &mut Record, prepared: &Prepared) -> Result<Option<Problem>, Halt> {
        let Aim::Turns(steps) = &prepared.aim else { return Err(Halt::Failed(problem::cannot_see())) };
        if self.status.is_some_and(|s| !s.square_known) {
            self.find_square().await?;
        }
        let pace = rec.tuning.pace();
        let plan = plan_of(rec, prepared, None, steps, estimate(steps, &pace));
        if let Some(progress) = &mut self.progress {
            progress.plan = Some(plan);
        }
        self.stage(rec, Stage::Turn);
        self.turn(rec, steps, pace, 0, None, None).await?;
        Ok(None)
    }

    pub fn stage(&mut self, rec: &Record, stage: Stage) {
        if let Some(progress) = &mut self.progress {
            progress.stage = stage;
            progress.times = rec.detail.summary.times.clone();
            self.shared.publish(Event::Run(progress.clone()));
        }
    }

    /// The cube before the first turn, with every tip square.
    pub async fn starting_cube(&mut self, rec: &mut Record, first: bool) -> Result<Cube, Halt> {
        let square_known = |o: &Self| o.status.is_none_or(|s| s.square_known);
        if let Some(cube) = self.corrected.take().filter(|_| first && square_known(self)) {
            self.note(LogLevel::Info, "Using the reading that you corrected.");
            return Ok(cube);
        }
        if std::mem::take(&mut self.self_test.cut_off) && square_known(self) {
            // The self-test left a tip off square. Its motor pulls it back.
            self.jog(Face::U, 0).await?;
        }
        let mut looked_for_all = false;
        loop {
            if !square_known(self) {
                self.find_square().await?;
                looked_for_all = true;
            }
            let (cube, angles) = self.look_until_clear(Some(rec.detail.summary.id)).await?;
            let crooked = angles.tips.iter().filter(|t| t.is_none_or(|t| t.abs() > TIP_LIMIT)).count();
            match judge(&angles, None) {
                // They may hold each other, so all of them have to be sorted out together first.
                Verdict::Crooked(..) if crooked > 1 && !looked_for_all => {
                    self.note(LogLevel::Warn, format!("{crooked} tips aren't square. Correcting them."));
                    rec.troubled = true;
                    self.find_square().await?;
                    looked_for_all = true;
                }
                Verdict::Crooked(face, _) => drop(self.put_right(rec, face).await?),
                Verdict::Lost(face) | Verdict::Jam(face) => self.catch_up(rec, face).await?,
                verdict => {
                    if let Verdict::Nudge(face, error) = verdict {
                        self.nudge(face, error).await?;
                    }
                    return cube.ok_or_else(|| Halt::Failed(problem::square_not_found()));
                }
            }
        }
    }

    async fn plan(
        &mut self,
        tuning: &Tuning,
        pace: &Pace,
        find: impl FnOnce(&dyn Planner, &Options) -> Result<twist_solver::Plan, SolveError> + Send + 'static,
    ) -> Result<Vec<Step>, Halt> {
        let (planner, options) = (self.planner.clone(), actions::options(tuning, pace));
        let plan = self.think(move || find(&*planner, &options)).await?;
        plan.map(|p| p.steps).map_err(|e| {
            tracing::error!("planning failed: {e}");
            Halt::Failed(problem::internal())
        })
    }

    /// Sends the turns to the Pico and waits until it has done them all. It looks after each of the first
    /// steps, as many as `looks`, and returns what must be put right before it can go on. Before the rest it
    /// also reads the cube, if it's known how it began, since a motor that lost a half turn stands square.
    /// While a tip may be loose, it goes on looking every few steps.
    ///
    /// With a `schedule`, each step waits for its time. Looks only cost time if there is none left between two
    /// steps.
    async fn turn(
        &mut self,
        rec: &mut Record,
        steps: &[Step],
        pace: Pace,
        looks: usize,
        start: Option<Cube>,
        mut schedule: Option<&Schedule>,
    ) -> Result<Option<Snag>, Halt> {
        let (looks, uneasy) = (looks.min(steps.len()), self.is_uneasy(rec));
        let (mut pace, mut done) = (pace, 0);
        if let Some(start) = start {
            self.remember_run(start, steps.to_vec());
        }
        while done < steps.len() {
            let size = match uneasy {
                _ if done < looks => 1,
                true => FEW_STEPS,
                false => MAX_STEPS,
            };
            let part = &steps[done..steps.len().min(done + size)];
            let passed = rec.clock.map_or(Duration::ZERO, |t| t.elapsed());
            let starts = schedule.map(|s| s.starts_ms(done, part.len(), passed)).unwrap_or_default();
            let result = self.perform_steps(part, done as u32, pace, starts).await;
            let motion = self.motion.take();
            if result.is_err() {
                self.post(ToPico::Stop);
            }
            let mut did = part.len();
            if let Some(m) = motion {
                let before = ms(rec.turning);
                rec.detail.step_ms.extend(m.done_us.iter().map(|us| before + (us / 1000) as u32));
                let turned = m.steps[..m.done_us.len()].iter().map(|s| s.turns().count() as u32);
                rec.detail.summary.turns += turned.sum::<u32>();
                // One that was ended before its first step never started.
                let whole = m.finished && m.started_at.is_some();
                let last = if whole { m.ended_us.saturating_sub(m.started_us) } else { 0 };
                rec.turning += Duration::from_micros(last.max(m.done_us.last().copied().unwrap_or(0)));
                if self.early.is_some() {
                    did = m.done_us.len();
                }
                self.note_clock(rec, &m, &pace, schedule);
            }
            rec.detail.summary.times.turn_ms = Some(ms(rec.turning));
            rec.detail.summary.times.total_ms = Some(ms(rec.began.elapsed()));
            result?;
            done += did;
            match self.early {
                Some(Early::Skip) if done < steps.len() => return Err(Halt::Skipped),
                Some(Early::Hurry) => {
                    (schedule, pace) = (None, rec.tuning.pace());
                    (self.early, self.hurries) = (None, true);
                }
                _ => {}
            }
            if did == 0 || done == steps.len() || (done > looks && !uneasy) {
                continue;
            }
            match self.check_step(&part[did - 1]).await? {
                Some(Verdict::Crooked(face, _)) => return Ok(Some(Snag::Tip(face))),
                Some(Verdict::Lost(face)) => return Ok(Some(Snag::Face(face))),
                _ => {}
            }
            if done == looks
                && let Some(start) = start
            {
                let expected = start.turned(steps[..looks].iter().flat_map(|step| step.turns()));
                if self.look_until_clear(Some(rec.detail.summary.id)).await?.0 != Some(expected) {
                    return Ok(Some(Snag::Cube));
                }
            }
        }
        Ok(None)
    }

    /// Reads the clock at the end of these steps, for a run that has one.
    fn note_clock(&self, rec: &mut Record, motion: &Motion, pace: &Pace, schedule: Option<&Schedule>) {
        let (Some(started_at), true) = (motion.started_at, motion.finished) else { return };
        let old = rec.detail.summary.times.clock;
        if schedule.is_none() && old.is_none() {
            return;
        }
        let due = started_at.checked_sub(motion.late).unwrap_or(started_at);
        let before = started_at - *rec.clock.get_or_insert(due);
        // The Pico knows best how long its part took. Nothing moves in the wait after the last step.
        let here = Duration::from_micros(motion.ended_us.saturating_sub(motion.started_us));
        let total = before + here.saturating_sub(Duration::from_millis(pace.settle_ms.into()));
        let wanted_ms = old.map_or_else(|| schedule.and_then(|s| s.to_api().wanted_ms), |c| c.wanted_ms);
        rec.detail.summary.times.clock = Some(Clocked { ms: rounded_ms(total), wanted_ms, limited: false });
    }

    /// Hands turns to the Pico, and says under which number.
    async fn load(&mut self, steps: &[Step], pace: Pace, starts_ms: Vec<u32>) -> Result<u32, Halt> {
        self.next_pico_run = self.next_pico_run.wrapping_add(1);
        let run = self.next_pico_run;
        let steps = steps.iter().copied().take(MAX_STEPS).collect();
        let starts_ms = starts_ms.into_iter().take(MAX_STEPS).collect();
        self.send(ToPico::LoadRun { run, speed: pace.for_pico(), steps, starts_ms }).await?;
        Ok(run)
    }

    /// The Pico's word is final: this returns well only if it says that the run finished. Each step waits for its
    /// time in `starts_ms`, or for nothing if that is empty.
    pub async fn perform_steps(
        &mut self,
        steps: &[Step],
        offset: u32,
        pace: Pace,
        starts_ms: Vec<u32>,
    ) -> Result<(), Halt> {
        let run = match self.loaded_run.take() {
            Some(run) => run,
            None => self.load(steps, pace, starts_ms).await?,
        };
        self.motion = Some(Motion { offset, ..Motion::new(run, steps.to_vec()) });
        let late_ms =
            self.due_since.take().map_or(0, |t| t.elapsed().as_millis().min(u16::MAX.into()) as u16);
        if let Some(motion) = &mut self.motion {
            motion.late = Duration::from_millis(late_ms.into());
        }
        self.send(ToPico::StartRun { run, late_ms }).await?;
        self.started_moving();
        if self.early.is_some() {
            // Somebody wanted that just before it began.
            self.post(ToPico::EndRun { run });
        }
        while !self.motion.as_ref().is_some_and(|m| m.finished) {
            if let Err(halt) = self.pump().await {
                let cut = self.motion.as_ref().and_then(|m| m.steps.get(m.done_us.len()).copied());
                self.suspect(cut.iter().flat_map(|step| step.turns()).map(|turn| turn.face));
                return Err(halt);
            }
        }
        Ok(())
    }

    // Pictures.

    /// Takes one set of pictures with the lights on.
    pub async fn photograph(&mut self) -> Result<Arc<ReadingFrames>, Halt> {
        self.send(ToPico::Lights { ms: LIGHTS_FOR_PICTURE }).await?;
        if self.lit_since.is_none_or(|t| t.elapsed() < LIGHT_RISE) {
            self.during(tokio::time::sleep(LIGHT_RISE)).await?;
        }
        let cameras = self.cameras.clone();
        let frames = self.during(async move { cameras.read().await }).await;
        self.set_lights();
        let frames = Arc::new(frames??);
        self.last_frames = Some(frames.clone());
        Ok(frames)
    }

    /// Takes one reading, stores it and shows it.
    async fn look(&mut self, run: Option<i64>) -> Result<(Reading, Angles), Halt> {
        let frames = self.photograph().await?;
        let (reader, taken, calibration) = (self.reader.clone(), frames.clone(), self.vision());
        let (confidence, way) = (self.tuning().min_confidence, self.way());
        let angles = {
            let (reader, taken, calibration) = (reader.clone(), taken.clone(), calibration.clone());
            tokio::task::spawn_blocking(move || {
                (reader.angles(&taken, &calibration), kinds_at_square(&*reader, &taken, &calibration))
            })
        };
        let seen = self.think(move || reader.read(&taken, &calibration, &way, confidence)).await?;
        let (angles, kinds) = self.during(angles).await?.map_err(|_| Halt::Failed(problem::internal()))?;
        self.check_tips(&angles, kinds).await?;

        let id = self.next_reading;
        self.next_reading += 1;
        let reading = to_api(&seen, id, (self.clock)(), confidence);
        self.reading = Some(reading.clone());
        self.reading_fresh = true;
        self.corrected = None;
        *lock(&self.shared.frames) = Some(frames.clone());
        self.shared.publish(Event::Reading(reading.clone()));
        if let Ok(cube) = seen.cube {
            self.self_test.sees_well();
            self.remember(cube);
            self.set_cube(Some(cube));
        }
        let stored = reading.clone();
        self.writer.write(move |store| store.save_reading(run, &stored));
        if let Some(run) = run {
            self.picture_writer.write(move |store| store.save_pictures(run, id, &frames));
        }
        Ok((reading, angles))
    }

    /// Reads the cube, with new pictures once if the first ones aren't clear. There is no cube only if
    /// something is so far from square that a face stands between two positions.
    pub async fn look_until_clear(&mut self, run: Option<i64>) -> Result<(Option<Cube>, Angles), Halt> {
        let mut again = true;
        loop {
            let (reading, angles) = self.look(run).await?;
            let cube = reading.cube.as_deref().and_then(|c| c.parse().ok());
            let square = matches!(judge(&angles, None), Verdict::Fine | Verdict::Nudge(..));
            if cube.is_some() || !square {
                return Ok((cube, angles));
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
        let mut result = match self.take_cameras().await {
            Ok(()) => self.look(None).await,
            Err(halt) => Err(halt),
        };
        if let Err(Halt::OtherTips(tips)) = result {
            self.change_tips(tips);
            result = self.look(None).await;
        }
        self.post(ToPico::Activity(Activity::Idle));
        result.map(|(reading, _)| reading).map_err(|halt| match halt {
            Halt::Stopped(p) | Halt::Failed(p) => p,
            Halt::Cancelled => problem::stopped_by_user(),
            Halt::Skipped => problem::stopped_by_user(),
            Halt::OtherTips(_) => problem::tips_unclear(),
        })
    }
}

/// The motor that did none of its turns, if that alone explains the cube, and how many it had.
fn idle_motor(start: &Cube, steps: &[Step], seen: &Cube) -> Option<(Face, usize)> {
    let turns = || steps.iter().flat_map(|step| step.turns());
    let idle = |face: &Face| start.turned(turns().filter(|turn| turn.face != *face)) == *seen;
    let face = Face::MOTORS.into_iter().find(idle)?;
    Some((face, turns().filter(|turn| turn.face == face).count()))
}

fn profile_name(tuning: &Tuning) -> String {
    match tuning.profile.speed {
        speed if speed < tuning.full_speed => format!("{}, held to {speed:.0} °/s", tuning.profile.name),
        _ => tuning.profile.name.clone(),
    }
}

/// Notes the steps, and puts them as the pages show them.
fn plan_of(
    rec: &mut Record,
    prepared: &Prepared,
    ends: Option<(String, String)>,
    steps: &[Step],
    time: Duration,
) -> Plan {
    let steps = step_text(steps);
    let (start, goal) = ends.unzip();
    rec.detail.steps.extend(steps.iter().cloned());
    Plan {
        action: rec.detail.summary.action.clone(),
        start,
        goal,
        steps,
        scramble: None,
        estimated_ms: Some(ms(time)),
        note: prepared.note.clone(),
        timing: None,
        written: Vec::new(),
    }
}

pub(crate) fn first_progress(rec: &Record, round: Option<u32>) -> RunProgress {
    RunProgress {
        id: rec.detail.summary.id,
        action: rec.detail.summary.action.clone(),
        stage: Stage::Read,
        attempt: 1,
        round,
        plan: None,
        steps_done: 0,
        times: StageTimes::default(),
        preparing: false,
        countdown: None,
        puppet: None,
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
