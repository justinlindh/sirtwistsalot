//! From places on the cube to places in a picture.

use twist_cube::Face;

use crate::{Calibration, Quad};

/// A perspective map from a flat square, 0 to 1 across and down, to a picture.
#[derive(Clone, Copy, Debug)]
pub struct Map([f32; 8]);

impl Map {
    pub fn new(quad: &Quad) -> Self {
        let [a, b, c, d] = *quad;
        let sum = [a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]];
        let (e, f) = ([b[0] - c[0], b[1] - c[1]], [d[0] - c[0], d[1] - c[1]]);
        let area = e[0] * f[1] - f[0] * e[1];
        // Corners on one line can't be mapped. Without perspective the result is at least finite.
        let k = if area.abs() > 1e-9 { 1.0 / area } else { 0.0 };
        let g = (sum[0] * f[1] - f[0] * sum[1]) * k;
        let h = (e[0] * sum[1] - sum[0] * e[1]) * k;
        Map([
            b[0] - a[0] + g * b[0],
            d[0] - a[0] + h * d[0],
            a[0],
            b[1] - a[1] + g * b[1],
            d[1] - a[1] + h * d[1],
            a[1],
            g,
            h,
        ])
    }

    pub fn at(&self, u: f32, v: f32) -> [f32; 2] {
        let m = &self.0;
        let w = 1.0 / (m[6] * u + m[7] * v + 1.0);
        [(m[0] * u + m[1] * v + m[2]) * w, (m[3] * u + m[4] * v + m[5]) * w]
    }

    /// The outline of one of a face's nine stickers.
    pub fn sticker(&self, index: usize) -> Quad {
        let (col, row) = ((index % 3) as f32, (index / 3) as f32);
        let edge = 0.05;
        [[edge, edge], [1.0 - edge, edge], [1.0 - edge, 1.0 - edge], [edge, 1.0 - edge]]
            .map(|[u, v]| self.at((col + u) / 3.0, (row + v) / 3.0))
    }
}

/// How far to the side of its middle a tip can hide its face, in millimeters. The camera sees a little
/// more than the tip's own diagonal, since the tip is nearer than the face.
const TIP_SIDE: f32 = crate::TIP_HALF * std::f32::consts::SQRT_2 * 1.17;

/// Whether a square tip leaves this place on its face in view. Places run 0 to 1 across and down.
///
/// The tip hides a strip from the middle of the face to the corner furthest from the camera.
pub fn beside_tip(face: Face, [u, v]: [f32; 2]) -> bool {
    let (sin, cos) = Axes::of(face).toward(seen_from_top(face)).to_radians().sin_cos();
    let (u, v) = ((u - 0.5) * 2.0 * HALF, (v - 0.5) * 2.0 * HALF);
    let (nearer, sideways) = (u * cos + v * sin, v * cos - u * sin);
    sideways.abs() > TIP_SIDE || nearer > TIP_SIDE
}

/// Half the width of the cube in millimeters.
const HALF: f32 = 28.0;

/// The faces that the top camera sees. The lower one sees the others.
pub fn seen_from_top(face: Face) -> bool {
    matches!(face, Face::U | Face::L | Face::B)
}

/// Across, down and outward from the middle of a face, as seen from outside the cube.
#[derive(Clone, Copy, Debug)]
pub struct Axes {
    right: [f32; 3],
    down: [f32; 3],
    out: [f32; 3],
}

impl Axes {
    pub fn of(face: Face) -> Self {
        let first = face.index() * 9;
        let at = |i: usize| twist_cube::place(first + i).cubie.map(f32::from);
        let less = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|i| a[i] - b[i]);
        Axes { right: less(at(5), at(4)), down: less(at(7), at(4)), out: at(4) }
    }

    /// A place in millimeters from the middle of the face, seen from the cube's center.
    pub fn place(&self, u: f32, v: f32, height: f32) -> [f32; 3] {
        std::array::from_fn(|i| self.right[i] * u + self.down[i] * v + self.out[i] * (HALF + height))
    }

    /// The direction of the camera as it looks from this face, in degrees clockwise from the right.
    /// Both cameras look along a long diagonal of the cube.
    pub fn toward(&self, top: bool) -> f32 {
        let camera = if top { [-1.0, 1.0, -1.0] } else { [1.0, -1.0, 1.0] };
        let along = |a: [f32; 3]| (0..3).map(|i| a[i] * camera[i]).sum::<f32>();
        along(self.down).atan2(along(self.right)).to_degrees()
    }
}

/// A whole camera, worked out from where it sees the corners of three faces.
#[derive(Clone, Copy, Debug)]
pub struct Projection([f32; 11]);

impl Projection {
    /// `None` if the corners don't fit any camera.
    pub fn new(calibration: &Calibration, top: bool) -> Option<Self> {
        // Least squares over the twelve known corners, for the eleven free numbers of a camera.
        let mut normal = [[0.0f64; 12]; 11];
        for face in Face::ALL.into_iter().filter(|f| seen_from_top(*f) == top) {
            let axes = Axes::of(face);
            let corners = [[-HALF, -HALF], [HALF, -HALF], [HALF, HALF], [-HALF, HALF]];
            for ([u, v], seen) in corners.into_iter().zip(calibration.faces[face.index()]) {
                // Lengths in half cubes keep the numbers alike in size.
                let [x, y, z] = axes.place(u, v, 0.0).map(|a| f64::from(a / HALF));
                for (axis, s) in seen.into_iter().enumerate() {
                    let s = f64::from(s);
                    let mut row = [0.0; 12];
                    row[axis * 4..axis * 4 + 4].copy_from_slice(&[x, y, z, 1.0]);
                    row[8..12].copy_from_slice(&[-s * x, -s * y, -s * z, s]);
                    for i in 0..11 {
                        for j in 0..12 {
                            normal[i][j] += row[i] * row[j];
                        }
                    }
                }
            }
        }
        solve(normal).map(|m| Projection(m.map(|v| v as f32)))
    }

    pub fn at(&self, place: [f32; 3]) -> [f32; 2] {
        let m = &self.0;
        let [x, y, z] = place.map(|a| a / HALF);
        let w = 1.0 / (m[8] * x + m[9] * y + m[10] * z + 1.0);
        [(m[0] * x + m[1] * y + m[2] * z + m[3]) * w, (m[4] * x + m[5] * y + m[6] * z + m[7]) * w]
    }
}

/// Solves eleven equations by elimination. The last column is the right side.
fn solve(mut m: [[f64; 12]; 11]) -> Option<[f64; 11]> {
    for col in 0..11 {
        let pivot = (col..11).max_by(|a, b| m[*a][col].abs().total_cmp(&m[*b][col].abs()))?;
        if m[pivot][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, pivot);
        let lead = m[col];
        for (row, line) in m.iter_mut().enumerate() {
            if row != col {
                let k = line[col] / lead[col];
                line.iter_mut().zip(lead).for_each(|(a, b)| *a -= k * b);
            }
        }
    }
    Some(std::array::from_fn(|i| m[i][11] / m[i][i]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_passes_through_its_corners() {
        let quad = [[0.1, 0.2], [0.7, 0.1], [0.9, 0.8], [0.2, 0.6]];
        let map = Map::new(&quad);
        for (corner, [u, v]) in quad.iter().zip([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]) {
            let p = map.at(u, v);
            assert!((p[0] - corner[0]).abs() < 1e-5 && (p[1] - corner[1]).abs() < 1e-5);
        }
    }
}
