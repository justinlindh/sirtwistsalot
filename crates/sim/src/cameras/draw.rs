//! Draws flat shapes in perspective, on the CPU.

use super::geometry::{Camera, Frame, V3, add, dot, scale, sub};
use super::scene::{Light, Material};

/// A flat convex shape. Its corners are across and down in its frame.
pub struct Shape {
    pub frame: Frame,
    pub corners: Vec<[f32; 2]>,
    pub material: Material,
}

/// A shape prepared for one camera.
struct Projected<'a> {
    shape: &'a Shape,
    /// Signed distance in pixels to each edge, positive inside: `a x + b y + c`.
    edges: Vec<[f32; 3]>,
    /// Position on the shape is `u / w` and `v / w`, each `a x + b y + c`.
    u: [f32; 3],
    v: [f32; 3],
    w: [f32; 3],
    /// Distance from the camera to the shape's plane.
    reach: f32,
}

const NEAR: f32 = 5.0;
const TILE: usize = 16;
/// Offsets of the extra samples where an edge crosses a pixel.
const SPREAD: [[f32; 2]; 4] = [[-0.125, -0.375], [0.375, -0.125], [0.125, 0.375], [-0.375, 0.125]];

fn plane(p: [f32; 3], x: f32, y: f32) -> f32 {
    p[0] * x + p[1] * y + p[2]
}

impl<'a> Projected<'a> {
    /// `None` when the shape faces away or lies outside the picture.
    fn new(camera: &Camera, shape: &'a Shape) -> Option<Self> {
        let f = &shape.frame;
        if !camera.sees(f) {
            return None;
        }
        let view: Vec<V3> = shape.corners.iter().map(|c| camera.to_view(f.at(c[0], c[1], 0.0))).collect();
        let points: Vec<[f32; 2]> = clip_near(&view).into_iter().map(|p| camera.project_view(p)).collect();
        if points.len() < 3 {
            return None;
        }
        let next = |i: usize| points[(i + 1) % points.len()];
        let area: f32 = points.iter().enumerate().map(|(i, p)| p[0] * next(i)[1] - p[1] * next(i)[0]).sum();
        let sign = area.signum();
        let edges: Vec<[f32; 3]> = points
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let q = next(i);
                let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
                let length = dx.hypot(dy);
                let k = sign / length;
                (length > 1e-3).then(|| [-dy * k, dx * k, (dy * p[0] - dx * p[1]) * k])
            })
            .collect();

        // A ray hits the plane at `reach / (ray . out)`, so positions on it are ratios of linear functions.
        let linear = |g: &dyn Fn(V3) -> f32| [g(camera.right), -g(camera.up), g(camera.ray(0.0, 0.0))];
        let from = sub(camera.pos, f.origin);
        let reach = -dot(from, f.out);
        Some(Projected {
            shape,
            edges,
            w: linear(&|d| dot(d, f.out)),
            u: linear(&|d| dot(from, f.right) * dot(d, f.out) + reach * dot(d, f.right)),
            v: linear(&|d| dot(from, f.down) * dot(d, f.out) + reach * dot(d, f.down)),
            reach,
        })
    }

    fn inside(&self, x: f32, y: f32) -> f32 {
        self.edges.iter().fold(f32::MAX, |least, e| least.min(plane(*e, x, y)))
    }

    fn position(&self, x: f32, y: f32) -> [f32; 2] {
        let k = 1.0 / plane(self.w, x, y);
        [plane(self.u, x, y) * k, plane(self.v, x, y) * k]
    }

    fn color(&self, camera: &Camera, light: &Light, x: f32, y: f32) -> [f32; 3] {
        let [u, v] = self.position(x, y);
        let point = self.shape.frame.at(u, v, 0.0);
        // Millimeters per pixel here, halfway between the widest and narrowest direction.
        let along = self.reach / plane(self.w, x, y);
        let tilt = plane(self.w, x, y).abs() / camera.focal;
        let pixel = along * 0.5 * (1.0 + 1.0 / tilt.max(0.2));
        let to_camera = scale(camera.ray(x, y), -1.0 / camera.focal);
        light.shade(&self.shape.material, &self.shape.frame, [u, v], point, to_camera, pixel)
    }
}

fn clip_near(points: &[V3]) -> Vec<V3> {
    let mut out = Vec::with_capacity(points.len() + 1);
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        if a[2] >= NEAR {
            out.push(*a);
        }
        if (a[2] >= NEAR) != (b[2] >= NEAR) {
            out.push(add(*a, scale(sub(b, *a), (NEAR - a[2]) / (b[2] - a[2]))));
        }
    }
    out
}

/// The scene from one camera. Later shapes cover earlier ones.
pub struct View<'a> {
    camera: Camera,
    light: &'a Light,
    /// Nearest first.
    shapes: Vec<Projected<'a>>,
}

impl<'a> View<'a> {
    pub fn new(camera: Camera, shapes: &'a [Shape], light: &'a Light) -> Self {
        let shapes = shapes.iter().rev().filter_map(|s| Projected::new(&camera, s)).collect();
        View { camera, light, shapes }
    }

    /// Fills whole rows of linear light, starting at `first`, which must be a multiple of the tile size.
    pub fn draw(&self, first: usize, rows: &mut [[f32; 3]]) {
        let width = self.camera.width;
        let count = rows.len() / width;
        let mut near: Vec<(&Projected, bool)> = Vec::new();
        for top in (0..count).step_by(TILE) {
            for left in (0..width).step_by(TILE) {
                let (x0, y0) = (left as f32, (first + top) as f32);
                self.cull(x0, y0, &mut near);
                for row in top..(top + TILE).min(count) {
                    for col in left..(left + TILE).min(width) {
                        let (x, y) = (col as f32 + 0.5, (first + row) as f32 + 0.5);
                        rows[row * width + col] = self.pixel(&near, x, y);
                    }
                }
            }
        }
    }

    /// Collects the shapes that touch a tile, down to the first that fills it.
    fn cull<'s>(&'s self, x0: f32, y0: f32, near: &mut Vec<(&'s Projected<'a>, bool)>) {
        near.clear();
        let half = TILE as f32 / 2.0;
        for s in &self.shapes {
            let mut fills = true;
            let mut touches = true;
            for e in &s.edges {
                let middle = plane(*e, x0 + half, y0 + half);
                let reach = (e[0].abs() + e[1].abs()) * half;
                touches &= middle > -reach;
                fills &= middle > reach;
            }
            if touches {
                near.push((s, fills));
                if fills && s.shape.material.clear() == 0.0 {
                    break;
                }
            }
        }
    }

    fn pixel(&self, near: &[(&Projected, bool)], x: f32, y: f32) -> [f32; 3] {
        let mut on_edge = false;
        for (s, fills) in near {
            let inside = if *fills { f32::MAX } else { s.inside(x, y) };
            on_edge |= inside.abs() < 0.71;
            if inside >= 0.0 && s.shape.material.clear() == 0.0 {
                break;
            }
        }
        if !on_edge {
            return self.color(near, x, y);
        }
        let spread = SPREAD.map(|[dx, dy]| self.color(near, x + dx, y + dy));
        scale(spread.into_iter().fold([0.0; 3], add), 0.25)
    }

    /// The nearest shape, and whatever shows through it.
    fn color(&self, near: &[(&Projected, bool)], x: f32, y: f32) -> [f32; 3] {
        let mut sum = [0.0; 3];
        let mut share = 1.0;
        let mut behind_tip = false;
        for (s, _) in near.iter().filter(|(s, fills)| *fills || s.inside(x, y) >= 0.0) {
            let clear = s.shape.material.clear();
            // A tip is one body, so only its first side counts.
            if clear > 0.0 && std::mem::replace(&mut behind_tip, true) {
                continue;
            }
            sum = add(sum, scale(s.color(&self.camera, self.light, x, y), share));
            share *= clear;
            if share == 0.0 {
                break;
            }
        }
        sum
    }

    /// The topmost shape at a pixel position, and the place on it.
    #[cfg(test)]
    pub fn topmost(&self, x: f32, y: f32) -> Option<(&Shape, [f32; 2])> {
        self.shapes.iter().find(|s| s.inside(x, y) >= 0.0).map(|s| (s.shape, s.position(x, y)))
    }
}
