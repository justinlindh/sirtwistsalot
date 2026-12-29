//! How the two cameras are mounted and plugged in. All of it is here.

use twist_api::CameraId;

/// The Pi's two camera sockets, CAM/DISP 0 and CAM/DISP 1, by the part of libcamera's name for a camera that
/// says where it is plugged in.
pub const SOCKETS: [&str; 2] = ["i2c@88000", "i2c@80000"];

pub const CAMERAS: [CameraId; 2] = [CameraId::Top, CameraId::Lower];

/// The place in [`SOCKETS`] of a camera. The first guess is the top one in socket 0, and `swapped` is the other
/// way round.
pub fn socket(camera: CameraId, swapped: bool) -> usize {
    usize::from((camera == CameraId::Lower) != swapped)
}

/// Whether a camera hangs upside down.
///
/// A Camera Module 3 stands upright with its ribbon at the bottom. Both sit on the same bracket, with the
/// ribbon's socket at its lower edge. The lower camera's bracket is mounted the other way up. Neither picture is
/// mirrored.
pub fn is_upside_down(camera: CameraId) -> bool {
    camera == CameraId::Lower
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_camera_has_a_socket_of_its_own() {
        for swapped in [false, true] {
            let [top, lower] = CAMERAS.map(|c| socket(c, swapped));
            assert_ne!(top, lower);
            assert_eq!(top, usize::from(swapped));
        }
    }
}
