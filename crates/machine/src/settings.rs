//! Every setting, defined once, and the speed profiles.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value, json};
use twist_api::{ChoiceOption, Problem, Profile, SettingDef, SettingKind, Settings, Tips};
use twist_motion::Limits;
use twist_protocol::{Config, Speed};
use twist_types::{Amount, Step};

use crate::orientation::Orientation;
use crate::problem::problem;

pub const FIRST_RUN: &str = "First run";
const MOST_PROFILES: usize = 50;

/// Which numbers a profile holds, by the keys of their definitions.
const PROFILE_KEYS: [&str; 4] =
    ["profile.speed", "profile.accel", "profile.settle_ms", "profile.backoff_deg"];

pub fn built_in_profiles() -> Vec<Profile> {
    [
        (FIRST_RUN, 180.0, 1000.0, 350),
        ("Careful", 720.0, 8000.0, 60),
        ("Fast", 2400.0, 60_000.0, 15),
        ("Full", 4500.0, 220_000.0, 8),
    ]
    .map(|(name, speed, accel, settle_ms)| Profile {
        name: name.into(),
        builtin: true,
        speed,
        accel,
        settle_ms,
        backoff_deg: 0.0,
    })
    .into()
}

fn number(min: f64, max: f64, step: f64) -> SettingKind {
    SettingKind::Number { min, max, step }
}

fn choice(options: &[(&str, &str)]) -> SettingKind {
    let options =
        options.iter().map(|(v, l)| ChoiceOption { value: (*v).into(), label: (*l).into() }).collect();
    SettingKind::Choice { options }
}

/// All settings in the order the page shows them. Limits and choices depend on what is fitted
/// and which profiles exist.
pub fn schema(profiles: &[Profile], tips: Tips) -> Vec<SettingDef> {
    let limits = Limits::for_tips(tips);
    let profile_names = profiles.iter().map(|p| (p.name.as_str(), p.name.as_str())).collect::<Vec<_>>();
    let mut defs = Vec::new();
    let mut add =
        |key: &str, group: &str, label: &str, unit: &str, kind, default, help: &str, confirm: &str| {
            defs.push(SettingDef {
                key: key.into(),
                group: group.into(),
                label: label.into(),
                help: help.into(),
                unit: (!unit.is_empty()).then(|| unit.into()),
                kind,
                default,
                confirm: (!confirm.is_empty()).then(|| confirm.into()),
            });
        };

    add(
        "load_orientation",
        "Cube",
        "How the cube is loaded",
        "",
        SettingKind::Choice { options: Orientation::options() },
        json!("white_green"),
        "Which colors point up and to the front when you put the cube in.",
        "",
    );
    add(
        "tips",
        "Cube",
        "Fitted tips",
        "",
        choice(&[("claw", "Claw"), ("corner", "Corner")]),
        json!("claw"),
        "Claw tips are for a cube with robot caps. Corner tips are for ordinary cubes, and are slow.",
        "Choose the tips that are really on the motors. The wrong choice can break the cube. \
         The Square and Speed steps of the calibration must be done again.",
    );
    add(
        "motion.profile",
        "Motion",
        "Speed",
        "",
        choice(&profile_names),
        json!(FIRST_RUN),
        "The speed profile used for every run.",
        "",
    );
    add(
        "motion.pair_opposite",
        "Motion",
        "Turn opposite faces together",
        "",
        SettingKind::Bool,
        json!(false),
        "Saves time when two opposite faces follow each other. Never used with corner tips.",
        "",
    );
    add(
        "motion.microsteps",
        "Motion",
        "Microsteps",
        "per full step",
        choice(&[("1", "1"), ("2", "2"), ("4", "4"), ("8", "8"), ("16", "16"), ("32", "32")]),
        json!("8"),
        "More makes the motors smoother and quieter. Fewer allows higher speeds.",
        "Low values shake the cube and make the motors miss steps sooner.",
    );
    add(
        "profile.speed",
        "Speed profile",
        "Top speed",
        "°/s",
        number(45.0, f64::from(limits.speed), 5.0),
        json!(180),
        "How fast a face turns at most.",
        "Too fast makes the motors miss steps, and can burst the cube. Keep the lid closed.",
    );
    add(
        "profile.accel",
        "Speed profile",
        "Acceleration",
        "°/s²",
        number(200.0, f64::from(limits.accel), 100.0),
        json!(1000),
        "How quickly a face gets up to speed. On short turns this matters more than top speed.",
        "Too much makes the motors miss steps, and can burst the cube. Keep the lid closed.",
    );
    add(
        "profile.settle_ms",
        "Speed profile",
        "Wait after a turn",
        "ms",
        number(0.0, 1000.0, 1.0),
        json!(350),
        "Lets a face come to rest before the next one moves.",
        "",
    );
    add(
        "profile.backoff_deg",
        "Speed profile",
        "Overshoot",
        "°",
        number(0.0, 10.0, 0.1),
        json!(0),
        "Turns a little too far and comes back, for tips that have play.",
        "",
    );
    add(
        "solver.budget_ms",
        "Solver",
        "Search time",
        "ms",
        number(10.0, 5000.0, 10.0),
        json!(80),
        "Longer finds quicker solutions, but the search itself takes time too.",
        "",
    );
    add(
        "vision.short_us",
        "Vision",
        "Short exposure",
        "µs",
        number(50.0, 200_000.0, 50.0),
        json!(4000),
        "For the bright side of the cube.",
        "",
    );
    add(
        "vision.long_us",
        "Vision",
        "Long exposure",
        "µs",
        number(50.0, 200_000.0, 50.0),
        json!(32_000),
        "For the dark side of the cube. Must be longer than the short one.",
        "",
    );
    add(
        "vision.gain",
        "Vision",
        "Sensor gain",
        "",
        number(1.0, 16.0, 0.1),
        json!(1.0),
        "Makes pictures brighter, and noisier.",
        "",
    );
    add(
        "vision.min_confidence",
        "Vision",
        "Lowest confidence",
        "",
        number(0.0, 1.0, 0.05),
        json!(0.6),
        "Below this, the machine asks you instead of guessing a color.",
        "",
    );
    add(
        "run.retries",
        "Runs",
        "Repeats after a wrong result",
        "",
        number(0.0, 5.0, 1.0),
        json!(2),
        "Each repeat reads the cube again and turns at half speed.",
        "",
    );
    add(
        "run.keep",
        "Runs",
        "Runs that keep their pictures",
        "",
        number(10.0, 5000.0, 1.0),
        json!(200),
        "Pictures of older runs are deleted. Their results stay.",
        "",
    );
    add(
        "endurance.rest_s",
        "Runs",
        "Rest during endurance",
        "s",
        number(5.0, 600.0, 1.0),
        json!(10),
        "Rest after each scramble and solve, so the motors stay cool.",
        "",
    );
    add(
        "safety.arm_minutes",
        "Start button",
        "Time for web starts",
        "min",
        number(0.0, 30.0, 1.0),
        json!(5),
        "How long one press of Start allows runs from the web page. With 0, every run needs a press.",
        "",
    );
    add(
        "button.hold_ms",
        "Start button",
        "Hold to scramble",
        "ms",
        number(500.0, 2000.0, 50.0),
        json!(1000),
        "Hold Start this long to scramble instead of solve.",
        "",
    );
    add(
        "button.stuck_ms",
        "Start button",
        "Ignore after",
        "ms",
        number(3000.0, 10_000.0, 100.0),
        json!(5000),
        "A longer press does nothing, because the button may be stuck.",
        "",
    );
    defs
}

pub fn defaults() -> Settings {
    let profiles = built_in_profiles();
    let values = schema(&profiles, Tips::Claw)
        .into_iter()
        .filter(|d| !PROFILE_KEYS.contains(&d.key.as_str()))
        .map(|d| (d.key, d.default))
        .collect();
    Settings { version: 1, values, profiles }
}

fn invalid(message: impl Into<String>, fix: impl Into<String>) -> Problem {
    problem("invalid_setting", message, fix)
}

/// The value as it is stored, or what is wrong with it.
fn check(def: &SettingDef, value: &Value) -> Result<Value, Problem> {
    let name = &def.label;
    match &def.kind {
        SettingKind::Bool if value.is_boolean() => Ok(value.clone()),
        SettingKind::Bool => Err(invalid(format!("“{name}” must be on or off."), "")),
        SettingKind::Choice { options } => {
            // Choices that are numbers may arrive as numbers.
            let text = value.as_str().map_or_else(|| value.to_string(), String::from);
            if options.iter().any(|o| o.value == text) {
                Ok(json!(text))
            } else {
                Err(invalid(format!("“{name}” can't be “{text}”."), "Pick one from the list."))
            }
        }
        SettingKind::Number { min, max, step } => {
            let unit = def.unit.as_ref().map(|u| format!(" {u}")).unwrap_or_default();
            let n = value.as_f64().filter(|n| n.is_finite()).ok_or_else(|| {
                invalid(format!("“{name}” must be a number."), format!("Use {min} to {max}{unit}."))
            })?;
            if n < *min || n > *max {
                return Err(invalid(
                    format!("“{name}” can't be {n}{unit}."),
                    format!("Use {min} to {max}{unit}."),
                ));
            }
            if n.fract() == 0.0 {
                return Ok(json!(n as i64));
            }
            if step.fract() == 0.0 {
                return Err(invalid(format!("“{name}” must be a whole number."), ""));
            }
            Ok(json!(n))
        }
    }
}

fn same(a: &Profile, b: &Profile) -> bool {
    a.name == b.name
        && a.speed == b.speed
        && a.accel == b.accel
        && a.settle_ms == b.settle_ms
        && a.backoff_deg == b.backoff_deg
}

fn check_profiles(new: &[Profile], old: &[Profile], tips: Tips) -> Result<Vec<Profile>, Problem> {
    let built_in = built_in_profiles();
    for fixed in &built_in {
        if !new.iter().any(|p| same(p, fixed)) {
            return Err(invalid(
                format!("The profile “{}” is built in and can't be changed.", fixed.name),
                "Copy it and change the copy.",
            ));
        }
    }
    if new.len() > MOST_PROFILES {
        return Err(invalid(
            format!("There can be at most {MOST_PROFILES} profiles."),
            "Delete one you don't use.",
        ));
    }
    let defs = schema(&built_in, tips);
    let mut out = built_in.clone();
    for p in new.iter().filter(|p| !built_in.iter().any(|b| same(b, p))) {
        let mut p = Profile { name: p.name.trim().into(), builtin: false, ..p.clone() };
        if p.name.is_empty() || p.name.chars().count() > 40 {
            return Err(invalid("A profile needs a name of 1 to 40 letters.", ""));
        }
        if out.iter().any(|o| o.name.to_lowercase() == p.name.to_lowercase()) {
            return Err(invalid(
                format!("There are two profiles called “{}”.", p.name),
                "Rename one of them.",
            ));
        }
        // One made for other tips may stay as it is. The limits also apply when it runs.
        if !old.iter().any(|o| same(o, &p)) {
            for (key, value) in PROFILE_KEYS.iter().zip([
                f64::from(p.speed),
                f64::from(p.accel),
                f64::from(p.settle_ms),
                f64::from(p.backoff_deg),
            ]) {
                // Top speed and acceleration may be any number in range, whole or not.
                if let Some(def) = defs.iter().find(|d| d.key == *key) {
                    let mut def = def.clone();
                    if let SettingKind::Number { step, .. } = &mut def.kind {
                        *step = 0.1;
                    }
                    check(&def, &json!(value)).map_err(|mut e| {
                        e.message = format!("Profile “{}”: {}", p.name, e.message);
                        e
                    })?;
                }
            }
        }
        p.builtin = false;
        out.push(p);
    }
    Ok(out)
}

fn tips_in(values: &BTreeMap<String, Value>) -> Tips {
    if values.get("tips").and_then(Value::as_str) == Some("corner") { Tips::Corner } else { Tips::Claw }
}

/// Checks an edit against what is in use now, and returns the next version. Keys that are left out
/// keep their value.
pub fn edit(current: &Settings, new: Settings, calibrated: bool) -> Result<Settings, Problem> {
    if new.version != current.version {
        return Err(problem(
            "settings_changed",
            "Somebody else changed the settings in the meantime.",
            "Look at the new values, then make your change again.",
        ));
    }
    let tips = tips_in(&new.values);
    let profiles = check_profiles(&new.profiles, &current.profiles, tips)?;
    let defs = schema(&profiles, tips);
    let mut values = current.values.clone();
    for (key, value) in &new.values {
        let def = defs
            .iter()
            .find(|d| d.key == *key && !PROFILE_KEYS.contains(&key.as_str()))
            .ok_or_else(|| invalid(format!("There is no setting called “{key}”."), "Reload the page."))?;
        values.insert(key.clone(), check(def, value)?);
    }
    let selected = values.get("motion.profile").and_then(Value::as_str).unwrap_or_default().to_string();
    if !profiles.iter().any(|p| p.name == selected) {
        return Err(invalid(
            format!("The profile “{selected}” is in use and can't be deleted or renamed."),
            "Choose another speed first.",
        ));
    }
    if !calibrated && selected != FIRST_RUN && current.values.get("motion.profile") != Some(&json!(selected))
    {
        return Err(problem(
            "not_calibrated",
            "Until the machine is calibrated it only runs at the speed “First run”.",
            "Do the first three steps on the Calibrate page.",
        ));
    }
    let get = |key: &str| values.get(key).and_then(Value::as_f64).unwrap_or_default();
    if get("vision.short_us") >= get("vision.long_us") {
        return Err(invalid("The short exposure must be shorter than the long one.", ""));
    }
    Ok(Settings { version: current.version + 1, values, profiles })
}

/// Makes stored settings fit this version of the program. Unknown keys go, and missing or
/// unusable ones get their default.
pub fn repair(stored: Settings) -> Settings {
    let mut out = defaults();
    out.version = stored.version.max(1);
    for p in stored.profiles {
        let clash = out.profiles.iter().any(|o| o.name.to_lowercase() == p.name.to_lowercase());
        let sound = p.speed.is_finite() && p.speed >= 45.0 && p.accel.is_finite() && p.accel >= 200.0;
        if !clash && sound {
            out.profiles.push(Profile { builtin: false, ..p });
        }
    }
    for def in schema(&out.profiles, Tips::Claw) {
        if let Some(value) = stored.values.get(&def.key).and_then(|v| check(&def, v).ok())
            && let Some(slot) = out.values.get_mut(&def.key)
        {
            *slot = value;
        }
    }
    out
}

/// Keys that differ, for the list of versions.
pub fn changed(old: &Settings, new: &Settings) -> Vec<String> {
    let mut keys: Vec<String> =
        new.values.iter().filter(|(k, v)| old.values.get(*k) != Some(v)).map(|(k, _)| k.clone()).collect();
    let both_ways = [(&old.profiles, &new.profiles), (&new.profiles, &old.profiles)];
    for (a, b) in both_ways {
        for p in a.iter().filter(|p| !b.iter().any(|q| same(p, q))) {
            let key = format!("profile “{}”", p.name);
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

/// The settings in the form the machine uses.
#[derive(Clone, Debug)]
pub struct Tuning {
    pub orientation: Orientation,
    pub tips: Tips,
    pub arm_minutes: u32,
    /// The one in use, within the limits of the fitted tips.
    pub profile: Profile,
    pub pair_opposite: bool,
    pub microsteps: u8,
    pub budget: Duration,
    pub short_us: u32,
    pub long_us: u32,
    pub gain: f32,
    pub min_confidence: f32,
    pub retries: u32,
    pub keep: u32,
    pub rest: Duration,
    hold_ms: u16,
    stuck_ms: u16,
}

impl Tuning {
    /// Without calibration only the slowest profile is used, whatever is chosen.
    pub fn new(settings: &Settings, calibrated: bool) -> Self {
        let text = |key: &str| settings.values.get(key).and_then(Value::as_str).unwrap_or_default();
        let number = |key: &str| settings.values.get(key).and_then(Value::as_f64).unwrap_or_default();
        let flag = |key: &str| settings.values.get(key).and_then(Value::as_bool).unwrap_or_default();
        let tips = tips_in(&settings.values);
        let limits = Limits::for_tips(tips);
        let wanted = if calibrated { text("motion.profile") } else { FIRST_RUN };
        let mut profile = settings
            .profiles
            .iter()
            .find(|p| p.name == wanted)
            .cloned()
            .unwrap_or_else(|| built_in_profiles().swap_remove(0));
        profile.speed = profile.speed.min(limits.speed);
        profile.accel = profile.accel.min(limits.accel);
        Tuning {
            orientation: Orientation::from_key(text("load_orientation")).unwrap_or_default(),
            tips,
            arm_minutes: number("safety.arm_minutes") as u32,
            profile,
            pair_opposite: flag("motion.pair_opposite") && limits.pairs,
            microsteps: text("motion.microsteps").parse().unwrap_or(8),
            budget: Duration::from_millis(number("solver.budget_ms") as u64),
            short_us: number("vision.short_us") as u32,
            long_us: number("vision.long_us") as u32,
            gain: number("vision.gain") as f32,
            min_confidence: number("vision.min_confidence") as f32,
            retries: number("run.retries") as u32,
            keep: number("run.keep") as u32,
            rest: Duration::from_secs(number("endurance.rest_s") as u64),
            hold_ms: number("button.hold_ms") as u16,
            stuck_ms: number("button.stuck_ms") as u16,
        }
    }

    pub fn speed(&self) -> Speed {
        let p = &self.profile;
        Speed { speed: p.speed, accel: p.accel, settle_ms: p.settle_ms, backoff_deg: p.backoff_deg }
    }

    pub fn half_speed(&self) -> Speed {
        let full = self.speed();
        Speed { speed: (full.speed / 2.0).max(45.0), accel: (full.accel / 2.0).max(200.0), ..full }
    }

    pub fn pico_config(&self, reversed: [bool; 6]) -> Config {
        Config {
            tips: self.tips,
            microsteps: self.microsteps,
            reversed,
            arm_ms: self.arm_minutes * 60_000,
            hold_ms: self.hold_ms,
            stuck_ms: self.stuck_ms,
        }
    }
}

/// How long these steps take, from the first movement to standing still.
pub fn estimate(steps: &[Step], speed: &Speed) -> Duration {
    let seconds: f32 = steps
        .iter()
        .map(|step| {
            let half = step.turns().any(|t| t.amount == Amount::Half);
            let amount = if half { Amount::Half } else { Amount::Cw };
            twist_motion::turn_seconds(speed.speed, speed.accel, amount) + f32::from(speed.settle_ms) / 1000.0
        })
        .sum();
    Duration::from_secs_f32(seconds)
}
