//! Lets the cube on the running page turn its sides. The Pi only says how it stands after each turn, so the turn
//! is found by comparing.
use heapless::Vec;

/// A single turn takes this long, if nothing hurries it.
pub(crate) const TURN_MS: u64 = 160;
/// So many turns can be told from a single change.
const MOST: usize = 2;

pub(crate) type Cube = [u8; 54];

/// One side, by its number, and how many quarters clockwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Twist {
    pub face: u8,
    pub quarters: u8,
}

type Spot = ([i8; 3], [i8; 3]);

/// Which way each side looks, and where its columns and rows go. x is to the right, y up, z to the viewer.
const SIDES: [[[i8; 3]; 3]; 6] = [
    [[0, 1, 0], [1, 0, 0], [0, 0, 1]],
    [[1, 0, 0], [0, 0, -1], [0, -1, 0]],
    [[0, 0, 1], [1, 0, 0], [0, -1, 0]],
    [[0, -1, 0], [1, 0, 0], [0, 0, -1]],
    [[-1, 0, 0], [0, 0, 1], [0, -1, 0]],
    [[0, 0, -1], [-1, 0, 0], [0, -1, 0]],
];

/// The piece that a sticker is on, and which way it looks.
const fn spot(sticker: usize) -> Spot {
    let [out, columns, rows] = SIDES[sticker / 9];
    let (column, row) = ((sticker % 3) as i8 - 1, (sticker % 9 / 3) as i8 - 1);
    let mut piece = [0; 3];
    let mut i = 0;
    while i < 3 {
        piece[i] = out[i] + columns[i] * column + rows[i] * row;
        i += 1;
    }
    (piece, out)
}

const fn same(a: Spot, b: Spot) -> bool {
    let mut i = 0;
    while i < 3 {
        if a.0[i] != b.0[i] || a.1[i] != b.1[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// A quarter turn clockwise, as seen from outside along `out`.
const fn quarter(v: [i8; 3], out: [i8; 3]) -> [i8; 3] {
    // What is along the axis stays, and the rest goes to its cross product with the axis.
    let along = v[0] * out[0] + v[1] * out[1] + v[2] * out[2];
    [
        v[1] * out[2] - v[2] * out[1] + out[0] * along,
        v[2] * out[0] - v[0] * out[2] + out[1] * along,
        v[0] * out[1] - v[1] * out[0] + out[2] * along,
    ]
}

/// For each side, where each sticker comes from in a quarter turn.
const MAPS: [[u8; 54]; 6] = {
    let mut maps = [[0; 54]; 6];
    let mut face = 0;
    while face < 6 {
        let out = SIDES[face][0];
        let mut from = 0;
        while from < 54 {
            let (piece, looks) = spot(from);
            let turns = piece[0] * out[0] + piece[1] * out[1] + piece[2] * out[2] == 1;
            let now = if turns { (quarter(piece, out), quarter(looks, out)) } else { (piece, looks) };
            let mut to = 0;
            while !same(spot(to), now) {
                to += 1;
            }
            maps[face][to] = from as u8;
            from += 1;
        }
        face += 1;
    }
    maps
};

pub(crate) fn turned(cube: &Cube, twist: Twist) -> Cube {
    let mut out = *cube;
    for _ in 0..twist.quarters {
        let old = out;
        for (to, from) in out.iter_mut().zip(MAPS[usize::from(twist.face)]) {
            *to = old[usize::from(from)];
        }
    }
    out
}

fn all() -> impl Iterator<Item = Twist> {
    (0..18).map(|n| Twist { face: n / 3, quarters: n % 3 + 1 })
}

/// The turns between two cubes, if there are no more than two.
fn between(before: &Cube, after: &Cube) -> Option<Vec<Twist, MOST>> {
    if let Some(one) = all().find(|t| turned(before, *t) == *after) {
        return Vec::from_slice(&[one]).ok();
    }
    all().find_map(|first| {
        let middle = turned(before, first);
        let second = all().find(|t| t.face != first.face && turned(&middle, *t) == *after)?;
        Vec::from_slice(&[first, second]).ok()
    })
}

/// How the cube looks at one moment: how it stands, and by how many degrees each side is behind that.
pub(crate) struct Pose {
    pub cube: Cube,
    pub behind: [i16; 6],
}

pub(crate) struct Twister {
    /// How it stood before the turns.
    before: Cube,
    after: Cube,
    twists: Vec<Twist, MOST>,
    began: u64,
    takes: u64,
    is_known: bool,
}

impl Twister {
    /// `takes` is for one turn, or for all that come at once.
    pub const fn new(takes: u64) -> Self {
        Twister { before: [0; 54], after: [0; 54], twists: Vec::new(), began: 0, takes, is_known: false }
    }

    pub fn forget(&mut self) {
        self.is_known = false;
        self.twists.clear();
    }

    /// It stands like this now. If it can't have got there with a turn or two, it jumps.
    pub fn stands(&mut self, now: u64, cube: &Cube) {
        if self.is_known && *cube == self.after {
            return;
        }
        let twists = if self.is_known { between(&self.after, cube) } else { None };
        (self.before, self.after) = (self.after, *cube);
        self.twists = twists.unwrap_or_default();
        self.began = now;
        self.is_known = true;
    }

    pub fn pose(&self, now: u64) -> Option<Pose> {
        if !self.is_known {
            return None;
        }
        let mut pose = Pose { cube: self.after, behind: [0; 6] };
        let count = self.twists.len() as u64;
        let gone = now.saturating_sub(self.began);
        // Opposite sides turn together, and others one after the other. All of it takes no longer than one turn.
        let opposite = count == 2 && self.twists[0].face % 3 == self.twists[1].face % 3;
        if count == 0 || gone >= self.takes {
            return Some(pose);
        }
        let each = if opposite { self.takes } else { self.takes / count };
        let left = each - gone % each;
        let mut show = |twist: &Twist| {
            // The short way round.
            let quarters = if twist.quarters == 3 { -1 } else { i16::from(twist.quarters) };
            pose.behind[usize::from(twist.face)] =
                (i32::from(quarters) * 90 * left as i32 / each as i32) as i16;
        };
        if opposite {
            self.twists.iter().for_each(show);
        } else {
            let at = (gone / each) as usize;
            show(&self.twists[at]);
            pose.cube = self.twists[..=at].iter().fold(self.before, |cube, t| turned(&cube, *t));
        }
        Some(pose)
    }
}

#[cfg(test)]
mod tests {
    use rand::Rng;
    use twist_cube::{Amount, Cube as Real, Face, Turn};

    use super::*;

    fn numbers(cube: &Real) -> Cube {
        cube.0.map(|f| f.index() as u8)
    }

    fn real(twist: Twist) -> Turn {
        let amount = [Amount::Cw, Amount::Half, Amount::Ccw][usize::from(twist.quarters) - 1];
        Turn::new(Face::ALL[usize::from(twist.face)], amount)
    }

    #[test]
    fn a_turn_here_is_a_turn_of_the_real_cube() {
        let mut rng = rand::rng();
        let mixed = Real::random(&mut rng);
        for twist in all() {
            assert_eq!(turned(&numbers(&mixed), twist), numbers(&mixed.turned([real(twist)])), "{twist:?}");
        }
    }

    #[test]
    fn it_ends_as_it_stands_whatever_happens_between() {
        let mut rng = rand::rng();
        let (mut twister, mut now) = (Twister::new(TURN_MS), 0);
        let mut cube = Real::random(&mut rng);
        assert!(twister.pose(0).is_none());
        for round in 0..300 {
            // Three turns are too many to tell, so it jumps.
            for _ in 0..rng.random_range(0..4) {
                cube.turn(real(Twist { face: rng.random_range(0..6), quarters: rng.random_range(1..4) }));
            }
            twister.stands(now, &numbers(&cube));
            for _ in 0..rng.random_range(0..6) {
                now += rng.random_range(0..60);
                let pose = twister.pose(now).unwrap();
                assert!(pose.behind.iter().all(|b| b.abs() <= 180), "{round}: {:?}", pose.behind);
                assert!(pose.behind.iter().filter(|b| **b != 0).count() <= 2);
            }
            let still = twister.pose(now + TURN_MS).unwrap();
            assert_eq!((still.cube, still.behind), (numbers(&cube), [0; 6]));
        }
    }

    #[test]
    fn one_turn_goes_the_short_way_and_two_follow_each_other() {
        let start = numbers(&Real::solved());
        let (right, up) = (Twist { face: 1, quarters: 3 }, Twist { face: 0, quarters: 1 });
        let mut twister = Twister::new(TURN_MS);
        twister.stands(0, &start);
        twister.stands(1000, &turned(&start, right));
        assert_eq!(twister.pose(1000).unwrap().behind, [0, -90, 0, 0, 0, 0]);
        assert_eq!(twister.pose(1080).unwrap().behind, [0, -45, 0, 0, 0, 0]);
        assert_eq!(twister.pose(1160).unwrap().behind, [0; 6]);

        let before = turned(&start, right);
        let after = turned(&turned(&before, up), right);
        twister.stands(2000, &after);
        let first = twister.pose(2040).unwrap();
        assert_eq!((first.cube, first.behind), (turned(&before, up), [45, 0, 0, 0, 0, 0]));
        let second = twister.pose(2120).unwrap();
        assert_eq!((second.cube, second.behind), (after, [0, -45, 0, 0, 0, 0]));

        // Both at once, as the machine does it.
        let both = turned(&turned(&after, Twist { face: 1, quarters: 1 }), Twist { face: 4, quarters: 2 });
        twister.stands(3000, &both);
        assert_eq!(twister.pose(3080).unwrap().behind, [0, 45, 0, 0, 90, 0]);
    }
}
