//! The worker with the real camera library, but with the library's made-up cameras. Needs the container of
//! `crates/camera/test.sh`, which runs this.
//!
//! Their settings count three frames late, and the first rows of each picture show the exposure.
#![cfg(feature = "libcamera")]

use std::process::Command;
use std::time::Duration;

use tokio::time::timeout;
use twist_api::CameraId;
use twist_camera::{RealCameras, Setup};
use twist_machine::hardware::{CameraConfig, CameraError, CameraSource};
use twist_vision::Picture;

async fn until(cameras: &RealCameras, up: bool) {
    for camera in [CameraId::Top, CameraId::Lower] {
        let mut now = cameras.is_up(camera);
        timeout(Duration::from_secs(10), now.wait_for(|now| *now == up)).await.expect("too late").unwrap();
    }
}

fn shown_us(picture: &Picture) -> u32 {
    u32::from(picture.rgb[0]) * 200
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "run crates/camera/test.sh"]
async fn both_cameras_give_what_they_are_asked_for() {
    let folder = tempfile::tempdir().unwrap();
    let cameras = RealCameras::start(Setup {
        program: env!("CARGO_BIN_EXE_sirtwist-camera").into(),
        sockets: ["Virtual top".into(), "Virtual lower".into()],
        ..Setup::here(folder.path())
    });
    until(&cameras, true).await;
    for (short_us, long_us, gain) in [(4000, 32_000, 1.0), (2000, 20_000, 1.0), (10_000, 50_000, 4.0)] {
        let config = CameraConfig { short_us, long_us, gain, white_balance: [1.0; 2], focus: [5.0, 7.0] };
        cameras.configure(config).await.unwrap();
        for _ in 0..10 {
            let frames = cameras.read().await.unwrap();
            for shots in [&frames.top, &frames.lower] {
                assert_eq!((shown_us(&shots.short), shown_us(&shots.long)), (short_us, long_us));
            }
            let (shutters, _) = cameras.shutters().read.unwrap();
            assert!(shutters.iter().flatten().all(|s| (s.gain - gain.max(1.123)).abs() < 0.001));
            assert_eq!(shutters.map(|s| s[0].focus), [Some(5.0), Some(7.0)]);
        }
    }

    // Whatever ends a worker, the next one has the camera soon.
    assert!(Command::new("pkill").args(["-KILL", "-f", "sirtwist-camera work"]).status().unwrap().success());
    until(&cameras, false).await;
    assert!(matches!(cameras.read().await, Err(CameraError::Missing(_))));
    until(&cameras, true).await;
    cameras.read().await.unwrap();

    // They end with the program.
    drop(cameras);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!Command::new("pgrep").args(["-f", "sirtwist-camera work"]).status().unwrap().success());
}

#[test]
#[ignore = "run crates/camera/test.sh"]
fn the_librarys_own_tuning_can_be_used() {
    let original = std::fs::read_to_string("/libcamera/src/ipa/rpi/pisp/data/imx708.json").unwrap();
    let ours = twist_camera::tuning::made_from(&original).unwrap();
    assert!(original.contains("tdn") && original.contains("rpi.sharpen"));
    assert!(!ours.contains("\"tdn\"") && !ours.contains("rpi.sharpen"));
    // Everything else about this sensor stays.
    for kept in ["rpi.black_level", "rpi.awb", "rpi.agc", "rpi.alsc", "rpi.ccm", "rpi.af", "rpi.dpc"] {
        assert!(ours.contains(kept), "{kept}");
    }
}
