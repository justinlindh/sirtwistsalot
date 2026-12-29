//! Showing a solve of the library on the real cube, and racing against one.

use twist_api::{
    Action, BeatStart, FamousSolve, PlayHow, PlayTime, PlayTimes, Problem, RepeatPace, SolveSource, Time,
    TimedTurn,
};
use twist_machine::Machine;
use twist_machine::problem::{internal, problem};

/// A smart cube tells of a half turn as two quarter turns. A person made one, which was done with the second.
pub fn turns_made(turns: &[TimedTurn]) -> Vec<TimedTurn> {
    let mut made: Vec<TimedTurn> = Vec::new();
    let mut half = false;
    for turn in turns {
        half = !half && made.last().is_some_and(|last| last.turn == turn.turn);
        match (made.last_mut(), turn.turn.chars().next()) {
            (Some(last), Some(face)) if half => {
                *last = TimedTurn { turn: format!("{face}2"), ms: turn.ms };
            }
            _ => made.push(turn.clone()),
        }
    }
    made
}

/// Repeats a solve that somebody did with a smart cube, with their own pauses.
pub fn again(time: &Time, pace: RepeatPace) -> Result<Action, Problem> {
    let missing = || problem("no_turns", "Nobody knows the turns of this solve.", "Solve with a smart cube.");
    let scramble = time.scramble.clone().filter(|_| !time.turns.is_empty()).ok_or_else(missing)?;
    let made = turns_made(&time.turns);
    let turns: Vec<_> = made.iter().map(|t| t.turn.as_str()).collect();
    Ok(Action::Repeat {
        name: "Your solve".into(),
        scramble,
        turns: Some(turns.join(" ")),
        turns_by: None,
        total_ms: made.last().map(|t| t.ms.max(1)),
        done_ms: Some(made.iter().map(|t| t.ms).collect()),
        pace,
    })
}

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
            return Ok(Action::Repeat {
                name,
                scramble,
                turns: None,
                turns_by: None,
                total_ms: None,
                done_ms: None,
                pace,
            });
        }
    };
    if solve.turns.is_empty() {
        return Err(problem("no_turns", "The turns of this solve aren't here yet.", "Pick another one."));
    }
    let turns = solve.turns.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" ");
    let (turns, turns_by, total_ms) = (Some(turns), solve.turns_by.clone(), Some(solve.summary.ms));
    // Only a smart cube knows when each turn was done. The others are spread evenly.
    let done_ms = solve.turns.iter().map(|t| t.ms).collect();
    Ok(Action::Repeat { name, scramble, turns, turns_by, total_ms, done_ms, pace })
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
