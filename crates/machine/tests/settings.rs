//! Settings, profiles and their limits.

mod common;

use common::{Bench, scrambled, turns, wait};
use serde_json::json;
use twist_api::{Action, Profile, SettingKind, Settings, Tips};
use twist_cube::Cube;
use twist_machine::calibration::{CalibrationData, STEPS};
use twist_machine::fakes::MemoryStore;
use twist_machine::settings::{
    Tuning, after_a_loss, built_in_profiles, change_tips, changed, defaults, edit, named_tips, repair,
    schema, suits_tips,
};
use twist_protocol::ToPico;

/// Every step done with either set of tips, and claws on the motors.
fn set_up() -> CalibrationData {
    fitted(Tips::Claw)
}

fn fitted(tips: Tips) -> CalibrationData {
    let mut data = CalibrationData { tips: Some(tips), ..CalibrationData::default() };
    for step in STEPS {
        for tips in [Tips::Claw, Tips::Corner] {
            data.finish(step, tips, 1, String::new());
        }
    }
    data
}

fn with(key: &str, value: serde_json::Value) -> Settings {
    let mut s = defaults();
    s.values.insert(key.into(), value);
    s
}

fn refused(new: Settings) -> String {
    let p = edit(&defaults(), new, &set_up()).unwrap_err();
    assert!(!p.message.is_empty());
    p.message
}

fn fresh(name: &str, speed: f32) -> Profile {
    Profile {
        name: name.into(),
        builtin: false,
        speed,
        accel: 5000.0,
        settle_ms: 50,
        overshoot_deg: 0.0,
        return_deg: 0.0,
    }
}

#[test]
fn every_setting_of_the_spec_is_there_with_its_default() {
    let s = defaults();
    let expected = [
        ("load_orientation", json!("white_green")),
        ("motion.profile", json!("First run")),
        ("motion.pair_opposite", json!(false)),
        ("motion.microsteps", json!("8")),
        ("solver.budget_ms", json!(80)),
        ("vision.short_us", json!(4000)),
        ("vision.long_us", json!(32_000)),
        ("vision.gain", json!(1.0)),
        ("vision.min_confidence", json!(0.6)),
        ("run.retries", json!(2)),
        ("run.keep", json!(200)),
        ("endurance.rest_s", json!(10)),
        ("button.hold_ms", json!(1000)),
        ("button.stuck_ms", json!(5000)),
    ];
    assert_eq!(s.values.len(), expected.len());
    for (key, value) in &expected {
        assert_eq!(&s.values[*key], value, "{key}");
    }
    let defs = schema(&s.profiles, Tips::Claw);
    assert_eq!(defs.len(), expected.len() + 5);
    assert!(defs.iter().all(|d| !d.help.is_empty() && !d.label.is_empty()));
    for key in ["motion.microsteps", "profile.speed", "profile.accel"] {
        assert!(defs.iter().find(|d| d.key == key).unwrap().confirm.is_some(), "{key}");
    }
    let names: Vec<_> = s.profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["First run", "Standard tips", "Careful", "Fast", "Full"]);
}

#[test]
fn every_number_is_held_to_its_range() {
    for def in schema(&defaults().profiles, Tips::Claw) {
        let SettingKind::Number { min, max, .. } = def.kind else { continue };
        if def.key.starts_with("profile.") {
            continue;
        }
        for bad in [json!(min - 1.0), json!(max + 1.0), json!("a lot"), json!(null)] {
            assert!(refused(with(&def.key, bad)).contains(&def.label), "{}", def.key);
        }
        if !def.key.starts_with("vision.") {
            edit(&defaults(), with(&def.key, json!(min)), &set_up()).unwrap();
            edit(&defaults(), with(&def.key, json!(max)), &set_up()).unwrap();
        }
    }
}

#[test]
fn nonsense_is_refused() {
    refused(with("motion.microsteps", json!(3)));
    refused(with("load_orientation", json!("white_yellow")));
    refused(with("tips", json!(1)));
    refused(with("motion.pair_opposite", json!("yes")));
    refused(with("run.retries", json!(1.5)));
    refused(with("made.up", json!(1)));
    refused(with("profile.speed", json!(100)));
    refused(with("vision.short_us", json!(32_000)));
    refused(with("motion.profile", json!("Nope")));
    // Numbers in a list of choices may come as numbers.
    let s = edit(&defaults(), with("motion.microsteps", json!(16)), &set_up()).unwrap();
    assert_eq!(s.values["motion.microsteps"], json!("16"));
    assert_eq!(s.version, 2);
}

#[test]
fn an_edit_of_an_old_version_is_a_conflict() {
    let old = Settings { version: 7, ..defaults() };
    assert_eq!(edit(&defaults(), old, &set_up()).unwrap_err().code, "settings_changed");
}

#[test]
fn built_in_profiles_are_locked_and_copies_are_not() {
    let mut s = defaults();
    s.profiles[2].speed = 800.0;
    assert!(refused(s).contains("Careful"));
    let mut s = defaults();
    s.profiles.remove(4);
    assert!(refused(s).contains("Full"));
    let mut s = defaults();
    s.profiles.push(fresh("careful", 500.0));
    assert!(refused(s).contains("two profiles"));
    let mut s = defaults();
    s.profiles.push(fresh("  ", 500.0));
    refused(s);

    let mut s = defaults();
    s.profiles.push(Profile { builtin: true, ..fresh(" Mine ", 500.0) });
    s.values.insert("motion.profile".into(), json!("Mine"));
    let saved = edit(&defaults(), s, &set_up()).unwrap();
    assert_eq!((saved.profiles[5].name.as_str(), saved.profiles[5].builtin), ("Mine", false));
    // Renaming the one in use would leave nothing selected.
    let mut s = saved.clone();
    s.profiles[5].name = "Other".into();
    assert!(edit(&saved, s, &set_up()).unwrap_err().message.contains("Mine"));
}

#[test]
fn limits_follow_the_tips() {
    let try_speed = |tips, speed| {
        let mut s = defaults();
        s.profiles.push(fresh("Mine", speed));
        edit(&defaults(), s, &fitted(tips)).map_err(|p| p.message)
    };
    try_speed(Tips::Claw, 9000.0).unwrap();
    try_speed(Tips::Claw, 9001.0).unwrap_err();
    try_speed(Tips::Corner, 360.0).unwrap();
    assert!(try_speed(Tips::Corner, 361.0).unwrap_err().contains("Mine"));
    try_speed(Tips::Claw, 44.0).unwrap_err();

    // A profile made for claws stays when the tips change, but only the limits of the tips count.
    let claws = try_speed(Tips::Claw, 5000.0).unwrap();
    let corner = change_tips(&claws, Tips::Corner, &fitted(Tips::Corner));
    let corner = edit(&corner, corner.clone(), &fitted(Tips::Corner)).unwrap();
    let max = |tips| {
        let defs = schema(&corner.profiles, tips);
        match defs.iter().find(|d| d.key == "profile.speed").unwrap().kind {
            SettingKind::Number { max, .. } => max,
            _ => 0.0,
        }
    };
    assert_eq!((max(Tips::Claw), max(Tips::Corner)), (9000.0, 360.0));
}

#[test]
fn each_set_of_tips_has_its_own_speed() {
    let choices = |tips| {
        let defs = schema(&defaults().profiles, tips);
        match &defs.iter().find(|d| d.key == "motion.profile").unwrap().kind {
            SettingKind::Choice { options } => options.iter().map(|o| o.value.clone()).collect::<Vec<_>>(),
            _ => Vec::new(),
        }
    };
    assert_eq!(choices(Tips::Corner), ["First run", "Standard tips"]);
    assert_eq!(choices(Tips::Claw).len(), 5);

    let claws = edit(&defaults(), with("motion.profile", json!("Fast")), &set_up()).unwrap();
    let mut data = fitted(Tips::Corner);
    let corner = change_tips(&claws, Tips::Corner, &data);
    assert_eq!(
        (&corner.values["motion.profile"], corner.version),
        (&json!("Standard tips"), claws.version + 1)
    );
    let mut s = corner.clone();
    s.values.insert("motion.profile".into(), json!("Fast"));
    assert!(edit(&corner, s, &data).unwrap_err().message.contains("too fast for standard tips"));

    data.sets.claw.profile = Some("Fast".into());
    assert_eq!(change_tips(&corner, Tips::Claw, &data).values["motion.profile"], "Fast");
}

#[test]
fn stored_profiles_get_their_present_names() {
    let mut old = with("motion.profile", json!("Measured, corner tips"));
    old.profiles[1].name = "Corner tips".into();
    old.profiles.push(fresh("Measured, corner tips", 250.0));
    let new = repair(old.clone());
    let names: Vec<_> = new.profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names[..2], ["First run", "Standard tips"]);
    assert_eq!((names.len(), names[5]), (6, "Measured, standard tips"));
    assert_eq!(new.values["motion.profile"], "Measured, standard tips");
    old.values.insert("motion.profile".into(), json!("Corner tips"));
    assert_eq!(repair(old).values["motion.profile"], "Standard tips");

    // The speed that comes back with a set of tips as well.
    let mut data = fitted(Tips::Claw);
    data.sets.corner.profile = Some("Measured, corner tips".into());
    let data = data.sort_by_set(Tips::Claw);
    assert_eq!(change_tips(&new, Tips::Corner, &data).values["motion.profile"], "Measured, standard tips");
}

/// Settings that were stored when somebody still had to say which tips are fitted.
#[test]
fn tips_named_in_old_settings_are_found_once() {
    let mut old = with("tips", json!("corner"));
    assert_eq!(named_tips(&old), Some(Tips::Corner));
    old = repair(old);
    assert_eq!((named_tips(&old), old.values.contains_key("tips")), (None, false));
}

#[test]
fn stored_settings_from_another_version_are_repaired() {
    let mut old = defaults();
    old.version = 9;
    old.values.insert("gone.key".into(), json!(1));
    old.values.insert("run.retries".into(), json!(99));
    old.values.insert("run.keep".into(), json!(50));
    old.values.remove("vision.gain");
    old.profiles[0].speed = 1.0;
    old.profiles.push(fresh("Mine", 700.0));
    let s = repair(old);
    assert_eq!((s.version, s.values.len()), (9, defaults().values.len()));
    assert_eq!((&s.values["run.retries"], &s.values["run.keep"]), (&json!(2), &json!(50)));
    assert_eq!(s.profiles.len(), 6);
    assert_eq!(s.profiles[0].speed, built_in_profiles()[0].speed);
}

#[test]
fn changes_are_listed() {
    let mut new = with("run.keep", json!(50));
    new.profiles.push(fresh("Mine", 700.0));
    assert_eq!(changed(&defaults(), &new), ["run.keep", "profile “Mine”"]);
}

#[tokio::test(start_paused = true)]
async fn saved_settings_reach_the_pico_the_cameras_and_the_store() {
    let b = Bench::ready(Cube::solved()).await;
    b.set("button.hold_ms", 700.into()).await.unwrap();
    b.set("vision.long_us", 50_000.into()).await.unwrap();
    wait(100).await;
    assert_eq!(b.rig.truth().config.as_ref().unwrap().hold_ms, 700);
    assert_eq!(b.rig.truth().camera_config.unwrap().long_us, 50_000);
    let versions: Vec<i64> = b.store.memory().settings.iter().map(|s| s.version).collect();
    assert_eq!(versions, [1, 2, 3]);
    let restored = b.machine.restore_settings(2).await.unwrap();
    assert_eq!((restored.version, &restored.values["vision.long_us"]), (4, &json!(32_000)));
    assert_eq!(b.machine.restore_settings(99).await.unwrap_err().code, "not_found");

    // The next program on the same card starts with them.
    let again = b.rig.machine(std::sync::Arc::new(b.store.clone()));
    assert_eq!(again.snapshot().settings.version, 4);
}

#[tokio::test(start_paused = true)]
async fn settings_saved_during_a_run_count_from_the_next_one() {
    let mut b = Bench::ready(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(twist_machine::fakes::Trouble::Slip(0));
    b.machine.act(Action::Solve).await.unwrap();
    wait(10).await;
    b.set("button.hold_ms", 900.into()).await.unwrap();
    assert_eq!(b.set("load_orientation", "red_green".into()).await.unwrap_err().code, "busy");
    assert_ne!(b.rig.truth().config.as_ref().unwrap().hold_ms, 900);
    b.ended().await;
    wait(60).await;
    assert_eq!(b.rig.truth().config.as_ref().unwrap().hold_ms, 900);
}

#[tokio::test(start_paused = true)]
async fn messages_name_the_cube_that_fits_the_tips() {
    for (store, cube) in [
        (MemoryStore::calibrated(), "a cube with robot caps"),
        (MemoryStore::with_corner_tips(), "an ordinary cube"),
    ] {
        let b = Bench::open(store).await;
        wait(600).await;
        b.rig.close();
        wait(200).await;
        let empty = b.machine.snapshot().machine.blocked.unwrap();
        assert_eq!(empty.code, "no_cube");
        assert!(empty.fix.unwrap().contains(cube));
    }
}

#[tokio::test(start_paused = true)]
async fn before_calibration_nothing_turns() {
    let b = Bench::open(MemoryStore::default()).await;
    b.rig.close();
    wait(60).await;
    for action in [Action::Solve, Action::Scramble { cube: None }, turns("R U"), turns("R")] {
        let refusal = b.machine.act(action.clone()).await.unwrap_err();
        assert_eq!(refusal.code, "not_calibrated", "{action:?}");
        assert!(refusal.fix.unwrap().contains("Calibrate page"));
    }
    assert_eq!(b.machine.read().await.unwrap_err().code, "cameras_not_calibrated");
    wait(2000).await;
    let moves =
        |c: &ToPico| matches!(c, ToPico::LoadRun { .. } | ToPico::StartRun { .. } | ToPico::Jog { .. });
    assert!(!b.rig.truth().commands.iter().any(moves));
}

/// Claw speed on corner tips can break fingers or a cube, so nobody may assume claws.
#[tokio::test(start_paused = true)]
async fn with_nothing_stored_the_limits_are_those_of_corner_tips() {
    let b = Bench::open(MemoryStore::default()).await;
    assert_eq!(b.rig.truth().config.as_ref().unwrap().tips, Tips::Corner);
    // Not even if the settings ask for more, and every step was done once.
    let mut settings = defaults();
    settings.values.insert("motion.profile".into(), json!("Full"));
    let mut data = set_up();
    data.tips = None;
    let (tuning, limits) = (Tuning::new(&settings, &data), twist_motion::Limits::for_tips(Tips::Corner));
    assert!(tuning.profile.speed <= limits.speed && tuning.profile.accel <= limits.accel);
    assert!(!tuning.pair_opposite);
}

#[test]
fn after_a_loss_the_speed_suits_any_tips() {
    let mut earlier = defaults();
    earlier.values.insert("tips".into(), json!("claw"));
    earlier.values.insert("motion.profile".into(), json!("Full"));
    earlier.values.insert("run.keep".into(), json!(74));
    let s = after_a_loss(earlier);
    assert_eq!((named_tips(&s), &s.values["run.keep"]), (None, &json!(74)));
    assert!(suits_tips(&s, Tips::Claw) && suits_tips(&s, Tips::Corner));
}
