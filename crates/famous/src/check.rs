//! Whether a scramble and some turns end in a solved cube.

use std::collections::HashSet;

use twist_cube::notation::{NotationError, Written, parse, written};
use twist_cube::{Cube, place};

/// In letters.
pub const LONGEST_SCRAMBLE: usize = 500;
pub const LONGEST_TURNS: usize = 2000;
/// How many turns either may have, with those of the whole cube.
const MOST: usize = 300;

/// A scramble and turns that solve it, however the cube is held at the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Solve {
    /// After the scramble, with white on top and green in front.
    pub start: Cube,
    pub turns: Vec<Written>,
}

impl Solve {
    /// The number of turns as cubers count them: a middle layer is one, and turning the whole cube is none.
    pub fn count(&self) -> usize {
        self.turns.iter().filter(|t| !t.turns.is_empty()).count()
    }
}

/// What's wrong, in a plain sentence.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Wrong {
    #[error("Paste a scramble to begin.")]
    NoScramble,
    #[error("In the scramble: {0}.")]
    Scramble(NotationError),
    #[error("That scramble is too long.")]
    LongScramble,
    #[error("That scramble leaves the cube solved.")]
    EmptyScramble,
    #[error("Now the turns.")]
    NoTurns,
    #[error("In the turns: {0}.")]
    Turns(NotationError),
    #[error("Those are too many turns.")]
    LongTurns,
    #[error("Not solved: {0} pieces are wrong at the end. A turn may be missing.")]
    Unsolved(usize),
}

impl Wrong {
    /// Characters from the start of the text at fault.
    pub fn at(&self) -> Option<usize> {
        match self {
            Wrong::Scramble(e) | Wrong::Turns(e) => Some(e.at),
            _ => None,
        }
    }

    pub fn in_scramble(&self) -> bool {
        matches!(self, Wrong::NoScramble | Wrong::Scramble(_) | Wrong::LongScramble | Wrong::EmptyScramble)
    }
}

/// The cube after a scramble.
pub fn scrambled(scramble: &str) -> Result<Cube, Wrong> {
    if scramble.chars().count() > LONGEST_SCRAMBLE {
        return Err(Wrong::LongScramble);
    }
    let turns = parse(scramble).map_err(Wrong::Scramble)?.turns;
    if turns.is_empty() {
        return Err(Wrong::NoScramble);
    }
    if turns.len() > MOST {
        return Err(Wrong::LongScramble);
    }
    let cube = Cube::solved().turned(turns);
    if cube.is_solved() { Err(Wrong::EmptyScramble) } else { Ok(cube) }
}

pub fn solve(scramble: &str, turns: &str) -> Result<Solve, Wrong> {
    let start = scrambled(scramble)?;
    if turns.chars().count() > LONGEST_TURNS {
        return Err(Wrong::LongTurns);
    }
    let alone = written(turns).map_err(Wrong::Turns)?;
    if alone.iter().all(|t| t.turns.is_empty()) {
        return Err(Wrong::NoTurns);
    }
    if alone.len() > MOST {
        return Err(Wrong::LongTurns);
    }
    // Together, since a scramble may leave the cube turned round. The new line ends a comment.
    let mut turns = written(&format!("{scramble}\n{turns}")).map_err(|_| Wrong::LongTurns)?;
    let turns = turns.split_off(turns.len() - alone.len());
    let end = start.turned(turns.iter().flat_map(|t| t.turns.iter().copied()));
    match wrong_pieces(&end) {
        0 => Ok(Solve { start, turns }),
        n => Err(Wrong::Unsolved(n)),
    }
}

/// Centers never move, since every turn is one of outer sides by now.
fn wrong_pieces(cube: &Cube) -> usize {
    let solved = Cube::solved();
    let wrong = (0..54).filter(|s| cube.0[*s] != solved.0[*s]).map(|s| place(s).cubie);
    wrong.collect::<HashSet<_>>().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made up, like every solve in these tests.
    const SCRAMBLE: &str = "R U2 F' L D";

    #[test]
    fn a_solve_may_end_held_any_way_round() {
        for turns in [
            "D' L' F U2 R'",
            "D' L' F U2 R' x y2",
            "(D' L') // two\nF U2 R'",
            // The same for somebody who turned the cube over first.
            "x2 U' L' B D2 R'",
            // A wide turn is the opposite side, and the cube goes along.
            "D' r' x F U2 R'",
            // A middle layer, and back again.
            "M M' D' L' F U2 R'",
        ] {
            let solve = solve(SCRAMBLE, turns).unwrap_or_else(|e| panic!("{turns}: {e}"));
            assert_eq!(solve.start, Cube::solved().turned(parse(SCRAMBLE).unwrap().turns));
        }
        assert_eq!(solve(SCRAMBLE, "x2 U' L' B D2 R' y").unwrap().count(), 5);
        assert_eq!(solve(SCRAMBLE, "M M' D' L' F U2 R'").unwrap().count(), 7);
        // After a scramble that turns the cube round, the turns go on from there.
        assert!(solve("R U2 F' L D y", "y' D' L' F U2 R'").is_ok());
        assert!(solve("R U2 F' L D y", "D' B' L U2 F'").is_ok());
        assert!(solve("R U2 F' L D // like this", "D' L' F U2 R'").is_ok());
    }

    #[test]
    fn what_is_wrong_is_said_plainly() {
        for (scramble, turns, says, at) in [
            ("", "R", "Paste a scramble to begin.", None),
            ("x y", "R", "Paste a scramble to begin.", None),
            ("R Q", "", "In the scramble: Q isn't a turn.", Some(2)),
            ("R R'", "R", "That scramble leaves the cube solved.", None),
            ("R", "", "Now the turns.", None),
            ("R", "x2 y", "Now the turns.", None),
            ("R", "R' (U", "In the turns: This bracket is never closed.", Some(3)),
            ("R", "R", "Not solved: 8 pieces are wrong at the end. A turn may be missing.", None),
            ("R", "(x)301 R'", "Those are too many turns.", None),
            ("(R U)200", "R", "That scramble is too long.", None),
        ] {
            let wrong = solve(scramble, turns).unwrap_err();
            assert_eq!((wrong.to_string().as_str(), wrong.at()), (says, at), "{scramble} / {turns}");
        }
        assert_eq!(solve(&"R ".repeat(251), "R"), Err(Wrong::LongScramble));
        assert_eq!(solve("R", &"R ".repeat(1001)), Err(Wrong::LongTurns));
    }
}
