//! A duel as the screen shows it.

use twist_api::DuelPhase as Now;
use twist_screen::{Duel, DuelPhase, DuelSide};

use super::text::{name, sentences};
use super::yours::near;

pub fn duel(duel: twist_api::Duel) -> Duel {
    let side = |side: twist_api::DuelSide| DuelSide {
        player: name(&side.player),
        wins: u16::try_from(side.wins).unwrap_or(u16::MAX),
        clock: side.clock.as_deref().map(name).unwrap_or_default(),
        running_ms: side.running_ms,
        ms: side.ms,
        near: near(side.unsure_ms),
    };
    Duel {
        sides: duel.sides.map(side),
        phase: duel.phase.map(|phase| match phase {
            Now::Scramble => DuelPhase::Scramble,
            Now::Swap => DuelPhase::Swap,
            Now::Other => DuelPhase::Other,
            Now::Ready => DuelPhase::Ready,
            Now::Done => DuelPhase::Done,
        }),
        scramble: duel.scramble.as_deref().map(sentences).unwrap_or_default(),
        winner: duel.winner,
        note: duel.note.as_deref().map(sentences).unwrap_or_default(),
    }
}

/// The screen counts running clocks by itself.
pub fn same_but_time(old: Option<&Duel>, new: Option<&Duel>) -> bool {
    let still = |duel: Option<&Duel>| {
        duel.cloned().map(|mut duel| {
            for side in &mut duel.sides {
                side.running_ms = side.running_ms.map(|_| 0);
            }
            duel
        })
    };
    still(old) == still(new)
}
