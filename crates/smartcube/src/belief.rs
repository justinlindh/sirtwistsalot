//! Correcting a cube that is wrong about itself.
//!
//! A smart cube only counts turns, from a state that it took for solved. If that was wrong, what it believes
//! differs from its stickers. The difference stays the same however the cube is turned.

use serde::{Deserialize, Serialize};
use twist_cube::Cube;

use crate::pieces::{colors, homes};

/// For each sticker that the cube believes to have somewhere, the one that is really there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<u8>", into = "Vec<u8>")]
pub struct Difference([u8; 54]);

impl Default for Difference {
    fn default() -> Self {
        Difference(std::array::from_fn(|i| i as u8))
    }
}

impl TryFrom<Vec<u8>> for Difference {
    type Error = &'static str;

    fn try_from(v: Vec<u8>) -> Result<Self, Self::Error> {
        let stickers: [u8; 54] = v.try_into().map_err(|_| "a difference has 54 numbers")?;
        // Anything that isn't one would show an impossible cube.
        let possible = stickers.iter().all(|s| *s < 54) && homes(&colors(&stickers)) == Some(stickers);
        possible.then_some(Difference(stickers)).ok_or("these numbers aren't a difference")
    }
}

impl From<Difference> for Vec<u8> {
    fn from(d: Difference) -> Self {
        d.0.to_vec()
    }
}

impl Difference {
    /// What makes the one cube out of the other. `None` if one of them isn't possible.
    pub fn between(believed: &Cube, real: &Cube) -> Option<Self> {
        let (believed, real) = (homes(believed)?, homes(real)?);
        let mut out = [0; 54];
        for (b, r) in believed.into_iter().zip(real) {
            out[usize::from(b)] = r;
        }
        Some(Difference(out))
    }

    pub fn is_none(&self) -> bool {
        *self == Difference::default()
    }

    /// The real cube.
    pub fn correct(&self, believed: &Cube) -> Cube {
        homes(believed).map_or(*believed, |b| colors(&b.map(|sticker| self.0[usize::from(sticker)])))
    }
}

#[cfg(test)]
mod tests {
    use rand::{Rng, SeedableRng, rngs::StdRng};
    use twist_types::{Amount, Face, Turn};

    use super::*;

    #[test]
    fn the_difference_stays_the_same_however_the_cube_is_turned() {
        let seed = rand::rng().random();
        println!("seed {seed}");
        let mut rng = StdRng::seed_from_u64(seed);
        let turn = |rng: &mut StdRng| Turn::new(Face::ALL[rng.random_range(0..6)], Amount::Cw);
        for _ in 0..50 {
            let mut real = Cube::solved().turned((0..40).map(|_| turn(&mut rng)));
            let mut believed = Cube::solved().turned((0..40).map(|_| turn(&mut rng)));
            let difference = Difference::between(&believed, &real).unwrap();
            for _ in 0..40 {
                let t = turn(&mut rng);
                real.turn(t);
                believed.turn(t);
                assert_eq!(difference.correct(&believed), real);
            }
            let text: Vec<u8> = difference.into();
            assert_eq!(Difference::try_from(text), Ok(difference));
        }
    }

    #[test]
    fn a_cube_that_is_right_needs_no_correction() {
        let cube = Cube::solved().turned([Turn::new(Face::R, Amount::Cw), Turn::new(Face::U, Amount::Half)]);
        assert!(Difference::between(&cube, &cube).unwrap().is_none());
        assert_eq!(Difference::default().correct(&cube), cube);
        assert!(Difference::try_from(vec![0; 54]).is_err());
        assert!(Difference::try_from(vec![200; 54]).is_err());
    }
}
