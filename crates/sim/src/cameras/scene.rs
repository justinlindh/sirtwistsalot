//! What the cameras look at: the cube, the tips, the motors, the machine around them, and the light.

use std::f32::consts::FRAC_1_SQRT_2;

use twist_api::{CameraId, Filament, MockFault};
use twist_types::{Face, Tips};
use twist_vision::design::{self, TipShape};
use twist_vision::orientation;

use super::draw::Shape;
use super::geometry::{Camera, Frame, HALF, PITCH, V3, add, camera_of, dot, scale, sub, unit};
use crate::world::World;

/// Half the width of a sticker, and the radius of its corners.
const STICKER: f32 = 8.45;
const STICKER_RADIUS: f32 = 2.1;
/// Half the width of a robot cap, and how much of each side its cut corners take. It lies flush in its face.
const CAP: f32 = 9.5;
const CUT: f32 = 4.3;
/// How deep the cap reaches into the face.
const CAP_DEPTH: f32 = 2.4;
/// The indent at each cut corner is open to the outside. How far from the middle it begins, half its width, and
/// its depth.
const INDENT_FROM: f32 = 9.0;
const INDENT: f32 = 2.25;
const INDENT_DEPTH: f32 = 1.5;
/// The arms of a claw reach into the indents. How far from the axis they begin, half their width, and how far
/// they reach beyond the body.
const ARM_FROM: f32 = 9.2;
const ARM: f32 = 2.05;
const ARM_LENGTH: f32 = 2.2;
/// The radius of the dot on some robot caps.
const DOT: f32 = 5.0;
/// A face further off square than this, in degrees, is between two positions.
const LOOSE: f32 = 10.0;
/// Half the width of a corner tip's finger.
const FINGER: f32 = 1.2;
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

/// The share of light left when the lights are dim.
const LIGHTS_DIM: f32 = 0.045;

/// How much light each color reflects, in linear light, in the order U R F D L B.
pub type Shades = [[f32; 3]; 6];

const STICKERS: Shades = [
    [0.80, 0.82, 0.82],
    [0.43, 0.022, 0.026],
    [0.022, 0.31, 0.080],
    [0.80, 0.60, 0.030],
    [0.76, 0.128, 0.018],
    [0.012, 0.075, 0.37],
];
const COLORED_PLASTIC: Shades = [
    [0.86, 0.87, 0.86],
    [0.60, 0.026, 0.038],
    [0.020, 0.44, 0.105],
    [0.86, 0.72, 0.022],
    [0.90, 0.185, 0.020],
    [0.012, 0.125, 0.52],
];

/// Half the gap between the pieces of a stickerless cube, and how far their edges are rounded.
const GAP: f32 = 0.24;
const ROUND: f32 = 1.5;

const BLACK_PLASTIC: [f32; 3] = [0.016, 0.016, 0.018];
const WHITE_PLASTIC: [f32; 3] = [0.47, 0.458, 0.437];
const MOTOR_BLACK: [f32; 3] = [0.020, 0.020, 0.022];

/// The center caps of the cube.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Caps {
    /// Like the other pieces.
    Ordinary,
    /// Robot caps in the color of their face.
    Robot,
    /// Robot caps in one color, given in linear light, with a dot in the color of their face.
    Dotted([f32; 3]),
    /// Robot caps in one color all over.
    Plain([f32; 3]),
}

/// How the cube is made.
#[derive(Clone, Copy, Debug)]
pub struct Make {
    pub caps: Caps,
    pub shades: Shades,
    pub stickerless: bool,
}

impl Make {
    /// The cube in the machine, with the caps that its tips need.
    pub fn of(world: &World) -> Self {
        Make {
            caps: match world.tips {
                Tips::Claw => Caps::Robot,
                Tips::Corner => Caps::Ordinary,
            },
            shades: world.shades.unwrap_or(if world.stickerless { COLORED_PLASTIC } else { STICKERS }),
            stickerless: world.stickerless,
        }
    }
}

#[derive(Clone)]
pub enum Material {
    /// One side of a black cube with stickers. Colors row by row.
    Stickers([[f32; 3]; 9]),
    /// One side of a cube of colored pieces. Colors row by row, and beyond each edge of the side the
    /// colors around the corner: right, left, down and up, each across or down.
    Pieces {
        colors: [[f32; 3]; 9],
        beyond: [[[f32; 3]; 3]; 4],
    },
    /// A robot cap with its indents, and the color of its dot.
    Cap {
        base: [f32; 3],
        dot: [f32; 3],
    },
    Plain {
        color: [f32; 3],
        gloss: f32,
    },
    /// The side of a tip. `bend` is how far its direction leans at its edges, where it is round.
    Tip {
        look: TipLook,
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
    /// Share of full light, in each channel.
    pub level: [f32; 3],
    /// The tips, which shade and tint what is next to them.
    pub tip: TipShape,
}

/// What light does on the plastic of a tip.
#[derive(Clone, Copy, Debug)]
pub struct TipLook {
    color: [f32; 3],
    gloss: f32,
    /// How small the reflections of the lamps are. Matte plastic smears them.
    sharpness: f32,
    /// The share of the light that comes from all over the inside, whichever way the surface faces.
    milky: f32,
    /// The share that comes from what is behind.
    clear: f32,
}

impl TipLook {
    fn of(filament: Filament, tips: Tips) -> Self {
        let matte = |color| TipLook { color, gloss: 0.03, sharpness: 40.0, milky: 0.0, clear: 0.0 };
        match filament {
            Filament::AsDrawn => TipLook { gloss: 0.35, sharpness: 700.0, ..matte(design::tip(tips).color) },
            Filament::Black => matte([0.022, 0.022, 0.024]),
            Filament::White => matte([0.80, 0.80, 0.78]),
            Filament::AvocadoGreen => matte([0.16, 0.22, 0.05]),
            Filament::Violet => matte([0.17, 0.06, 0.38]),
            Filament::BabyBlue => matte([0.32, 0.55, 0.78]),
            Filament::ClearBlue => {
                TipLook { gloss: 0.5, sharpness: 500.0, milky: 0.5, clear: 0.3, ..matte([0.38, 0.62, 0.80]) }
            }
            Filament::BlackAbs => TipLook { gloss: 0.12, sharpness: 200.0, ..matte([0.018, 0.018, 0.020]) },
        }
    }
}

impl Material {
    /// The share of what is behind that shows through.
    pub fn clear(&self) -> f32 {
        if let Material::Tip { look, .. } = self { look.clear } else { 0.0 }
    }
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

    fn on_tip(&self, look: &TipLook, point: V3, normal: V3, to_camera: V3) -> [f32; 3] {
        let light = self.arriving(point, normal);
        // Milky plastic spreads what falls on it from all sides.
        let around = Face::ALL
            .map(|face| self.arriving(point, Frame::of(face).out))
            .into_iter()
            .fold([0.0; 3], |sum, light| add(sum, scale(light, 1.0 / 6.0)));
        let glint = look.gloss * self.glints(point, normal, to_camera, look.sharpness);
        std::array::from_fn(|i| {
            look.color[i] * (light[i] * (1.0 - look.milky) + around[i] * look.milky) * (1.0 - look.clear)
                + glint
        })
    }

    /// The tip shades the middle of the face, and tints what is next to it.
    fn beside_tip(&self, light: [f32; 3], u: f32, v: f32) -> [f32; 3] {
        let away = rounded(u, v, self.tip.half, self.tip.radius).max(0.0);
        let near = (-away / 4.0).exp();
        std::array::from_fn(|i| light[i] * (1.0 - 0.35 * near + 0.18 * near * self.tip.color[i]))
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
        let sideways = |a: f32, b: f32| add(scale(frame.right, a), scale(frame.down, b));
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
                self.beside_tip(out, u, v)
            }
            Material::Pieces { colors, beyond } => {
                let cell = |a: f32| ((a / PITCH + 1.5).floor()).clamp(0.0, 2.0);
                let (col, row) = (cell(u), cell(v));
                let (du, dv) = (u - (col - 1.0) * PITCH, v - (row - 1.0) * PITCH);
                let out_right = u.abs() > PITCH / 2.0 && du * u > 0.0;
                let out_down = v.abs() > PITCH / 2.0 && dv * v > 0.0;
                // Edges between two pieces end at a gap. The outer ones meet the next side.
                let half = |outer: bool| PITCH / 2.0 - if outer { 0.0 } else { GAP };
                let (a, b) = (half(out_right) - du.abs(), half(out_down) - dv.abs());
                let share = cover(-a).min(cover(-b)) * cover(1.1 - (a + b).max(0.0));
                let slope = |depth: f32| (1.0 - depth / ROUND).clamp(0.0, 1.0).powi(2);
                let (su, sv) = (slope(a), slope(b));
                let mut color = colors[(row * 3.0 + col) as usize];
                // Halfway around an outer edge begins the color of the next side.
                for (outer, depth, side, along) in [
                    (out_right, a, usize::from(du < 0.0), row),
                    (out_down, b, 2 + usize::from(dv < 0.0), col),
                ] {
                    if outer {
                        let next = cover(depth - 0.35);
                        let other = beyond[side][along as usize];
                        color = std::array::from_fn(|i| color[i] * (1.0 - next) + other[i] * next);
                    }
                }
                let normal = lean(
                    0.02 * du / STICKER + 1.3 * su * du.signum(),
                    0.02 * dv / STICKER + 1.3 * sv * dv.signum(),
                );
                // Little light finds its way into a gap.
                let deep = |outer: bool, slope: f32| if outer { 1.0 } else { 1.0 - 0.65 * slope * slope };
                let shade = deep(out_right, su) * deep(out_down, sv);
                let on = self.surface(color, 0.95 * shade, point, normal, to_camera);
                let on = on.map(|c| (c + 0.016 * self.around(point, normal)) * shade);
                let gap = self.surface(scale(BLACK_PLASTIC, 0.4), 0.0, point, frame.out, to_camera);
                let out = add(scale(gap, 1.0 - share), scale(on, share));
                self.beside_tip(out, u, v)
            }
            Material::Cap { base, dot } => {
                // How far the line of sight goes to the side for each millimeter that it goes down.
                let down = super::geometry::dot(to_camera, frame.out).max(1e-3);
                let aside = [
                    -super::geometry::dot(to_camera, frame.right) / down,
                    -super::geometry::dot(to_camera, frame.down) / down,
                ];
                let mut sum = [0.0; 3];
                for [a, b] in [[-0.25, -0.25], [0.25, -0.25], [0.25, 0.25], [-0.25, 0.25]] {
                    let (u, v) = (u + a * pixel, v + b * pixel);
                    let on = match look_into_cap([u, v], aside) {
                        Depth::Top => {
                            let on_dot = cover(u.hypot(v) - DOT);
                            let color = std::array::from_fn(|i| base[i] * (1.0 - on_dot) + dot[i] * on_dot);
                            self.surface(color, 0.4, point, frame.out, to_camera)
                        }
                        // Less light finds its way down there.
                        Depth::Floor => self.surface(scale(*base, 0.4), 0.0, point, frame.out, to_camera),
                        Depth::Wall([a, b]) => {
                            self.surface(scale(*base, 0.28), 0.0, point, sideways(a, b), to_camera)
                        }
                        Depth::Hole => scale(BLACK_PLASTIC, 0.3),
                    };
                    sum = add(sum, scale(on, 0.25));
                }
                sum
            }
            Material::Tip { look, half, bend } => {
                self.on_tip(look, point, lean(bend * u / half, 0.0), to_camera)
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
        std::array::from_fn(|i| color[i] * self.level[i])
    }
}

/// What a line of sight meets in a robot cap.
enum Depth {
    Top,
    Floor,
    /// A wall that faces this way, across and down.
    Wall([f32; 2]),
    /// Nothing but the dark inside of the cube.
    Hole,
}

/// Follows a line of sight that enters a robot cap at this place.
fn look_into_cap([u, v]: [f32; 2], aside: [f32; 2]) -> Depth {
    // The corners are all alike, so one is enough: across and along its diagonal.
    let place = |u: f32, v: f32| {
        let (a, b) = (u.abs(), v.abs());
        let (along, across) = ((a + b) * FRAC_1_SQRT_2, (a - b) * FRAC_1_SQRT_2);
        let outside = a > CAP || b > CAP || a + b > 2.0 * CAP - CUT;
        (outside, along > INDENT_FROM && across.abs() < INDENT, along, across)
    };
    let solid = |depth: f32, outside: bool, indent: bool| !outside && (!indent || depth >= INDENT_DEPTH);
    let (outside, indent, ..) = place(u, v);
    if solid(0.0, outside, indent) {
        return Depth::Top;
    }
    let mut was_indent = indent && !outside;
    for n in 1..=(CAP_DEPTH / 0.1) as i32 {
        let depth = n as f32 * 0.1;
        let (u, v) = (u + aside[0] * depth, v + aside[1] * depth);
        let (outside, indent, along, across) = place(u, v);
        if solid(depth, outside, indent) {
            if indent && was_indent {
                return Depth::Floor;
            }
            let outward = [u.signum() * FRAC_1_SQRT_2, v.signum() * FRAC_1_SQRT_2];
            // The walls beside an indent face each other, and all others face outward.
            let beside = was_indent && along > INDENT_FROM;
            let turn = -across.signum();
            return Depth::Wall(if beside { [outward[0] * turn, -outward[1] * turn] } else { outward });
        }
        was_indent = indent && !outside;
    }
    Depth::Hole
}

/// How far a point is outside a rounded square. Negative inside.
fn rounded(u: f32, v: f32, half: f32, radius: f32) -> f32 {
    let (a, b) = (u.abs() - half + radius, v.abs() - half + radius);
    a.max(0.0).hypot(b.max(0.0)) + a.max(b).min(0.0) - radius
}

/// Everything one camera sees, in the order it must be drawn.
pub struct Scene {
    pub shapes: Vec<Shape>,
    pub light: Light,
}

impl Scene {
    pub fn new(world: &World, make: &Make, camera: &Camera, id: CameraId) -> Self {
        let mut shapes = Vec::with_capacity(150);
        room(&mut shapes, id);
        if id == CameraId::Top {
            // The lower motor stands in the deck's opening, and the others on the deck.
            drive(&mut shapes, world, camera, Face::D, false);
            deck(&mut shapes, id);
        }
        for face in Face::ALL {
            if camera_of(face) != id && face != Face::D {
                drive(&mut shapes, world, camera, face, false);
            }
        }
        if let Some(cube) = &world.cube {
            // The cube names places on the machine, so look up which color lies there.
            let sides = orientation::colors_by_side(world.up, world.front).unwrap_or(Face::ALL);
            let colors = cube.0.map(|side| sides[side.index()]);
            let mut paint = colors.map(|c| make.shades[c.index()]);
            for fault in &world.faults {
                if let MockFault::MisreadSticker { index } = fault
                    && let Some(color) = colors.get(*index as usize)
                {
                    paint[*index as usize] = make.shades[look_alike(*color).index()];
                }
            }
            cube_shapes(&mut shapes, &paint, make, world.turning, camera);
        }
        for face in Face::ALL {
            if camera_of(face) == id && face != Face::D {
                drive(&mut shapes, world, camera, face, true);
            }
        }
        if id == CameraId::Lower {
            deck(&mut shapes, id);
            drive(&mut shapes, world, camera, Face::D, true);
        }
        let dim = world.faults.contains(&MockFault::DimLights);
        let dark = !world.lights_on || world.faults.contains(&MockFault::DeadLights);
        let level = match (dark, dim) {
            _ if world.faults.contains(&MockFault::CameraCovered { camera: id }) => 0.0,
            (true, _) => world.room_light,
            (false, true) => LIGHTS_DIM,
            (false, false) => 1.0,
        };
        let look = TipLook::of(world.filament, world.tips);
        let tip = TipShape { color: look.color, ..design::tip(world.tips) };
        Scene { shapes, light: Light { level: world.light.map(|c| c * level), tip } }
    }
}

/// The kind of tip on this motor.
fn tips_on(world: &World, face: Face) -> Tips {
    match world.tips {
        tips if !world.has(&MockFault::OddTip { face }) => tips,
        Tips::Claw => Tips::Corner,
        Tips::Corner => Tips::Claw,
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

fn rectangle(u: [f32; 2], v: [f32; 2]) -> Vec<[f32; 2]> {
    vec![[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]]
}

/// The cube, piece by piece. Each piece turns with all the faces it belongs to.
fn cube_shapes(
    shapes: &mut Vec<Shape>,
    paint: &[[f32; 3]; 54],
    make: &Make,
    turning: [f32; 6],
    camera: &Camera,
) {
    let stickers: [Material; 6] = Face::ALL.map(|side| {
        let first = side.index() * 9;
        let colors = std::array::from_fn(|i| paint[first + i]);
        if make.stickerless {
            Material::Pieces { colors, beyond: beyond(paint, side) }
        } else {
            Material::Stickers(colors)
        }
    });
    if turning == [0.0; 6] {
        for (side, material) in Face::ALL.into_iter().zip(&stickers) {
            let corners = rectangle([-HALF, HALF], [-HALF, HALF]);
            shapes.push(Shape { frame: Frame::of(side), corners, material: material.clone() });
        }
        Face::ALL.into_iter().for_each(|side| cap(shapes, paint, make.caps, side, Frame::of(side), camera));
        return;
    }

    let steps = [-1.0f32, 0.0, 1.0];
    let mut pieces: Vec<(f32, V3)> = Vec::with_capacity(27);
    for piece in steps.iter().flat_map(|x| steps.iter().flat_map(|y| steps.map(|z| [*x, *y, z]))) {
        let mut middle = Frame { origin: scale(piece, PITCH), ..Frame::of(Face::U) };
        turn_along(&mut middle, piece, turning);
        let away = sub(camera.pos, middle.origin);
        pieces.push((dot(away, away), piece));
    }
    pieces.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, piece) in pieces {
        for (side, material) in Face::ALL.into_iter().zip(&stickers) {
            let mut frame = Frame::of(side);
            let along = dot(piece, frame.out);
            let (u, v) = (dot(piece, frame.right) * PITCH, dot(piece, frame.down) * PITCH);
            frame.origin = scale(frame.out, (along + 0.5) * PITCH);
            turn_along(&mut frame, piece, turning);
            if !camera.sees(&frame) {
                continue;
            }
            let half = PITCH / 2.0;
            let corners = rectangle([u - half, u + half], [v - half, v + half]);
            let outside = along == 1.0;
            let material = if outside {
                material.clone()
            } else {
                Material::Plain { color: BLACK_PLASTIC, gloss: 0.05 }
            };
            shapes.push(Shape { frame, corners, material });
            if outside && u == 0.0 && v == 0.0 {
                cap(shapes, paint, make.caps, side, frame, camera);
            }
        }
    }
}

/// The colors just around each edge of a side: right, left, down and up.
fn beyond(paint: &[[f32; 3]; 54], side: Face) -> [[[f32; 3]; 3]; 4] {
    let first = side.index() * 9;
    let edges = [[2, 5, 8], [0, 3, 6], [6, 7, 8], [0, 1, 2]];
    let frame = Frame::of(side);
    let outward = [frame.right, scale(frame.right, -1.0), frame.down, scale(frame.down, -1.0)];
    std::array::from_fn(|edge| {
        edges[edge].map(|i| {
            let cubie = twist_cube::place(first + i).cubie;
            let next = (0..54)
                .map(twist_cube::place)
                .position(|p| p.cubie == cubie && p.normal.map(f32::from) == outward[edge]);
            paint[next.unwrap_or(first + i)]
        })
    })
}

/// Turns a frame along with the faces that a piece belongs to.
///
/// Faces that are only loose turn it a little each, all at once. One that is between two positions then
/// carries all that along.
fn turn_along(frame: &mut Frame, piece: V3, turning: [f32; 6]) {
    let mine = || Face::ALL.into_iter().filter(|f| dot(piece, Frame::of(*f).out) == 1.0);
    let far = mine().find(|f| turning[f.motor()].abs() > LOOSE);
    let loose = mine()
        .filter(|f| turning[f.motor()].abs() <= LOOSE)
        .fold([0.0; 3], |sum, f| add(sum, scale(Frame::of(f).out, turning[f.motor()])));
    let total = dot(loose, loose).sqrt();
    if total > 0.0 {
        *frame = frame.turned(scale(loose, 1.0 / total), total);
    }
    if let Some(face) = far {
        *frame = frame.turned(Frame::of(face).out, turning[face.motor()]);
    }
}

/// The robot cap on a center, if there is one.
fn cap(
    shapes: &mut Vec<Shape>,
    paint: &[[f32; 3]; 54],
    caps: Caps,
    side: Face,
    frame: Frame,
    camera: &Camera,
) {
    let dot = paint[side.index() * 9 + 4];
    let (base, dot) = match caps {
        Caps::Ordinary => return,
        Caps::Robot => (dot, dot),
        Caps::Dotted(base) => (base, dot),
        Caps::Plain(base) => (base, base),
    };
    if !camera.sees(&frame) {
        return;
    }
    // As far as its own piece goes. The rest lies under the edges of the pieces beside it.
    shapes.push(Shape { frame, corners: square(PITCH / 2.0, 0.0), material: Material::Cap { base, dot } });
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
fn drive(shapes: &mut Vec<Shape>, world: &World, camera: &Camera, face: Face, tip_first: bool) {
    let Some(out) = standoff(world, face) else { return };
    let frame = Frame::of(face);
    if tip_first {
        tip(shapes, world, camera, face, out);
    }
    motor(shapes, &frame, face, out, tip_first);
    if !tip_first {
        tip(shapes, world, camera, face, out);
    }
}

fn tip(shapes: &mut Vec<Shape>, world: &World, camera: &Camera, face: Face, out: f32) {
    let frame = Frame::of(face);
    // The tip holds the face, so it turns along with it.
    let turned = world.turning[face.motor()] + world.tip_error[face.motor()];
    let frame = frame.turned(frame.out, turned);
    // Straight sides, with each round edge in a few flat pieces that are shaded as one curve.
    const PIECES: usize = 8;
    let tips = tips_on(world, face);
    let (shape, look) = (design::tip(tips), TipLook::of(world.filament, tips));
    let plain = || Material::Plain { color: look.color, gloss: look.gloss * 0.3 };
    let middle = shape.half - shape.radius;
    let mut outline = Vec::with_capacity(4 * (PIECES + 1));
    for (quarter, [u, v]) in [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]].into_iter().enumerate() {
        for piece in 0..=PIECES {
            let angle = (quarter as f32 + piece as f32 / PIECES as f32) * std::f32::consts::FRAC_PI_2;
            let (sin, cos) = angle.sin_cos();
            outline.push([u * middle + shape.radius * cos, v * middle + shape.radius * sin]);
        }
    }
    let bend = (std::f32::consts::FRAC_PI_4 / PIECES as f32).tan();
    let height = [out + design::TIP_START, out + design::TIP_END];
    let corners = [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]];
    let (fingers, length) = match tips {
        Tips::Claw => (corners.map(|corner| arm(corner, &outline)), ARM_LENGTH),
        Tips::Corner => {
            let at = shape.half - FINGER;
            let finger = |[u, v]: [f32; 2]| {
                rectangle([u * at - FINGER, u * at + FINGER], [v * at - FINGER, v * at + FINGER])
            };
            (corners.map(finger), shape.fingers)
        }
    };
    // What reaches into the cube is out of sight.
    let reach = height[0] - length;
    let first = if world.cube.is_some() { reach.max(0.0) } else { reach };
    let mut fingers: Vec<_> = fingers.into_iter().filter(|_| first < height[0]).collect();
    let away = |finger: &Vec<[f32; 2]>| {
        let to = sub(camera.pos, frame.at(finger[0][0], finger[0][1], first));
        dot(to, to)
    };
    fingers.sort_by(|a, b| away(b).total_cmp(&away(a)));
    let mut hold = |shapes: &mut Vec<Shape>| {
        for finger in fingers.drain(..) {
            prism(shapes, &frame, &finger, [first, height[0]], |_| plain());
            shapes.push(Shape { frame: facing_in(&frame, first), corners: finger, material: plain() });
        }
    };
    // From the cube's side the fingers are in front of the body.
    let in_front = camera.sees(&facing_in(&frame, height[0]));
    if !in_front {
        hold(shapes);
    }
    prism(shapes, &frame, &outline, height, |half| Material::Tip {
        look,
        half,
        bend: if half < shape.radius { bend } else { 0.0 },
    });
    shapes.push(Shape { frame: facing_in(&frame, height[0]), corners: outline.clone(), material: plain() });
    let top = Frame { origin: frame.at(0.0, 0.0, height[1]), ..frame };
    shapes.push(Shape { frame: top, corners: outline, material: plain() });
    if in_front {
        hold(shapes);
    }
}

/// The outline of a claw's arm in this corner: what lies within the claw's own outline.
fn arm([u, v]: [f32; 2], outline: &[[f32; 2]]) -> Vec<[f32; 2]> {
    // Along the diagonal, and across it.
    let place = |along: f32, across: f32| {
        [u * (along - across * u * v) * FRAC_1_SQRT_2, v * (along + across * u * v) * FRAC_1_SQRT_2]
    };
    let mut arm = vec![place(ARM_FROM, -ARM), place(20.0, -ARM), place(20.0, ARM), place(ARM_FROM, ARM)];
    for (n, a) in outline.iter().enumerate() {
        let b = outline[(n + 1) % outline.len()];
        // Positive on the side where the axis is.
        let side = |p: [f32; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let inner = side([0.0, 0.0]).signum();
        let old = std::mem::take(&mut arm);
        for (i, p) in old.iter().enumerate() {
            let q = old[(i + 1) % old.len()];
            let (from, to) = (side(*p) * inner, side(q) * inner);
            if from >= 0.0 {
                arm.push(*p);
            }
            if (from >= 0.0) != (to >= 0.0) {
                let share = from / (from - to);
                arm.push([p[0] + (q[0] - p[0]) * share, p[1] + (q[1] - p[1]) * share]);
            }
        }
    }
    arm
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
    let orange = design::CLAW.color;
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
