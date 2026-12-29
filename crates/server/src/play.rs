//! Showing a solve of the library on the real cube, and racing against one.

use twist_api::{
    Action, BeatStart, FamousSolve, PlayHow, PlayTime, PlayTimes, Problem, RepeatPace, SolveSource,
};
use twist_machine::Machine;
use twist_machine::problem::{internal, problem};

fn name(solve: &FamousSolve) -> String {
    match solve.summary.source {
        SolveSource::SmartCube => "Your best".into(),
        SolveSource::Famous | SolveSource::Own => solve.summary.player.clone(),
    }
}

fn scramble(solve: &FamousSolve) -> Result<String, Problem> {
    let missing =
        || problem("no_scramble", "The scramble of this solve isn't here yet.", "Pick another one.");
    solve.scramble.clone().ok_or_else(missing)
}

/// What the machine has to do for it.
pub fn action(solve: &FamousSolve, how: PlayHow) -> Result<Action, Problem> {
    let (name, scramble) = (name(solve), scramble(solve)?);
    let pace = match how {
        PlayHow::Watch => RepeatPace::Real,
        PlayHow::Slow => RepeatPace::Quarter,
        PlayHow::Own => {
            let pace = RepeatPace::Real;
            return Ok(Action::Repeat { name, scramble, turns: None, turns_by: None, total_ms: None, pace });
        }
    };
    if solve.turns.is_empty() {
        return Err(problem("no_turns", "The turns of this solve aren't here yet.", "Pick another one."));
    }
    let turns = solve.turns.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" ");
    let (turns, turns_by, total_ms) = (Some(turns), solve.turns_by.clone(), Some(solve.summary.ms));
    Ok(Action::Repeat { name, scramble, turns, turns_by, total_ms, pace })
}

pub fn to_beat(solve: &FamousSolve) -> Result<BeatStart, Problem> {
    Ok(BeatStart { name: name(solve), scramble: scramble(solve)?, ms: solve.summary.ms })
}

/// How long the machine would take now, with these tips at this speed. Nothing moves.
pub async fn times(machine: &Machine, solve: &FamousSolve) -> Result<PlayTimes, Problem> {
    let time = async |how| {
        let timing = machine.preview(action(solve, how)?).await?.timing.ok_or_else(internal)?;
        Ok::<_, Problem>(PlayTime { ms: timing.total_ms, limited: timing.limited })
    };
    Ok(PlayTimes { watch: time(PlayHow::Watch).await?, slow: time(PlayHow::Slow).await? })
}
