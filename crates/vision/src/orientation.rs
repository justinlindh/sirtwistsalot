//! Which color faces which way.
//!
//! A color is named by the face it usually has: white is U, red R, green F, yellow D, orange L and blue B.

use twist_cube::Face;

fn normal(face: Face) -> [i8; 3] {
    twist_cube::place(face.index() * 9 + 4).normal
}

fn facing(normal: [i8; 3]) -> Option<Face> {
    Face::ALL.into_iter().find(|f| self::normal(*f) == normal)
}

/// The color on each of the machine's faces, U R F D L B, for a cube with these colors up and in front.
/// `None` if the two are the same or opposite.
pub fn colors_by_side(up: Face, front: Face) -> Option<[Face; 6]> {
    let (u, f) = (normal(up), normal(front));
    let right = facing([u[1] * f[2] - u[2] * f[1], u[2] * f[0] - u[0] * f[2], u[0] * f[1] - u[1] * f[0]])?;
    Some([up, right, front, up.opposite(), right.opposite(), front.opposite()])
}

/// All 24 ways a cube can lie, as the colors up and in front.
pub fn all() -> impl Iterator<Item = (Face, Face)> {
    Face::ALL
        .into_iter()
        .flat_map(|up| Face::ALL.map(|front| (up, front)))
        .filter(|(up, front)| colors_by_side(*up, *front).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_24_ways() {
        assert_eq!(colors_by_side(Face::U, Face::F), Some(Face::ALL));
        assert_eq!(all().count(), 24);
        let mut seen: Vec<_> = all().filter_map(|(u, f)| colors_by_side(u, f)).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 24);
        assert_eq!(colors_by_side(Face::U, Face::D), None);
    }
}
