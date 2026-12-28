//! Settings, profiles and their limits.

mod common;

use common::{Bench, code, scrambled, turns, wait};
use serde_json::json;
use twist_api::{Action, Outcome, Profile, SettingKind, Settings, Tips};
use twist_cube::Cube;
use twist_machine::calibration::{CalibrationData, STEPS};
use twist_machine::fakes::MemoryStore;
use twist_machine::settings::{built_in_profiles, changed, defaults, edit, repair, schema};
use twist_protocol::ToPico;

/// Every step done with either set of tips.
fn set_up() -> CalibrationData {
    let mut data = CalibrationData::default();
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
        ("tips", json!("claw")),
        ("safety.arm_minutes", json!(5)),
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
    for key in ["tips", "motion.microsteps", "profile.speed", "profile.accel"] {
        assert!(defs.iter().find(|d| d.key == key).unwrap().confirm.is_some(), "{key}");
    }
    let names: Vec<_> = s.profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["First run", "Corner tips", "Careful", "Fast", "Full"]);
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
    let with_tips = |tips: &str, speed| {
        let mut s = with("tips", json!(tips));
        s.profiles.push(fresh("Mine", speed));
        s
    };
    edit(&defaults(), with_tips("claw", 9000.0), &set_up()).unwrap();
    refused(with_tips("claw", 9001.0));
    edit(&defaults(), with_tips("corner", 360.0), &set_up()).unwrap();
    assert!(refused(with_tips("corner", 361.0)).contains("Mine"));
    refused(with_tips("claw", 44.0));

    // A profile made for claws stays when the tips change, but only the limits of the tips count.
    let claws = edit(&defaults(), with_tips("claw", 5000.0), &set_up()).unwrap();
    let mut s = claws.clone();
    s.values.insert("tips".into(), json!("corner"));
    let corner = edit(&claws, s, &set_up()).unwrap();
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
    assert_eq!(choices(Tips::Corner), ["First run", "Corner tips"]);
    assert_eq!(choices(Tips::Claw).len(), 5);

    let claws = edit(&defaults(), with("motion.profile", json!("Fast")), &set_up()).unwrap();
    let mut s = claws.clone();
    s.values.insert("tips".into(), json!("corner"));
    let corner = edit(&claws, s, &set_up()).unwrap();
    assert_eq!(corner.values["motion.profile"], "Corner tips");
    let mut s = corner.clone();
    s.values.insert("motion.profile".into(), json!("Fast"));
    assert!(edit(&corner, s, &set_up()).unwrap_err().message.contains("too fast for corner tips"));

    let mut data = set_up();
    data.sets.claw.profile = Some("Fast".into());
    let mut s = corner.clone();
    s.values.insert("tips".into(), json!("claw"));
    assert_eq!(edit(&corner, s, &data).unwrap().values["motion.profile"], "Fast");
}

#[test]
fn stored_settings_from_another_version_are_repaired() {
    let mut old = defaults();
    old.version = 9;
    old.values.insert("gone.key".into(), json!(1));
    old.values.insert("run.retries".into(), json!(99));
    old.values.insert("run.keep".into(), json!(50));
    old.values.remove("tips");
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
    b.set("safety.arm_minutes", 7.into()).await.unwrap();
    b.set("vision.long_us", 50_000.into()).await.unwrap();
    wait(100).await;
    assert_eq!(b.rig.truth().config.as_ref().unwrap().arm_ms, 420_000);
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
    let mut b = Bench::armed(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(twist_machine::fakes::Trouble::Slip(0));
    b.machine.act(Action::Solve).await.unwrap();
    wait(100).await;
    b.set("safety.arm_minutes", 9.into()).await.unwrap();
    assert_eq!(b.set("tips", "corner".into()).await.unwrap_err().code, "busy");
    assert_ne!(b.rig.truth().config.as_ref().unwrap().arm_ms, 540_000);
    b.ended().await;
    wait(60).await;
    assert_eq!(b.rig.truth().config.as_ref().unwrap().arm_ms, 540_000);
}

#[tokio::test(start_paused = true)]
async fn swapping_tips_changes_speed_calibration_and_what_to_load() {
    let mut b = Bench::armed(scrambled("R")).await;
    b.set("motion.pair_opposite", true.into()).await.unwrap();
    let saved = b.set("tips", "corner".into()).await.unwrap();
    assert_eq!(saved.values["motion.profile"], "Corner tips");
    // The reminder stays until the machine has been opened and closed.
    let reminder = b.machine.snapshot().machine.blocked.unwrap();
    assert_eq!(reminder.code, "swap_tips");
    assert!(reminder.fix.unwrap().contains("corner tips on all six motors and load an ordinary cube"));
    b.rig.open();
    wait(60).await;
    assert_eq!(b.blocked().as_deref(), Some("swap_tips"));
    b.load(scrambled("R")).await;
    b.arm().await;

    // The new set has to be calibrated, and until then only single turns work.
    assert_eq!(b.machine.act(Action::Solve).await.unwrap_err().code, "not_calibrated");
    let run = b.run(turns("R")).await;
    assert_eq!((run.outcome, run.profile.as_str()), (Outcome::Done, "First run"));
    let mut data = b.machine.backup().await.unwrap();
    data.calibration.finish(twist_api::CalibrationStep::Square, Tips::Corner, 1, String::new());
    b.machine.restore(data).await.unwrap();
    b.rig.truth().commands.clear();
    assert_eq!(b.run(Action::Solve).await.profile, "Corner tips");
    let turned = |b: &Bench| {
        let commands = b.rig.truth().commands.clone();
        commands.into_iter().rev().find_map(|c| match c {
            ToPico::LoadRun { speed, .. } => Some(speed),
            _ => None,
        })
    };
    let speed = turned(&b).unwrap();
    assert_eq!((speed.speed, speed.overshoot_deg, speed.return_deg), (200.0, 8.0, 13.0));

    // Going back needs no calibration, and brings back the speed.
    b.set("tips", "claw".into()).await.unwrap();
    b.load(scrambled("R")).await;
    b.arm().await;
    assert_eq!(b.run(Action::Solve).await.profile, "Careful");
    assert_eq!(turned(&b).unwrap().speed, 720.0);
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
async fn before_calibration_only_slow_single_turns_work() {
    let mut b = Bench::open(MemoryStore::default()).await;
    b.rig.close();
    wait(60).await;
    assert_eq!(b.machine.act(Action::Solve).await.unwrap_err().code, "not_calibrated");
    assert_eq!(b.machine.act(turns("R U")).await.unwrap_err().code, "not_calibrated");
    assert_eq!(b.machine.read().await.unwrap_err().code, "cameras_not_calibrated");
    assert_eq!(b.set("motion.profile", "Fast".into()).await.unwrap_err().code, "not_calibrated");
    b.machine.act(turns("R")).await.unwrap();
    let run = b.press(twist_api::Press::Tap).await;
    assert_eq!((run.outcome, run.turns, code(&run.problem)), (Outcome::Done, 1, ""));
    assert_eq!(run.profile, "First run");
}
