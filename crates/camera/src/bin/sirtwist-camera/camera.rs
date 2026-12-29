//! One camera through libcamera.

use std::io;
use std::sync::mpsc;

use anyhow::{Context, bail};
use libcamera::camera::{ActiveCamera, CameraConfiguration, Orientation, SensorConfiguration};
use libcamera::camera_manager::CameraManager;
use libcamera::control::ControlList;
use libcamera::controls::{
    AfMode, AnalogueGain, AnalogueGainMode, ColourGains, ControlId, DigitalGain, ExposureTime,
    ExposureTimeMode, FrameDurationLimits, LensPosition, SensorTimestamp,
};
use libcamera::formats;
use libcamera::framebuffer::{AsFrameBuffer, FrameBufferPlane, FrameMetadataStatus, OwnedFrameBuffer};
use libcamera::geometry::Size;
use libcamera::pixel_format::PixelFormat;
use libcamera::properties::Model;
use libcamera::request::{Request, RequestStatus, ReuseFlag};
use libcamera::stream::{Stream, StreamRole};
use twist_camera::shots::{Exposure, Settings, Taken, Turns};
use twist_camera::wire::{self, FromWorker, HEIGHT, ToWorker, WIDTH};
use twist_camera::worker::{Ends, Pixels, Worker};

use crate::buffers::Buffer;

/// Enough that the camera always has some, while settings are on their way for three frames.
const BUFFERS: usize = 6;
/// The sensor's mode that shows all it sees, with four pixels in one. A smaller one would cut off the edges, and
/// the library would choose that by itself.
const SENSOR: (u32, u32, u32) = (2304, 1296, 10);
/// Only with HDR does that mode need longer for a frame than this.
const HDR_US: i64 = 25_000;
/// Red and blue gains of a Camera Module 3 for plain white light of about 4600 K, from Raspberry Pi's tuning.
const WHITE: [f32; 2] = [1.94, 1.85];

pub fn list() -> anyhow::Result<()> {
    let manager = CameraManager::new().context("the camera library doesn't start")?;
    let cameras = manager.cameras();
    println!("libcamera {}, {} cameras", manager.version(), cameras.len());
    for camera in cameras.iter() {
        let model = camera.properties().get::<Model>().map(|m| m.0).unwrap_or_default();
        println!("\n{}\n  {model}", camera.id());
        let Some(config) = camera.generate_configuration(&[StreamRole::ViewFinder]) else { continue };
        println!("  usually: {}", config.to_string_repr().trim());
    }
    Ok(())
}

enum Event {
    Done(Request),
    Heard(ToWorker),
    /// The program has ended.
    Alone,
}

pub fn work(socket: &str, upside_down: bool) -> anyhow::Result<()> {
    let ends = Ends::of_this_program()?;
    let mut hears = ends.socket.try_clone()?;
    let mut worker = Worker::new(ends);
    let manager = CameraManager::new().context("the camera library doesn't start")?;
    let cameras = manager.cameras();
    let ids: Vec<String> = cameras.iter().map(|c| c.id().into()).collect();
    let Some(camera) = cameras.iter().find(|c| c.id().contains(socket)) else {
        return Ok(worker.say(&FromWorker::NoCamera(ids))?);
    };
    let model = camera.properties().get::<Model>().map(|m| m.0).unwrap_or_default();
    let mut active = camera.acquire().context("another program has the camera")?;
    let mut config = configure(&active, upside_down)?;
    active.configure(&mut config).context("the camera refuses its configuration")?;
    let limits = active.controls().find(ControlId::FrameDurationLimits as u32);
    let quickest_us = limits.ok().and_then(|limits| i64::try_from(limits.min()).ok());
    if quickest_us.is_some_and(|us| us > HDR_US) {
        // Another program has left it on. The library doesn't switch it off, but a restart does.
        eprintln!("The camera is in its HDR mode, which bends the colors. Restart the Pi.");
    }
    let (stream, stride, step, size) = {
        let made = config.get(0).context("no stream")?;
        let step = if made.get_pixel_format() == formats::BGR888 { 3 } else { 4 };
        (made.stream().context("no stream")?, made.get_stride(), step, made.get_frame_size())
    };
    worker.say(&FromWorker::Started(format!("{model}, {}", config.to_string_repr().trim())))?;

    let (events, happens) = mpsc::channel();
    let heard = events.clone();
    std::thread::spawn(move || {
        while let Ok((message, _)) = wire::read(&mut hears) {
            if heard.send(Event::Heard(message)).is_err() {
                return;
            }
        }
        let _ = heard.send(Event::Alone);
    });
    active.on_request_completed(move |request| drop(events.send(Event::Done(request))));

    let buffers: Vec<Buffer> =
        (0..BUFFERS).map(|_| Buffer::new(size as usize)).collect::<Result<_, _>>().context("no memory")?;
    let mut requests = Vec::with_capacity(BUFFERS);
    for (i, buffer) in buffers.iter().enumerate() {
        let mut request = active.create_request(Some(i as u64)).context("no request")?;
        let plane = FrameBufferPlane { fd: buffer.share()?, offset: 0, length: size };
        request.add_buffer(&stream, OwnedFrameBuffer::new(vec![plane], None)?)?;
        requests.push(request);
    }

    // What the program has asked for before the camera runs counts from the first frame on.
    for event in happens.try_iter() {
        match event {
            Event::Heard(message) => worker.hear(message),
            Event::Alone => return Ok(()),
            Event::Done(_) => {}
        }
    }
    let mut turns = Turns::default();
    let mut first = ControlList::new();
    fixed(&mut first)?;
    ask_for(&mut first, worker.settings(), Exposure::Short)?;
    active.start(Some(&first)).context("the camera doesn't start")?;
    for request in requests {
        queue(&active, request, worker.settings(), &mut turns)?;
    }
    let result = go_on(&mut worker, &active, &happens, &mut turns, &buffers, |request, buffer, worker| {
        look(request, buffer, &stream, stride as usize, step, worker)
    });
    active.stop().context("the camera doesn't stop")?;
    result
}

fn go_on(
    worker: &mut Worker,
    active: &ActiveCamera,
    happens: &mpsc::Receiver<Event>,
    turns: &mut Turns,
    buffers: &[Buffer],
    look: impl Fn(&Request, &Buffer, &mut Worker) -> io::Result<()>,
) -> anyhow::Result<()> {
    loop {
        match happens.recv()? {
            Event::Alone => return Ok(()),
            Event::Heard(message) => worker.hear(message),
            Event::Done(mut request) => {
                // The library gives up by itself on a camera that sends nothing any more.
                if request.status() == RequestStatus::Cancelled {
                    bail!("the camera has stopped");
                }
                // The program is gone if this fails.
                if look(&request, &buffers[request.cookie() as usize], worker).is_err() {
                    return Ok(());
                }
                request.reuse(ReuseFlag::REUSE_BUFFERS);
                queue(active, request, worker.settings(), turns)?;
            }
        }
    }
}

/// Red, green and blue, without and with a fourth byte. The names are those of the bits in a number, so red comes
/// first in memory. The Pi does the first, which needs no more work.
const FORMATS: [PixelFormat; 2] = [formats::BGR888, formats::XBGR8888];

fn configure(camera: &ActiveCamera, upside_down: bool) -> anyhow::Result<CameraConfiguration> {
    for format in FORMATS {
        let mut config =
            camera.generate_configuration(&[StreamRole::ViewFinder]).context("no configuration")?;
        {
            let mut stream = config.get_mut(0).context("no stream")?;
            stream.set_pixel_format(format);
            stream.set_size(Size { width: WIDTH as u32, height: HEIGHT as u32 });
            stream.set_buffer_count(BUFFERS as u32);
        }
        let mut sensor = SensorConfiguration::new();
        sensor.set_output_size(SENSOR.0, SENSOR.1);
        sensor.set_bit_depth(SENSOR.2);
        config.set_sensor_configuration(sensor);
        config.set_orientation(if upside_down { Orientation::Rotate180 } else { Orientation::Rotate0 });
        if config.validate().is_invalid() {
            continue;
        }
        let fits = config.get(0).is_some_and(|made| {
            let size = made.get_size();
            made.get_pixel_format() == format
                && (size.width as usize, size.height as usize) == (WIDTH, HEIGHT)
        });
        if fits {
            return Ok(config);
        }
    }
    bail!("this camera can't do what the machine needs")
}

/// Nothing is left to the camera to decide.
fn fixed(controls: &mut ControlList) -> anyhow::Result<()> {
    controls.set(ExposureTimeMode::Manual)?;
    controls.set(AnalogueGainMode::Manual)?;
    controls.set(AfMode::Manual)?;
    Ok(())
}

fn ask_for(controls: &mut ControlList, settings: &Settings, exposure: Exposure) -> anyhow::Result<()> {
    let frame = i64::from(settings.frame_us());
    let [red, blue] = [0, 1].map(|i| WHITE[i] * settings.white_balance[i]);
    controls.set(ExposureTime(settings.time_us(exposure) as i32))?;
    controls.set(AnalogueGain(settings.real_gain()))?;
    controls.set(FrameDurationLimits([frame, frame]))?;
    controls.set(ColourGains([red, blue]))?;
    controls.set(LensPosition(settings.focus))?;
    Ok(())
}

fn queue(
    camera: &ActiveCamera,
    mut request: Request,
    settings: &Settings,
    turns: &mut Turns,
) -> anyhow::Result<()> {
    ask_for(request.controls_mut(), settings, turns.take())?;
    camera.queue_request(request).map_err(|(_, e)| e).context("the camera takes no more requests")
}

fn look(
    request: &Request,
    buffer: &Buffer,
    stream: &Stream,
    stride: usize,
    step: usize,
    worker: &mut Worker,
) -> io::Result<()> {
    let written = request.buffer::<OwnedFrameBuffer>(stream).and_then(|b| b.metadata().map(|m| m.status()));
    if written != Some(FrameMetadataStatus::Success) {
        return Ok(());
    }
    let said = request.metadata();
    // A frame that doesn't say how it was taken is no use.
    let (Ok(sent), Ok(time), Ok(gain)) =
        (said.get::<SensorTimestamp>(), said.get::<ExposureTime>(), said.get::<AnalogueGain>())
    else {
        return Ok(());
    };
    let taken = Taken {
        sent_ns: sent.0 as u64,
        exposure_us: time.0 as u32,
        gain: gain.0 * said.get::<DigitalGain>().map_or(1.0, |g| g.0),
        focus: said.get::<LensPosition>().ok().map(|f| f.0),
    };
    buffer.read(|bytes| worker.frame(taken, Pixels { bytes, stride, step }))
}
