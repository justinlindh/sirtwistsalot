//! Simulated cameras that draw the mock machine's cube.

mod draw;
mod geometry;
mod scene;
mod sensor;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use tokio::sync::watch;
use twist_api::MockFault;
use twist_cube::{Cube, Face};
use twist_machine::hardware::{CameraConfig, CameraError, CameraId, CameraSource, Shutter, Shutters};
use twist_types::Tips;
use twist_vision::{Calibration, Picture, Quad, ReadingFrames, Shots};

use crate::world::{SharedWorld, World};
use draw::View;
use geometry::{Camera, Frame, HALF, camera_of};
use scene::Scene;
pub use scene::{Caps, Make, Shades};
use sensor::Exposure;

/// Size of the pictures used for reading.
pub const WIDTH: usize = 1152;
pub const HEIGHT: usize = 648;
const PREVIEW_WIDTH: usize = 640;
const PREVIEW_HEIGHT: usize = 360;
const PREVIEW_EVERY: Duration = Duration::from_millis(100);
/// The longest exposure of a live picture, in microseconds.
const LONGEST_PREVIEW: f32 = 60_000.0;
const PREVIEW_QUALITY: u8 = 82;

/// The time a real camera needs to deliver each frame, besides its exposure.
const FRAME_TIME: Duration = Duration::from_millis(33);

const CAMERAS: [CameraId; 2] = [CameraId::Top, CameraId::Lower];

/// Threads that share the drawing of one picture.
const WORKERS: usize = 4;

/// Stickers that the tips and motors hide, in cube order.
const HIDDEN: [usize; 6] = [8, 11, 18, 33, 44, 51];

/// The settings that the mock cameras start with, and that suit the mock machine's light.
pub fn default_config() -> CameraConfig {
    CameraConfig { short_us: 4000, long_us: 32_000, gain: 1.0, white_balance: [1.0; 2], focus: [5.0; 2] }
}

/// Mock cameras looking at the mock machine.
///
/// They are always in focus, so that setting changes nothing.
#[derive(Clone)]
pub struct MockCameras(Arc<Shared>);

struct Shared {
    world: SharedWorld,
    config: Mutex<CameraConfig>,
    previews: [watch::Sender<Option<Arc<[u8]>>>; 2],
    up: [watch::Sender<bool>; 2],
    seed: AtomicU64,
    /// Which way round the software believes the cables to be.
    swapped: AtomicBool,
    /// How long the last reading took.
    took: Mutex<Option<Duration>>,
}

impl MockCameras {
    /// Starts a small thread for the live pictures. It ends when the last clone is dropped.
    pub fn new(world: SharedWorld) -> Self {
        Self::with_seed(world, clock_seed())
    }

    /// The same with noise that can be repeated.
    pub fn with_seed(world: SharedWorld, seed: u64) -> Self {
        let up = {
            let world = world.lock();
            CAMERAS.map(|id| watch::Sender::new(plugged_in(&world, id)))
        };
        let shared = Arc::new(Shared {
            world,
            config: Mutex::new(default_config()),
            previews: CAMERAS.map(|_| watch::Sender::new(None)),
            up,
            seed: AtomicU64::new(seed),
            swapped: AtomicBool::new(false),
            took: Mutex::new(None),
        });
        let weak = Arc::downgrade(&shared);
        let started =
            std::thread::Builder::new().name("mock-cameras".into()).spawn(move || run_previews(&weak));
        if let Err(e) = started {
            tracing::error!("the mock cameras have no live picture: {e}");
        }
        MockCameras(shared)
    }
}

/// Makes the noise differ between runs.
fn clock_seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
}

fn plugged_in(world: &World, id: CameraId) -> bool {
    !world.faults.contains(&MockFault::CameraUnplugged { camera: id })
}

impl Shared {
    fn config(&self) -> CameraConfig {
        *self.config.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn next_seed(&self) -> u64 {
        self.seed.fetch_add(1, Ordering::Relaxed)
    }

    /// Whether each camera shows what the other one should.
    fn exchanged(&self, world: &World) -> bool {
        world.cables_swapped != self.swapped.load(Ordering::Relaxed)
    }

    /// Tells everyone waiting whether each camera is there. Returns the first that is missing.
    fn notice_faults(&self, world: &World) -> Option<CameraId> {
        let mut missing = None;
        for (i, id) in CAMERAS.into_iter().enumerate() {
            let there = plugged_in(world, id);
            self.up[i].send_if_modified(|up| std::mem::replace(up, there) != there);
            if !there {
                self.previews[i].send_if_modified(|p| p.take().is_some());
                missing = missing.or(Some(id));
            }
        }
        missing
    }
}

/// Draws live pictures for as long as the cameras exist, but only while someone is watching.
fn run_previews(cameras: &Weak<Shared>) {
    loop {
        let began = Instant::now();
        {
            let Some(shared) = cameras.upgrade() else { return };
            let watched: Vec<usize> = (0..2).filter(|i| shared.previews[*i].receiver_count() > 0).collect();
            let world = shared.world.snapshot();
            shared.notice_faults(&world);
            for i in watched {
                if plugged_in(&world, CAMERAS[i]) {
                    let exchanged = shared.exchanged(&world);
                    let jpeg = draw_preview(&world, CAMERAS[i], exchanged, shared.next_seed());
                    if jpeg.is_some() {
                        shared.previews[i].send_replace(jpeg);
                    }
                }
            }
        }
        std::thread::sleep(PREVIEW_EVERY.saturating_sub(began.elapsed()).max(Duration::from_millis(5)));
    }
}

#[async_trait]
impl CameraSource for MockCameras {
    async fn configure(&self, config: CameraConfig) -> Result<(), CameraError> {
        if let Some(id) = self.0.notice_faults(&self.0.world.snapshot()) {
            return Err(CameraError::Missing(id));
        }
        *self.0.config.lock().unwrap_or_else(|e| e.into_inner()) = config;
        Ok(())
    }

    async fn read(&self) -> Result<ReadingFrames, CameraError> {
        // The clock of the simulation. A test whose clock stands still must not see how long drawing takes.
        let began = tokio::time::Instant::now();
        let world = self.0.world.snapshot();
        if let Some(id) = self.0.notice_faults(&world) {
            return Err(CameraError::Missing(id));
        }
        let config = self.0.config();
        let exposures = Duration::from_micros(u64::from(config.short_us) + u64::from(config.long_us));
        let takes = (exposures + FRAME_TIME * 2).div_f32(world.speed.max(0.01));
        let seed = self.0.next_seed();
        let exchanged = self.0.exchanged(&world);
        let frames = tokio::task::spawn_blocking(move || {
            let frames = draw(&world, &config, seed);
            if exchanged { frames.exchanged() } else { frames }
        })
        .await
        .map_err(|_| CameraError::Timeout)?;
        tokio::time::sleep(takes.saturating_sub(began.elapsed())).await;
        *self.0.took.lock().unwrap_or_else(|e| e.into_inner()) = Some(began.elapsed());
        // The plug may have been pulled in the meantime.
        match self.0.notice_faults(&self.0.world.snapshot()) {
            Some(id) => Err(CameraError::Missing(id)),
            None => Ok(frames),
        }
    }

    fn preview(&self, camera: CameraId) -> watch::Receiver<Option<Arc<[u8]>>> {
        self.0.previews[camera as usize].subscribe()
    }

    fn is_up(&self, camera: CameraId) -> watch::Receiver<bool> {
        self.0.notice_faults(&self.0.world.snapshot());
        self.0.up[camera as usize].subscribe()
    }

    fn swap(&self) {
        self.0.swapped.fetch_xor(true, Ordering::Relaxed);
    }

    fn shutters(&self) -> Shutters {
        let config = self.0.config();
        let shutter = |camera: usize, exposure_us| Shutter {
            exposure_us,
            gain: config.gain,
            focus: Some(config.focus[camera]),
            sharpness: None,
        };
        let both = [0, 1].map(|c| [config.short_us, config.long_us].map(|us| shutter(c, us)));
        let live = [0, 1].map(|c| self.0.up[c].borrow().then_some(both[c][1]));
        let took = *self.0.took.lock().unwrap_or_else(|e| e.into_inner());
        Shutters { live, read: took.map(|took| (both, took)) }
    }
}

/// Both exposures from both cameras, as they are at this moment. The seed decides the noise.
pub fn draw(world: &World, config: &CameraConfig, seed: u64) -> ReadingFrames {
    draw_cube(world, &Make::of(world), config, seed)
}

/// The same for a cube of another make.
pub fn draw_cube(world: &World, make: &Make, config: &CameraConfig, seed: u64) -> ReadingFrames {
    let micros = [config.short_us as f32, config.long_us as f32];
    let take = |id: CameraId| {
        let mut light = Linear::draw(world, make, id, WIDTH, HEIGHT);
        light.balance(config.white_balance);
        let seed = seed.wrapping_mul(4).wrapping_add(2 * id as u64);
        let [short, long] = light.develop(micros, config.gain, seed);
        Shots { short, long }
    };
    let (top, lower) = std::thread::scope(|s| {
        let top = s.spawn(|| take(CameraId::Top));
        let lower = take(CameraId::Lower);
        (top.join(), lower)
    });
    ReadingFrames { top: top.unwrap_or_else(|e| std::panic::resume_unwind(e)), lower }
}

/// The live picture as JPEG, with the exposure chosen from the picture as a camera would.
fn draw_preview(world: &World, id: CameraId, exchanged: bool, seed: u64) -> Option<Arc<[u8]>> {
    let id = if exchanged { CAMERAS[1 - id as usize] } else { id };
    let light = Linear::draw(world, &Make::of(world), id, PREVIEW_WIDTH, PREVIEW_HEIGHT);
    let (micros, gain) = light.metered(id);
    let [mut picture] = light.develop([micros], gain, seed);
    if exchanged {
        picture = picture.half_turn();
    }
    let mut jpeg = Vec::with_capacity(64 * 1024);
    jpeg_encoder::Encoder::new(&mut jpeg, PREVIEW_QUALITY)
        .encode(&picture.rgb, PREVIEW_WIDTH as u16, PREVIEW_HEIGHT as u16, jpeg_encoder::ColorType::Rgb)
        .ok()?;
    Some(jpeg.into())
}

/// A picture in linear light, before any exposure.
struct Linear {
    width: usize,
    height: usize,
    light: Vec<[f32; 3]>,
}

impl Linear {
    fn draw(world: &World, make: &Make, id: CameraId, width: usize, height: usize) -> Self {
        let camera = Camera::new(id, width, height);
        let scene = Scene::new(world, make, &camera, id);
        let view = View::new(camera, &scene.shapes, &scene.light);
        let mut light = vec![[0.0; 3]; width * height];
        // Whole tiles, so that no tile is shared between threads.
        let rows = (height / WORKERS).next_multiple_of(16);
        std::thread::scope(|s| {
            for (i, part) in light.chunks_mut(rows * width).enumerate() {
                let view = &view;
                s.spawn(move || {
                    view.draw(i * rows, part);
                    part.chunks_mut(width).for_each(sensor::soften_row);
                });
            }
        });
        Linear { width, height, light }
    }

    fn balance(&mut self, [red, blue]: [f32; 2]) {
        if [red, blue] != [1.0; 2] {
            self.light.iter_mut().for_each(|c| (c[0], c[2]) = (c[0] * red, c[2] * blue));
        }
    }

    /// One picture for each exposure time.
    fn develop<const N: usize>(&self, micros: [f32; N], gain: f32, seed: u64) -> [Picture; N] {
        let (width, height) = (self.width, self.height);
        let mut number = 0;
        let exposures = micros.map(|us| {
            number += 1;
            Exposure::new(us, gain, seed.wrapping_mul(0x5851_F42D_4C95_7F2D) ^ number, width, height)
        });
        let mut out = [(); N].map(|()| vec![0u8; width * height * 3]);
        let rows = height.div_ceil(WORKERS);
        std::thread::scope(|s| {
            let mut parts: Vec<Vec<&mut [u8]>> = (0..WORKERS).map(|_| Vec::new()).collect();
            for picture in &mut out {
                picture.chunks_mut(rows * width * 3).zip(&mut parts).for_each(|(c, p)| p.push(c));
            }
            for (i, mut part) in parts.into_iter().enumerate() {
                let exposures = &exposures;
                s.spawn(move || {
                    let mut soft = vec![[0.0; 3]; width];
                    for y in i * rows..((i + 1) * rows).min(height) {
                        self.soft_row(y, &mut soft);
                        for (exposure, picture) in exposures.iter().zip(&mut part) {
                            let at = (y - i * rows) * width * 3;
                            exposure.develop(y, &soft, &mut picture[at..at + width * 3]);
                        }
                    }
                });
            }
        });
        out.map(|rgb| Picture { width: width as u32, height: height as u32, rgb: rgb.into() })
    }

    fn soft_row(&self, y: usize, out: &mut [[f32; 3]]) {
        let row = |y: usize| &self.light[y * self.width..(y + 1) * self.width];
        let (above, here, below) = (row(y.saturating_sub(1)), row(y), row((y + 1).min(self.height - 1)));
        for (x, o) in out.iter_mut().enumerate() {
            *o = std::array::from_fn(|i| sensor::soften(above[x][i], here[x][i], below[x][i]));
        }
    }

    /// The exposure time and gain that show the cube well, whatever is around it.
    fn metered(&self, id: CameraId) -> (f32, f32) {
        let camera = Camera::new(id, self.width, self.height);
        let steps = || (0..12).map(|n| (n as f32 + 0.5) / 6.0 * HALF - HALF);
        let mut levels: Vec<f32> = Vec::with_capacity(3 * 144);
        for frame in Face::ALL.into_iter().filter(|f| camera_of(*f) == id).map(Frame::of) {
            for [x, y] in steps()
                .flat_map(|u| steps().map(move |v| [u, v]))
                .map(|[u, v]| camera.project(frame.at(u, v, 0.0)))
            {
                let c = self.light[y as usize * self.width + x as usize];
                levels.push(c[0].max(c[1]).max(c[2]));
            }
        }
        let at = levels.len() * 60 / 100;
        let (_, bright, _) = levels.select_nth_unstable_by(at, f32::total_cmp);
        let wanted = 0.8e6 / (bright.max(1e-6) * sensor::SENSITIVITY);
        // In the dark a camera turns up its gain, and the picture gets noisy.
        (wanted.clamp(500.0, LONGEST_PREVIEW), (wanted / LONGEST_PREVIEW).clamp(1.0, 8.0))
    }
}

/// Where a face is in its camera's picture.
fn quad(face: Face) -> Quad {
    let camera = Camera::new(camera_of(face), WIDTH, HEIGHT);
    let frame = Frame::of(face);
    [[-HALF, -HALF], [HALF, -HALF], [HALF, HALF], [-HALF, HALF]].map(|[u, v]| {
        let [x, y] = camera.project(frame.at(u, v, 0.0));
        [x / WIDTH as f32, y / HEIGHT as f32]
    })
}

/// The calibration that fits the mock cameras with their default settings and these tips.
///
/// The corners come from the cameras' positions. The colors and the light are learned from pictures of
/// a solved cube, as on the real machine. Each is worked out once and then kept.
pub fn calibration(tips: Tips) -> Calibration {
    static KNOWN: [OnceLock<Calibration>; Tips::ALL.len()] = [const { OnceLock::new() }; Tips::ALL.len()];
    KNOWN[tips as usize]
        .get_or_init(|| {
            let config = default_config();
            let corners = Calibration {
                faces: Face::ALL.map(quad),
                references: [[1.0; 3]; 6],
                brightness: vec![1.0; 54],
                hidden: HIDDEN.to_vec(),
                exposure_ratio: config.long_us as f32 / config.short_us as f32,
                tips,
            };
            let world = World {
                cube: Some(Cube::solved()),
                tips,
                lid_closed: true,
                lever_closed: true,
                lights_on: true,
                ..World::default()
            };
            twist_vision::learn_colors(&draw(&world, &config, 0), &corners)
                .expect("a solved cube in full light can be learned from")
        })
        .clone()
}
