//! What each action asks for: a goal, or turns to do literally.

use twist_api::{Action, Calibration, CalibrationStep, Plan, Problem};
use twist_cube::{Cube, Step, Turn, notation::Hold};
use twist_solver::Options;

use crate::brains::Planner;
use crate::orientation::color_name;
use crate::problem::{impossible, problem};
use crate::settings::{Tuning, estimate};

const LONGEST_TEXT: usize = 2000;
const MOST_TURNS: usize = 1000;

#[derive(Clone, Debug)]
pub enum Aim {
    Goal(Cube),
    Turns(Vec<Step>),
    Endurance { rounds: Option<u32>, minutes: Option<u32> },
}

/// An action that has been checked and can run.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub action: Action,
    pub aim: Aim,
    pub note: Option<String>,
}

impl Prepared {
    /// One turn of one face, which is allowed before calibration.
    pub fn is_single_turn(&self) -> bool {
        matches!(&self.aim, Aim::Turns(steps) if steps.len() == 1)
    }
}

pub fn may_run(calibration: &Calibration) -> bool {
    let first = [CalibrationStep::Cutoffs, CalibrationStep::Directions, CalibrationStep::Square];
    first.iter().all(|f| calibration.steps.iter().any(|s| s.step == *f && s.done_at.is_some()))
}

fn turns(text: &str, planner: &dyn Planner) -> Result<(Vec<Turn>, Option<Hold>), Problem> {
    if text.chars().count() > LONGEST_TEXT {
        return Err(problem(
            "too_long",
            "That is too long to read.",
            format!("Use at most {LONGEST_TEXT} letters."),
        ));
    }
    let parsed =
        planner.parse(text).map_err(|e| problem("bad_notation", e.message, "Correct the marked part."))?;
    if parsed.turns.len() > MOST_TURNS {
        return Err(problem("too_long", "That is too many turns.", format!("Use at most {MOST_TURNS}.")));
    }
    Ok((parsed.turns, parsed.hold))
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

pub fn prepare(action: Action, planner: &dyn Planner, tuning: &Tuning) -> Result<Prepared, Problem> {
    let mut note = None;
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
            let goal = Cube::solved().turned(tuning.orientation.motors_for(&typed));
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
            let color = |side| tuning.orientation.color_at(side);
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
    };
    Ok(Prepared { action, aim, note })
}

fn hold_note(up: twist_cube::Face, front: twist_cube::Face) -> String {
    format!(
        "What you typed also turns the whole cube. To see the same result, hold it with {} on top and {} in front.",
        color_name(up),
        color_name(front)
    )
}

pub fn options(tuning: &Tuning, speed: &twist_protocol::Speed) -> Options {
    Options {
        budget: tuning.budget,
        pair_opposite: tuning.pair_opposite,
        speed: speed.speed,
        accel: speed.accel,
        settle: std::time::Duration::from_millis(speed.settle_ms.into()),
    }
}

/// As the web page shows them.
pub fn step_text(steps: &[Step]) -> Vec<Vec<String>> {
    steps.iter().map(|s| s.turns().map(|t| t.to_string()).collect()).collect()
}

pub fn preview(
    prepared: Prepared,
    start: Option<Cube>,
    planner: &dyn Planner,
    tuning: &Tuning,
) -> Result<Plan, Problem> {
    let speed = tuning.speed();
    let options = options(tuning, &speed);
    let plan = |from: &Cube, to: &Cube| {
        planner.plan(from, to, &options).map_err(|e| {
            tracing::error!("planning failed: {e}");
            crate::problem::internal()
        })
    };
    let mut out = Plan {
        action: prepared.action,
        start: start.map(|c| c.to_string()),
        goal: None,
        steps: Vec::new(),
        scramble: None,
        estimated_ms: None,
        note: prepared.note,
    };
    match prepared.aim {
        Aim::Goal(goal) => {
            out.goal = Some(goal.to_string());
            if let Action::Scramble { .. } = out.action {
                let turns = plan(&Cube::solved(), &goal)?.steps;
                let usual =
                    turns.iter().flat_map(|s| s.turns()).map(|t| tuning.orientation.usual_for(t).to_string());
                out.scramble = Some(usual.collect::<Vec<_>>().join(" "));
            }
            if let Some(start) = start {
                let found = plan(&start, &goal)?;
                out.steps = step_text(&found.steps);
                out.estimated_ms = Some(found.time.as_millis() as u32);
            }
        }
        Aim::Turns(steps) => {
            out.goal = start.map(|c| c.turned(steps.iter().flat_map(|s| s.turns())).to_string());
            out.estimated_ms = Some(estimate(&steps, &speed).as_millis() as u32);
            out.steps = step_text(&steps);
        }
        Aim::Endurance { .. } => {}
    }
    Ok(out)
}
