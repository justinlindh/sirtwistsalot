//! Reads turns as people write them.

use crate::{Amount, Face, Turn};

/// The most turns a text may stand for once its repeats are written out.
pub const MAX_TURNS: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    /// Face turns only. Wide turns, slices and rotations have been converted.
    pub turns: Vec<Turn>,
    /// Which colors end up on top and in front, if the text rotated the whole cube.
    pub hold: Option<Hold>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hold {
    pub up: Face,
    pub front: Face,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct NotationError {
    /// Characters from the start of the text.
    pub at: usize,
    pub message: String,
}

fn error<T>(at: usize, message: impl Into<String>) -> Result<T, NotationError> {
    Err(NotationError { at, message: message.into() })
}

/// Reads face turns, wide turns (`Rw`, `r`), slices (`M E S`), rotations (`x y z`) and brackets with
/// repeats. Text after `//` is a comment, up to the end of its line.
pub fn parse(text: &str) -> Result<Parsed, NotationError> {
    read(text).map(|moves| convert(&moves))
}

/// One turn as somebody wrote it, and what the outer sides do for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// In its short form, such as `R2`, `r'`, `M` or `y`.
    pub name: String,
    /// Two for a middle layer, and none for turning the whole cube.
    pub turns: Vec<Turn>,
    /// Which colors are on top and in front afterwards.
    pub hold: Hold,
}

/// Reads the same as [`parse`], but keeps the turns apart as they were written.
pub fn written(text: &str) -> Result<Vec<Written>, NotationError> {
    let mut at = Face::ALL;
    let one = |m: &Move| Written { name: m.name(), turns: m.carry_out(&mut at), hold: hold(&at) };
    Ok(read(text)?.iter().map(one).collect())
}

/// All turns in order, with repeats written out.
fn read(text: &str) -> Result<Vec<Move>, NotationError> {
    let mut reader = Reader { chars: text.chars().collect(), at: 0 };
    // The innermost open bracket is last. The first entry is the text outside all brackets.
    let mut open: Vec<Group> = vec![Group { at: 0, moves: Vec::new() }];
    while let Some((at, c)) = reader.next_symbol() {
        let mut moves = match c {
            '(' => {
                open.push(Group { at, moves: Vec::new() });
                continue;
            }
            ')' => {
                let group = match open.pop() {
                    Some(group) if !open.is_empty() => group.moves,
                    _ => return error(at, "This bracket closes nothing"),
                };
                reader.skip_space();
                let suffix = reader.suffix()?;
                let times = suffix.number.map_or(1, |(_, n)| n);
                if let Some((at, 0)) = suffix.number {
                    return error(at, "A repeat must be at least 1");
                }
                if weight(&group).saturating_mul(times) > MAX_TURNS {
                    return error(suffix.number.map_or(at, |(at, _)| at), too_long());
                }
                let mut moves = group.repeat(times);
                if suffix.prime {
                    moves.reverse();
                    moves.iter_mut().for_each(|m| m.quarters = -m.quarters);
                }
                moves
            }
            _ => vec![reader.single(at, c)?],
        };
        if let Some(group) = open.last_mut() {
            group.moves.append(&mut moves);
            if weight(&group.moves) > MAX_TURNS {
                return error(at, too_long());
            }
        }
    }
    match (open.pop(), open.is_empty()) {
        (Some(all), true) => Ok(all.moves),
        (Some(unclosed), false) => error(unclosed.at, "This bracket is never closed"),
        (None, _) => Ok(Vec::new()),
    }
}

fn too_long() -> String {
    format!("That makes more than {MAX_TURNS} turns")
}

struct Group {
    at: usize,
    moves: Vec<Move>,
}

/// A turn as written, before conversion to face turns.
#[derive(Clone, Copy)]
struct Move {
    kind: Kind,
    quarters: i8,
}

#[derive(Clone, Copy)]
enum Kind {
    Face(Face),
    Wide(Face),
    /// The middle layer, turning along with this face.
    Slice(Face),
    /// The whole cube, turning along with this face.
    Rotation(Face),
}

/// How many turns the moves make at most.
fn weight(moves: &[Move]) -> usize {
    moves.iter().map(|m| if matches!(m.kind, Kind::Slice(_)) { 2 } else { 1 }).sum()
}

/// What may follow a turn or a closing bracket.
struct Suffix {
    /// Where the number is, and the number.
    number: Option<(usize, usize)>,
    prime: bool,
}

struct Reader {
    chars: Vec<char>,
    at: usize,
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn skip_space(&mut self) {
        // The last two are invisible characters that copying from web pages can leave behind.
        while self.peek().is_some_and(|c| c.is_whitespace() || matches!(c, '\u{200b}' | '\u{feff}')) {
            self.at += 1;
        }
    }

    /// The next character that isn't space or comment, and its position.
    fn next_symbol(&mut self) -> Option<(usize, char)> {
        loop {
            self.skip_space();
            if self.chars[self.at..].starts_with(&['/', '/']) {
                while self.peek().is_some_and(|c| c != '\n' && c != '\r') {
                    self.at += 1;
                }
                continue;
            }
            let found = self.peek().map(|c| (self.at, c));
            self.at += 1;
            return found;
        }
    }

    fn single(&mut self, at: usize, c: char) -> Result<Move, NotationError> {
        let mut kind = match c {
            'x' => Kind::Rotation(Face::R),
            'y' => Kind::Rotation(Face::U),
            'z' => Kind::Rotation(Face::F),
            'M' => Kind::Slice(Face::L),
            'E' => Kind::Slice(Face::D),
            'S' => Kind::Slice(Face::F),
            _ => match (Face::from_letter(c), Face::from_letter(c.to_ascii_uppercase())) {
                (Some(face), _) => Kind::Face(face),
                (None, Some(face)) => Kind::Wide(face),
                _ => return error(at, unknown(c)),
            },
        };
        if self.peek() == Some('w') {
            let Kind::Face(face) = kind else {
                return error(self.at, "Only U, R, F, D, L and B can be followed by w");
            };
            kind = Kind::Wide(face);
            self.at += 1;
        }
        let suffix = self.suffix()?;
        let quarters = match suffix.number {
            None => 1,
            Some((_, n @ 1..=3)) => n as i8,
            Some((at, _)) => return error(at, "A turn can be repeated 2 or 3 times at most"),
        };
        Ok(Move { kind, quarters: if suffix.prime { -quarters } else { quarters } })
    }

    /// A number and a prime, both optional and in either order.
    fn suffix(&mut self) -> Result<Suffix, NotationError> {
        let mut suffix = Suffix { number: None, prime: false };
        while let Some(c) = self.peek() {
            if is_prime(c) {
                if suffix.prime {
                    return error(self.at, "There is a second ' here");
                }
                suffix.prime = true;
                self.at += 1;
            } else if c.is_ascii_digit() {
                if suffix.number.is_some() {
                    return error(self.at, "There is a second number here");
                }
                let start = self.at;
                let mut number = 0usize;
                while let Some(digit) = self.peek().and_then(|c| c.to_digit(10)) {
                    number = number.saturating_mul(10).saturating_add(digit as usize);
                    self.at += 1;
                }
                suffix.number = Some((start, number));
            } else {
                break;
            }
        }
        Ok(suffix)
    }
}

fn is_prime(c: char) -> bool {
    matches!(c, '\'' | '’' | '‘' | '‛' | '′' | '`' | '´' | 'ʼ' | '＇' | 'i')
}

fn unknown(c: char) -> String {
    match c {
        _ if is_prime(c) && c != 'i' => "This ' has no turn before it".into(),
        '0'..='9' => "This number has no turn before it".into(),
        'w' => "This w has no turn before it".into(),
        '[' | ']' | '{' | '}' => "Only round brackets work here".into(),
        '/' => "A comment starts with two slashes".into(),
        'X' | 'Y' | 'Z' => format!("Write {} for turning the whole cube", c.to_ascii_lowercase()),
        'm' | 'e' | 's' => format!("Write {} for the middle layer", c.to_ascii_uppercase()),
        _ => format!("{c} isn't a turn"),
    }
}

impl Move {
    fn name(&self) -> String {
        let letter = match self.kind {
            Kind::Face(face) => face.letter(),
            Kind::Wide(face) => face.letter().to_ascii_lowercase(),
            Kind::Slice(Face::L) => 'M',
            Kind::Slice(Face::D) => 'E',
            Kind::Slice(_) => 'S',
            Kind::Rotation(Face::R) => 'x',
            Kind::Rotation(Face::U) => 'y',
            Kind::Rotation(_) => 'z',
        };
        let how = match self.quarters.rem_euclid(4) {
            2 => "2",
            3 => "'",
            _ => "",
        };
        format!("{letter}{how}")
    }

    /// The turns of outer sides that do the same. `at` says which side of the solved cube is where the
    /// writer sees each side, and moves along.
    fn carry_out(&self, at: &mut [Face; 6]) -> Vec<Turn> {
        let turn = |face: Face, quarters: i8| {
            let amount = match quarters.rem_euclid(4) {
                1 => Amount::Cw,
                2 => Amount::Half,
                3 => Amount::Ccw,
                _ => return None,
            };
            Some(Turn::new(at[face.index()], amount))
        };
        let quarters = self.quarters;
        let (turns, along) = match self.kind {
            Kind::Face(face) => ([turn(face, quarters), None], None),
            Kind::Wide(face) => ([turn(face.opposite(), quarters), None], Some(face)),
            Kind::Slice(face) => ([turn(face, -quarters), turn(face.opposite(), quarters)], Some(face)),
            Kind::Rotation(face) => ([None, None], Some(face)),
        };
        if let Some(about) = along {
            for _ in 0..quarters.rem_euclid(4) {
                rotate(at, about);
            }
        }
        turns.into_iter().flatten().collect()
    }
}

fn hold(at: &[Face; 6]) -> Hold {
    Hold { up: at[Face::U.index()], front: at[Face::F.index()] }
}

fn convert(moves: &[Move]) -> Parsed {
    let mut at = Face::ALL;
    let turns = moves.iter().flat_map(|m| m.carry_out(&mut at)).collect();
    Parsed { turns, hold: (at != Face::ALL).then(|| hold(&at)) }
}

/// Turns the whole cube a quarter clockwise, as seen from `about`.
fn rotate(at: &mut [Face; 6], about: Face) {
    let ring = match about {
        Face::U => [Face::F, Face::L, Face::B, Face::R],
        Face::D => [Face::F, Face::R, Face::B, Face::L],
        Face::R => [Face::F, Face::U, Face::B, Face::D],
        Face::L => [Face::F, Face::D, Face::B, Face::U],
        Face::F => [Face::U, Face::R, Face::D, Face::L],
        Face::B => [Face::U, Face::L, Face::D, Face::R],
    };
    let old = *at;
    for (i, from) in ring.into_iter().enumerate() {
        at[ring[(i + 1) % 4].index()] = old[from.index()];
    }
}

#[cfg(test)]
mod tests {
    use rand::{Rng, SeedableRng, rngs::StdRng};

    use super::*;
    use crate::{Cube, place};

    fn in_a_row(text: &str) -> String {
        let turns = parse(text).unwrap_or_else(|e| panic!("{text}: {e:?}")).turns;
        turns.iter().map(Turn::to_string).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn accepts_every_way_of_writing_the_same_thing() {
        for (text, turns) in [
            ("", ""),
            (" \n\t ", ""),
            ("// nothing here", ""),
            ("R U R' U'", "R U R' U'"),
            ("RUR'U'", "R U R' U'"),
            ("R2 R2' R'2 R3 R3' R1", "R2 R2 R2 R' R R"),
            ("R’ R‘ R′ R` R´ Ri R2i", "R' R' R' R' R' R' R2"),
            ("\u{feff}R\u{a0}U\u{2003}F\u{200b}\r\n\r\nD", "R U F D"),
            ("R // right R R\nU //(\r\nF// up", "R U F"),
            ("(R U)2", "R U R U"),
            ("(R U) 2", "R U R U"),
            ("(R U)", "R U"),
            ("()5 (())", ""),
            ("(R U2)'", "U2 R'"),
            ("(R U)2' (R U)'2", "U' R' U' R' U' R' U' R'"),
            ("((R U)2 F)2", "R U R U F R U R U F"),
            ("( R\n( U ) 3 )", "R U U U"),
        ] {
            assert_eq!(in_a_row(text), turns, "{text:?}");
            assert_eq!(parse(text).unwrap().hold, None, "{text:?}");
        }
    }

    #[test]
    fn converts_other_layers_to_face_turns() {
        let hold = |up, front| Some(Hold { up, front });
        for (text, turns, end) in [
            ("x", "", hold(Face::F, Face::D)),
            ("y", "", hold(Face::U, Face::R)),
            ("z", "", hold(Face::L, Face::F)),
            ("x2 y2 z2", "", None),
            ("Rw", "L", hold(Face::F, Face::D)),
            ("r2'", "L2", hold(Face::D, Face::B)),
            ("Uw'", "D'", hold(Face::U, Face::L)),
            ("Fwi", "B'", hold(Face::R, Face::F)),
            ("M", "L' R", hold(Face::B, Face::U)),
            ("M'", "L R'", hold(Face::F, Face::D)),
            ("x U x'", "F", None),
            ("y R", "B", hold(Face::U, Face::R)),
            ("M2 E2 S2", "L2 R2 U2 D2 F2 B2", None),
            ("(r U)'", "U' L'", hold(Face::B, Face::U)),
        ] {
            let parsed = parse(text).unwrap();
            assert_eq!(in_a_row(text), turns, "{text}");
            assert_eq!(parsed.hold, end, "{text}");
        }
    }

    #[test]
    fn keeps_turns_apart_as_written() {
        let tell = |text: &str| {
            let one = |w: &Written| {
                let turns: Vec<_> = w.turns.iter().map(Turn::to_string).collect();
                format!("{}={}/{}{}", w.name, turns.join("+"), w.hold.up.letter(), w.hold.front.letter())
            };
            written(text).unwrap().iter().map(one).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(tell("y R // to the right\nRw2' (M U3)'"), "y=/UR R=B/UR r2=F2/DL U=D/DL M'=F+B'/LU");
        assert_eq!(tell("E S2 z' x3"), "E=D'+U/UL S2=L2+R2/DL z'=/BL x'=/RB");
        assert_eq!(written("R Q"), Err(parse("R Q").unwrap_err()));
    }

    #[test]
    fn errors_point_at_the_character() {
        for (text, at, message) in [
            ("R U Q", 4, "Q isn't a turn"),
            ("R’ U’ ?", 6, "? isn't a turn"),
            ("R // Q\nQ", 7, "Q isn't a turn"),
            ("R ' U", 2, "This ' has no turn before it"),
            ("i", 0, "i isn't a turn"),
            ("R 2", 2, "This number has no turn before it"),
            ("2R", 0, "This number has no turn before it"),
            ("R''", 2, "There is a second ' here"),
            ("R2'2", 3, "There is a second number here"),
            ("R4", 1, "A turn can be repeated 2 or 3 times at most"),
            ("R0", 1, "A turn can be repeated 2 or 3 times at most"),
            ("U Mw", 3, "Only U, R, F, D, L and B can be followed by w"),
            ("rw", 1, "Only U, R, F, D, L and B can be followed by w"),
            ("w", 0, "This w has no turn before it"),
            ("X", 0, "Write x for turning the whole cube"),
            ("R m", 2, "Write M for the middle layer"),
            ("[R U]", 0, "Only round brackets work here"),
            ("R / U", 2, "A comment starts with two slashes"),
            ("R (U (F)", 2, "This bracket is never closed"),
            ("(R (U", 3, "This bracket is never closed"),
            ("R U) F", 3, "This bracket closes nothing"),
            ("(R U)0", 5, "A repeat must be at least 1"),
            ("(R U)501", 5, "That makes more than 1000 turns"),
            ("((((((R)999)999)999)999)999)999", 12, "That makes more than 1000 turns"),
            ("(R)99999999999999999999999999", 3, "That makes more than 1000 turns"),
        ] {
            assert_eq!(parse(text), error(at, message), "{text:?}");
        }
    }

    #[test]
    fn length_is_limited_after_repeats() {
        assert_eq!(parse("(R U)500").unwrap().turns.len(), 1000);
        assert_eq!(parse("(M)500").unwrap().turns.len(), 1000);
        assert!(parse("(M)501").is_err());
        assert!(parse(&"R".repeat(1000)).is_ok());
        assert_eq!(parse(&"R".repeat(1001)).unwrap_err().at, 1000);
        assert!(parse(&"()9999999999".repeat(1000)).is_ok());
    }

    /// Any text at all gives an answer.
    #[test]
    fn never_panics() {
        let mut rng = StdRng::seed_from_u64(4);
        let alphabet: Vec<char> = "URFDLBurfdlbMESxyzw()''’2i30/ \n?é".chars().collect();
        for _ in 0..50_000 {
            let length = rng.random_range(0..25);
            let text: String = (0..length).map(|_| alphabet[rng.random_range(0..alphabet.len())]).collect();
            if let Err(e) = parse(&text) {
                assert!(e.at < text.chars().count(), "{text:?} {e:?}");
            }
        }
    }

    /// Turns layers by geometry, centers included, as a check that shares nothing with `convert`.
    ///
    /// `layers` picks positions along the outward direction of `face`.
    fn turn_layers(cube: &mut [Face; 54], face: Face, layers: &[i8], quarters: i8) {
        let axis = place(face.index() * 9 + 4).normal;
        let dot = |v: [i8; 3]| (0..3).map(|i| v[i] * axis[i]).sum::<i8>();
        let rotate = |v: [i8; 3]| -> [i8; 3] {
            let along = dot(v);
            std::array::from_fn(|i| {
                let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                v[j] * axis[k] - v[k] * axis[j] + axis[i] * along
            })
        };
        for _ in 0..quarters.rem_euclid(4) {
            let old = *cube;
            for (from, color) in old.iter().enumerate() {
                let p = place(from);
                if layers.contains(&dot(p.cubie)) {
                    let (cubie, normal) = (rotate(p.cubie), rotate(p.normal));
                    let to = (0..54).find(|s| place(*s).cubie == cubie && place(*s).normal == normal);
                    cube[to.unwrap()] = *color;
                }
            }
        }
    }

    /// Writes random turns, and applies them to `cube` as written.
    fn random_text(rng: &mut StdRng, cube: &mut [Face; 54], depth: usize) -> String {
        let mut text = String::new();
        for _ in 0..rng.random_range(0..6) {
            if depth > 0 && rng.random_bool(0.2) {
                let (seed, times) = (rng.random(), rng.random_range(1..4));
                let mut inner = String::new();
                for _ in 0..times {
                    inner = random_text(&mut StdRng::seed_from_u64(seed), cube, depth - 1);
                }
                text += &format!("({inner}){times} ");
                continue;
            }
            let (letter, face, layers): (_, _, &[i8]) = match rng.random_range(0..21) {
                n @ 0..6 => (Face::ALL[n].letter().to_string(), Face::ALL[n], &[1]),
                n @ 6..12 => (format!("{}w", Face::ALL[n - 6].letter()), Face::ALL[n - 6], &[0, 1]),
                n @ 12..15 => {
                    let face = [Face::R, Face::U, Face::F][n - 12];
                    (face.letter().to_ascii_lowercase().to_string(), face, &[0, 1])
                }
                n @ 15..18 => {
                    let (letter, face) = [("M", Face::L), ("E", Face::D), ("S", Face::F)][n - 15];
                    (letter.into(), face, &[0])
                }
                n => {
                    let (letter, face) = [("x", Face::R), ("y", Face::U), ("z", Face::F)][n - 18];
                    (letter.into(), face, &[-1, 0, 1])
                }
            };
            let (suffix, quarters) =
                [("", 1), ("2", 2), ("'", -1), ("2'", -2), ("’", -1), ("i", -1)][rng.random_range(0..6)];
            turn_layers(cube, face, layers, quarters);
            text += &format!("{letter}{suffix}{}", [" ", "", "\n"][rng.random_range(0..3)]);
        }
        text
    }

    #[test]
    fn parse_apply_and_inverse_agree() {
        let mut rng = StdRng::seed_from_u64(5);
        for _ in 0..500 {
            let mut truth = Cube::solved().0;
            let text = random_text(&mut rng, &mut truth, 2);
            let parsed = parse(&text).unwrap_or_else(|e| panic!("{text:?}: {e:?}"));
            let turned = Cube::solved().turned(parsed.turns.iter().copied());

            // Holding the turned cube as told must show the same stickers as doing it by hand.
            let hold = parsed.hold.unwrap_or(Hold { up: Face::U, front: Face::F });
            assert_eq!((truth[4], truth[22]), (hold.up, hold.front), "{text:?}");
            let tilts = [(Face::R, 0), (Face::R, 1), (Face::R, 2), (Face::R, 3), (Face::F, 1), (Face::F, 3)];
            let held = tilts.iter().flat_map(|tilt| (0..4).map(move |spin| [*tilt, (Face::U, spin)]));
            let held = held
                .map(|ways| {
                    let mut cube = turned.0;
                    ways.iter().for_each(|(face, n)| turn_layers(&mut cube, *face, &[-1, 0, 1], *n));
                    cube
                })
                .find(|cube| cube[4] == hold.up && cube[22] == hold.front)
                .unwrap();
            assert_eq!(held, truth, "{text:?}");

            let apart = written(&text).unwrap();
            assert_eq!(
                apart.iter().flat_map(|w| w.turns.clone()).collect::<Vec<_>>(),
                parsed.turns,
                "{text:?}"
            );
            assert_eq!(apart.last().map_or(hold, |w| w.hold), hold, "{text:?}");
            let names: Vec<_> = apart.iter().map(|w| w.name.as_str()).collect();
            assert_eq!(parse(&names.join(" ")).unwrap(), parsed, "{text:?}");

            let back = turned.turned(parsed.turns.iter().rev().map(|t| t.inverse()));
            assert!(back.is_solved(), "{text:?}");

            let there_and_back = parse(&format!("({text}) ({text})'")).unwrap();
            assert_eq!(there_and_back.hold, None, "{text:?}");
            assert!(Cube::solved().turned(there_and_back.turns).is_solved(), "{text:?}");
        }
    }
}
