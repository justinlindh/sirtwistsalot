//! What the cameras look at: the cube, the tips, the motors, the machine around them, and the light.

use twist_api::{CameraId, MockFault};
use twist_types::Face;
use twist_vision::design;

use super::draw::Shape;
use super::geometry::{Camera, Frame, HALF, PITCH, V3, add, camera_of, dot, scale, sub, unit};
use crate::world::World;

/// Half the width of a sticker, and the radius of its corners.
const STICKER: f32 = 8.45;
const STICKER_RADIUS: f32 = 2.1;
/// The robot cap on each center.
const CAP: f32 = 6.4;
const CAP_HEIGHT: f32 = 2.2;
/// The motor plate's cut corners and thickness, and the motor's size.
const PLATE_CHAMFER: f32 = 7.0;
const PLATE: f32 = 6.0;
const MOTOR: f32 = 21.0;
const MOTOR_CHAMFER: f32 = 3.5;
/// The slim hub between the tip and the plate.
const HUB: f32 = 6.5;
/// The deck that the side motors slide on, and the ring of the lever below it.
const DECK_TOP: f32 = -27.0;
const DECK_BOTTOM: f32 = -37.0;
const RING_WIDTH: f32 = 16.0;
/// Half the width and depth of the machine's inside, its floor, and its lid.
const INSIDE: f32 = 150.0;
const FLOOR: f32 = -112.0;
const LID: f32 = 126.0;

/// The share of light left when the lights are off, and when they are dim.
const LIGHTS_OFF: f32 = 0.0012;
const LIGHTS_DIM: f32 = 0.045;

/// How much of each color the stickers reflect, in linear light, in the order U R F D L B.
const COLORS: [[f32; 3]; 6] = [
    [0.80, 0.82, 0.82],
    [0.43, 0.022, 0.026],
    [0.022, 0.31, 0.080],
    [0.80, 0.60, 0.030],
    [0.76, 0.128, 0.018],
    [0.012, 0.075, 0.37],
];

const BLACK_PLASTIC: [f32; 3] = [0.016, 0.016, 0.018];
const WHITE_PLASTIC: [f32; 3] = [0.47, 0.458, 0.437];
const MOTOR_BLACK: [f32; 3] = [0.020, 0.020, 0.022];

pub enum Material {
    /// One side of the cube. Colors row by row.
    Stickers([[f32; 3]; 9]),
    /// The top of a robot cap, with its socket.
    Cap([f32; 3]),
    Plain {
        color: [f32; 3],
        gloss: f32,
    },
    /// The side of a tip. `bend` is how far its direction leans at its edges, where it is round.
    Tip {
        half: f32,
        bend: f32,
    },
    /// The side of a plate that faces the cube, with its screws.
    PlateFront,
    /// The side of a motor. Down is outward along its axis, from its middle.
    MotorSide,
}

struct Lamp {
    at: V3,
    /// Reaches this far to both sides, as a strip. Matters only for its reflections.
    half_length: f32,
    power: f32,
    tint: [f32; 3],
}

const FRONT_POWER: f32 = 30_000.0;

const LAMPS: [Lamp; 3] = [
    Lamp { at: [15.0, 99.0, 150.0], half_length: 105.0, power: FRONT_POWER, tint: [1.0, 0.985, 0.96] },
    Lamp { at: [130.0, 110.0, -78.0], half_length: 0.0, power: 15_000.0, tint: [0.98, 0.99, 1.02] },
    Lamp { at: [-115.0, 125.0, -100.0], half_length: 0.0, power: 9_500.0, tint: [1.0, 1.0, 0.98] },
];

pub struct Light {
    /// Share of full light.
    pub level: f32,
}

impl Light {
    /// Light thrown back by the floor and walls, most of all near the front.
    fn around(&self, point: V3, normal: V3) -> f32 {
        let around = 0.165 + 0.045 * normal[1] + 0.035 * normal[2] + 0.02 * normal[0];
        around * (1.0 + 0.0035 * point[2] + 0.0015 * point[0])
    }

    /// Light arriving at a surface from the lamps and from everything around, 1 at the front of the cube.
    fn arriving(&self, point: V3, normal: V3) -> [f32; 3] {
        let mut sum = [self.around(point, normal); 3];
        for lamp in &LAMPS {
            let to = sub(lamp.at, point);
            let facing = dot(to, normal);
            if facing > 0.0 {
                let square = dot(to, to);
                let k = lamp.power * facing / (square * square.sqrt());
                sum = add(sum, scale(lamp.tint, k));
            }
        }
        sum
    }

    /// Mirror-like reflections of the lamps. A higher `sharpness` makes them smaller.
    fn glints(&self, point: V3, normal: V3, to_camera: V3, sharpness: f32) -> f32 {
        let to_camera = unit(to_camera);
        let mirrored = sub(scale(normal, 2.0 * dot(normal, to_camera)), to_camera);
        let mut sum = 0.0;
        for lamp in &LAMPS {
            let mut to = sub(lamp.at, point);
            if lamp.half_length > 0.0 {
                // The part of the strip nearest to the mirrored line of sight.
                let reach = (to[1] * mirrored[1] + to[2] * mirrored[2]).max(0.0);
                let best = mirrored[0] * reach / (1.0 - mirrored[0] * mirrored[0]).max(0.05);
                to[0] = best.clamp(to[0] - lamp.half_length, to[0] + lamp.half_length);
            }
            let miss = (1.0 - dot(unit(to), mirrored)) * sharpness;
            if miss < 7.0 && dot(to, normal) > 0.0 {
                sum += (-miss).exp() * lamp.power / FRONT_POWER;
            }
        }
        sum
    }

    fn surface(&self, color: [f32; 3], gloss: f32, point: V3, normal: V3, to_camera: V3) -> [f32; 3] {
        let light = self.arriving(point, normal);
        let glint = if gloss > 0.0 { gloss * self.glints(point, normal, to_camera, 700.0) } else { 0.0 };
        std::array::from_fn(|i| color[i] * light[i] + glint)
    }

    /// The light that leaves a place on a shape for the camera. `pixel` is a pixel's size in millimeters.
    pub fn shade(
        &self,
        material: &Material,
        frame: &Frame,
        [u, v]: [f32; 2],
        point: V3,
        to_camera: V3,
        pixel: f32,
    ) -> [f32; 3] {
        // How much of the pixel lies inside an outline, from the distance outside it.
        let cover = |outside: f32| (0.5 - outside / pixel).clamp(0.0, 1.0);
        let lean = |a: f32, b: f32| unit(add(frame.out, add(scale(frame.right, a), scale(frame.down, b))));
        let color = match material {
            Material::Plain { color, gloss } => self.surface(*color, *gloss, point, frame.out, to_camera),
            Material::Stickers(colors) => {
                let cell = |a: f32| ((a / PITCH + 1.5).floor()).clamp(0.0, 2.0);
                let (col, row) = (cell(u), cell(v));
                let (du, dv) = (u - (col - 1.0) * PITCH, v - (row - 1.0) * PITCH);
                let share = cover(rounded(du, dv, STICKER, STICKER_RADIUS));
                let mut out = [0.0; 3];
                if share < 1.0 {
                    // The gap between two pieces is darker than the plastic beside it.
                    let gap = (PITCH / 2.0 - du.abs().max(dv.abs())).max(0.0);
                    let edge = HALF - u.abs().max(v.abs());
                    let k = if gap < 0.45 && edge > 1.0 { 0.35 } else { 1.0 };
                    let bent = lean(0.25 * du / STICKER, 0.25 * dv / STICKER);
                    out = self.surface(scale(BLACK_PLASTIC, k), 0.05 * k, point, bent, to_camera);
                }
                if share > 0.0 {
                    // Stickers are slightly domed, most of all near their edges.
                    let bend = |d: f32| 0.03 * d / STICKER + 0.10 * (d / STICKER).powi(5);
                    let color = colors[(row * 3.0 + col) as usize];
                    let normal = lean(bend(du), bend(dv));
                    let on = self.surface(color, 0.7, point, normal, to_camera);
                    // A clear surface sends back a little of the light around it, whatever its color.
                    let on = on.map(|c| c + 0.012 * self.around(point, normal));
                    out = add(scale(out, 1.0 - share), scale(on, share));
                }
                // The tip shades the middle of the face, and tints what is next to it.
                let away = rounded(u, v, design::TIP_HALF, design::TIP_RADIUS).max(0.0);
                let near = (-away / 4.0).exp();
                std::array::from_fn(|i| out[i] * (1.0 - 0.35 * near + 0.18 * near * design::TIP_COLOR[i]))
            }
            Material::Cap(color) => {
                let socket = cover(cross_shape(u, v)).max(1.0 - cover(rounded(u, v, CAP - 0.6, 1.2)));
                self.surface(scale(*color, 1.0 - 0.45 * socket), 0.4, point, frame.out, to_camera)
            }
            Material::Tip { half, bend } => {
                let normal = lean(bend * u / half, 0.0);
                self.surface(design::TIP_COLOR, 0.35, point, normal, to_camera)
            }
            Material::PlateFront => {
                let screw = (u.abs() - 15.5).hypot(v.abs() - 15.5);
                let (head, socket) = (cover(screw - 2.7), cover(screw - 1.3));
                let color = std::array::from_fn(|i| {
                    WHITE_PLASTIC[i] * (1.0 - head) + 0.10 * head * (1.0 - 0.9 * socket)
                });
                self.surface(color, 0.02 + 0.15 * head, point, frame.out, to_camera)
            }
            Material::MotorSide => {
                // Fine grooves where the end caps meet the middle.
                let groove = cover((v.abs() - 11.0).abs() - 0.4);
                self.surface(scale(MOTOR_BLACK, 1.0 - 0.8 * groove), 0.05, point, frame.out, to_camera)
            }
        };
        scale(color, self.level)
    }
}

/// How far a point is outside a rounded square. Negative inside.
fn rounded(u: f32, v: f32, half: f32, radius: f32) -> f32 {
    let (a, b) = (u.abs() - half + radius, v.abs() - half + radius);
    a.max(0.0).hypot(b.max(0.0)) + a.max(b).min(0.0) - radius
}

fn cross_shape(u: f32, v: f32) -> f32 {
    let bar = |a: f32, b: f32| (a.abs() - 4.2).max(b.abs() - 1.3);
    bar(u, v).min(bar(v, u))
}

/// Everything one camera sees, in the order it must be drawn.
pub struct Scene {
    pub shapes: Vec<Shape>,
    pub light: Light,
}

impl Scene {
    pub fn new(world: &World, camera: &Camera, id: CameraId) -> Self {
        let mut shapes = Vec::with_capacity(150);
        room(&mut shapes, id);
        if id == CameraId::Top {
            // The lower motor stands in the deck's opening, and the others on the deck.
            drive(&mut shapes, world, Face::D, false);
            deck(&mut shapes, id);
        }
        for face in Face::ALL {
            if camera_of(face) != id && face != Face::D {
                drive(&mut shapes, world, face, false);
            }
        }
        if let Some(cube) = &world.cube {
            let mut colors = cube.0;
            if world.loaded_wrong {
                colors = turned_whole(colors);
            }
            let mut paint = colors.map(|c| COLORS[c.index()]);
            for fault in &world.faults {
                if let MockFault::MisreadSticker { index } = fault
                    && let Some(color) = colors.get(*index as usize)
                {
                    paint[*index as usize] = COLORS[look_alike(*color).index()];
                }
            }
            cube_shapes(&mut shapes, &paint, world.turning, camera);
        }
        for face in Face::ALL {
            if camera_of(face) == id && face != Face::D {
                drive(&mut shapes, world, face, true);
            }
        }
        if id == CameraId::Lower {
            deck(&mut shapes, id);
            drive(&mut shapes, world, Face::D, true);
        }
        let dim = world.faults.contains(&MockFault::DimLights);
        let level = match (world.lights_on, dim) {
            (false, _) => LIGHTS_OFF,
            (true, true) => LIGHTS_DIM,
            (true, false) => 1.0,
        };
        Scene { shapes, light: Light { level } }
    }
}

/// The color that a sticker is most easily taken for.
fn look_alike(color: Face) -> Face {
    match color {
        Face::R => Face::L,
        Face::L => Face::R,
        Face::U => Face::D,
        Face::D => Face::U,
        Face::F => Face::B,
        Face::B => Face::F,
    }
}

/// The whole cube a quarter turn around the vertical axis, so that its front lands on the left.
fn turned_whole(colors: [Face; 54]) -> [Face; 54] {
    // The way back: where the sticker now at a place came from.
    let back = |[x, y, z]: [i8; 3]| [z, y, -x];
    let places: [twist_cube::Place; 54] = std::array::from_fn(twist_cube::place);
    std::array::from_fn(|i| {
        let (cubie, normal) = (back(places[i].cubie), back(places[i].normal));
        let from = places.iter().position(|p| p.cubie == cubie && p.normal == normal);
        colors[from.expect("turning keeps the cube's shape")]
    })
}

fn rectangle(u: [f32; 2], v: [f32; 2]) -> Vec<[f32; 2]> {
    vec![[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]]
}

/// The cube in three slabs across the axis that is turning, farthest first.
fn cube_shapes(shapes: &mut Vec<Shape>, paint: &[[f32; 3]; 54], turning: [f32; 6], camera: &Camera) {
    // Only one axis can turn at a time, so the one furthest from square decides.
    let axis = Face::MOTORS
        .into_iter()
        .max_by(|a, b| turning[a.motor()].abs().total_cmp(&turning[b.motor()].abs()))
        .unwrap_or(Face::U);
    let normal = Frame::of(axis).out;
    let mut slabs = [
        (axis.opposite(), -1.0, turning[axis.opposite().motor()]),
        (axis, 0.0, 0.0),
        (axis, 1.0, turning[axis.motor()]),
    ];
    if dot(camera.pos, normal) < 0.0 {
        slabs.reverse();
    }
    for (face, layer, clockwise) in slabs {
        let spin = Frame::of(face).out;
        for side in Face::ALL {
            let mut frame = Frame::of(side);
            let along = dot(frame.out, normal);
            let whole = [-HALF, HALF];
            // The slab's reach along the axis, measured on this side.
            let reach = [(layer - 0.5) * PITCH, (layer + 0.5) * PITCH];
            let (corners, outside) = if along != 0.0 {
                let outside = along == layer;
                if !outside {
                    let height = layer * along * PITCH + PITCH / 2.0;
                    frame.origin = scale(frame.out, height);
                }
                (rectangle(whole, whole), outside)
            } else {
                let (r, d) = (dot(frame.right, normal), dot(frame.down, normal));
                let order = |k: f32| if k > 0.0 { reach } else { [-reach[1], -reach[0]] };
                let (u, v) = if r != 0.0 { (order(r), whole) } else { (whole, order(d)) };
                (rectangle(u, v), true)
            };
            let first = side.index() * 9;
            let material = if outside {
                Material::Stickers(std::array::from_fn(|i| paint[first + i]))
            } else {
                Material::Plain { color: BLACK_PLASTIC, gloss: 0.05 }
            };
            shapes.push(Shape { frame: frame.turned(spin, clockwise), corners, material });
        }
        // The caps on this slab's own centers.
        for side in Face::ALL {
            let frame = Frame::of(side);
            if dot(frame.out, normal) != layer {
                continue;
            }
            let color = paint[side.index() * 9 + 4];
            let frame = frame.turned(spin, clockwise);
            if camera.sees(&frame) {
                prism(shapes, &frame, &square(CAP, 1.2), [0.0, CAP_HEIGHT], |_| Material::Plain {
                    color: scale(color, 0.8),
                    gloss: 0.0,
                });
                let top = Frame { origin: frame.at(0.0, 0.0, CAP_HEIGHT), ..frame };
                shapes.push(Shape { frame: top, corners: square(CAP, 1.2), material: Material::Cap(color) });
            }
        }
    }
}

/// A square outline with cut corners, clockwise from the top left.
fn square(half: f32, cut: f32) -> Vec<[f32; 2]> {
    let k = half - cut;
    let all =
        [[-k, -half], [k, -half], [half, -k], [half, k], [k, half], [-k, half], [-half, k], [-half, -k]];
    if cut > 0.0 { all.to_vec() } else { vec![[-half, -half], [half, -half], [half, half], [-half, half]] }
}

/// The sides of a straight shape that stands on a frame. Each side's down points outward along it.
fn prism(
    shapes: &mut Vec<Shape>,
    frame: &Frame,
    outline: &[[f32; 2]],
    height: [f32; 2],
    material: impl Fn(f32) -> Material,
) {
    let middle = (height[0] + height[1]) / 2.0;
    for (i, a) in outline.iter().enumerate() {
        let b = outline[(i + 1) % outline.len()];
        let (a, b) = (frame.at(a[0], a[1], middle), frame.at(b[0], b[1], middle));
        let along = sub(b, a);
        let half = dot(along, along).sqrt() / 2.0;
        let right = unit(along);
        let out = super::geometry::cross(right, frame.out);
        let origin = scale(add(a, b), 0.5);
        // The outline may run either way around, so point outward from the axis.
        let axis = frame.at(0.0, 0.0, middle);
        let out = if dot(sub(origin, axis), out) < 0.0 { scale(out, -1.0) } else { out };
        let long = (height[1] - height[0]) / 2.0;
        shapes.push(Shape {
            frame: Frame { origin, right, down: frame.out, out },
            corners: rectangle([-half, half], [-long, long]),
            material: material(half),
        });
    }
}

/// How far a face's motor and tip stand out from where they work. `None` for the motor on the open lid.
fn standoff(world: &World, face: Face) -> Option<f32> {
    match face {
        Face::U => world.lid_closed.then_some(0.0),
        Face::D => Some(0.0),
        _ => Some(if world.lever_closed { 0.0 } else { design::LEVER_TRAVEL }),
    }
}

/// A face's tip, hub, plate and motor. The tip comes first where it is the part furthest from the camera.
fn drive(shapes: &mut Vec<Shape>, world: &World, face: Face, tip_first: bool) {
    let Some(out) = standoff(world, face) else { return };
    let frame = Frame::of(face);
    if tip_first {
        tip(shapes, world, face, out);
    }
    motor(shapes, &frame, face, out, tip_first);
    if !tip_first {
        tip(shapes, world, face, out);
    }
}

fn tip(shapes: &mut Vec<Shape>, world: &World, face: Face, out: f32) {
    let frame = Frame::of(face);
    // The tip holds the face, so it turns along with it.
    let turned = world.turning[face.motor()] + world.tip_error[face.motor()];
    let frame = frame.turned(frame.out, turned);
    // Straight sides, with each round edge in a few flat pieces that are shaded as one curve.
    const PIECES: usize = 8;
    let middle = design::TIP_HALF - design::TIP_RADIUS;
    let mut outline = Vec::with_capacity(4 * (PIECES + 1));
    for (quarter, [u, v]) in [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]].into_iter().enumerate() {
        for piece in 0..=PIECES {
            let angle = (quarter as f32 + piece as f32 / PIECES as f32) * std::f32::consts::FRAC_PI_2;
            let (sin, cos) = angle.sin_cos();
            outline.push([u * middle + design::TIP_RADIUS * cos, v * middle + design::TIP_RADIUS * sin]);
        }
    }
    let bend = (std::f32::consts::FRAC_PI_4 / PIECES as f32).tan();
    let height = [out + design::TIP_START, out + design::TIP_END];
    prism(shapes, &frame, &outline, height, |half| Material::Tip {
        half,
        bend: if half < design::TIP_RADIUS { bend } else { 0.0 },
    });
    let orange = || Material::Plain { color: design::TIP_COLOR, gloss: 0.1 };
    shapes.push(Shape { frame: facing_in(&frame, height[0]), corners: outline.clone(), material: orange() });
    let top = Frame { origin: frame.at(0.0, 0.0, height[1]), ..frame };
    shapes.push(Shape { frame: top, corners: outline, material: orange() });
}

/// A plane across a face's axis, seen from the cube.
fn facing_in(frame: &Frame, height: f32) -> Frame {
    Frame { origin: frame.at(0.0, 0.0, height), out: scale(frame.out, -1.0), ..*frame }
}

/// Everything behind a tip. Parts closer to the cube come first if `inner_first`.
fn motor(shapes: &mut Vec<Shape>, frame: &Frame, face: Face, out: f32, inner_first: bool) {
    let white = |gloss| Material::Plain { color: WHITE_PLASTIC, gloss };
    let plate = [out + design::MOUNT_START, out + design::MOUNT_START + PLATE];
    let hub = |shapes: &mut Vec<Shape>| {
        let round: Vec<[f32; 2]> = (0..16)
            .map(|n| (n as f32 * std::f32::consts::TAU / 16.0).sin_cos())
            .map(|(sin, cos)| [HUB * cos, HUB * sin])
            .collect();
        prism(shapes, frame, &round, [out + design::TIP_END, plate[0]], |_| white(0.05));
    };
    let mount = |shapes: &mut Vec<Shape>| {
        let outline = square(design::MOUNT_HALF, PLATE_CHAMFER);
        prism(shapes, frame, &outline, plate, |_| white(0.03));
        shapes.push(Shape {
            frame: facing_in(frame, plate[0]),
            corners: outline,
            material: Material::PlateFront,
        });
    };
    let body = |shapes: &mut Vec<Shape>| {
        if face != Face::U && face != Face::D {
            // The slide that carries a side motor on the deck. Down is down here.
            let slide = rectangle([-26.0, 26.0], [MOTOR + 1.0, -DECK_TOP]);
            prism(shapes, frame, &slide, [plate[0] + 2.0, out + design::MOTOR_END + 8.0], |_| white(0.03));
            shapes.push(Shape {
                frame: facing_in(frame, plate[0] + 2.0),
                corners: slide,
                material: white(0.03),
            });
        }
        let end = out + design::MOTOR_END;
        prism(shapes, frame, &square(MOTOR, MOTOR_CHAMFER), [plate[1], end], |half| {
            if half > MOTOR_CHAMFER {
                Material::MotorSide
            } else {
                Material::Plain { color: MOTOR_BLACK, gloss: 0.08 }
            }
        });
        let back = Frame { origin: frame.at(0.0, 0.0, end), ..*frame };
        shapes.push(Shape {
            frame: back,
            corners: square(MOTOR, MOTOR_CHAMFER),
            material: Material::Plain { color: MOTOR_BLACK, gloss: 0.05 },
        });
    };
    if inner_first {
        hub(shapes);
        mount(shapes);
        body(shapes);
    } else {
        body(shapes);
        mount(shapes);
        hub(shapes);
    }
}

/// The deck with its round opening, and the lever's ring below it.
fn deck(shapes: &mut Vec<Shape>, id: CameraId) {
    const PIECES: usize = 72;
    let around = |n: usize, radius: f32| {
        let (sin, cos) = (n as f32 * std::f32::consts::TAU / PIECES as f32).sin_cos();
        [radius * cos, radius * sin]
    };
    let level = |face: Face, y: f32| Frame { origin: [0.0, y, 0.0], ..Frame::of(face) };
    let mut flat = |face: Face, y: f32, from: f32, to: f32, color: [f32; 3], gloss: f32| {
        for n in 0..PIECES {
            shapes.push(Shape {
                frame: level(face, y),
                corners: vec![around(n, from), around(n, to), around(n + 1, to), around(n + 1, from)],
                material: Material::Plain { color, gloss },
            });
        }
    };
    let radius = design::OPENING_RADIUS;
    let orange = design::TIP_COLOR;
    match id {
        CameraId::Top => flat(Face::U, DECK_TOP, radius, 400.0, WHITE_PLASTIC, 0.02),
        CameraId::Lower => {
            // Only the far half of the opening's wall shows, and the undersides around it.
            let ring = design::OPENING_Y;
            flat(Face::D, DECK_BOTTOM, radius + RING_WIDTH, 400.0, BLACK_PLASTIC, 0.02);
            flat(Face::D, ring, radius, radius + RING_WIDTH, scale(orange, 0.55), 0.04);
            let mut wall = |heights: [f32; 2], color: [f32; 3]| {
                for n in 0..PIECES {
                    let (a, b) = (around(n, radius), around(n + 1, radius));
                    let middle = [(a[0] + b[0]) / 2.0, heights[0].midpoint(heights[1]), (a[1] + b[1]) / 2.0];
                    let right = unit([b[0] - a[0], 0.0, b[1] - a[1]]);
                    let half = (b[0] - a[0]).hypot(b[1] - a[1]) / 2.0;
                    let long = (heights[1] - heights[0]) / 2.0;
                    shapes.push(Shape {
                        frame: Frame {
                            origin: middle,
                            right,
                            down: [0.0, -1.0, 0.0],
                            out: unit([-middle[0], 0.0, -middle[2]]),
                        },
                        corners: rectangle([-half, half], [-long, long]),
                        material: Material::Plain { color, gloss: 0.03 },
                    });
                }
            };
            wall([DECK_BOTTOM, DECK_TOP], WHITE_PLASTIC);
            wall([ring, DECK_BOTTOM], orange);
        }
    }
}

/// The inside of the machine, seen from one camera's corner.
fn room(shapes: &mut Vec<Shape>, id: CameraId) {
    let plain = |color| Material::Plain { color, gloss: 0.0 };
    let wall = |face: Face, at: f32| Frame {
        origin: scale(Frame::of(face).out, at),
        out: scale(Frame::of(face).out, -1.0),
        ..Frame::of(face)
    };
    let (sides, level, end, color) = match id {
        CameraId::Top => ([Face::R, Face::F], FLOOR, Face::D, scale(BLACK_PLASTIC, 2.0)),
        CameraId::Lower => ([Face::L, Face::B], LID, Face::U, scale(WHITE_PLASTIC, 0.35)),
    };
    for side in sides {
        shapes.push(Shape {
            frame: wall(side, INSIDE),
            corners: rectangle([-400.0, 400.0], [-400.0, 400.0]),
            material: plain([0.075, 0.078, 0.085]),
        });
    }
    shapes.push(Shape {
        frame: wall(end, level.abs()),
        corners: rectangle([-INSIDE, INSIDE], [-INSIDE, INSIDE]),
        material: plain(color),
    });
    // The post in the far corner.
    let sign = if id == CameraId::Top { 1.0 } else { -1.0 };
    let post = Frame { origin: [sign * 125.0, 0.0, sign * 125.0], ..Frame::of(Face::U) };
    prism(shapes, &post, &square(11.0, 1.5), [DECK_TOP, LID], |_| Material::Plain {
        color: WHITE_PLASTIC,
        gloss: 0.02,
    });
}
