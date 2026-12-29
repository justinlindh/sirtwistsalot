//! Races as the screen hears of them.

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
        note: now.note.as_deref().map(sentences).unwrap_or_default(),
        result: now.result.map(|r| HeatResult { ms: r.ms, won: r.won, even_ms: r.even_ms }),
    }
}

/// `chosen` is the level, and whether there are two cubes.
pub fn contest(race: Race, chosen: (Level, bool)) -> Contest {
    let mut levels_ms = [0; 4];
    for time in &race.levels {
        levels_ms[level(time.level) as usize] = time.ms;
    }
    let first = race.won.len().saturating_sub(10);
    Contest {
        levels_ms,
        knows_you: race.knows_you,
        won: race.won[first..].iter().copied().collect(),
        level: chosen.0,
        two_cubes: chosen.1,
        now: race.now.map(heat),
    }
}
