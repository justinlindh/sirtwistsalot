//! Cubes that look nice.

use crate::Cube;

pub struct Pattern {
    pub id: &'static str,
    pub name: &'static str,
    pub cube: Cube,
}

pub fn all() -> Vec<Pattern> {
    todo!("package A")
}
