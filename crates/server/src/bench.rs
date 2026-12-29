//! A bench for the cameras: a page of its own for whoever sets them up or collects pictures for the vision. It
//! works before anything is calibrated, and with mock cameras too.
//!
//! The page is one plain file, `bench.html`, and only it uses the types here.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::extract::State as Shared;
use axum::http::header;
use axum::response::{Html, IntoResponse, Json, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use twist_api::{CameraId, Problem};
use twist_machine::bench::{PhotoSet, Taken};
use twist_machine::hardware::Shutter;
use twist_machine::problem::{internal, problem, side};
use twist_types::{Face, Tips};
use twist_vision::{Loading, Picture, Quad, ReadingFrames};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::answer::{Answer, At, Body, Refusal, blocking};
use crate::{App, report};

type Ours = Shared<Arc<App>>;

/// In the folder with the other data.
const FOLDER: &str = "test-pictures";
/// Leaves room for what the machine itself has to store.
const ROOM: u64 = 500 * 1024 * 1024;
const LONGEST_LABEL: usize = 40;
/// The lights make a picture brighter by this much at least, as a share of the brightest possible.
const BRIGHTER: f32 = 0.03;

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/bench", get(state))
        .route("/bench/look", post(look))
        .route("/bench/sets", post(save).get(all_sets))
        .route("/bench/sets/{name}", get(one_set))
}

pub async fn page() -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Html(include_str!("bench.html"))).into_response()
}

#[derive(Serialize)]
struct Shot {
    exposure_ms: f32,
    gain: f32,
    /// In dioptres.
    focus: Option<f32>,
    sharpness: Option<f32>,
}

impl From<Shutter> for Shot {
    fn from(s: Shutter) -> Self {
        let exposure_ms = s.exposure_us as f32 / 1000.0;
        Shot { exposure_ms, gain: s.gain, focus: s.focus, sharpness: s.sharpness }
    }
}

#[derive(Serialize)]
struct Set {
    name: String,
    bytes: u64,
}

/// What the page asks for every second.
#[derive(Serialize)]
struct State {
    up: [bool; 2],
    live: [Option<Shot>; 2],
    lights_on: bool,
    /// Nobody switches the real lights.
    mock_lights: bool,
    /// How long the last reading took.
    read_ms: Option<f32>,
    folder: PathBuf,
    sets: Vec<Set>,
    room_for: u64,
}

#[derive(Serialize)]
struct Tip {
    side: &'static str,
    kind: Option<&'static str>,
    degrees: Option<f32>,
}

#[derive(Serialize)]
struct Sticker {
    color: Option<Face>,
    confidence: f32,
    hidden: bool,
    outline: Quad,
}

/// What the vision makes of a set of pictures.
#[derive(Serialize)]
struct Seen {
    tips: Vec<Tip>,
    /// How bright the long exposures are, for the top and the lower camera.
    lit: [f32; 2],
    dark: Option<[f32; 2]>,
    /// Whether the lights made a difference. `None` without a dark picture.
    lights_work: Option<bool>,
    /// How much of the short exposure's range the brightest sticker fills.
    brightest: f32,
    /// How the cube lies, in words.
    loading: String,
    /// All 54, if it's known how the cube lies.
    stickers: Vec<Sticker>,
    cube: Option<String>,
    faces: [Quad; 6],
    /// The corners are those of the design, since nobody has placed them yet.
    as_designed: bool,
    read_ms: Option<f32>,
    /// The name of the set, if it was saved.
    saved: Option<String>,
}

fn ms(shutters: &twist_machine::hardware::Shutters) -> Option<f32> {
    shutters.read.map(|(_, took)| took.as_secs_f32() * 1000.0)
}

fn sets(folder: &Path) -> Vec<Set> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut sets: Vec<Set> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| {
            let files = std::fs::read_dir(e.path()).into_iter().flatten().flatten();
            let bytes = files.filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum();
            Set { name: e.file_name().to_string_lossy().into_owned(), bytes }
        })
        .collect();
    sets.sort_by(|a, b| b.name.cmp(&a.name));
    sets
}

async fn state(Shared(app): Ours) -> Answer<Json<State>> {
    let folder = app.data.join(FOLDER);
    let place = folder.clone();
    let sets = blocking(move || sets(&place)).await?;
    let machine = app.machine.snapshot().machine;
    let shutters = app.machine.shutters();
    let each = sets.first().map_or(12_000_000, |s| s.bytes.max(1));
    Ok(Json(State {
        up: [machine.top_camera_up, machine.lower_camera_up],
        live: shutters.live.map(|s| s.map(Shot::from)),
        lights_on: machine.lights_on,
        mock_lights: app.mode.mock_motion && !app.mode.mock_cameras,
        read_ms: ms(&shutters),
        room_for: app.vitals.free_bytes(&app.data).saturating_sub(ROOM) / each,
        folder: std::path::absolute(&folder).unwrap_or(folder),
        sets,
    }))
}

fn examine(set: &PhotoSet, before: Option<twist_api::Orientation>) -> Seen {
    let (frames, calibration) = (&*set.lit.frames, &set.calibration);
    let kinds = twist_vision::kinds(frames, calibration);
    let mut calibration = calibration.clone();
    // The set of tips decides which stickers are hidden.
    if let Some(tips) = kinds.iter().flatten().next() {
        calibration.tips = *tips;
    }
    let angles = twist_vision::tip_errors(frames, &calibration);
    let tips = Face::MOTORS.map(|face| Tip {
        side: side(face),
        kind: kinds[face.motor()].map(|k| if k == Tips::Claw { "Robot" } else { "Standard" }),
        degrees: angles[face.motor()],
    });
    let level = |frames: &ReadingFrames| twist_vision::glow(frames).map(|g| g.level);
    let lit = level(frames);
    let dark = set.dark.as_ref().map(|d| level(&d.frames));
    let loading = twist_vision::check_loading(frames, &calibration);
    let (words, way) = match loading {
        Loading::Empty => ("No cube".to_string(), None),
        Loading::Unclear => ("Can't tell how the cube lies".to_string(), before.map(|o| (o.up, o.front))),
        Loading::SameCaps => ("A cube whose caps all look the same".to_string(), None),
        Loading::Seen { up, front } => {
            let name = twist_machine::orientation::color_name;
            (format!("A cube with {} on top and {} in front", name(up), name(front)), Some((up, front)))
        }
    };
    let reading = way.map(|(up, front)| twist_vision::read(frames, &calibration, up, front, 0.6));
    let cube = reading.as_ref().and_then(|r| r.cube.as_ref().ok()).map(|c| c.to_string());
    let sticker = |s: &twist_vision::Sticker| Sticker {
        color: s.color,
        confidence: s.confidence,
        hidden: s.hidden,
        outline: s.outline,
    };
    Seen {
        tips: tips.into(),
        lit,
        dark,
        lights_work: dark.map(|dark| lit.iter().zip(dark).all(|(l, d)| *l > d + BRIGHTER)),
        brightest: twist_vision::brightest(frames, &calibration),
        loading: words,
        stickers: reading.iter().flat_map(|r| r.stickers.iter().map(sticker)).collect(),
        cube,
        faces: calibration.faces,
        as_designed: set.as_designed,
        read_ms: ms(&set.lit.shutters),
        saved: None,
    }
}

async fn look(Shared(app): Ours) -> Answer<Json<Seen>> {
    let before = app.machine.snapshot().orientation;
    let set = app.machine.photo_set(false).await?;
    Ok(Json(blocking(move || examine(&set, before)).await?))
}

#[derive(Deserialize)]
struct Save {
    /// What is in the pictures.
    #[serde(default)]
    label: String,
}

async fn save(Shared(app): Ours, Body(Save { label }): Body<Save>) -> Answer<Json<Seen>> {
    if app.vitals.free_bytes(&app.data) < ROOM {
        let fix = "Download the sets, then delete them on the Pi.";
        return Err(problem("no_room", "There is no more room for pictures.", fix).into());
    }
    let before = app.machine.snapshot().orientation;
    let set = app.machine.photo_set(true).await?;
    let backup = app.machine.backup().await?;
    let seen = blocking(move || {
        let mut seen = examine(&set, before);
        let at = app.machine.now();
        let label: String = label.trim().chars().take(LONGEST_LABEL).collect();
        let name = name_of(at, &label);
        let info = serde_json::json!({
            "label": label,
            "at": at,
            "version": app.mode.version,
            "mock_cameras": app.mode.mock_cameras,
            "lights": if app.mode.mock_motion { "switched by hand" } else { "switched by the machine" },
            "settings": backup.settings,
            "calibration": backup.calibration,
            "used": set.calibration,
            "shots": shots(&set),
            "seen": seen,
        });
        write(&app.data.join(FOLDER), &name, &set, &info)?;
        seen.saved = Some(name);
        anyhow::Ok(seen)
    });
    let seen = seen.await?.map_err(|e| {
        tracing::error!("saving test pictures failed: {e:#}");
        Refusal::from(twist_machine::problem::storage())
    })?;
    Ok(Json(seen))
}

/// How each picture was taken, by the name of its file.
fn shots(set: &PhotoSet) -> serde_json::Value {
    let mut all = serde_json::Map::new();
    for (light, taken) in lights(set) {
        let Some((read, _)) = taken.shutters.read else { continue };
        for (camera, shutters) in ["top", "lower"].into_iter().zip(read) {
            for (exposure, shutter) in ["short", "long"].into_iter().zip(shutters) {
                let shot = serde_json::to_value(Shot::from(shutter)).unwrap_or_default();
                all.insert(format!("{light}-{camera}-{exposure}"), shot);
            }
        }
    }
    all.into()
}

fn lights(set: &PhotoSet) -> impl Iterator<Item = (&'static str, &Taken)> {
    set.dark.iter().map(|dark| ("dark", dark)).chain([("lit", &set.lit)])
}

/// Sorts by time, and is safe as the name of a folder.
fn name_of(at: i64, label: &str) -> String {
    let at = chrono::DateTime::from_timestamp_millis(at).unwrap_or_default();
    let words: Vec<String> = label
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let name = at.format("%Y-%m-%d-%H%M%S").to_string();
    if words.is_empty() { name } else { format!("{name}-{}", words.join("-")) }
}

fn png(picture: &Picture) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, picture.width, picture.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header()?.write_image_data(&picture.rgb)?;
    Ok(out)
}

/// Writes a set under another name first, so that there are only whole ones.
fn write(folder: &Path, name: &str, set: &PhotoSet, info: &serde_json::Value) -> anyhow::Result<()> {
    let new = folder.join(format!(".{name}"));
    std::fs::create_dir_all(&new)?;
    for (light, taken) in lights(set) {
        for (camera, shots) in [(CameraId::Top, &taken.frames.top), (CameraId::Lower, &taken.frames.lower)] {
            let camera = if camera == CameraId::Top { "top" } else { "lower" };
            for (exposure, picture) in [("short", &shots.short), ("long", &shots.long)] {
                let file = std::fs::File::create(new.join(format!("{light}-{camera}-{exposure}.png")))?;
                (&file).write_all(&png(picture)?)?;
                file.sync_all()?;
            }
        }
    }
    let file = std::fs::File::create(new.join("info.json"))?;
    (&file).write_all(&serde_json::to_vec_pretty(info)?)?;
    file.sync_all()?;
    std::fs::rename(&new, folder.join(name))?;
    Ok(std::fs::File::open(folder)?.sync_all()?)
}

fn pack(folder: &Path, names: &[String]) -> anyhow::Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    // The pictures are compressed already.
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for name in names {
        for file in std::fs::read_dir(folder.join(name))?.flatten() {
            zip.start_file(format!("{name}/{}", file.file_name().to_string_lossy()), options)?;
            zip.write_all(&std::fs::read(file.path())?)?;
        }
    }
    Ok(zip.finish()?.into_inner())
}

async fn send(app: Arc<App>, file: String, names: Vec<String>) -> Answer<Response> {
    let folder = app.data.join(FOLDER);
    let bytes = blocking(move || pack(&folder, &names)).await?.map_err(|e| {
        tracing::error!("packing test pictures failed: {e:#}");
        Refusal::from(internal())
    })?;
    Ok(report::download(&file, "application/zip", bytes))
}

/// As many of the latest ones as fit in memory without trouble.
async fn all_sets(Shared(app): Ours) -> Answer<Response> {
    const MOST: u64 = 300 * 1024 * 1024;
    let mut left = MOST;
    let mut names = Vec::new();
    for set in sets(&app.data.join(FOLDER)) {
        let Some(rest) = left.checked_sub(set.bytes) else { break };
        left = rest;
        names.push(set.name);
    }
    if names.is_empty() {
        return Err(nothing());
    }
    send(app, "test-pictures.zip".into(), names).await
}

async fn one_set(Shared(app): Ours, At(name): At<String>) -> Answer<Response> {
    // Only names that are really there, so an address can't lead anywhere else.
    if !sets(&app.data.join(FOLDER)).iter().any(|s| s.name == name) {
        return Err(nothing());
    }
    send(app, format!("{name}.zip"), vec![name]).await
}

fn nothing() -> Refusal {
    let p: Problem = problem("not_found", "There is no such set of pictures.", "Reload the page.");
    p.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_and_sort_by_time() {
        assert_eq!(name_of(0, ""), "1970-01-01-000000");
        assert_eq!(name_of(1000, " ../GAN 356 / müde! "), "1970-01-01-000001-gan-356-m-de");
        assert!(name_of(1000, "z") < name_of(2000, "a"));
    }
}
