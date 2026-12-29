//! Measures where the time of a picture goes, over the same way that the machine takes.

use std::path::Path;
use std::time::Duration;

use anyhow::Context;
use tokio::time::{sleep, timeout};
use twist_api::CameraId;
use twist_camera::shots::READOUT_US;
use twist_camera::{RealCameras, Setup, Trace};
use twist_machine::hardware::{CameraConfig, CameraSource};

#[tokio::main]
pub async fn measure(
    count: usize,
    short_us: u32,
    long_us: u32,
    sockets: Option<Vec<String>>,
    folder: &Path,
) -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_writer(std::io::stderr).with_target(false).init();
    let mut setup = Setup::here(folder);
    setup.program = std::env::current_exe()?;
    if let Some(Ok(sockets)) = sockets.map(<[String; 2]>::try_from) {
        setup.sockets = sockets;
    }
    let cameras = RealCameras::start(setup);
    let config = CameraConfig { short_us, long_us, gain: 1.0, white_balance: [1.0; 2], focus: [6.5; 2] };
    cameras.configure(config).await?;
    for camera in [CameraId::Top, CameraId::Lower] {
        let mut up = cameras.is_up(camera);
        let came = timeout(Duration::from_secs(12), up.wait_for(|up| *up)).await;
        came.with_context(|| format!("the {camera:?} camera doesn't answer. See `sirtwist-camera list`"))??;
    }
    let mut traces = Vec::with_capacity(count);
    let mut failed = 0;
    for i in 0..count {
        match cameras.read().await {
            Ok(_) => traces.extend(cameras.trace()),
            Err(e) => {
                failed += 1;
                eprintln!("{e}");
            }
        }
        // At every moment between two frames.
        sleep(Duration::from_micros(5000 + (i as u64 * 7919) % 70_000)).await;
    }
    println!("{} readings, {failed} failed. Milliseconds from the question on:\n", traces.len());
    println!("{:<44}{:>8}{:>8}{:>8}", "", "mean", "median", "most");
    let ms = |ns: u64| ns as f64 / 1e6;
    // The picture that everybody waited for.
    let last = |t: &Trace| *t.steps.iter().flatten().max_by_key(|s| s.arrived_ns).expect("there are four");
    show("Waiting for the last exposure to begin", &traces, |t| ms(last(t).taken.began_ns() - t.asked_ns));
    show("Exposure and sending it, row by row", &traces, |t| {
        ms(last(t).taken.ended_ns() - last(t).taken.began_ns())
    });
    show("Image processor and library", &traces, |t| {
        ms(last(t).came_ns.saturating_sub(last(t).taken.ended_ns()))
    });
    show("Copying it out of the camera's memory", &traces, |t| ms(last(t).copied_ns - last(t).came_ns));
    show("Handing it to the program", &traces, |t| ms(last(t).arrived_ns - last(t).copied_ns));
    show("All", &traces, |t| ms(t.done_ns - t.asked_ns));
    println!("\nThe sensor is taken to need {READOUT_US} us to send a picture.");
    Ok(())
}

fn show(what: &str, traces: &[Trace], time: impl Fn(&Trace) -> f64) {
    let mut times: Vec<f64> = traces.iter().map(time).collect();
    times.sort_by(f64::total_cmp);
    let Some(most) = times.last() else { return };
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    println!("{what:<44}{mean:>8.1}{:>8.1}{most:>8.1}", times[times.len() / 2]);
}
