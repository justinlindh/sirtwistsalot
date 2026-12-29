//! The settings of the Pi's image processor, made from the ones that come with its camera library.
//!
//! The vision measures light, so a picture must show the same light the same way every time, whatever else is in
//! it and whatever was in the picture before. Some of what makes ordinary pictures nicer breaks that, and is
//! taken out:
//!
//! | Taken out | What it does |
//! |---|---|
//! | Noise reduction over time | Mixes each picture with the one before, which has another exposure here |
//! | Adaptive contrast | Bends the brightness by what is in the picture |
//! | Adaptive color shading | Changes the color of each region by what is in the picture |
//! | Sharpening | Draws bright and dark lines along edges, where the angles of tips are measured |
//!
//! The brightness curve becomes that of sRGB, which the vision expects.

use std::path::Path;

use anyhow::Context;
use serde_json::{Value, json};

/// Where Raspberry Pi OS keeps the original for the Camera Module 3 on a Pi 5.
pub const ORIGINAL: &str = "/usr/share/libcamera/ipa/rpi/pisp/imx708.json";
/// How the library is told of another file.
pub const VARIABLE: &str = "LIBCAMERA_RPI_TUNING_FILE";

/// Steps of light at which the image processor knows the curve. It draws straight lines in between.
fn steps() -> impl Iterator<Item = u32> {
    (0..32)
        .map(|i| i * 512)
        .chain((0..16).map(|i| 16_384 + i * 1024))
        .chain((0..=16).map(|i| 32_768 + i * 2048))
}

fn srgb() -> Vec<u32> {
    let curve = |light: f64| {
        if light <= 0.003_130_8 { 12.92 * light } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
    };
    steps()
        .map(|x| x.min(65_535))
        .flat_map(|x| [x, (curve(f64::from(x) / 65_535.0) * 65_535.0).round() as u32])
        .collect()
}

/// Turns the text of the original into that of ours.
pub fn made_from(original: &str) -> anyhow::Result<String> {
    let mut tuning: Value = serde_json::from_str(original)?;
    let algorithms = tuning["algorithms"].as_array_mut().context("there are no algorithms in it")?;
    algorithms.retain(|a| a.get("rpi.sharpen").is_none());
    let mut found = 0;
    for algorithm in algorithms.iter_mut() {
        if let Some(contrast) = algorithm.get_mut("rpi.contrast") {
            *contrast = json!({ "ce_enable": 0, "gamma_curve": srgb() });
            found += 1;
        }
        if let Some(shading) = algorithm.get_mut("rpi.alsc") {
            shading["n_iter"] = json!(0);
        }
        if let Some(modes) = algorithm.get_mut("rpi.denoise").and_then(Value::as_object_mut) {
            modes.remove("tdn");
            modes.values_mut().filter_map(Value::as_object_mut).for_each(|mode| drop(mode.remove("tdn")));
        }
    }
    anyhow::ensure!(found == 1, "there is no brightness curve in it");
    Ok(serde_json::to_string(&tuning)?)
}

/// Writes ours, unless it's there already. A new version of the library may bring another original.
pub fn write(original: &Path, ours: &Path) -> anyhow::Result<()> {
    let text =
        std::fs::read_to_string(original).with_context(|| format!("can't read {}", original.display()))?;
    let text = made_from(&text).with_context(|| format!("can't use {}", original.display()))?;
    if std::fs::read_to_string(ours).is_ok_and(|there| there == text) {
        return Ok(());
    }
    crate::real::replace(ours, text.as_bytes()).with_context(|| format!("can't write {}", ours.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINAL: &str = r#"{ "version": 2.0, "target": "pisp", "algorithms": [
        { "rpi.black_level": { "black_level": 4096 } },
        { "rpi.denoise": { "normal": { "sdn": { "strength": 0.9 }, "tdn": { "deviation": 1.0 } },
                           "night": { "tdn": { "deviation": 1.0 } } } },
        { "rpi.alsc": { "n_iter": 100, "luminance_strength": 0.8 } },
        { "rpi.contrast": { "ce_enable": 1, "gamma_curve": [0, 0, 65535, 65535] } },
        { "rpi.sharpen": { "strength": 1.0 } } ] }"#;

    #[test]
    fn what_changes_from_picture_to_picture_is_taken_out() {
        let text = made_from(ORIGINAL).unwrap();
        for gone in ["tdn", "sharpen"] {
            assert!(!text.contains(gone), "{gone}");
        }
        let tuning: Value = serde_json::from_str(&text).unwrap();
        let algorithms = tuning["algorithms"].as_array().unwrap();
        assert_eq!(algorithms[0]["rpi.black_level"]["black_level"], 4096);
        assert_eq!(algorithms[1]["rpi.denoise"]["normal"]["sdn"]["strength"], 0.9);
        assert_eq!(algorithms[2]["rpi.alsc"]["n_iter"], 0);
        assert_eq!(algorithms[3]["rpi.contrast"]["ce_enable"], 0);
        assert!(made_from("{}").is_err());
        assert!(made_from(r#"{ "algorithms": [] }"#).is_err());
    }

    #[test]
    fn the_curve_is_that_of_srgb() {
        let curve = srgb();
        let (points, _) = curve.as_chunks::<2>();
        assert!(points.is_sorted_by(|a, b| a[0] < b[0] && a[1] < b[1]));
        assert_eq!((points[0], points[points.len() - 1]), ([0, 0], [65_535, 65_535]));
        // Middle gray.
        let gray = points.iter().find(|p| p[0] == 13_824).unwrap()[1];
        assert!((f64::from(gray) / 65_535.0 - 0.4967).abs() < 0.001, "{gray}");
    }

    #[test]
    fn ours_is_written_only_when_it_changes() {
        let folder = tempfile::tempdir().unwrap();
        let [original, ours] = ["original.json", "ours.json"].map(|n| folder.path().join(n));
        assert!(write(&original, &ours).is_err());
        std::fs::write(&original, super::tests::ORIGINAL).unwrap();
        write(&original, &ours).unwrap();
        let before = std::fs::metadata(&ours).unwrap().modified().unwrap();
        write(&original, &ours).unwrap();
        assert_eq!(std::fs::metadata(&ours).unwrap().modified().unwrap(), before);
    }
}
