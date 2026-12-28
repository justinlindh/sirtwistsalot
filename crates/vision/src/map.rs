//! From places on the machine to places in a picture.

use twist_cube::Face;

use crate::design::{self, CUBE_HALF};
use crate::{Calibration, Picture};

type V3 = [f32; 3];

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn less(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: V3) -> V3 {
    let length = dot(a, a).sqrt().max(1e-9);
    a.map(|c| c / length)
}

/// The faces that the top camera sees. The lower one sees the others.
pub fn seen_from_top(face: Face) -> bool {
    matches!(face, Face::U | Face::L | Face::B)
}

/// Across, down and outward from the middle of a face, as seen from outside the cube.
#[derive(Clone, Copy, Debug)]
pub struct Axes {
    right: V3,
    down: V3,
    out: V3,
}

impl Axes {
    pub fn of(face: Face) -> Self {
        let first = face.index() * 9;
        let at = |i: usize| twist_cube::place(first + i).cubie.map(f32::from);
        Axes { right: less(at(5), at(4)), down: less(at(7), at(4)), out: at(4) }
    }

    /// A place in millimeters from the middle of the face, seen from the cube's center.
    pub fn place(&self, u: f32, v: f32, height: f32) -> V3 {
        std::array::from_fn(|i| self.right[i] * u + self.down[i] * v + self.out[i] * (CUBE_HALF + height))
    }

    /// The other way round: across, down, and height above the face.
    pub fn locate(&self, place: V3) -> V3 {
        [dot(place, self.right), dot(place, self.down), dot(place, self.out) - CUBE_HALF]
    }

    /// The direction of the tip's corner that is nearest to a camera, in degrees clockwise from the right.
    pub fn toward(&self, camera: V3) -> f32 {
        let along = |a: V3| dot(a, camera).signum();
        along(self.down).atan2(along(self.right)).to_degrees()
    }
}

/// The corners of a face, in the order of stickers 0, 2, 8 and 6.
const CORNERS: [[f32; 2]; 4] =
    [[-CUBE_HALF, -CUBE_HALF], [CUBE_HALF, -CUBE_HALF], [CUBE_HALF, CUBE_HALF], [-CUBE_HALF, CUBE_HALF]];

/// How far the corners may be from the design's expected lens, as shares of its focal length and of the
/// picture's width. Corners placed by hand say little about the focal length, so the design counts too.
const FOCAL_SPREAD: f64 = 0.04;
const CORNER_SPREAD: f64 = 0.0015;

/// Where a camera is and how it looks, worked out from where it sees the corners of three faces.
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    pub position: V3,
    right: V3,
    down: V3,
    forward: V3,
    /// As shares of the picture's width and height.
    focal: [f32; 2],
}

impl Projection {
    /// Starts from the design's camera and adjusts it until all corners fit as well as they can together.
    ///
    /// That evens out mistakes in single corners, which are placed by hand.
    pub fn new(calibration: &Calibration, top: bool, picture: &Picture) -> Self {
        let aspect = picture.width as f32 / picture.height.max(1) as f32;
        let position = design::TOP_CAMERA.map(|c| if top { c } else { -c });
        let forward = unit(position.map(|c| -c));
        let right = unit(cross(forward, [0.0, 1.0, 0.0]));
        let mut camera = Projection {
            position,
            right,
            down: cross(forward, right),
            forward,
            focal: [design::FOCAL, design::FOCAL * aspect],
        };
        let seen: Vec<(V3, [f32; 2])> = Face::ALL
            .into_iter()
            .filter(|f| seen_from_top(*f) == top)
            .flat_map(|face| {
                let axes = Axes::of(face);
                let quad = calibration.faces[face.index()];
                (0..4).map(move |i| (axes.place(CORNERS[i][0], CORNERS[i][1], 0.0), quad[i]))
            })
            .collect();
        for _ in 0..12 {
            let Some(step) = camera.improvement(&seen, aspect) else { break };
            camera = camera.moved(step);
        }
        camera
    }

    /// Turned and shifted a little: three angles, three distances in centimeters, and the focal length.
    fn moved(&self, by: [f32; 7]) -> Self {
        let turn = [by[0], by[1], by[2]];
        let turned = |v: V3| {
            let c = cross(turn, v);
            std::array::from_fn(|i| v[i] + c[i])
        };
        let forward = unit(turned(self.forward));
        let right = turned(self.right);
        let along = dot(right, forward);
        let right = unit(std::array::from_fn(|i| right[i] - forward[i] * along));
        Projection {
            position: std::array::from_fn(|i| self.position[i] + by[3 + i] * 10.0),
            right,
            down: cross(forward, right),
            forward,
            focal: self.focal.map(|f| f * by[6].exp()),
        }
    }

    /// One step of least squares.
    fn improvement(&self, seen: &[(V3, [f32; 2])], aspect: f32) -> Option<[f32; 7]> {
        const TINY: f32 = 1e-3;
        let misses = |camera: &Projection| -> Vec<f32> {
            let miss = |(place, at): &(V3, [f32; 2])| {
                let p = camera.at(*place);
                [p[0] - at[0], (p[1] - at[1]) / aspect]
            };
            seen.iter().flat_map(miss).collect()
        };
        let now = misses(self);
        let slopes: [Vec<f32>; 7] = std::array::from_fn(|i| {
            let mut by = [0.0; 7];
            by[i] = TINY;
            misses(&self.moved(by)).iter().zip(&now).map(|(a, b)| (a - b) / TINY).collect()
        });
        let mut m = [[0.0f64; 8]; 7];
        for i in 0..7 {
            for j in 0..7 {
                m[i][j] = slopes[i].iter().zip(&slopes[j]).map(|(a, b)| f64::from(a * b)).sum();
            }
            m[i][7] = -slopes[i].iter().zip(&now).map(|(a, b)| f64::from(a * b)).sum::<f64>();
            m[i][i] += 1e-9;
        }
        let weight = (CORNER_SPREAD / FOCAL_SPREAD).powi(2);
        m[6][6] += weight;
        m[6][7] -= weight * f64::from((self.focal[0] / design::FOCAL).ln());
        let step = solve(m)?.map(|v| v as f32);
        step.iter().all(|v| v.is_finite() && v.abs() < 5.0).then_some(step)
    }

    /// A place in the picture, 0 to 1 across and down.
    pub fn at(&self, place: V3) -> [f32; 2] {
        let d = less(place, self.position);
        let depth = dot(d, self.forward).max(1.0);
        [0.5 + self.focal[0] * dot(d, self.right) / depth, 0.5 + self.focal[1] * dot(d, self.down) / depth]
    }
}

/// Solves equations by elimination. The last column is the right side.
pub fn solve<const N: usize, const WIDE: usize>(mut m: [[f64; WIDE]; N]) -> Option<[f64; N]> {
    for col in 0..N {
        let pivot = (col..N).max_by(|a, b| m[*a][col].abs().total_cmp(&m[*b][col].abs()))?;
        if m[pivot][col].abs() < 1e-15 {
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
    Some(std::array::from_fn(|i| m[i][N] / m[i][i]))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn picture() -> Picture {
        Picture { width: 1600, height: 900, rgb: Vec::new().into() }
    }

    /// The calibration that fits a camera exactly.
    pub fn exact(cameras: [Projection; 2]) -> Calibration {
        let faces = Face::ALL.map(|face| {
            let axes = Axes::of(face);
            CORNERS.map(|[u, v]| cameras[usize::from(seen_from_top(face))].at(axes.place(u, v, 0.0)))
        });
        Calibration {
            faces,
            references: [[1.0; 3]; 6],
            brightness: vec![1.0; 54],
            hidden: vec![],
            exposure_ratio: 8.0,
        }
    }

    pub fn design() -> [Projection; 2] {
        [false, true].map(|top| {
            let faces = [[[0.5; 2]; 4]; 6];
            let any = Calibration {
                faces,
                references: [[1.0; 3]; 6],
                brightness: vec![],
                hidden: vec![],
                exposure_ratio: 8.0,
            };
            let aspect = 16.0 / 9.0;
            let mut camera = Projection::new(&any, top, &picture());
            let position = design::TOP_CAMERA.map(|c| if top { c } else { -c });
            camera.position = position;
            camera.forward = unit(position.map(|c| -c));
            camera.right = unit(cross(camera.forward, [0.0, 1.0, 0.0]));
            camera.down = cross(camera.forward, camera.right);
            camera.focal = [design::FOCAL, design::FOCAL * aspect];
            camera
        })
    }

    #[test]
    fn a_moved_camera_is_found_from_its_corners() {
        let real = design().map(|c| c.moved([0.03, -0.04, 0.05, 0.6, -0.5, 0.4, 0.0]));
        let calibration = exact(real);
        for (top, real) in [false, true].into_iter().zip(real) {
            let found = Projection::new(&calibration, top, &picture());
            for i in 0..3 {
                assert!((found.position[i] - real.position[i]).abs() < 0.5, "{found:?} {real:?}");
            }
            let place = [40.0, 0.0, 0.0];
            let (a, b) = (found.at(place), real.at(place));
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 5e-4, "{a:?} {b:?}");
        }
    }
}
