//! Finds the quickest turns from one cube to another.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use twist_cube::{Amount, Cube, Face, Step, Turn};

mod part;
mod search;
mod state;
mod tables;

use part::PartTables;
use search::Costs;
use state::{State, Symmetry};
use tables::Tables;

pub use part::Stage;

pub struct Solver {
    tables: Tables,
    /// For stopping on the way. Made in the background, since nothing needs them right at the start.
    parts: Arc<OnceLock<PartTables>>,
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Search this long for something quicker. The first solution is returned even if it takes longer.
    pub budget: Duration,
    /// Turn opposite faces together where possible.
    pub pair_opposite: bool,
    /// Degrees per second, and per second squared. Solutions are ranked by their time at this speed.
    pub speed: f32,
    pub accel: f32,
    pub settle: Duration,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// Estimated time from the first movement to standing still.
    pub time: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum SolveError {
    #[error("the starting cube is impossible: {0}")]
    Start(twist_cube::check::Impossible),
    #[error("the goal is impossible: {0}")]
    Goal(twist_cube::check::Impossible),
}

impl Solver {
    /// Reads the search tables from `dir`, and creates them there if they are missing.
    ///
    /// Reading takes a moment. Creating them can take a minute on a small computer.
    pub fn load(dir: &Path) -> std::io::Result<Self> {
        let solver = Solver { tables: Tables::load(dir)?, parts: Arc::default() };
        let parts = solver.parts.clone();
        // Without a thread to spare, whoever needs them first makes them.
        let _ = std::thread::Builder::new().name("part tables".into()).spawn(move || {
            parts.get_or_init(PartTables::build);
        });
        Ok(solver)
    }

    pub fn plan(&self, start: &Cube, goal: &Cube, options: &Options) -> Result<Plan, SolveError> {
        let began = Instant::now();
        let start = State::from_pieces(&start.pieces().map_err(SolveError::Start)?);
        let goal = State::from_pieces(&goal.pieces().map_err(SolveError::Goal)?);
        // Turns that lead from start to goal are those that solve this.
        let apart = goal.inverse().after(&start);
        if apart == State::SOLVED {
            return Ok(Plan { steps: Vec::new(), time: Duration::ZERO });
        }
        let turns = search::solve(&self.tables, &apart, costs(options), began, options.budget);
        Ok(plan_turns(turns, options))
    }

    /// The quickest way found to a cube that is solved up to `stage` and no further, with the cross on this
    /// side. `None` if more than that is done already.
    pub fn plan_up_to(
        &self,
        start: &Cube,
        cross: Face,
        stage: Stage,
        options: &Options,
    ) -> Result<Option<Plan>, SolveError> {
        let began = Instant::now();
        let start = State::from_pieces(&start.pieces().map_err(SolveError::Start)?);
        let hold = Symmetry::with_down(cross);
        let start = hold.apply(&start);
        let turns = match part::stage(&start) {
            Some(done) if done > stage => return Ok(None),
            Some(done) if done == stage => Vec::new(),
            _ => {
                let parts = self.parts.get_or_init(PartTables::build);
                part::solve(&self.tables, parts, &start, stage, costs(options), began, options.budget)
            }
        };
        Ok(Some(plan_turns(turns.into_iter().map(|turn| hold.undo_turn(turn)), options)))
    }
}

/// How far a cube is solved with the cross on this side. `None` if the cross isn't done.
pub fn stage(cube: &Cube, cross: Face) -> Option<Stage> {
    let state = State::from_pieces(&cube.pieces().ok()?);
    part::stage(&Symmetry::with_down(cross).apply(&state))
}

/// The steps for a list of turns, and how long they take.
///
/// Turns of the same face that follow each other become one, also with the opposite face in between.
/// Those that cancel out are dropped.
pub fn plan_turns(turns: impl IntoIterator<Item = Turn>, options: &Options) -> Plan {
    // Signed quarter turns for two opposite faces, for each time the axis changes.
    let mut runs: Vec<[(Face, i8); 2]> = Vec::new();
    for turn in turns {
        let quarters = turn.amount.quarters();
        match runs.last_mut() {
            Some(run) if run.iter().any(|(face, _)| *face == turn.face) => {
                run.iter_mut().filter(|(face, _)| *face == turn.face).for_each(|(_, q)| *q += quarters);
                run.iter_mut().for_each(|(_, q)| *q = q.rem_euclid(4));
                if run.iter().all(|(_, q)| *q == 0) {
                    runs.pop();
                }
            }
            _ => runs.push([(turn.face, quarters.rem_euclid(4)), (turn.face.opposite(), 0)]),
        }
    }
    let mut steps = Vec::new();
    for run in runs {
        let turns: Vec<Turn> = run
            .into_iter()
            .filter_map(|(face, quarters)| {
                let amount = match quarters {
                    0 => return None,
                    1 => Amount::Cw,
                    2 => Amount::Half,
                    _ => Amount::Ccw,
                };
                Some(Turn::new(face, amount))
            })
            .collect();
        match turns[..] {
            [a, b] if options.pair_opposite => steps.extend(Step::pair(a, b)),
            _ => steps.extend(turns.into_iter().map(Step::single)),
        }
    }
    let costs = costs(options);
    let cost = |turn: Turn| if turn.amount == Amount::Half { costs.half } else { costs.quarter };
    let time = steps.iter().filter_map(|step| step.turns().map(cost).max()).sum();
    Plan { steps, time: Duration::from_nanos(time) }
}

fn costs(options: &Options) -> Costs {
    let settle = options.settle.as_secs_f64();
    let nanos = |amount| {
        let turning = f64::from(twist_motion::turn_seconds(options.speed, options.accel, amount));
        // Settings that make no sense still have to give an answer, so keep to between 1 ns and an hour.
        let seconds = if turning.is_finite() { turning.max(0.0) + settle } else { 1.0 };
        (seconds * 1e9).clamp(1.0, 3.6e12) as u64
    };
    Costs { quarter: nanos(Amount::Cw), half: nanos(Amount::Half), pairs: options.pair_opposite }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(pair_opposite: bool) -> Options {
        Options {
            budget: Duration::from_millis(20),
            pair_opposite,
            speed: 720.0,
            accel: 8000.0,
            settle: Duration::from_millis(60),
        }
    }

    fn written(text: &str, pair_opposite: bool) -> String {
        let turns = twist_cube::notation::parse(text).unwrap().turns;
        let step = |s: &Step| s.turns().map(|t| t.to_string()).collect::<Vec<_>>().join("+");
        let plan = plan_turns(turns, &options(pair_opposite));
        plan.steps.iter().map(step).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn neighboring_turns_are_merged() {
        for (text, single, paired) in [
            ("", "", ""),
            ("R R", "R2", "R2"),
            ("R R'", "", ""),
            ("R L R", "R2 L", "R2+L"),
            ("R L R L' R2", "", ""),
            ("L R2 R' U", "L R U", "L+R U"),
            ("U R L R' L' U", "U2", "U2"),
            ("F U D' D U' F' B", "B", "B"),
            ("R U L", "R U L", "R U L"),
            ("U D2 R L' F B", "U D2 R L' F B", "U+D2 R+L' F+B"),
        ] {
            assert_eq!(written(text, false), single, "{text}");
            assert_eq!(written(text, true), paired, "{text}");
        }
    }

    #[test]
    fn time_counts_the_slower_face_and_the_wait() {
        let time = |text, pair| {
            let turns = twist_cube::notation::parse(text).unwrap().turns;
            plan_turns(turns, &options(pair)).time.as_secs_f32()
        };
        let turn = |amount| twist_motion::turn_seconds(720.0, 8000.0, amount) + 0.06;
        let (quarter, half) = (turn(Amount::Cw), turn(Amount::Half));
        for (text, pair, seconds) in [
            ("", true, 0.0),
            ("R", true, quarter),
            ("R'", true, quarter),
            ("R L2", true, half),
            ("R L2", false, quarter + half),
            ("R L U2", true, quarter + half),
        ] {
            assert!((time(text, pair) - seconds).abs() < 1e-4, "{text}");
        }
    }
}
