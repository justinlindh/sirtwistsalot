//! Points, frames and the two pinhole cameras. Millimeters, with the cube's center at the origin.

use twist_api::CameraId;
use twist_types::Face;

pub type V3 = [f32; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn unit(a: V3) -> V3 {
    scale(a, 1.0 / dot(a, a).sqrt())
}

/// Turns `v` around the unit vector `axis`, counterclockwise when the axis points at the viewer.
pub fn rotate(v: V3, axis: V3, degrees: f32) -> V3 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    add(add(scale(v, cos), scale(cross(axis, v), sin)), scale(axis, dot(axis, v) * (1.0 - cos)))
}

/// Half the width of the cube.
pub const HALF: f32 = 28.0;
/// Distance between neighboring stickers.
pub const PITCH: f32 = 2.0 * HALF / 3.0;

/// A plane's own directions: across, down and outward, as seen from outside the cube.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub origin: V3,
    pub right: V3,
    pub down: V3,
    pub out: V3,
}

impl Frame {
    /// The frame at the middle of a face.
    pub fn of(face: Face) -> Self {
        let at = |i: usize| twist_cube::place(face.index() * 9 + i).cubie.map(f32::from);
        let out = twist_cube::place(face.index() * 9 + 4).normal.map(f32::from);
        Frame { origin: scale(out, HALF), right: sub(at(5), at(4)), down: sub(at(7), at(4)), out }
    }

    pub fn at(&self, u: f32, v: f32, height: f32) -> V3 {
        add(self.origin, add(scale(self.right, u), add(scale(self.down, v), scale(self.out, height))))
    }

    /// Turned clockwise as seen from outside, around `axis` through the cube's center.
    pub fn turned(&self, axis: V3, clockwise: f32) -> Self {
        let r = |v| rotate(v, axis, -clockwise);
        Frame { origin: r(self.origin), right: r(self.right), down: r(self.down), out: r(self.out) }
    }
}

/// How far each camera is from the cube's center.
const DISTANCE: f32 = 205.0;
/// Focal length, as a share of the picture's width.
const FOCAL: f32 = 1.06;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub pos: V3,
    pub right: V3,
    pub up: V3,
    pub forward: V3,
    /// In pixels, like the rest below.
    pub focal: f32,
    pub width: usize,
    pub height: usize,
}

impl Camera {
    pub fn new(id: CameraId, width: usize, height: usize) -> Self {
        let from: V3 = match id {
            CameraId::Top => [-1.0, 1.0, -1.0],
            CameraId::Lower => [1.0, -1.0, 1.0],
        };
        let forward = unit(scale(from, -1.0));
        let right = unit(cross(forward, [0.0, 1.0, 0.0]));
        Camera {
            pos: scale(unit(from), DISTANCE),
            right,
            up: cross(right, forward),
            forward,
            focal: FOCAL * width as f32,
            width,
            height,
        }
    }

    /// Across, down and depth.
    pub fn to_view(self, p: V3) -> V3 {
        let d = sub(p, self.pos);
        [dot(d, self.right), -dot(d, self.up), dot(d, self.forward)]
    }

    pub fn project_view(&self, v: V3) -> [f32; 2] {
        let k = self.focal / v[2];
        [v[0] * k + self.width as f32 / 2.0, v[1] * k + self.height as f32 / 2.0]
    }

    /// The pixel position of a point in front of the camera.
    pub fn project(&self, p: V3) -> [f32; 2] {
        self.project_view(self.to_view(p))
    }

    /// The direction of a pixel position, not of unit length.
    pub fn ray(&self, x: f32, y: f32) -> V3 {
        let across = scale(self.right, x - self.width as f32 / 2.0);
        let down = scale(self.up, self.height as f32 / 2.0 - y);
        add(scale(self.forward, self.focal), add(across, down))
    }

    pub fn sees(&self, frame: &Frame) -> bool {
        dot(sub(self.pos, frame.origin), frame.out) > 0.0
    }
}

/// The camera that looks at a face.
pub fn camera_of(face: Face) -> CameraId {
    match face {
        Face::U | Face::L | Face::B => CameraId::Top,
        Face::D | Face::R | Face::F => CameraId::Lower,
    }
}
