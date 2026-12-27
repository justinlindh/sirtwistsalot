//! How the cube is loaded: which colors point up and to the front.
//!
//! Inside the program a face letter means a side of the machine. People, typed scrambles and the
//! stored reference colors use the usual scheme instead, where U is white and F is green.

use twist_api::ChoiceOption;
use twist_types::{Face, Turn};

use Face::{B, D, F, L, R, U};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Orientation {
    /// The usual letter of the color on each side of the machine, in [`Face::ALL`] order.
    colors: [Face; 6],
}

/// The name of a color by its letter in the usual scheme.
pub fn color_name(face: Face) -> &'static str {
    match face {
        U => "white",
        R => "red",
        F => "green",
        D => "yellow",
        L => "orange",
        B => "blue",
    }
}

/// The face to the right when `up` is on top and `front` in front.
fn right_of(up: Face, front: Face) -> Option<Face> {
    // The four sides in the order they pass the front as the cube is turned clockwise from above.
    let ring = match up {
        U => [F, R, B, L],
        D => [F, L, B, R],
        F => [U, L, D, R],
        B => [U, R, D, L],
        R => [U, F, D, B],
        L => [U, B, D, F],
    };
    ring.iter().position(|f| *f == front).map(|i| ring[(i + 1) % 4])
}

impl Orientation {
    /// `None` if the two colors are the same or opposite.
    pub fn new(up: Face, front: Face) -> Option<Self> {
        let right = right_of(up, front)?;
        Some(Orientation { colors: [up, right, front, up.opposite(), right.opposite(), front.opposite()] })
    }

    pub fn all() -> impl Iterator<Item = (Face, Face)> {
        Face::ALL
            .into_iter()
            .flat_map(|up| Face::ALL.map(|front| (up, front)))
            .filter(|(up, front)| right_of(*up, *front).is_some())
    }

    pub fn key(up: Face, front: Face) -> String {
        format!("{}_{}", color_name(up), color_name(front))
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::all().find(|(u, f)| Self::key(*u, *f) == key).and_then(|(u, f)| Self::new(u, f))
    }

    pub fn options() -> Vec<ChoiceOption> {
        Self::all()
            .map(|(up, front)| {
                let name = color_name(up);
                let label =
                    format!("{}{} up, {} front", name[..1].to_uppercase(), &name[1..], color_name(front));
                ChoiceOption { value: Self::key(up, front), label }
            })
            .collect()
    }

    /// The usual letter of the color on this side of the machine.
    pub fn color_at(&self, side: Face) -> Face {
        self.colors[side.index()]
    }

    /// The side of the machine that shows this color.
    pub fn side_of(&self, color: Face) -> Face {
        Face::ALL[self.colors.iter().position(|c| *c == color).unwrap_or(color.index())]
    }

    /// Turns written for a cube with white on top and green in front, as turns of the motors.
    pub fn motors_for(&self, turns: &[Turn]) -> Vec<Turn> {
        turns.iter().map(|t| Turn::new(self.side_of(t.face), t.amount)).collect()
    }

    /// Turns of the motors, as somebody holding the cube the usual way would write them.
    pub fn usual_for(&self, turn: Turn) -> Turn {
        Turn::new(self.color_at(turn.face), turn.amount)
    }
}

impl Default for Orientation {
    fn default() -> Self {
        Orientation { colors: Face::ALL }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twist_cube::place;
    use twist_types::Amount;

    #[test]
    fn there_are_24_and_each_is_a_real_rotation() {
        assert_eq!(Orientation::all().count(), 24);
        let axis = |f: Face| place(f.index() * 9 + 4).normal.map(i32::from);
        for (up, front) in Orientation::all() {
            let o = Orientation::new(up, front).unwrap();
            let [u, r, f] = [U, R, F].map(|side| axis(o.color_at(side)));
            // A mirrored cube would give -1.
            let volume = r[0] * (u[1] * f[2] - u[2] * f[1]) - r[1] * (u[0] * f[2] - u[2] * f[0])
                + r[2] * (u[0] * f[1] - u[1] * f[0]);
            assert_eq!(volume, 1, "{up:?} {front:?}");
            assert_eq!(Orientation::from_key(&Orientation::key(up, front)), Some(o));
        }
    }

    #[test]
    fn the_usual_way_changes_nothing() {
        assert_eq!(Orientation::new(U, F), Some(Orientation::default()));
    }

    #[test]
    fn turns_follow_their_color() {
        let o = Orientation::new(D, F).unwrap();
        let typed = [Turn::new(R, Amount::Cw), Turn::new(U, Amount::Half)];
        let motors = o.motors_for(&typed);
        assert_eq!(motors, [Turn::new(L, Amount::Cw), Turn::new(D, Amount::Half)]);
        assert_eq!(motors.iter().map(|t| o.usual_for(*t)).collect::<Vec<_>>(), typed);
    }
}
