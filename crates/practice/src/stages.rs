//! Where the time of a solve went: cross, first two layers, last layer facing up, last layer in place.

use twist_api::Split;
use twist_cube::{Amount, CORNERS, Cube, EDGES, Face, Turn};

/// What has to be done before a clock stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Goal {
    Cross,
    F2l,
    Oll,
    #[default]
    Solved,
}

impl Goal {
    /// Whichever side somebody began with.
    pub fn is_reached(self, cube: &Cube) -> bool {
        let any = |done: fn(&Cube, Face) -> bool| Face::ALL.into_iter().any(|bottom| done(cube, bottom));
        match self {
            Goal::Cross => any(cross),
            Goal::F2l => any(two_layers),
            Goal::Oll => any(faces_up),
            Goal::Solved => cube.is_solved(),
        }
    }
}

fn side(sticker: usize) -> Face {
    Face::ALL[sticker / 9]
}

fn home(cube: &Cube, piece: &[usize]) -> bool {
    piece.iter().all(|s| cube.0[*s] == side(*s))
}

fn has(piece: &[usize], face: Face) -> bool {
    piece.iter().any(|s| side(*s) == face)
}

fn cross(cube: &Cube, bottom: Face) -> bool {
    EDGES.iter().filter(|e| has(*e, bottom)).all(|e| home(cube, e))
}

/// How many corners of the bottom are done together with the edge above them.
fn pairs(cube: &Cube, bottom: Face) -> usize {
    let above = |corner: &[usize; 3]| {
        let on_corner = |s: &usize| side(*s) != bottom && has(corner, side(*s));
        EDGES.iter().find(|e| e.iter().all(on_corner))
    };
    let done = |c: &&[usize; 3]| home(cube, *c) && above(c).is_some_and(|e| home(cube, e));
    CORNERS.iter().filter(|c| has(*c, bottom)).filter(done).count()
}

fn two_layers(cube: &Cube, bottom: Face) -> bool {
    cross(cube, bottom) && pairs(cube, bottom) == 4
}

fn faces_up(cube: &Cube, bottom: Face) -> bool {
    let top = bottom.opposite();
    two_layers(cube, bottom) && (0..9).all(|i| cube.sticker(top, i) == top)
}

/// Every piece of the top is in its place, however it's turned there. The top as a whole may be turned.
fn placed(cube: &Cube, top: Face) -> bool {
    let sorted = |mut faces: Vec<Face>| {
        faces.sort_by_key(|f| f.index());
        faces
    };
    let fits = |cube: &Cube, piece: &[usize]| {
        sorted(piece.iter().map(|s| cube.0[*s]).collect()) == sorted(piece.iter().map(|s| side(*s)).collect())
    };
    (0..4).any(|quarters| {
        let cube = cube.turned(std::iter::repeat_n(Turn::new(top, Amount::Cw), quarters));
        EDGES.iter().filter(|e| has(*e, top)).all(|e| fits(&cube, e))
            && CORNERS.iter().filter(|c| has(*c, top)).all(|c| fits(&cube, c))
    })
}

/// How many turns it took until each stage was done, or `None` if it was solved in another way.
fn ends(cubes: &[Cube]) -> Option<([usize; 4], Face)> {
    let last = cubes.len() - 1;
    let after = |from: usize, done: &dyn Fn(&Cube) -> bool| (from..=last).find(|n| done(&cubes[*n]));
    let layers = after(0, &|c| Goal::F2l.is_reached(c))?;
    if !cubes[last].is_solved() || cubes[layers].is_solved() {
        return None;
    }
    let bottom = Face::ALL.into_iter().find(|b| two_layers(&cubes[layers], *b))?;
    let first = after(0, &|c| cross(c, bottom))?;
    // Other methods get the cross almost by themselves, near the end of the two layers.
    if first > 0 && pairs(&cubes[first], bottom) > 2 {
        return None;
    }
    let up = after(layers, &|c| faces_up(c, bottom))?;
    // Without a last layer there was no last layer to solve, only a top to turn.
    if up == layers && placed(&cubes[up], bottom.opposite()) {
        return None;
    }
    // Beginners often turn the last pieces around where they are.
    let turned_last = |c: &Cube| two_layers(c, bottom) && placed(c, bottom.opposite());
    if placed(&cubes[up], bottom.opposite()) && cubes[layers..up].iter().any(turned_last) {
        return None;
    }
    Some(([first, layers, up, last], bottom))
}

/// Splits a solve into its stages. `turns` are quarter turns, each with the time when it was done, counted from
/// the first one. Empty if it wasn't solved this way, or if there was only one stage to do.
///
/// Looking is the pause before a stage, and before each pair of the first two layers.
pub fn splits(start: &Cube, turns: &[(Turn, u32)]) -> Vec<Split> {
    let mut cubes = vec![*start];
    for (turn, _) in turns {
        cubes.extend(cubes.last().map(|c| c.turned([*turn])));
    }
    let Some((ends, bottom)) = ends(&cubes) else { return Vec::new() };
    let done_at = |n: usize| n.checked_sub(1).map_or(0, |i| turns[i].1);
    let pause_after = |n: usize| if n == 0 { 0 } else { done_at(n + 1) - done_at(n) };
    let mut out = Vec::new();
    let mut from = 0;
    for (name, end) in ["Cross", "F2L", "OLL", "PLL"].into_iter().zip(ends) {
        if end == 0 {
            // It was done already.
            continue;
        }
        let mut look = if end > from { pause_after(from) } else { 0 };
        if name == "F2L" {
            let mut most = pairs(&cubes[from], bottom);
            for (n, cube) in cubes.iter().enumerate().take(end).skip(from + 1) {
                let now = if cross(cube, bottom) { pairs(cube, bottom) } else { 0 };
                if now > most {
                    most = now;
                    look += pause_after(n);
                }
            }
        }
        out.push(Split { name: name.into(), ms: done_at(end) - done_at(from), look_ms: Some(look) });
        from = end;
    }
    if out.len() < 2 { Vec::new() } else { out }
}

#[cfg(test)]
mod tests {
    use rand::rngs::StdRng;
    use rand::seq::{IndexedRandom, SliceRandom};
    use rand::{Rng, SeedableRng};
    use twist_cube::notation::parse;

    use super::*;

    const PAIRS: [&str; 8] = [
        "R U R'",
        "R U' R'",
        "F' U' F",
        "L' U' L",
        "L' U L",
        "B U B'",
        "R' U' R U R' U' R",
        "L U L' U' L U L'",
    ];
    /// Which corner each of those fills.
    const SLOTS: [usize; 8] = [0, 0, 0, 1, 1, 2, 2, 3];
    const OLL: [&str; 5] = [
        "R U R' U R U2 R'",
        "F R U R' U' F'",
        "R U R' U' R' F R F'",
        "R U2 R2 U' R2 U' R2 U2 R",
        "f R U R' U' f'",
    ];
    const PLL: [&str; 5] = [
        "R U R' U' R' F R2 U' R' U' R U R' F'",
        "R U' R U R U R U' R' U' R2",
        "F R U' R' U' R U R' F' R U R' U' R' F R F'",
        "M2 U M2 U2 M2 U M2",
        "R' F R' B2 R F' R' B2 R2",
    ];

    fn random() -> StdRng {
        let seed = rand::rng().random();
        println!("seed {seed}");
        StdRng::seed_from_u64(seed)
    }

    fn turns(text: &str) -> Vec<Turn> {
        let quarters = |t: Turn| match t.amount {
            Amount::Half => vec![Turn::new(t.face, Amount::Cw); 2],
            _ => vec![t],
        };
        parse(text).unwrap().turns.into_iter().flat_map(quarters).collect()
    }

    fn before(turns: &[Turn]) -> Cube {
        Cube::solved().turned(turns.iter().rev().map(|t| t.inverse()))
    }

    /// The same solve by somebody who holds the cube another way: `x` and `y` name the sides that take the
    /// places of the right one and the upper one.
    fn held_another_way(all: &[Turn], rng: &mut StdRng) -> Vec<Turn> {
        let way = ["", "x", "x2", "x'", "z", "z'"].choose(rng).unwrap().to_string() + " ";
        let way = way + ["", "y", "y2", "y'"].choose(rng).unwrap();
        let name = |t: &Turn| t.to_string();
        let text = all.iter().map(name).collect::<Vec<_>>().join(" ");
        parse(&format!("{way} {text}")).unwrap().turns
    }

    /// A solve in the usual way, and after how many turns a person sees each stage done.
    fn solve(rng: &mut StdRng) -> (Vec<Turn>, [usize; 4]) {
        loop {
            let mut all = Vec::new();
            let any = |rng: &mut StdRng| {
                Turn::new(*Face::ALL.choose(rng).unwrap(), *[Amount::Cw, Amount::Ccw].choose(rng).unwrap())
            };
            for _ in 0..rng.random_range(5..9) {
                all.push(any(rng));
            }
            let first = all.len();
            let up = |rng: &mut StdRng| turns(["", "U", "U'", "U2"].choose(rng).unwrap());
            let mut slots = [0, 1, 2, 3];
            slots.shuffle(rng);
            for slot in slots {
                let ways: Vec<usize> = (0..8).filter(|i| SLOTS[*i] == slot).collect();
                all.extend(up(rng));
                all.extend(turns(PAIRS[*ways.choose(rng).unwrap()]));
            }
            let layers = all.len();
            all.extend(up(rng));
            all.extend(turns(OLL.choose(rng).unwrap()));
            let facing = all.len();
            all.extend(up(rng));
            all.extend(turns(PLL.choose(rng).unwrap()));
            all.extend(up(rng));
            let ends = [first, layers, facing, all.len()];
            // Random turns may have done the cross before their end, which nobody would do on purpose.
            let start = before(&all);
            let mut cubes = (0..first).map(|n| start.turned(all[..n].iter().copied()));
            if cubes.all(|c| !cross(&c, Face::D)) {
                return (all, ends);
            }
        }
    }

    #[test]
    fn fifty_solves_split_where_a_person_would_split_them() {
        let mut rng = random();
        for _ in 0..50 {
            let (all, ends) = solve(&mut rng);
            let all = held_another_way(&all, &mut rng);
            let mut at = 0;
            let timed: Vec<(Turn, u32)> = all
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    at += if i == 0 { 0 } else { rng.random_range(40..900) };
                    (*t, at)
                })
                .collect();
            let splits = splits(&before(&all), &timed);
            let names: Vec<_> = splits.iter().map(|s| s.name.as_str()).collect();
            assert_eq!(names, ["Cross", "F2L", "OLL", "PLL"], "{all:?}");
            let mut from = 0;
            for (split, end) in splits.iter().zip(ends) {
                let begins = if from == 0 { 0 } else { timed[from - 1].1 };
                assert_eq!(split.ms, timed[end - 1].1 - begins, "{} in {all:?}", split.name);
                if split.name != "F2L" {
                    let look = if from == 0 { 0 } else { timed[from].1 - begins };
                    assert_eq!(split.look_ms, Some(look));
                }
                from = end;
            }
            assert_eq!(splits.iter().map(|s| s.ms).sum::<u32>(), at);
        }
    }

    #[test]
    fn looking_for_each_pair_counts_as_looking() {
        let text = ["F2 D' R2 D", "U R U R'", "L' U' L", "U2 B U B'", "U L U L' U' L U L'", OLL[1], PLL[0]];
        let parts: Vec<Vec<Turn>> = text.into_iter().map(turns).collect();
        let all: Vec<Turn> = parts.iter().flatten().copied().collect();
        let begins: Vec<usize> =
            parts.iter().scan(0, |n, p| Some(std::mem::replace(n, *n + p.len()))).skip(1).collect();
        let mut at = 0;
        let timed = all.iter().enumerate().map(|(i, t)| {
            at += if i == 0 {
                0
            } else if begins.contains(&i) {
                1000
            } else {
                100
            };
            (*t, at)
        });
        let splits = splits(&before(&all), &timed.collect::<Vec<_>>());
        let looks: Vec<_> = splits.iter().map(|s| s.look_ms.unwrap()).collect();
        assert_eq!(looks, [0, 4000, 1000, 1000]);
    }

    #[test]
    fn a_case_to_practice_has_only_the_stages_that_were_left() {
        let last_layer = turns(&format!("U {} U' {}", OLL[2], PLL[1]));
        let timed = |all: &[Turn]| (0..).step_by(100).zip(all).map(|(at, t)| (*t, at)).collect::<Vec<_>>();
        let names =
            |all: &[Turn]| splits(&before(all), &timed(all)).into_iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names(&last_layer), ["OLL", "PLL"]);
        assert_eq!(names(&turns(PLL[0])), [""; 0]);
    }

    #[test]
    fn another_way_of_solving_gets_no_bars_instead_of_wrong_ones() {
        let mut rng = random();
        let none = |all: &[Turn]| {
            let timed: Vec<_> = (0..).step_by(100).zip(all).map(|(at, t)| (*t, at)).collect();
            assert_eq!(splits(&before(all), &timed), [], "{all:?}");
        };
        // As a computer does it, where nothing is done until the end.
        for _ in 0..500 {
            let all: Vec<Turn> = (0..30)
                .map(|_| {
                    let amount = *[Amount::Cw, Amount::Ccw].choose(&mut rng).unwrap();
                    Turn::new(*Face::ALL.choose(&mut rng).unwrap(), amount)
                })
                .collect();
            none(&all);
        }
        // Blocks on the left and on the right first, then the top corners, and the middle layer last.
        let blocks = "F L2 D B' R' U2 R U B2 r U' r' U R U' R2 U R";
        none(&turns(&format!("{blocks} R U R' U' R' F R F' M' U M U2 M' U' M2 U M2 U M' U2 M2 U2 M'")));
        // Layer by layer, and the last corners are turned where they are.
        let (mut all, [.., layers, _, _]) = solve(&mut rng);
        all.truncate(layers);
        all.extend(turns(
            "U R U' L' U R' U' L U' R' D' R D R' D' R D U R' D' R D R' D' R D R' D' R D R' D' R D U'",
        ));
        none(&all);
    }

    #[test]
    fn a_goal_is_reached_whichever_side_it_was_begun_on() {
        let case = before(&turns(&format!("{} {}", OLL[0], PLL[0])));
        let turned = |text: &str| case.turned(turns(text));
        assert!(Goal::F2l.is_reached(&case) && !Goal::Oll.is_reached(&case));
        assert!(Goal::Cross.is_reached(&case) && !Goal::Cross.is_reached(&turned("R F")));
        assert!(Goal::Oll.is_reached(&turned(OLL[0])) && !Goal::Solved.is_reached(&turned(OLL[0])));
    }
}
