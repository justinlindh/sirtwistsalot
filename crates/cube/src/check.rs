//! Tells possible cubes from impossible ones.

use crate::Cube;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Impossible {
    #[error("there must be nine stickers of each color")]
    ColorCount,
    #[error("the centers are out of place")]
    Centers,
    #[error("an edge or corner has colors that no real piece has")]
    UnknownPiece,
    #[error("the same piece appears twice")]
    RepeatedPiece,
    #[error("one corner is twisted")]
    TwistedCorner,
    #[error("one edge is flipped")]
    FlippedEdge,
    #[error("two pieces are swapped")]
    SwappedPieces,
}

impl Cube {
    pub fn check(&self) -> Result<(), Impossible> {
        todo!("package A")
    }

    /// Every possible cube is equally likely.
    pub fn random(_rng: &mut impl rand::Rng) -> Self {
        todo!("package A")
    }
}
