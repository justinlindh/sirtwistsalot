//! Cubes to practice on: a chosen case of the last layer or of the first two, with everything else random.
//!
//! Every cube here is held with the last layer on top. Which colors that means is up to the caller.

use rand::rngs::StdRng;
use rand::seq::{IndexedRandom, SliceRandom};
use rand::{Rng, SeedableRng};
use twist_api::{PracticeChoice, PracticeSet, SolveStage};
use twist_cube::Cube;
use twist_cube::check::Pieces;

mod groups;
mod names;
mod pieces;
pub mod stages;
#[cfg(test)]
mod tests;

pub use groups::{Group, groups};
use names::{F2L, OLL, PLL};
use pieces::{Pair, Top, any_top};

pub struct Case {
    /// Such as `T` or `21`.
    pub id: &'static str,
    /// Held as the case is usually shown. Only what belongs to the case means anything.
    pub cube: Cube,
}

/// All cases of a set. The last layer as a whole and the cross have none.
pub fn cases(set: PracticeSet) -> Vec<Case> {
    let top = |top: Top| Cube::from_pieces(&top.pieces());
    match set {
        PracticeSet::Pll => PLL.iter().map(|(id, cycles)| Case { id, cube: top(Top::pll(cycles)) }).collect(),
        PracticeSet::Oll => OLL.iter().map(|(id, shows)| Case { id, cube: top(Top::oll(shows)) }).collect(),
        PracticeSet::F2l => {
            let cube = |corner, edge| Pair::read(corner, edge).cube(0, &mut StdRng::seed_from_u64(0));
            let case = |(id, corner, edge)| Case { id, cube: Cube::from_pieces(&cube(corner, edge)) };
            F2L.into_iter().map(case).collect()
        }
        PracticeSet::LastLayer | PracticeSet::Cross => Vec::new(),
    }
}

/// What people call it, such as `PLL T`.
pub fn title(set: PracticeSet, id: Option<&str>) -> String {
    let name = match set {
        PracticeSet::Pll => "PLL",
        PracticeSet::Oll => "OLL",
        PracticeSet::LastLayer => "Last layer",
        PracticeSet::F2l => "F2L",
        PracticeSet::Cross => "Cross",
    };
    id.map_or(name.into(), |id| format!("{name} {id}"))
}

/// Leaves out cases that don't exist, for a choice that comes from outside.
pub fn only_known(choice: &mut PracticeChoice) {
    let keep = |ids: &mut Vec<String>, set| {
        let known = names_of(set);
        ids.retain(|id| known.contains(&id.as_str()));
    };
    keep(&mut choice.pll, PracticeSet::Pll);
    keep(&mut choice.oll, PracticeSet::Oll);
    keep(&mut choice.f2l, PracticeSet::F2l);
}

/// The names of all cases, in the usual order.
pub fn names_of(set: PracticeSet) -> Vec<&'static str> {
    match set {
        PracticeSet::Pll => PLL.iter().map(|(id, ..)| *id).collect(),
        PracticeSet::Oll => OLL.iter().map(|(id, ..)| *id).collect(),
        PracticeSet::F2l => F2L.iter().map(|(id, ..)| *id).collect(),
        PracticeSet::LastLayer | PracticeSet::Cross => Vec::new(),
    }
}

/// Picks one of the cases, each as likely as the others, and makes a cube that has it. Everything else is
/// random: the side it's seen from, how the top is turned, and what comes after it. No cases mean all of
/// them. `None` if there is no such case.
pub fn deal(set: PracticeSet, ids: &[String], rng: &mut impl Rng) -> Option<(Option<&'static str>, Cube)> {
    let mut all = names_of(set);
    if ids.iter().any(|id| !all.contains(&id.as_str())) {
        return None;
    }
    if !ids.is_empty() {
        all.retain(|id| ids.iter().any(|wanted| wanted == id));
    }
    let id = all.choose(rng).copied();
    let mut quarters = || rng.random_range(0..4);
    let (a, b) = (quarters(), quarters());
    let cube = match (set, id) {
        (PracticeSet::Pll, Some(id)) => {
            let (_, cycles) = PLL.iter().find(|(name, ..)| *name == id)?;
            Top::pll(cycles).turned(a, b).pieces()
        }
        (PracticeSet::Oll, Some(id)) => {
            let (_, shows) = OLL.iter().find(|(name, ..)| *name == id)?;
            Top { shows: Top::oll(shows).turned(0, a).shows, ..any_top(rng) }.pieces()
        }
        (PracticeSet::F2l, Some(id)) => {
            let (_, corner, edge) = F2L.iter().find(|(name, ..)| *name == id)?;
            Pair::read(corner, edge).top_turned(a).cube(b, rng)
        }
        (PracticeSet::Cross, _) => return Some((None, Cube::random(rng))),
        _ => loop {
            let top = any_top(rng);
            if (0..4).all(|quarters| top.turned(0, quarters) != Top::SOLVED) {
                break top.pieces();
            }
        },
    };
    Some((id, Cube::from_pieces(&cube)))
}

/// A random cube that is solved up to this stage and no further.
pub fn solved_up_to(stage: SolveStage, rng: &mut impl Rng) -> Cube {
    let pairs = match stage {
        SolveStage::Cross => 0,
        SolveStage::OnePair => 1,
        SolveStage::TwoPairs => 2,
        SolveStage::ThreePairs => 3,
        SolveStage::F2l => {
            let turned = |top: &Top| top.shows != Top::SOLVED.shows;
            return Cube::from_pieces(&until(|| any_top(rng), turned).pieces());
        }
        SolveStage::Oll => return deal(PracticeSet::Pll, &[], rng).expect("every set has cases").1,
    };
    let mut slots = [0, 1, 2, 3];
    slots.shuffle(rng);
    let open = &slots[pairs..];
    let missing = |cube: &Pieces| open.iter().all(|slot| Pair::of(cube, *slot) != Pair::HOME);
    Cube::from_pieces(&until(|| pieces::without_pairs(open, rng), missing))
}

fn until<T>(mut make: impl FnMut() -> T, fits: impl Fn(&T) -> bool) -> T {
    loop {
        let one = make();
        if fits(&one) {
            return one;
        }
    }
}

/// What the history calls a cube that was solved up to a stage.
pub fn title_after(stage: SolveStage) -> &'static str {
    match stage {
        SolveStage::Cross => "After the cross",
        SolveStage::OnePair => "After one pair",
        SolveStage::TwoPairs => "After two pairs",
        SolveStage::ThreePairs => "After three pairs",
        SolveStage::F2l => "After F2L",
        SolveStage::Oll => "After OLL",
    }
}

/// Which case of the set this cube has, held with the last layer on top. `None` if it has none.
pub fn which(set: PracticeSet, cube: &Cube) -> Option<&'static str> {
    let pieces = cube.pieces().ok()?;
    match set {
        PracticeSet::Pll => {
            let top = Top::of(&pieces)?;
            let same = |case: Top| (0..16).any(|n| case.turned(n / 4, n % 4) == top);
            PLL.iter().find(|(_, cycles)| same(Top::pll(cycles))).map(|(id, _)| *id)
        }
        PracticeSet::Oll => {
            let top = Top::of(&pieces)?;
            let same = |case: Top| (0..4).any(|n| case.turned(0, n).shows == top.shows);
            OLL.iter().find(|(_, shows)| same(Top::oll(shows))).map(|(id, _)| *id)
        }
        PracticeSet::F2l => {
            let open = pieces::open_slot(&pieces)?;
            let pair = Pair::of(&pieces, open);
            let same = |case: Pair| (0..4).any(|n| case.top_turned(n) == pair);
            F2L.iter().find(|(_, corner, edge)| same(Pair::read(corner, edge))).map(|(id, ..)| *id)
        }
        PracticeSet::LastLayer | PracticeSet::Cross => None,
    }
}
