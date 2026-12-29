use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use rand::Rng;
use twist_cube::Face;
use twist_cube::notation::parse;

use Face::{B, D, F, L, R, U};

use super::*;

const SETS: [(PracticeSet, usize); 3] =
    [(PracticeSet::Pll, 21), (PracticeSet::Oll, 57), (PracticeSet::F2l, 41)];

fn random() -> StdRng {
    let seed = rand::rng().random();
    println!("seed {seed}");
    StdRng::seed_from_u64(seed)
}

/// Every last layer that a real cube can have, sorted into groups that look the same after turning the cube or
/// its top. Says how many belong to each group, by one of its members.
fn groups<T: Copy + Eq + Hash>(all: &[T], alike: impl Fn(T) -> Vec<T>) -> Vec<(T, usize)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for one in all {
        if !seen.contains(one) {
            let family: HashSet<T> = alike(*one).into_iter().collect();
            out.push((*one, family.len()));
            seen.extend(family);
        }
    }
    assert_eq!(seen.len(), all.len(), "a group holds only members that are possible");
    out
}

/// Every order of the four edges and four corners of the top.
fn all_orders() -> Vec<Top> {
    let orders: Vec<[usize; 4]> = (0..256)
        .map(|n| [n / 64, n / 16 % 4, n / 4 % 4, n % 4])
        .filter(|o| o.iter().collect::<HashSet<_>>().len() == 4)
        .collect();
    let both = orders.iter().flat_map(|c| orders.iter().map(move |e| (c, e)));
    both.map(|(c, e)| {
        let homes = std::array::from_fn(|i| if i % 2 == 0 { 2 * c[i / 2] } else { 2 * e[i / 2] + 1 });
        Top { homes, ..Top::SOLVED }
    })
    .filter(|top| Cube::from_pieces(&top.pieces()).check().is_ok())
    .collect()
}

/// Every way that the pieces of the top can be turned in their places.
fn all_turned() -> Vec<Top> {
    let sides = [[U, B, L], [U, B, B], [U, R, B], [U, R, R], [U, F, R], [U, F, F], [U, L, F], [U, L, L]];
    (0..1296usize)
        .map(|n| {
            let (corners, edges) = (n / 16, n % 16);
            let shows = std::array::from_fn(|i| match i % 2 {
                0 => sides[i][corners / 3usize.pow(i as u32 / 2) % 3],
                _ => sides[i][edges >> (i / 2) & 1],
            });
            Top { shows, ..Top::SOLVED }
        })
        .filter(|top| Cube::from_pieces(&top.pieces()).check().is_ok())
        .collect()
}

/// Every place of a pair, in the slot in front on the right or in the top.
fn all_pairs() -> Vec<Pair> {
    let corner = |[a, b, c]: [Face; 3]| [[a, b, c], [b, c, a], [c, a, b]];
    let edge = |[a, b]: [Face; 2]| [[a, b], [b, a]];
    // Clockwise from outside, as the corner's bottom, right and front color are.
    let corners = [[D, R, F], [U, F, R], [U, R, B], [U, B, L], [U, L, F]].into_iter().flat_map(corner);
    let edges = || [[F, R], [U, B], [U, R], [U, F], [U, L]].into_iter().flat_map(edge);
    corners.flat_map(|corner| edges().map(move |edge| Pair { corner, edge })).collect()
}

fn same_order(top: Top) -> Vec<Top> {
    (0..16).map(|n| top.turned(n / 4, n % 4)).collect()
}

fn same_turned(top: Top) -> Vec<Top> {
    (0..4).map(|n| Top { shows: top.turned(0, n).shows, ..Top::SOLVED }).collect()
}

fn same_pair(pair: Pair) -> Vec<Pair> {
    (0..4).map(|n| pair.top_turned(n)).collect()
}

/// Each group has one entry in a table of names, except the one that is done already.
fn assert_named<T: Copy + Eq + Hash>(
    groups: &[(T, usize)],
    alike: impl Fn(T) -> Vec<T>,
    done: T,
    named: &[T],
) {
    for (one, _) in groups {
        let family = alike(*one);
        let names = named.iter().filter(|n| family.contains(n)).count();
        assert_eq!(names, usize::from(!family.contains(&done)));
    }
    assert_eq!(groups.len(), named.len() + 1);
}

#[test]
fn the_names_cover_every_order_of_the_last_layer_once() {
    let all = all_orders();
    assert_eq!(all.len(), 288);
    let groups = groups(&all, same_order);
    let named: Vec<Top> = PLL.iter().map(|(_, cycles)| Top::pll(cycles)).collect();
    assert_named(&groups, same_order, Top::SOLVED, &named);
    assert_eq!(groups.len(), 21 + 1);
}

#[test]
fn the_names_cover_every_way_the_last_layer_is_turned_once() {
    let all = all_turned();
    assert_eq!(all.len(), 216);
    let groups = groups(&all, same_turned);
    let named: Vec<Top> = OLL.iter().map(|(_, shows)| Top::oll(shows)).collect();
    assert_named(&groups, same_turned, Top::SOLVED, &named);
    assert_eq!(groups.len(), 57 + 1);
}

#[test]
fn the_names_cover_every_place_of_a_pair_once() {
    let all = all_pairs();
    assert_eq!(all.len(), 150);
    let groups = groups(&all, same_pair);
    let named: Vec<Pair> = F2L.iter().map(|(_, corner, edge)| Pair::read(corner, edge)).collect();
    assert_named(&groups, same_pair, Pair::HOME, &named);
    assert_eq!(groups.len(), 41 + 1);
}

/// How many in how many come up by chance, as cubers know them.
fn chances(set: PracticeSet) -> HashMap<&'static str, (usize, usize)> {
    let chance = |id: &str| match (set, id) {
        (PracticeSet::Pll, "H" | "Na" | "Nb") => (1, 72),
        (PracticeSet::Pll, "E" | "Z") => (1, 36),
        (PracticeSet::Pll, _) => (1, 18),
        (PracticeSet::Oll, "20") => (1, 216),
        (PracticeSet::Oll, "1" | "21" | "55" | "56" | "57") => (1, 108),
        (PracticeSet::Oll, _) => (1, 54),
        // Both pieces in the slot, but not as they should be.
        (_, "37" | "38" | "39" | "40" | "41") => (1, 150),
        _ => (4, 150),
    };
    cases(set).into_iter().map(|case| (case.id, chance(case.id))).collect()
}

#[test]
fn chances_are_the_known_ones() {
    let count = |set, found: Vec<Option<&'static str>>| {
        let all = found.len();
        for (id, (n, of)) in chances(set) {
            assert_eq!(
                found.iter().filter(|f| **f == Some(id)).count() * of,
                n * all,
                "{}",
                title(set, Some(id))
            );
        }
        // What is left is done already.
        found.iter().filter(|f| f.is_none()).count()
    };
    let which_top = |set, top: &Top| which(set, &Cube::from_pieces(&top.pieces()));
    let plls = all_orders().iter().map(|top| which_top(PracticeSet::Pll, top)).collect();
    assert_eq!(count(PracticeSet::Pll, plls), 4);
    let olls = all_turned().iter().map(|top| which_top(PracticeSet::Oll, top)).collect();
    assert_eq!(count(PracticeSet::Oll, olls), 1);
    let mut rng = random();
    let pairs = all_pairs().into_iter().map(|pair| {
        which(PracticeSet::F2l, &Cube::from_pieces(&pair.cube(rng.random_range(0..4), &mut rng)))
    });
    assert_eq!(count(PracticeSet::F2l, pairs.collect()), 1);
}

#[test]
fn random_last_layers_bring_the_cases_as_often_as_known() {
    const COUNT: usize = 108_000;
    let mut rng = random();
    let mut found: HashMap<(usize, &str), usize> = HashMap::new();
    for _ in 0..COUNT {
        let top = any_top(&mut rng);
        let oll = which(PracticeSet::Oll, &Cube::from_pieces(&top.pieces()));
        let after = Top { shows: Top::SOLVED.shows, ..top };
        let pll = which(PracticeSet::Pll, &Cube::from_pieces(&after.pieces()));
        *found.entry((0, pll.unwrap_or("none"))).or_default() += 1;
        *found.entry((1, oll.unwrap_or("none"))).or_default() += 1;
    }
    for (i, set) in [PracticeSet::Pll, PracticeSet::Oll].into_iter().enumerate() {
        for (id, (n, of)) in chances(set) {
            let (expected, got) = ((COUNT * n / of) as f64, found[&(i, id)] as f64);
            // Six times the usual spread, which chance alone goes beyond about once in a billion.
            assert!((got - expected).abs() < 6.0 * expected.sqrt(), "{}: {got}", title(set, Some(id)));
        }
    }
}

#[test]
fn every_case_differs_is_possible_and_is_recognized() {
    for (set, count) in SETS {
        let all = cases(set);
        assert_eq!(all.len(), count);
        assert_eq!(all.iter().map(|c| c.id).collect::<HashSet<_>>().len(), count);
        for case in all {
            assert_eq!(case.cube.check(), Ok(()), "{}", title(set, Some(case.id)));
            assert_eq!(which(set, &case.cube), Some(case.id));
        }
    }
    let solved = Cube::solved();
    assert!(SETS.iter().all(|(set, _)| which(*set, &solved).is_none()));
}

/// The names of the pieces' sides are read as they are meant to be.
#[test]
fn a_few_cases_look_as_everybody_knows_them() {
    let after = |turns: &str| Cube::solved().turned(parse(turns).unwrap().turns);
    // A pair that three turns take out again.
    assert_eq!(which(PracticeSet::F2l, &after("R U' R'")), Some("4"));
    assert_eq!(which(PracticeSet::F2l, &after("F' U F")), Some("3"));
    // A cross on top, with one corner already right. Its other corners turn clockwise in the first one.
    let one_right = |cube: &Cube| (0..9).filter(|i| cube.sticker(U, *i) == U).count() == 6;
    for case in cases(PracticeSet::Oll) {
        assert_eq!(one_right(&case.cube) && [1, 3, 5, 7].iter().all(|i| case.cube.sticker(U, *i) == U), {
            matches!(case.id, "26" | "27")
        });
    }
    // Two opposite pairs of edges change places, and the corners don't.
    assert_eq!(which(PracticeSet::Pll, &after("R2 L2 D R2 L2 U2 R2 L2 D R2 L2")), Some("H"));
}

#[test]
fn a_dealt_cube_has_its_case_and_nothing_else_in_common() {
    let mut rng = random();
    for (set, _) in SETS {
        for case in cases(set) {
            let wanted = [case.id.to_string()];
            let dealt: HashSet<Cube> = (0..200)
                .map(|_| {
                    let (id, cube) = deal(set, &wanted, &mut rng).unwrap();
                    assert_eq!(id, Some(case.id));
                    assert_eq!(cube.check(), Ok(()));
                    assert_eq!(which(set, &cube), Some(case.id));
                    cube
                })
                .collect();
            // The fewest there can be is the four ways to turn the top of a case that looks the same from all
            // sides.
            let least = if set == PracticeSet::Pll { 4 } else { 100 };
            assert!(dealt.len() >= least, "{}: {}", title(set, Some(case.id)), dealt.len());
        }
    }
}

#[test]
fn a_thousand_picks_spread_evenly() {
    let mut rng = random();
    let some: Vec<String> = ["Aa", "T", "Y", "Z"].map(String::from).into();
    for (set, ids, count) in [
        (PracticeSet::Pll, vec![], 21),
        (PracticeSet::Oll, vec![], 57),
        (PracticeSet::F2l, vec![], 41),
        (PracticeSet::Pll, some, 4),
    ] {
        let mut found: HashMap<&str, usize> = HashMap::new();
        for _ in 0..1000 {
            *found.entry(deal(set, &ids, &mut rng).unwrap().0.unwrap()).or_default() += 1;
        }
        assert_eq!(found.len(), count);
        // The sum of squares that a fair choice gives is about one less than the number of cases.
        let expected = 1000.0 / count as f64;
        let odd: f64 = found.values().map(|n| (*n as f64 - expected).powi(2) / expected).sum();
        let usual = (count - 1) as f64;
        assert!(odd < usual + 6.0 * (2.0 * usual).sqrt() + 12.0, "{set:?}: {odd}");
    }
}

#[test]
fn a_last_layer_is_never_done_already_and_a_cross_is_any_cube() {
    let mut rng = random();
    for _ in 0..20_000 {
        let (id, cube) = deal(PracticeSet::LastLayer, &[], &mut rng).unwrap();
        assert!(id.is_none() && cube.check().is_ok());
        let named = which(PracticeSet::Oll, &cube).or_else(|| which(PracticeSet::Pll, &cube));
        assert!(named.is_some(), "{cube}");
    }
    assert!(deal(PracticeSet::Cross, &[], &mut rng).unwrap().1.check().is_ok());
}

#[test]
fn a_cube_is_solved_up_to_a_stage_and_no_further() {
    let mut rng = random();
    for (stage, expected) in [
        (SolveStage::Cross, 0),
        (SolveStage::OnePair, 1),
        (SolveStage::TwoPairs, 2),
        (SolveStage::ThreePairs, 3),
        (SolveStage::F2l, 4),
        (SolveStage::Oll, 4),
    ] {
        for _ in 0..500 {
            let cube = solved_up_to(stage, &mut rng);
            let pieces = cube.pieces().unwrap();
            assert_eq!((0..4).filter(|slot| Pair::of(&pieces, *slot) == Pair::HOME).count(), expected);
            assert!([1, 3, 5, 7].iter().all(|i| cube.sticker(D, *i) == D));
            match stage {
                SolveStage::F2l => assert!(which(PracticeSet::Oll, &cube).is_some()),
                SolveStage::Oll => assert!(which(PracticeSet::Pll, &cube).is_some()),
                _ => {}
            }
        }
    }
}

#[test]
fn unknown_cases_are_refused() {
    let mut rng = random();
    assert!(deal(PracticeSet::Pll, &["21".into()], &mut rng).is_none());
    assert!(deal(PracticeSet::Cross, &["T".into()], &mut rng).is_none());
}

/// The page's tests draw all cases without this program. `UPDATE_CASES=1` writes the file anew.
#[test]
fn the_page_has_the_same_cases_for_its_tests() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/dev/cases.json");
    let list = |set| {
        let case = |c: Case| serde_json::json!({ "id": c.id, "cube": c.cube.to_string() });
        cases(set).into_iter().map(case).collect::<Vec<_>>()
    };
    let all = serde_json::json!({
        "pll": list(PracticeSet::Pll), "oll": list(PracticeSet::Oll), "f2l": list(PracticeSet::F2l),
    });
    if std::env::var_os("UPDATE_CASES").is_some() {
        let lines = serde_json::to_string(&all).unwrap().replace("},{", "},\n{");
        std::fs::write(path, lines + "\n").unwrap();
    }
    let file: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert!(file == all, "run this test with UPDATE_CASES=1");
}
