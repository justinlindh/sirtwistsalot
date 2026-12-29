//! Every setting, defined once, and the speed profiles.

use std::time::Duration;

use serde_json::{Value, json};
use twist_api::{ChoiceOption, Problem, Profile, SettingDef, SettingKind, Settings, Tips};
use twist_motion::Limits;
use twist_protocol::{Config, Speed};
use twist_types::{Amount, Step};

use crate::calibration::{CalibrationData, Slack};
use crate::orientation::Orientation;
use crate::pacing::Drives;
use crate::problem::problem;

pub const FIRST_RUN: &str = "First run";
/// The built-in profile for ordinary cubes: a quarter turn takes about a second.
pub const STANDARD_TIPS: &str = "Standard tips";
/// What the Speed step calls the profile that it suggests for them.
pub const MEASURED_STANDARD: &str = "Measured, standard tips";
const MOST_PROFILES: usize = 50;

/// Which numbers a profile holds, by the keys of their definitions.
const PROFILE_KEYS: [&str; 5] =
    ["profile.speed", "profile.accel", "profile.settle_ms", "profile.overshoot_deg", "profile.return_deg"];

pub fn built_in_profiles() -> Vec<Profile> {
    [
        (FIRST_RUN, 180.0, 1000.0, 350),
        (STANDARD_TIPS, 200.0, 800.0, 80),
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
        overshoot_deg: 0.0,
        return_deg: 0.0,
    })
    .into()
}

/// Whether these tips can use this profile as it is.
fn suits(profile: &Profile, tips: Tips) -> bool {
    let limits = Limits::for_tips(tips);
    profile.speed <= limits.speed && profile.accel <= limits.accel
}

/// What to use with these tips until something else is chosen.
fn first_choice(tips: Tips) -> &'static str {
    match tips {
        Tips::Claw => FIRST_RUN,
        Tips::Corner => STANDARD_TIPS,
    }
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
    let profile_names = profiles
        .iter()
        .filter(|p| suits(p, tips))
        .map(|p| (p.name.as_str(), p.name.as_str()))
        .collect::<Vec<_>>();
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
        "Way round for look-alike caps",
        "",
        SettingKind::Choice { options: Orientation::options() },
        json!("white_green"),
        "Only for a cube whose center caps all look the same. Always put such a cube in this way. \
         With any other cube, the cameras see which way round it is.",
        "",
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
        "Saves time when two opposite faces follow each other. Never used with standard tips.",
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
        "profile.overshoot_deg",
        "Speed profile",
        "Overshoot",
        "°",
        number(0.0, f64::from(Slack::MOST), 0.1),
        json!(0),
        "Turns this far past square, because a face lags behind its motor. With 0 here and in the return, \
         the machine uses what the Square step measured.",
        "",
    );
    add(
        "profile.return_deg",
        "Speed profile",
        "Return",
        "°",
        number(0.0, f64::from(Slack::MOST), 0.1),
        json!(0),
        "Comes back this far after the overshoot, so that the tip doesn't block the next face.",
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
        && a.overshoot_deg == b.overshoot_deg
        && a.return_deg == b.return_deg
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
                f64::from(p.overshoot_deg),
                f64::from(p.return_deg),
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

/// The tips that settings from before the machine saw them by itself name.
pub fn named_tips(stored: &Settings) -> Option<Tips> {
    match stored.values.get("tips")?.as_str()? {
        "claw" => Some(Tips::Claw),
        "corner" => Some(Tips::Corner),
        _ => None,
    }
}

/// The speed profile that was last used with these tips, if it's still there.
pub fn last_profile<'a>(tips: Tips, profiles: &[Profile], calibration: &'a CalibrationData) -> &'a str {
    let last = calibration.set(tips).profile.as_deref();
    let last = last.filter(|name| profiles.iter().any(|p| p.name == *name && suits(p, tips)));
    last.unwrap_or(first_choice(tips))
}

/// Settings that take the place of newer ones that were lost. Nobody knows which speed was chosen last, or
/// which tips the lost ones named, so the slowest speed counts. It suits both kinds.
pub fn after_a_loss(mut earlier: Settings) -> Settings {
    earlier.values.remove("tips");
    earlier.values.insert("motion.profile".into(), json!(FIRST_RUN));
    earlier
}

/// Whether the chosen speed is one that these tips can use.
pub fn suits_tips(settings: &Settings, tips: Tips) -> bool {
    let chosen = settings.values.get("motion.profile").and_then(Value::as_str);
    settings.profiles.iter().any(|p| Some(p.name.as_str()) == chosen && suits(p, tips))
}

/// Chooses the same speed as other settings, and adds it if it's missing.
pub fn take_profile(settings: &mut Settings, from: &Settings) {
    let Some(name) = from.values.get("motion.profile") else { return };
    let named = |p: &&Profile| Some(p.name.as_str()) == name.as_str();
    if !settings.profiles.iter().any(|p| named(&p)) {
        settings.profiles.extend(from.profiles.iter().find(named).cloned());
    }
    settings.values.insert("motion.profile".into(), name.clone());
}

/// The next version of the settings for other tips, with the speed that was last used with them.
pub fn change_tips(current: &Settings, tips: Tips, calibration: &CalibrationData) -> Settings {
    let mut new = Settings { version: current.version + 1, ..current.clone() };
    let profile = last_profile(tips, &new.profiles, calibration);
    new.values.insert("motion.profile".into(), json!(profile));
    new
}

/// Checks an edit against what is in use now, and returns the next version. Keys that are left out
/// keep their value.
pub fn edit(current: &Settings, new: Settings, calibration: &CalibrationData) -> Result<Settings, Problem> {
    if new.version != current.version {
        return Err(problem(
            "settings_changed",
            "Somebody else changed the settings in the meantime.",
            "Look at the new values, then make your change again.",
        ));
    }
    let mut values = current.values.clone();
    values.extend(new.values);
    let tips = calibration.fitted();
    let profiles = check_profiles(&new.profiles, &current.profiles, tips)?;

    let selected = values.get("motion.profile").and_then(Value::as_str).unwrap_or_default().to_string();
    let found = profiles.iter().find(|p| p.name == selected);
    let usable = found.is_some_and(|p| suits(p, tips));
    let chosen_now = current.values.get("motion.profile") != Some(&json!(selected));
    if !chosen_now && found.is_some() && !usable {
        values.insert("motion.profile".into(), json!(last_profile(tips, &profiles, calibration)));
    } else if found.is_none() {
        return Err(invalid(
            format!("The profile “{selected}” is in use and can't be deleted or renamed."),
            "Choose another speed first.",
        ));
    } else if !usable {
        return Err(invalid(
            format!("The profile “{selected}” is too fast for standard tips."),
            format!("Choose “{STANDARD_TIPS}”."),
        ));
    } else if chosen_now && !calibration.may_run(tips) && selected != FIRST_RUN {
        return Err(problem(
            "not_calibrated",
            "Until the machine is calibrated it only runs at the speed “First run”.",
            "Do the first three steps on the Calibrate page.",
        ));
    }

    let defs = schema(&profiles, tips);
    for (key, value) in &mut values {
        let def = defs
            .iter()
            .find(|d| d.key == *key && !PROFILE_KEYS.contains(&key.as_str()))
            .ok_or_else(|| invalid(format!("There is no setting called “{key}”."), "Reload the page."))?;
        *value = check(def, value)?;
    }
    let get = |key: &str| values.get(key).and_then(Value::as_f64).unwrap_or_default();
    if get("vision.short_us") >= get("vision.long_us") {
        return Err(invalid("The short exposure must be shorter than the long one.", ""));
    }
    Ok(Settings { version: current.version + 1, values, profiles })
}

/// The present name of a speed profile, which may be stored with another one.
pub fn profile_name(stored: &str) -> &str {
    match stored {
        "Corner tips" => STANDARD_TIPS,
        "Measured, corner tips" => MEASURED_STANDARD,
        name => name,
    }
}

/// Makes stored settings fit this version of the program. Unknown keys go, and missing or
/// unusable ones get their default.
pub fn repair(mut stored: Settings) -> Settings {
    for p in &mut stored.profiles {
        p.name = profile_name(&p.name).into();
    }
    if let Some(Value::String(name)) = stored.values.get_mut("motion.profile") {
        *name = profile_name(name).into();
    }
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
    /// Which way round a cube is whose caps all look alike.
    pub usual_orientation: Orientation,
    pub tips: Tips,
    /// The one in use, within the limits of the fitted tips, and slower if its own speed was too much.
    pub profile: Profile,
    /// The speed that was chosen.
    pub full_speed: f32,
    /// The profile brings its own overshoot and return, instead of the measured ones.
    pub own_slack: bool,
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
    pub stuck_ms: u16,
}

impl Tuning {
    /// Without calibration only the slowest profile is used, whatever is chosen.
    pub fn new(settings: &Settings, calibration: &CalibrationData) -> Self {
        let text = |key: &str| settings.values.get(key).and_then(Value::as_str).unwrap_or_default();
        let number = |key: &str| settings.values.get(key).and_then(Value::as_f64).unwrap_or_default();
        let flag = |key: &str| settings.values.get(key).and_then(Value::as_bool).unwrap_or_default();
        let tips = calibration.fitted();
        let limits = Limits::for_tips(tips);
        let wanted = if calibration.may_run(tips) { text("motion.profile") } else { FIRST_RUN };
        let mut profile = settings
            .profiles
            .iter()
            .find(|p| p.name == wanted)
            .cloned()
            .unwrap_or_else(|| built_in_profiles().swap_remove(0));
        profile.speed = profile.speed.min(limits.speed);
        profile.accel = profile.accel.min(limits.accel);
        let full_speed = profile.speed;
        let set = calibration.set(tips);
        if let Some(easing) = set.easing.filter(|e| e.limit < full_speed) {
            profile.speed = easing.limit;
            profile.accel = (profile.accel * accel_share(easing.limit / full_speed)).max(200.0);
        }
        let own = Slack { overshoot_deg: profile.overshoot_deg, return_deg: profile.return_deg };
        let own_slack = (own.overshoot_deg > 0.0 || own.return_deg > 0.0) && set.misfit != Some(own);
        if !own_slack {
            let slack = set.slack.unwrap_or(Slack::usual(tips));
            (profile.overshoot_deg, profile.return_deg) = (slack.overshoot_deg, slack.return_deg);
        }
        Tuning {
            usual_orientation: Orientation::from_key(text("load_orientation")).unwrap_or_default(),
            tips,
            profile,
            full_speed,
            own_slack,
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

    pub fn pace(&self) -> Pace {
        let p = &self.profile;
        Pace {
            speed: p.speed,
            accel: p.accel,
            settle_ms: p.settle_ms,
            slack: Slack { overshoot_deg: p.overshoot_deg, return_deg: p.return_deg },
        }
    }

    pub fn drives(&self) -> Drives {
        Drives { tips: self.tips, microsteps: self.microsteps }
    }

    pub fn pico_config(&self, reversed: [bool; 6]) -> Config {
        Config {
            tips: self.tips,
            microsteps: self.microsteps,
            reversed,
            hold_ms: self.hold_ms,
            stuck_ms: self.stuck_ms,
        }
    }
}

/// How much of the acceleration goes with this share of a top speed, along the line of the built-in profiles.
pub fn accel_share(speed_share: f32) -> f32 {
    speed_share.powf(1.8)
}

/// How a run turns the faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    /// Degrees per second, and per second squared.
    pub speed: f32,
    pub accel: f32,
    pub settle_ms: u16,
    pub slack: Slack,
}

impl Pace {
    pub fn halved(self) -> Self {
        Pace { speed: (self.speed / 2.0).max(45.0), accel: (self.accel / 2.0).max(200.0), ..self }
    }

    /// The same movement in `by` times as long, without the wait afterwards.
    pub fn slower(self, by: f32) -> Self {
        Pace { speed: (self.speed / by).max(45.0), accel: (self.accel / (by * by)).max(200.0), ..self }
    }

    /// As the Pico takes it.
    pub fn for_pico(&self) -> Speed {
        Speed {
            speed: self.speed,
            accel: self.accel,
            settle_ms: self.settle_ms,
            overshoot_deg: self.slack.overshoot_deg,
            return_deg: self.slack.return_deg,
        }
    }
}

/// How long these steps take, from the first movement to standing still.
pub fn estimate(steps: &[Step], pace: &Pace) -> Duration {
    let Slack { overshoot_deg, return_deg } = pace.slack;
    let turn = |amount| {
        twist_motion::full_turn_seconds(pace.speed, pace.accel, amount, overshoot_deg, return_deg)
            + f32::from(pace.settle_ms) / 1000.0
    };
    let (quarter, half) = (turn(Amount::Cw), turn(Amount::Half));
    let is_half = |step: &Step| step.turns().any(|t| t.amount == Amount::Half);
    let seconds: f32 = steps.iter().map(|step| if is_half(step) { half } else { quarter }).sum();
    Duration::from_secs_f32(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use twist_types::{Face, Turn};

    #[test]
    fn corner_tips_start_at_about_one_quarter_turn_per_second() {
        let mut settings = defaults();
        settings.values.insert("motion.profile".into(), json!(STANDARD_TIPS));
        let mut data = CalibrationData { tips: Some(Tips::Corner), ..CalibrationData::default() };
        for step in crate::calibration::STEPS {
            data.finish(step, Tips::Corner, 1, String::new());
        }
        let pace = Tuning::new(&settings, &data).pace();
        assert_eq!(pace.slack, Slack::usual(Tips::Corner));
        let quarter = estimate(&[Step::single(Turn::new(Face::R, Amount::Cw))], &pace);
        assert!((0.9..1.25).contains(&quarter.as_secs_f32()), "{quarter:?}");
    }
}
