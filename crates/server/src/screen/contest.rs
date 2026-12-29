//! Races as the screen hears of them.

use serde::{Deserialize, Serialize};
use twist_api::{Race, RaceLevel, RaceNow, RacePhase, Rival};
use twist_screen::{Against, Contest, Heat, HeatResult, Level, Phase};

use super::text::sentences;

fn level(level: RaceLevel) -> Level {
    match level {
        RaceLevel::Even => Level::Even,
        RaceLevel::Easy => Level::Easy,
        RaceLevel::Hard => Level::Hard,
        RaceLevel::Full => Level::Full,
    }
}

/// What was chosen last for a race. It outlasts a restart.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaceChoice {
    pub level: Level,
    pub two_cubes: bool,
}

impl Default for RaceChoice {
    fn default() -> Self {
        RaceChoice { level: Level::Even, two_cubes: false }
    }
}

pub fn api_level(level: Level) -> RaceLevel {
    match level {
        Level::Even => RaceLevel::Even,
        Level::Easy => RaceLevel::Easy,
        Level::Hard => RaceLevel::Hard,
        Level::Full => RaceLevel::Full,
    }
}

pub fn level_name(level: RaceLevel) -> &'static str {
    match level {
        RaceLevel::Even => "Even",
        RaceLevel::Easy => "Easy",
        RaceLevel::Hard => "Hard",
        RaceLevel::Full => "Full speed",
    }
}

fn phase(phase: RacePhase) -> Phase {
    match phase {
        RacePhase::Scramble => Phase::Scramble,
        RacePhase::Machine => Phase::Machine,
        RacePhase::Again => Phase::Again,
        RacePhase::Swap => Phase::Swap,
        RacePhase::Other => Phase::Other,
        RacePhase::Ready => Phase::Ready,
        RacePhase::Going => Phase::Going,
        RacePhase::Done => Phase::Done,
    }
}

fn heat(now: RaceNow) -> Heat {
    Heat {
        against: match now.against {
            Rival::Machine { level: at } => Against::Machine(level(at)),
            Rival::Solve { name } => Against::Solve(sentences(&name)),
        },
        two_cubes: now.two_cubes,
        phase: phase(now.phase),
        rival_ms: now.rival_ms,
        limited: now.limited,
        clock_ms: now.clock_ms,
        note: now.note.as_deref().map(sentences).unwrap_or_default(),
        result: now.result.map(|r| HeatResult { ms: r.ms, won: r.won, even_ms: r.even_ms }),
    }
}

pub fn contest(race: Race, chosen: RaceChoice) -> Contest {
    let mut levels_ms = [0; 4];
    for time in &race.levels {
        levels_ms[level(time.level) as usize] = time.ms;
    }
    // A race that is on may have been started somewhere else.
    let RaceChoice { level, two_cubes } = match &race.now {
        Some(RaceNow { against: Rival::Machine { level: at }, two_cubes, phase, .. })
            if *phase != RacePhase::Done =>
        {
            RaceChoice { level: level(*at), two_cubes: *two_cubes }
        }
        _ => chosen,
    };
    let first = race.won.len().saturating_sub(10);
    Contest {
        levels_ms,
        knows_you: race.knows_you,
        won: race.won[first..].iter().copied().collect(),
        level,
        two_cubes,
        now: race.now.map(heat),
    }
}
