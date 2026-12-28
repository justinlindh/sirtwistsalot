//! Works out which part of each sticker its camera can see past the tips and motors.

use twist_cube::Face;

use crate::design;
use crate::map::{Axes, Projection, seen_from_top};

/// Four corners on a face, in millimeters across and down from its middle.
pub type Window = [[f32; 2]; 4];

type Polygon = Vec<[f32; 2]>;

const PITCH: f32 = 2.0 * design::CUBE_HALF / 3.0;
/// Reach from a sticker's middle that is surely sticker, even where the calibrated corners are a little off.
const REACH: f32 = 6.6;
/// Kept clear around everything that covers a face.
const MARGIN: f32 = 1.0;
/// Tips may stand this far off square.
const TIP_TURN: f32 = 6.0;
/// Smaller parts, in square millimeters, aren't worth reading.
const SMALLEST: f32 = 12.0;

/// The usable part of each of a face's nine stickers. `None` where too little can be seen, and for the
/// center.
///
/// `lift` is how much further out the tip and motor stand than when they hold the cube.
pub fn windows(face: Face, camera: &Projection, lift: f32) -> [Option<Window>; 9] {
    let axes = Axes::of(face);
    let eye = axes.locate(camera.position);
    let shadows = [tip_shadow(eye, lift), mount_shadow(eye, lift)];
    let opening = if seen_from_top(face) { Vec::new() } else { opening(&axes, eye) };
    std::array::from_fn(|i| {
        if i == 4 {
            return None;
        }
        let middle = [i % 3, i / 3].map(|n| (n as f32 - 1.0) * PITCH);
        let mut seen = square(middle, REACH).to_vec();
        for line in &opening {
            seen = clip(&seen, *line);
        }
        for shadow in &shadows {
            seen = outside(&seen, shadow);
        }
        (area(&seen) >= SMALLEST).then(|| four_corners(seen))
    })
}

/// All of a sticker.
pub fn whole(index: usize) -> Window {
    square([(index % 3) as f32 - 1.0, (index / 3) as f32 - 1.0].map(|n| n * PITCH), PITCH * 0.45)
}

/// A square window around a place.
pub fn square([u, v]: [f32; 2], reach: f32) -> Window {
    [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[a, b]| [u + a * reach, v + b * reach])
}

/// A half plane: the places where `a u + b v + c` is positive.
type Line = [f32; 3];

fn clip(shape: &[[f32; 2]], line: Line) -> Polygon {
    let side = |p: [f32; 2]| line[0] * p[0] + line[1] * p[1] + line[2];
    let mut out = Vec::with_capacity(shape.len() + 1);
    for (i, a) in shape.iter().enumerate() {
        let b = shape[(i + 1) % shape.len()];
        let (x, y) = (side(*a), side(b));
        if x >= 0.0 {
            out.push(*a);
        }
        if (x >= 0.0) != (y >= 0.0) {
            let k = x / (x - y);
            out.push([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
        }
    }
    out
}

pub fn area(shape: &[[f32; 2]]) -> f32 {
    let next = |i: usize| shape[(i + 1) % shape.len()];
    let twice: f32 = shape.iter().enumerate().map(|(i, p)| p[0] * next(i)[1] - p[1] * next(i)[0]).sum();
    twice.abs() / 2.0
}

/// The largest part of a shape that lies beyond one edge of a shadow, and so surely outside all of it.
fn outside(shape: &[[f32; 2]], shadow: &[[f32; 2]]) -> Polygon {
    // Shadows run clockwise as drawn, with down positive, so their inside is on the positive side.
    let edges = shadow.iter().enumerate().map(|(i, a)| {
        let b = shadow[(i + 1) % shadow.len()];
        let (du, dv) = (b[0] - a[0], b[1] - a[1]);
        clip(shape, [dv, -du, du * a[1] - dv * a[0]])
    });
    edges.max_by(|a, b| area(a).total_cmp(&area(b))).unwrap_or_default()
}

/// The smallest convex outline around some places, clockwise as drawn.
fn hull(mut points: Polygon) -> Polygon {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let turn =
        |a: [f32; 2], b: [f32; 2], c: [f32; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let mut out: Polygon = Vec::with_capacity(points.len());
    let backward: Polygon = points.iter().rev().copied().collect();
    for part in [&points, &backward] {
        let start = out.len();
        for p in part {
            while out.len() >= start + 2 && turn(out[out.len() - 2], out[out.len() - 1], *p) <= 0.0 {
                out.pop();
            }
            out.push(*p);
        }
        out.pop();
    }
    out
}

/// What a shape hides on the face behind it, given its corners at two heights.
fn shadow(eye: [f32; 3], corners: &[[f32; 2]], heights: [f32; 2]) -> Polygon {
    let cast = |[u, v]: [f32; 2], height: f32| {
        // Parts level with the camera or beyond can't hide the face.
        let k = eye[2] / (eye[2] - height.min(eye[2] * 0.9));
        [eye[0] + (u - eye[0]) * k, eye[1] + (v - eye[1]) * k]
    };
    hull(heights.iter().flat_map(|h| corners.iter().map(move |c| cast(*c, *h))).collect())
}

fn tip_shadow(eye: [f32; 3], lift: f32) -> Polygon {
    let middle = design::TIP_HALF - design::TIP_RADIUS;
    let mut corners = Vec::new();
    for turn in [-TIP_TURN, 0.0, TIP_TURN] {
        let (sin, cos) = turn.to_radians().sin_cos();
        for [a, b] in [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]] {
            let (u, v) = (a * middle * cos - b * middle * sin, a * middle * sin + b * middle * cos);
            // The round edge, with the margin around it.
            for n in 0..16 {
                let (sin, cos) = (n as f32 / 16.0 * std::f32::consts::TAU).sin_cos();
                let radius = (design::TIP_RADIUS + MARGIN) * 1.02;
                corners.push([u + radius * cos, v + radius * sin]);
            }
        }
    }
    shadow(eye, &corners, [lift, lift + design::TIP_END])
}

fn mount_shadow(eye: [f32; 3], lift: f32) -> Polygon {
    let half = design::MOUNT_HALF + MARGIN;
    let corners = [[-half, -half], [half, -half], [half, half], [-half, half]];
    shadow(eye, &corners, [lift + design::MOUNT_START, lift + design::MOTOR_END])
}

/// What the lower camera sees through the round opening, as lines on a face.
fn opening(axes: &Axes, eye: [f32; 3]) -> Vec<Line> {
    const PIECES: usize = 32;
    let radius = design::OPENING_RADIUS - 2.0 * MARGIN;
    let rim = |n: usize| {
        let (sin, cos) = (n as f32 / PIECES as f32 * std::f32::consts::TAU).sin_cos();
        axes.locate([radius * cos, design::OPENING_Y, radius * sin])
    };
    let from_eye = |p: [f32; 3]| [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
    let middle = from_eye(axes.locate([0.0, design::OPENING_Y, 0.0]));
    (0..PIECES)
        .map(|n| {
            // The plane through the camera and one piece of the rim.
            let (a, b) = (from_eye(rim(n)), from_eye(rim(n + 1)));
            let normal = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let inward = normal[0] * middle[0] + normal[1] * middle[1] + normal[2] * middle[2];
            let [a, b, c] = normal.map(|v| v * inward.signum());
            // Where that plane crosses the face, at height 0.
            [a, b, -a * eye[0] - b * eye[1] - c * eye[2]]
        })
        .collect()
}

/// Leaves out corners until four remain, always the one that costs the least area.
fn four_corners(mut shape: Polygon) -> Window {
    while shape.len() > 4 {
        let cost = |i: usize| {
            let n = shape.len();
            area(&[shape[(i + n - 1) % n], shape[i], shape[(i + 1) % n]])
        };
        let least = (0..shape.len()).min_by(|a, b| cost(*a).total_cmp(&cost(*b))).unwrap_or(0);
        shape.remove(least);
    }
    while shape.len() < 4 {
        // A triangle gets a fourth corner in the middle of its longest side.
        let length = |i: usize| {
            let (a, b) = (shape[i], shape[(i + 1) % shape.len()]);
            (a[0] - b[0]).hypot(a[1] - b[1])
        };
        let i = (0..shape.len()).max_by(|a, b| length(*a).total_cmp(&length(*b))).unwrap_or(0);
        let (a, b) = (shape[i], shape[(i + 1) % shape.len()]);
        shape.insert(i + 1, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
    }
    // Start at the top left, as for a whole sticker.
    let first = (0..4).min_by(|a, b| {
        let from_corner = |i: usize| shape[i][0] + shape[i][1];
        from_corner(*a).total_cmp(&from_corner(*b))
    });
    shape.rotate_left(first.unwrap_or(0));
    [shape[0], shape[1], shape[2], shape[3]]
}

/// Whether a place lies in a window.
pub fn holds(window: &Window, [u, v]: [f32; 2]) -> bool {
    (0..4).all(|i| {
        let (a, b) = (window[i], window[(i + 1) % 4]);
        (b[0] - a[0]) * (v - a[1]) - (b[1] - a[1]) * (u - a[0]) >= -1e-3
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::tests::design as cameras;

    /// The far corners that the machine is known to hide.
    const HIDDEN: [usize; 6] = [8, 11, 18, 33, 44, 51];

    #[test]
    fn all_but_the_six_far_corners_have_a_window() {
        let cameras = cameras();
        for face in Face::ALL {
            let found = windows(face, &cameras[usize::from(seen_from_top(face))], 0.0);
            for (i, window) in found.iter().enumerate().filter(|(i, _)| *i != 4) {
                let hidden = HIDDEN.contains(&(face.index() * 9 + i));
                assert_eq!(window.is_none(), hidden, "{face:?} {i} {window:?}");
            }
        }
    }

    #[test]
    fn a_shape_beside_a_shadow_stays_whole() {
        let shape = [[10.0, 0.0], [14.0, 0.0], [14.0, 4.0], [10.0, 4.0]];
        let shadow = hull(vec![[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 5.0], [2.0, 2.0]]);
        assert_eq!(shadow.len(), 4);
        assert_eq!(area(&outside(&shape, &shadow)), 16.0);
        let across = [[3.0, 1.0], [9.0, 1.0], [9.0, 3.0], [3.0, 3.0]];
        assert_eq!(area(&outside(&across, &shadow)), 8.0);
    }
}
