//! What each action asks for: a goal, or turns to do literally.

use std::time::Duration;

use rand::seq::IndexedRandom;
use twist_api::{Action, Handover, Plan, Problem, RepeatPace, SolveStage};
use twist_cube::notation::{Hold, Parsed};
use twist_cube::{Cube, Step, Turn, notation};
use twist_solver::Options;
use twist_types::{Amount, Face};

use crate::brains::Planner;
use crate::orientation::{Orientation, color_name};
use crate::pacing::{LONGEST, Timed};
use crate::problem::{impossible, problem};
use crate::settings::{Pace, Tuning, estimate};

const LONGEST_TEXT: usize = 2000;
const MOST_TURNS: usize = 1000;
const USUAL_TURNS: usize = 19;

#[derive(Clone, Debug)]
pub enum Aim {
    /// The result, for a cube held the usual way.
    Goal(Cube),
    /// Solved this far, with the cross in this color. The cube decides which result is the quickest.
    UpTo {
        stage: SolveStage,
        color: Face,
    },
    /// Turns of the motors.
    Turns(Vec<Step>),
    Endurance {
        rounds: Option<u32>,
        minutes: Option<u32>,
    },
    Repeat(Repeat),
    /// Whatever the cube in somebody's hand does.
    Hand,
}

/// A solve that somebody did. Everything is for a cube held the usual way.
#[derive(Clone, Debug)]
pub struct Repeat {
    pub text: String,
    pub scramble: Cube,
    /// `None` for the machine's own way.
    pub turns: Option<Vec<Turn>>,
}

impl Repeat {
    /// What to do once the cube has its scramble, with the cube lying this way.
    pub fn aim(&self, way: &Orientation) -> Aim {
        let Some(turns) = &self.turns else { return Aim::Goal(Cube::solved()) };
        let turn = |t: &Turn| Step::single(Turn::new(way.side_of(t.face), t.amount));
        Aim::Turns(turns.iter().map(turn).collect())
    }
}

/// An action that has been checked and can run.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub action: Action,
    pub aim: Aim,
    pub note: Option<String>,
    /// Only for a run with a clock.
    pub timed: Option<Timed>,
}

fn turns(text: &str, planner: &dyn Planner) -> Result<(Vec<Turn>, Option<Hold>), Problem> {
    parse(text, planner).map(|p| (p.turns, p.hold))
}

fn mistake(e: notation::NotationError) -> Problem {
    problem("bad_notation", e.message, "Correct the marked part.")
}

fn parse(text: &str, planner: &dyn Planner) -> Result<Parsed, Problem> {
    if text.chars().count() > LONGEST_TEXT {
        return Err(problem(
            "too_long",
            "That is too long to read.",
            format!("Use at most {LONGEST_TEXT} letters."),
        ));
    }
    let parsed = planner.parse(text).map_err(mistake)?;
    if parsed.turns.len() > MOST_TURNS {
        return Err(problem("too_long", "That is too many turns.", format!("Use at most {MOST_TURNS}.")));
    }
    Ok(parsed)
}

fn cube(text: &str, planner: &dyn Planner) -> Result<Cube, Problem> {
    let cube: Cube = text.trim().parse().map_err(|e: twist_cube::ParseCubeError| {
        problem("bad_cube", format!("That isn't a cube: {e}."), "Use 54 letters, in the order U R F D L B.")
    })?;
    planner.check(&cube).map_err(|e| impossible("This cube", e))?;
    Ok(cube)
}

fn in_range(name: &str, value: Option<u32>, most: u32) -> Result<(), Problem> {
    match value {
        Some(n) if n == 0 || n > most => {
            Err(problem("bad_request", format!("{name} can't be {n}."), format!("Use 1 to {most}.")))
        }
        _ => Ok(()),
    }
}

/// A time for a run, stretched by this much.
fn total(ms: Option<u32>, by: f32) -> Result<Option<Duration>, Problem> {
    let minutes = LONGEST.as_secs() / 60;
    match ms {
        Some(ms) if ms == 0 || u128::from(ms) > LONGEST.as_millis() => Err(problem(
            "bad_request",
            "That time can't be right.",
            format!("Use one of up to {minutes} minutes."),
        )),
        ms => Ok(ms.map(|ms| Duration::from_millis(ms.into()).mul_f32(by).min(LONGEST))),
    }
}

fn repeat(
    scramble: &str,
    turns: Option<&str>,
    ms: Option<u32>,
    done_ms: Option<&[u32]>,
    pace: RepeatPace,
    planner: &dyn Planner,
) -> Result<(Repeat, Timed), Problem> {
    let part = |name: &str, text: &str| {
        parse(text, planner).map_err(|p| Problem { message: format!("{name}: {}", p.message), ..p })
    };
    let first = part("Scramble", scramble)?;
    let by = match pace {
        RepeatPace::Real => 1.0,
        RepeatPace::Quarter => 4.0,
        RepeatPace::Double => 0.5,
    };
    let mut timed = Timed { total: total(ms, by)?, countdown: true, ..Timed::default() };
    let turns = match turns {
        None => None,
        Some(turns) => {
            if part("Turns", turns)?.turns.is_empty() {
                return Err(problem("no_turns", "There are no turns to do.", "Type some, such as R U R'."));
            }
            // Read in one go, since the scramble may have turned the whole cube as well.
            let mut all = notation::written(&format!("{scramble}\n{turns}")).map_err(mistake)?;
            timed.written = all.split_off(notation::written(scramble).map_err(mistake)?.len());
            if let Some(done) = done_ms {
                let last = done.last().copied().unwrap_or(0);
                total(Some(last.max(1)), 1.0)?;
                if done.len() != timed.written.len() || !done.is_sorted() {
                    let fix = "Give one for each turn, in order.";
                    return Err(problem("bad_request", "The times of the turns can't be right.", fix));
                }
                // A slow repeat of a long solve is only as slow as a run may be.
                let by = by.min(LONGEST.as_millis() as f32 / last.max(1) as f32);
                timed.done = done.iter().map(|ms| Duration::from_millis((*ms).into()).mul_f32(by)).collect();
            }
            Some(timed.written.iter().flat_map(|w| w.turns.iter().copied()).collect())
        }
    };
    let cube = Cube::solved().turned(first.turns);
    Ok((Repeat { text: scramble.into(), scramble: cube, turns }, timed))
}

/// `way` is how the cube is in the machine now.
pub fn prepare(action: Action, planner: &dyn Planner, way: &Orientation) -> Result<Prepared, Problem> {
    let (mut note, mut timed) = (None, None);
    let (action, aim) = match action {
        Action::Solve => (Action::Solve, Aim::Goal(Cube::solved())),
        Action::Scramble { cube: wanted } => {
            let goal = match wanted {
                Some(text) => cube(&text, planner)?,
                None => planner.random(),
            };
            (Action::Scramble { cube: Some(goal.to_string()) }, Aim::Goal(goal))
        }
        Action::SetScramble { text } => {
            let (typed, hold) = turns(&text, planner)?;
            note = hold.map(|h| hold_note(h.up, h.front));
            let goal = Cube::solved().turned(typed);
            (Action::SetScramble { text }, Aim::Goal(goal))
        }
        Action::SetState { cube: text } => {
            let goal = cube(&text, planner)?;
            (Action::SetState { cube: goal.to_string() }, Aim::Goal(goal))
        }
        Action::Pattern { id } => {
            let found = planner.patterns().into_iter().find(|p| p.id == id);
            let goal =
                found.ok_or_else(|| problem("not_found", "There is no such pattern.", "Reload the page."))?;
            (Action::Pattern { id }, Aim::Goal(goal.cube))
        }
        Action::Turns { text } => {
            let (typed, hold) = turns(&text, planner)?;
            if typed.is_empty() {
                return Err(problem("no_turns", "There are no turns to do.", "Type some, such as R U R'."));
            }
            let color = |side| way.color_at(side);
            note = hold.map(|h| hold_note(color(h.up), color(h.front)));
            (Action::Turns { text }, Aim::Turns(typed.into_iter().map(Step::single).collect()))
        }
        Action::Endurance { rounds, minutes } => {
            in_range("The number of rounds", rounds, 1000)?;
            in_range("The number of minutes", minutes, 1440)?;
            if rounds.is_none() && minutes.is_none() {
                return Err(problem("bad_request", "Endurance needs a limit.", "Enter rounds or minutes."));
            }
            (Action::Endurance { rounds, minutes }, Aim::Endurance { rounds, minutes })
        }
        Action::SolveIn { total_ms } => {
            timed = Some(Timed { total: total(total_ms, 1.0)?, ..Timed::default() });
            (Action::SolveIn { total_ms }, Aim::Goal(Cube::solved()))
        }
        Action::Repeat { name, scramble, turns, turns_by, total_ms, done_ms, pace } => {
            let (aim, clock) =
                repeat(&scramble, turns.as_deref(), total_ms, done_ms.as_deref(), pace, planner)?;
            timed = Some(clock);
            (Action::Repeat { name, scramble, turns, turns_by, total_ms, done_ms, pace }, Aim::Repeat(aim))
        }
        // It begins with `Machine::follow`, which knows the hand.
        Action::Puppet => return Err(crate::problem::no_hand()),
        Action::Practice { set, cases, color, handover: Some(handover) } => {
            let goal = cube(&handover.cube, planner)?;
            (Action::Practice { set, cases, color, handover: Some(handover) }, Aim::Goal(goal))
        }
        Action::Practice { set, cases, color, handover: None } => {
            let (case, held) = planner
                .practice(set, &cases)
                .ok_or_else(|| problem("not_found", "There is no such case.", "Choose the cases again."))?;
            let hold = way.tipped_up(cross(color).opposite());
            let goal = hold.unload(&held);
            let handover = Handover {
                case: twist_practice::title(set, case),
                cube: goal.to_string(),
                hold: hold.to_api(),
            };
            (Action::Practice { set, cases, color, handover: Some(handover) }, Aim::Goal(goal))
        }
        Action::SolveUpTo { stage, color, .. } => {
            let cross = cross(color);
            (Action::SolveUpTo { stage, color, handover: None }, Aim::UpTo { stage, color: cross })
        }
    };
    Ok(Prepared { action, aim, note, timed })
}

/// The action with what it leaves for a person, now that the result is known, the usual way.
pub fn handed_over(prepared: &Prepared, goal: &Cube, way: &Orientation) -> Action {
    match (&prepared.action, &prepared.aim) {
        (Action::SolveUpTo { stage, color, .. }, Aim::UpTo { color: cross, .. }) => {
            let handover = Handover {
                case: twist_practice::title_after(*stage).into(),
                cube: goal.to_string(),
                hold: way.tipped_up(cross.opposite()).to_api(),
            };
            Action::SolveUpTo { stage: *stage, color: *color, handover: Some(handover) }
        }
        (action, _) => action.clone(),
    }
}

/// The chosen color, or any.
fn cross(color: Option<Face>) -> Face {
    color.or_else(|| Face::ALL.choose(&mut rand::rng()).copied()).unwrap_or(Face::U)
}

fn hold_note(up: Face, front: Face) -> String {
    format!(
        "What you typed also turns the whole cube. To see the same result, hold it with {} on top and {} in front.",
        color_name(up),
        color_name(front)
    )
}

pub fn options(tuning: &Tuning, pace: &Pace) -> Options {
    Options {
        budget: tuning.budget,
        pair_opposite: tuning.pair_opposite,
        speed: pace.speed,
        accel: pace.accel,
        settle: std::time::Duration::from_millis(pace.settle_ms.into()),
    }
}

/// As the web page shows them.
pub fn step_text(steps: &[Step]) -> Vec<Vec<String>> {
    steps.iter().map(|s| s.turns().map(|t| t.to_string()).collect()).collect()
}

/// `start` is relative to the machine.
pub fn preview(
    prepared: Prepared,
    start: Option<Cube>,
    way: &Orientation,
    planner: &dyn Planner,
    tuning: &Tuning,
) -> Result<Plan, Problem> {
    let pace = tuning.pace();
    let options = options(tuning, &pace);
    let checked = |plan: Result<twist_solver::Plan, twist_solver::SolveError>| {
        plan.map_err(|e| {
            tracing::error!("planning failed: {e}");
            crate::problem::internal()
        })
    };
    let plan = |from: &Cube, to: &Cube| checked(planner.plan(from, to, &options));
    let mut out = Plan {
        action: prepared.action.clone(),
        start: start.map(|c| way.unload(&c).to_string()),
        goal: None,
        steps: Vec::new(),
        scramble: None,
        estimated_ms: None,
        note: prepared.note.clone(),
        timing: None,
        written: Vec::new(),
    };
    let clock = |out: &mut Plan, steps: Vec<Step>| {
        let Some(timed) = &prepared.timed else { return steps };
        let arranged = timed.arrange(steps, tuning.tips);
        let timing = timed.schedule(&arranged, &pace, tuning.drives()).to_api();
        out.estimated_ms = Some(timing.total_ms);
        (out.timing, out.written) = (Some(timing), arranged.written);
        arranged.steps
    };
    match prepared.aim {
        Aim::UpTo { stage, color } => {
            if let Some(start) = start {
                let steps = checked(planner.plan_up_to(&start, way.side_of(color), stage, &options))?.steps;
                let goal = way.unload(&start.turned(steps.iter().flat_map(|s| s.turns())));
                out.action = handed_over(&prepared, &goal, way);
                out.goal = Some(goal.to_string());
                out.estimated_ms = Some(estimate(&steps, &pace).as_millis() as u32);
                out.steps = step_text(&steps);
            }
        }
        Aim::Goal(goal) => {
            out.goal = Some(goal.to_string());
            if let Action::Scramble { .. } = out.action {
                let turns = plan(&Cube::solved(), &goal)?.steps;
                let usual = turns.iter().flat_map(|s| s.turns()).map(|t| t.to_string());
                out.scramble = Some(usual.collect::<Vec<_>>().join(" "));
            }
            if let Some(start) = start {
                let steps = plan(&start, &way.load(&goal))?.steps;
                out.estimated_ms = Some(estimate(&steps, &pace).as_millis() as u32);
                let steps = clock(&mut out, steps);
                out.steps = step_text(&steps);
            }
        }
        Aim::Repeat(repeat) => {
            let start = way.load(&repeat.scramble);
            let steps = match repeat.aim(way) {
                Aim::Turns(steps) => steps,
                _ => plan(&start, &way.load(&Cube::solved()))?.steps,
            };
            let goal = start.turned(steps.iter().flat_map(|s| s.turns()));
            (out.start, out.goal) = (Some(repeat.scramble.to_string()), Some(way.unload(&goal).to_string()));
            let steps = clock(&mut out, steps);
            out.steps = step_text(&steps);
        }
        Aim::Turns(steps) => {
            let turned = |c: Cube| way.unload(&c.turned(steps.iter().flat_map(|s| s.turns())));
            out.goal = start.map(|c| turned(c).to_string());
            out.estimated_ms = Some(estimate(&steps, &pace).as_millis() as u32);
            out.steps = step_text(&steps);
        }
        Aim::Endurance { .. } | Aim::Hand => {}
    }
    Ok(out)
}

/// About how long a scrambled cube takes with these settings, from the first turn to the end of the last.
pub fn usual_solve(tuning: &Tuning) -> Duration {
    // The solver needs about this many turns, a third of them half ones.
    let turn =
        |i: usize| Turn::new(Face::ALL[i % 6], if i.is_multiple_of(3) { Amount::Half } else { Amount::Cw });
    let steps: Vec<Step> = (0..USUAL_TURNS).map(|i| Step::single(turn(i))).collect();
    let pace = tuning.pace();
    estimate(&steps, &pace).saturating_sub(Duration::from_millis(pace.settle_ms.into()))
}
