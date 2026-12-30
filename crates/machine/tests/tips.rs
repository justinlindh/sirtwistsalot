//! The machine notices which tips are on its motors, and nobody has to tell it.

mod common;

use common::{Bench, code, scrambled, wait};
use twist_api::{Action, CalibrationStep, Outcome, Tips};
use twist_cube::{Cube, Face};
use twist_machine::fakes::{Looseness, MemoryStore, Rig, Shaft, Trouble};
use twist_protocol::{Speed, ToPico};

const CLAWS: [Option<Tips>; 6] = [Some(Tips::Claw); 6];
const CORNERS: [Option<Tips>; 6] = [Some(Tips::Corner); 6];
const UNSEEN: [Option<Tips>; 6] = [None; 6];

/// Opens the machine, puts on these tips, which sit a little differently on the motors, and closes it again.
async fn swap(b: &Bench, tips: [Option<Tips>; 6], cube: Cube) {
    b.rig.open();
    wait(600).await;
    {
        let mut t = b.rig.truth();
        t.tips = tips;
        t.loose = Looseness { hub: 2.0, finger: 5.5, ring: true };
        for (shaft, off) in t.shafts.iter_mut().zip([1.6, -2.0, 0.9, 2.0, -0.9, 0.0]) {
            *shaft = Shaft { motor: off, tip: off, face: 0.0 };
        }
        t.commands.clear();
    }
    b.load(cube).await;
}

/// The speed of the last turns.
fn speed(b: &Bench) -> Speed {
    let speeds = |c: &ToPico| if let ToPico::LoadRun { speed, .. } = c { Some(*speed) } else { None };
    b.rig.truth().commands.iter().rev().find_map(speeds).unwrap()
}

fn moved(b: &Bench) -> bool {
    let moves = |c: &ToPico| matches!(c, ToPico::StartRun { .. } | ToPico::Jog { .. });
    b.rig.truth().commands.iter().any(moves)
}

#[tokio::test(start_paused = true)]
async fn other_tips_bring_their_own_speed_and_slack_without_a_word() {
    let mut b = Bench::ready(scrambled("R")).await;
    b.set("motion.pair_opposite", true.into()).await.unwrap();
    swap(&b, CORNERS, scrambled("R U")).await;
    assert_eq!(b.blocked(), None);
    assert!(b.machine.snapshot().machine.notice.is_none());
    let run = b.run(Action::Solve).await;
    assert_eq!((run.outcome, run.profile.as_str(), code(&run.problem)), (Outcome::Done, "Standard tips", ""));
    let used = speed(&b);
    assert_eq!((used.speed, used.overshoot_deg, used.return_deg), (200.0, 8.0, 13.0));
    assert!(b.truth().is_solved());

    // Nobody did the Square step for them, and it isn't needed any more.
    let data = b.machine.backup().await.unwrap().calibration;
    assert!(data.is_done(CalibrationStep::Square, Tips::Corner));

    // Going back brings back the speed.
    swap(&b, CLAWS, scrambled("R")).await;
    assert_eq!(b.run(Action::Solve).await.profile, "Careful");
    assert_eq!(speed(&b).speed, 720.0);
}

#[tokio::test(start_paused = true)]
async fn one_odd_tip_is_named_and_nothing_moves() {
    let mut b = Bench::ready(scrambled("R")).await;
    let mut tips = CORNERS;
    tips[Face::L.motor()] = Some(Tips::Claw);
    swap(&b, tips, scrambled("R")).await;
    let said = b.machine.snapshot().machine.blocked.unwrap();
    assert_eq!(said.message, "The left side has a robot tip, and the others have standard tips.");
    assert_eq!(said.fix.unwrap(), "Open the machine and put a standard tip there.");
    assert_eq!(b.machine.act(Action::Solve).await.unwrap_err().code, "odd_tip");
    assert!(!moved(&b));

    // With the right one it goes on.
    swap(&b, CORNERS, scrambled("R")).await;
    assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
}

/// From the middle of a turn, a tip can look like one of the other kind.
#[tokio::test(start_paused = true)]
async fn a_tip_in_the_middle_of_a_turn_is_no_odd_tip() {
    for (degrees, blocked) in [(30.0, None), (0.0, Some("odd_tip"))] {
        let b = Bench::ready(scrambled("R")).await;
        swap(&b, CORNERS, scrambled("R")).await;
        b.rig.open();
        wait(600).await;
        b.rig.truth().tips[Face::L.motor()] = Some(Tips::Claw);
        b.rig.truth().shafts[Face::L.motor()] = Shaft { motor: degrees, tip: degrees, face: degrees };
        b.load(scrambled("R")).await;
        assert_eq!(b.blocked().as_deref(), blocked, "{degrees}°");
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_is_said_about_a_swap_that_is_going_on() {
    let b = Bench::ready(scrambled("R")).await;
    b.rig.open();
    b.rig.truth().tips =
        [Some(Tips::Corner), Some(Tips::Corner), None, None, Some(Tips::Claw), Some(Tips::Claw)];
    wait(1000).await;
    assert_eq!(b.blocked().as_deref(), Some("lid_open"));
}

/// Nobody could see the tips, so the run began with the wrong ones, and jammed.
#[tokio::test(start_paused = true)]
async fn a_jam_with_the_wrong_tips_is_no_jam_and_teaches_nothing() {
    let mut b = Bench::ready(scrambled("R")).await;
    let before = b.machine.backup().await.unwrap().calibration.sets;
    swap(&b, UNSEEN, scrambled("R U F")).await;
    b.rig.truth().picture_ms = 40;
    b.rig.truth().troubles.push_back(Trouble::Jam(0));
    b.machine.act(Action::Solve).await.unwrap();
    while !b.rig.truth().commands.iter().any(|c| matches!(c, ToPico::StartRun { .. })) {
        wait(5).await;
    }
    b.rig.truth().tips = CORNERS;
    let run = b.ended().await;
    assert_eq!((run.outcome, code(&run.problem)), (Outcome::Done, ""));
    assert_eq!((run.profile.as_str(), speed(&b).speed), ("Standard tips", 200.0));
    assert!(b.truth().is_solved());

    let after = b.machine.backup().await.unwrap().calibration.sets;
    assert_eq!(after.claw.profile.as_deref(), Some("Careful"));
    let learned = |sets: &twist_machine::calibration::TipSets| {
        let mut set = sets.claw.clone();
        (set.profile, set.square_at) = (None, None);
        set
    };
    assert_eq!(learned(&after), learned(&before));
    assert_eq!((after.corner.easing, after.corner.slack), (None, None));
}

#[tokio::test(start_paused = true)]
async fn in_doubt_the_last_known_tips_count_and_nothing_is_learned() {
    let mut b = Bench::ready(scrambled("R")).await;
    b.rig.open();
    b.rig.truth().tips = UNSEEN;
    b.load(scrambled("R U F")).await;
    let before = b.machine.backup().await.unwrap().calibration;
    b.rig.truth().troubles.push_back(Trouble::Slip(1));
    let run = b.run(Action::Solve).await;
    assert_eq!((run.outcome, run.profile.as_str()), (Outcome::Done, "Careful"));
    let after = b.machine.backup().await.unwrap().calibration;
    assert_eq!((after.sets, after.vision), (before.sets, before.vision));

    // The next look settles it.
    b.rig.truth().tips = CLAWS;
    b.load(scrambled("R U F")).await;
    b.rig.truth().troubles.push_back(Trouble::Slip(1));
    assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
    assert!(b.machine.backup().await.unwrap().calibration.sets.claw.easing.is_some());
}

#[tokio::test(start_paused = true)]
async fn tips_that_were_swapped_while_the_machine_was_off_are_noticed_when_it_starts() {
    let rig = Rig::default();
    rig.put_cube(scrambled("R"));
    rig.close();
    let machine = rig.machine(std::sync::Arc::new(MemoryStore::calibrated()));
    rig.truth().tips = CORNERS;
    wait(500).await;
    assert_eq!(machine.snapshot().settings.values["motion.profile"], "Standard tips");
}

#[tokio::test(start_paused = true)]
async fn a_backup_from_the_time_of_other_tips_changes_nothing_on_the_motors() {
    let mut b = Bench::ready(scrambled("R")).await;
    let backup = b.machine.backup().await.unwrap();
    swap(&b, CORNERS, scrambled("R")).await;
    b.machine.restore(backup).await.unwrap();
    assert_eq!(b.run(Action::Solve).await.profile, "Standard tips");
    swap(&b, CLAWS, scrambled("R")).await;
    assert_eq!(b.run(Action::Solve).await.profile, "Careful");
}

#[tokio::test(start_paused = true)]
async fn earlier_settings_can_be_restored_with_other_tips_on() {
    let b = Bench::ready(scrambled("R")).await;
    let version = b.set("button.hold_ms", 700.into()).await.unwrap().version;
    swap(&b, CORNERS, scrambled("R")).await;
    b.set("button.hold_ms", 800.into()).await.unwrap();
    let restored = b.machine.restore_settings(version).await.unwrap();
    assert_eq!(restored.values["button.hold_ms"], 700);
    assert_eq!(restored.values["motion.profile"], "Standard tips");
}

/// A machine that nobody has told anything about its tips goes by the slow ones, until a picture shows them.
#[tokio::test(start_paused = true)]
async fn unknown_tips_are_taken_for_the_slow_ones_until_the_first_picture() {
    for (tips, profile, speed_then) in [(CLAWS, "Careful", 720.0), (CORNERS, "Standard tips", 200.0)] {
        let store = MemoryStore::calibrated();
        store.memory().calibration.as_mut().unwrap().tips = None;
        let rig = Rig::default();
        let machine = rig.machine(std::sync::Arc::new(store.clone()));
        rig.truth().tips = UNSEEN;
        let events = machine.subscribe().1;
        let mut b = Bench { rig, store, machine, events };
        wait(500).await;
        assert_eq!(b.rig.truth().config.as_ref().unwrap().tips, Tips::Corner);
        b.rig.truth().tips = tips;
        b.load(scrambled("R U")).await;
        assert_eq!(b.blocked(), None);
        let run = b.run(Action::Solve).await;
        assert_eq!((run.outcome, run.profile.as_str()), (Outcome::Done, profile));
        assert_eq!(speed(&b).speed, speed_then);
        b.machine.flush().await;
        assert_eq!(b.store.memory().calibration.as_ref().unwrap().tips, tips[0], "it's stored");
    }
}

#[tokio::test(start_paused = true)]
async fn after_lost_settings_no_swap_brings_back_a_higher_speed() {
    let store = MemoryStore::calibrated();
    {
        let mut m = store.memory();
        m.notice = Some(twist_machine::problem::settings_lost());
        m.settings[0].values.insert("motion.profile".into(), "First run".into());
        let sets = &mut m.calibration.as_mut().unwrap().sets;
        (sets.claw.profile, sets.corner.profile) = (Some("Full".into()), Some("Standard tips".into()));
    }
    let mut b = Bench::open(store).await;
    for tips in [CORNERS, CLAWS] {
        swap(&b, tips, scrambled("R")).await;
        assert_eq!(b.run(Action::Solve).await.profile, "First run");
        assert_eq!(b.machine.snapshot().machine.notice.unwrap().code, "settings_lost");
    }
    // Once somebody picks a speed, everything is as usual, and what was remembered is still there.
    b.set("motion.profile", "Careful".into()).await.unwrap();
    swap(&b, CORNERS, scrambled("R")).await;
    assert_eq!(b.run(Action::Solve).await.profile, "Standard tips");
}

/// The power went between the two things that a swap stores.
#[tokio::test(start_paused = true)]
async fn a_speed_that_does_not_suit_the_stored_tips_is_replaced_at_the_start() {
    let store = MemoryStore::calibrated();
    store.memory().calibration.as_mut().unwrap().tips = Some(Tips::Corner);
    let b = Bench::open(store).await;
    assert_eq!(b.machine.snapshot().settings.values["motion.profile"], "Standard tips");
}
