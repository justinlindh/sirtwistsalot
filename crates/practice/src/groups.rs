//! Cases that look alike, for a screen that has no room for all of them.

use twist_api::PracticeSet;
use twist_cube::Face;

use crate::names::{F2L, OLL};
use crate::pieces::Pair;

pub struct Group {
    pub name: &'static str,
    /// Of its cases.
    pub ids: Vec<&'static str>,
}

const DOT: &str = "Dot";
const LINE: &str = "Line";
const L_SHAPE: &str = "L shape";
const CROSS: &str = "Cross";

/// By the edges of the top that already lie right.
fn oll(shows: &str) -> &'static str {
    let edges: Vec<bool> = shows.chars().skip(1).step_by(2).map(|side| side == 'U').collect();
    match edges.iter().filter(|right| **right).count() {
        0 => DOT,
        4 => CROSS,
        _ if edges[0] == edges[2] => LINE,
        _ => L_SHAPE,
    }
}

const READY: &str = "Ready to go in";
const ON_TOP: &str = "Both on top";
const CORNER: &str = "Corner in its slot";
const EDGE: &str = "Edge in its slot";
const STUCK: &str = "Both in, but wrong";
/// These take three turns, once the top is turned right.
const EASY: [&str; 4] = ["1", "2", "3", "4"];

fn f2l(id: &str, corner: &str, edge: &str) -> &'static str {
    let pair = Pair::read(corner, edge);
    let on_top = |sides: &[Face]| sides.contains(&Face::U);
    match (on_top(&pair.corner), on_top(&pair.edge)) {
        _ if EASY.contains(&id) => READY,
        (true, true) => ON_TOP,
        (false, true) => CORNER,
        (true, false) => EDGE,
        (false, false) => STUCK,
    }
}

/// Every case is in exactly one of them. Empty for sets whose cases are few, or that have none.
pub fn groups(set: PracticeSet) -> Vec<Group> {
    let sorted = |names: &[&'static str], cases: Vec<(&'static str, &'static str)>| {
        let of = |name| cases.iter().filter(|(_, group)| *group == name).map(|(id, _)| *id).collect();
        names.iter().map(|name| Group { name, ids: of(*name) }).collect()
    };
    match set {
        PracticeSet::Oll => {
            let cases = OLL.iter().map(|(id, shows)| (*id, oll(shows))).collect();
            sorted(&[DOT, LINE, L_SHAPE, CROSS], cases)
        }
        PracticeSet::F2l => {
            let cases = F2L.iter().map(|(id, corner, edge)| (*id, f2l(id, corner, edge))).collect();
            sorted(&[READY, ON_TOP, CORNER, EDGE, STUCK], cases)
        }
        PracticeSet::Pll | PracticeSet::LastLayer | PracticeSet::Cross => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The counts are those that every table of cases has.
    #[test]
    fn every_case_is_in_one_group() {
        for (set, all, counts) in
            [(PracticeSet::Oll, 57, vec![8, 15, 27, 7]), (PracticeSet::F2l, 41, vec![4, 20, 6, 6, 5])]
        {
            let groups = groups(set);
            assert_eq!(groups.iter().map(|g| g.ids.len()).collect::<Vec<_>>(), counts);
            let mut ids: Vec<_> = groups.into_iter().flat_map(|g| g.ids).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), all);
        }
        assert!(groups(PracticeSet::Pll).is_empty() && groups(PracticeSet::Cross).is_empty());
    }

    #[test]
    fn the_ready_ones_go_in_with_three_turns() {
        let mut ids: Vec<_> = ["R U R'", "R U' R'", "F' U F", "F' U' F"]
            .into_iter()
            .map(|way| {
                let turns = twist_cube::notation::parse(way).unwrap().turns;
                let before = turns.iter().rev().map(|t| t.inverse());
                crate::which(PracticeSet::F2l, &twist_cube::Cube::solved().turned(before)).unwrap()
            })
            .collect();
        ids.sort();
        assert_eq!(ids, EASY);
    }
}
