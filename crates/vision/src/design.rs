//! Sizes of the machine that decide what the cameras can see, from its 3D design. Millimeters.
//!
//! X points to the right face, Y up and Z to the front, with the cube's center at the origin. Heights
//! are measured outward from a face.

/// Half the width of the cube.
pub const CUBE_HALF: f32 = 28.0;

/// Where the top camera sits. The lower one is exactly opposite. Both look at the cube's center.
pub const TOP_CAMERA: [f32; 3] = [-88.2, 92.1, -88.2];
/// Focal length as a share of the picture's width, for a whole 16:9 picture.
pub const FOCAL: f32 = 4.74 / 6.45;

/// A claw tip: a square bar with rounded edges, standing on the middle of its face.
pub const TIP_HALF: f32 = 8.6;
pub const TIP_RADIUS: f32 = 2.9;
pub const TIP_START: f32 = 1.0;
pub const TIP_END: f32 = 17.0;
/// The tip's color in linear light.
pub const TIP_COLOR: [f32; 3] = [0.888, 0.144, 0.011];

/// The plate that carries the motor, and the motor behind it.
pub const MOUNT_HALF: f32 = 23.5;
pub const MOUNT_START: f32 = 28.0;
pub const MOTOR_END: f32 = 74.0;

/// How much further out the side motors stand while the lever is open.
pub const LEVER_TRAVEL: f32 = 10.0;

/// The round opening through which the lower camera looks up: the height of its lower edge, and its radius.
pub const OPENING_Y: f32 = -43.0;
pub const OPENING_RADIUS: f32 = 87.0;
