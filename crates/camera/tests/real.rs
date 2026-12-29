//! The program's side of the cameras, with workers whose cameras are made up.

use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use tokio::time::{sleep, timeout};
use twist_api::CameraId;
use twist_camera::wire::{HEIGHT, WIDTH, now_ns};
use twist_camera::{RealCameras, Setup};
use twist_machine::hardware::{CameraConfig, CameraError, CameraSource};
use twist_vision::{Picture, ReadingFrames};

const CONFIG: CameraConfig =
    CameraConfig { short_us: 4000, long_us: 32_000, gain: 1.0, white_balance: [1.0; 2], focus: [6.5; 2] };

struct Bench {
    cameras: RealCameras,
    folder: tempfile::TempDir,
}

/// The lamp's file is passed on through the environment, which all tests share. So they share the lamp as well.
fn lamp() -> &'static PathBuf {
    static LAMP: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    LAMP.get_or_init(|| {
        let folder = std::env::temp_dir().join(format!("sirtwist-lamp-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder.join("lamp")
    })
}

fn program() -> PathBuf {
    let me = std::env::current_exe().unwrap();
    let mut folders = me.ancestors().filter(|f| f.join("examples").is_dir());
    let found = folders.find_map(|f| {
        let direct = f.join("examples/fake_worker");
        direct.exists().then_some(direct)
    });
    let found = found.expect("run `cargo build -p twist-camera --example fake_worker` first");
    // The workers inherit nothing but this.
    let script = lamp().with_file_name("worker.sh");
    if !script.exists() {
        let text = format!("#!/bin/sh\nFAKE_LAMP={} exec {} \"$@\"\n", lamp().display(), found.display());
        let new = script.with_extension(format!("{:?}", std::thread::current().id()));
        std::fs::write(&new, text).unwrap();
        std::fs::set_permissions(&new, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::rename(new, &script).unwrap();
    }
    script
}

fn switch(on: bool) {
    let mut file = std::fs::OpenOptions::new().append(true).create(true).open(lamp()).unwrap();
    writeln!(file, "{} {}", now_ns(), if on { "on" } else { "off" }).unwrap();
}

impl Bench {
    fn new(sockets: [&str; 2]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let cameras = Self::start(&folder, sockets);
        Bench { cameras, folder }
    }

    fn start(folder: &tempfile::TempDir, sockets: [&str; 2]) -> RealCameras {
        RealCameras::start(Setup {
            program: program(),
            folder: folder.path().into(),
            sockets: sockets.map(String::from),
            tuning: "/nowhere".into(),
        })
    }

    async fn until_up(&self) {
        for camera in [CameraId::Top, CameraId::Lower] {
            let mut up = self.cameras.is_up(camera);
            timeout(Duration::from_secs(10), up.wait_for(|up| *up)).await.expect("never came up").unwrap();
        }
    }
}

fn both(frames: &ReadingFrames) -> [(&Picture, u8); 4] {
    let (top, lower) = (&frames.top, &frames.lower);
    [(&top.short, 20), (&top.long, 160), (&lower.short, 20), (&lower.long, 160)]
}

/// The level of every row, which is how much of its exposure had light. Checks the exposure too.
fn levels(picture: &Picture, exposure: u8) -> Vec<u8> {
    assert_eq!((picture.width as usize, picture.height as usize), (WIDTH, HEIGHT));
    let rows = picture.rgb.chunks(WIDTH * 3);
    rows.map(|row| {
        assert_eq!(row[0], exposure, "another exposure");
        row[WIDTH * 3 / 2]
    })
    .collect()
}

fn is_turned(picture: &Picture) -> bool {
    picture.rgb[WIDTH * 3 - 1] == 255
}

#[tokio::test(flavor = "multi_thread")]
async fn pictures_show_only_the_light_after_the_question() {
    let bench = Bench::new(["good a", "slow, loses b"]);
    bench.until_up().await;
    for _ in 0..12 {
        switch(false);
        sleep(Duration::from_millis(3)).await;
        let dark = bench.cameras.read().await.unwrap();
        switch(true);
        sleep(Duration::from_millis(3)).await;
        let lit = bench.cameras.read().await.unwrap();
        for (picture, exposure) in both(&dark) {
            assert!(levels(picture, exposure).iter().all(|l| *l == 0), "light in a dark picture");
        }
        for (picture, exposure) in both(&lit) {
            assert!(levels(picture, exposure).iter().all(|l| *l >= 199), "darkness in a lit picture");
        }
        assert!(!is_turned(&lit.top.long) && is_turned(&lit.lower.long));
    }
    let trace = bench.cameras.trace().unwrap();
    println!("the last reading took {} ms", (trace.done_ns - trace.asked_ns) / 1_000_000);
    let shutters = bench.cameras.shutters();
    let (read, took) = shutters.read.unwrap();
    assert_eq!(read.map(|r| r.map(|s| s.exposure_us)), [[4000, 32_000]; 2]);
    assert!(took < Duration::from_millis(400), "{took:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn new_settings_count_for_the_next_pictures() {
    let bench = Bench::new(["good c", "good d"]);
    bench.until_up().await;
    for (short_us, long_us) in [(2000, 20_000), (6000, 50_000), (4000, 4000)] {
        bench
            .cameras
            .configure(CameraConfig { short_us, long_us, focus: [5.0, 8.0], ..CONFIG })
            .await
            .unwrap();
        let frames = bench.cameras.read().await.unwrap();
        for (shots, focus) in [&frames.top, &frames.lower].into_iter().zip([5.0, 8.0]) {
            levels(&shots.short, (short_us / 200) as u8);
            levels(&shots.long, (long_us / 200) as u8);
            let (read, _) = bench.cameras.shutters().read.unwrap();
            assert!(read.iter().flatten().any(|s| s.focus == Some(focus)));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_camera_is_named_and_found_later() {
    let bench = Bench::new(["good e", "later f"]);
    let mut top = bench.cameras.is_up(CameraId::Top);
    timeout(Duration::from_secs(5), top.wait_for(|up| *up)).await.unwrap().unwrap();
    assert_eq!(bench.cameras.read().await.unwrap_err(), CameraError::Missing(CameraId::Lower));
    // Asking for other settings meanwhile is fine, and they count once it's there.
    bench.cameras.configure(CameraConfig { short_us: 2000, ..CONFIG }).await.unwrap();
    bench.until_up().await;
    let frames = bench.cameras.read().await.unwrap();
    levels(&frames.lower.short, 10);

    let nobody = Bench::new(["none g", "none h"]);
    sleep(Duration::from_millis(500)).await;
    assert_eq!(nobody.cameras.read().await.unwrap_err(), CameraError::Missing(CameraId::Top));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_camera_that_ends_or_stops_is_started_again() {
    for trouble in ["ends", "stops"] {
        let bench = Bench::new(["good i", &format!("{trouble} j")]);
        bench.until_up().await;
        let mut lower = bench.cameras.is_up(CameraId::Lower);
        for up in [true, false, true] {
            let changed = timeout(Duration::from_secs(8), lower.wait_for(|now| *now == up)).await;
            changed.unwrap_or_else(|_| panic!("{trouble}: never {up}")).unwrap();
            // Nobody waits long for an answer, whatever it is.
            let began = Instant::now();
            let _ = bench.cameras.read().await;
            assert!(began.elapsed() < Duration::from_secs(3), "{trouble}: {:?}", began.elapsed());
            assert!(*bench.cameras.is_up(CameraId::Top).borrow(), "the other one goes on");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_camera_with_the_wrong_exposure_never_answers() {
    let bench = Bench::new(["good k", "stubborn l"]);
    sleep(Duration::from_secs(1)).await;
    assert_eq!(bench.cameras.read().await.unwrap_err(), CameraError::Missing(CameraId::Lower));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_that_is_missing_counts_as_missing_cameras() {
    let folder = tempfile::tempdir().unwrap();
    let cameras = RealCameras::start(Setup {
        program: "/nowhere/worker".into(),
        folder: folder.path().into(),
        sockets: ["a".into(), "b".into()],
        tuning: "/nowhere".into(),
    });
    sleep(Duration::from_millis(100)).await;
    assert_eq!(cameras.read().await.unwrap_err(), CameraError::Missing(CameraId::Top));
}

#[tokio::test(flavor = "multi_thread")]
async fn swapped_cables_are_remembered() {
    let mut bench = Bench::new(["good m", "good n"]);
    bench.until_up().await;
    bench.cameras.swap();
    // Whoever asks right away only waits a little longer.
    let frames = bench.cameras.read().await.unwrap();
    assert!(!is_turned(&frames.top.long) && is_turned(&frames.lower.long));
    assert!(std::fs::read_to_string(bench.folder.path().join("cameras.json")).unwrap().contains("true"));
    bench.cameras = Bench::start(&bench.folder, ["good o", "none p"]);
    // The top camera is in the second socket now.
    let mut lower = bench.cameras.is_up(CameraId::Lower);
    timeout(Duration::from_secs(5), lower.wait_for(|up| *up)).await.unwrap().unwrap();
    assert_eq!(bench.cameras.read().await.unwrap_err(), CameraError::Missing(CameraId::Top));
}

#[tokio::test(flavor = "multi_thread")]
async fn live_pictures_come_only_while_somebody_looks() {
    let bench = Bench::new(["good q", "good r"]);
    bench.until_up().await;
    assert!(bench.cameras.shutters().live.iter().all(|l| l.is_some_and(|s| s.sharpness.is_none())));
    let mut top = bench.cameras.preview(CameraId::Top);
    let began = Instant::now();
    for _ in 0..10 {
        timeout(Duration::from_secs(2), top.changed()).await.unwrap().unwrap();
        assert!(top.borrow_and_update().as_ref().is_some_and(|jpeg| jpeg.starts_with(&[0xff, 0xd8])));
    }
    let took = began.elapsed();
    assert!((Duration::from_millis(700)..Duration::from_secs(3)).contains(&took), "{took:?}");
    assert!(bench.cameras.shutters().live[0].unwrap().sharpness.is_some());
    // A reading isn't held up by them.
    let _lower = bench.cameras.preview(CameraId::Lower);
    bench.cameras.read().await.unwrap();
}
