//! The lights stay on for as long as somebody does something in the open machine.

mod common;

use common::{Bench, scrambled, wait};
use twist_api::{Action, Outcome, Tips};
use twist_cube::Cube;
use twist_machine::brains::Seen;
use twist_machine::fakes::MemoryStore;
use twist_protocol::ToPico;

/// How long the lights stay on from now, as the Pico was told, in milliseconds.
async fn lit_for(b: &Bench) -> u32 {
    b.rig.truth().commands.clear();
    wait(1000).await;
    let asked = |c: &ToPico| if let ToPico::Lights { ms } = c { Some(*ms) } else { None };
    b.rig.truth().commands.iter().rev().find_map(asked).unwrap_or(0)
}

#[tokio::test(start_paused = true)]
async fn the_lights_go_off_two_minutes_after_the_last_movement() {
    let b = Bench::open(MemoryStore::calibrated()).await;
    assert!((117_000..=120_000).contains(&lit_for(&b).await));
    wait(60_000).await;
    b.rig.put_cube(Cube::solved());
    assert!((117_000..=120_000).contains(&lit_for(&b).await));
    wait(100_000).await;
    assert!((15_000..25_000).contains(&lit_for(&b).await));
    wait(25_000).await;
    assert_eq!(lit_for(&b).await, 0);

    // What happened since then was in the dark.
    b.rig.close();
    wait(100).await;
    assert_eq!(b.blocked().as_deref(), Some("loading_not_seen"));
}

/// Each of six tips takes a while, and all of it together far longer than the lights stay on by themselves.
#[tokio::test(start_paused = true)]
async fn a_slow_swap_of_all_six_tips_needs_no_second_opening() {
    let mut b = Bench::ready(scrambled("R")).await;
    b.rig.open();
    b.rig.truth().cube = None;
    for n in 0..6 {
        wait(90_000).await;
        let mut t = b.rig.truth();
        (t.tips[n], t.scene) = (Some(Tips::Corner), 40 * n as u8 + 40);
    }
    wait(90_000).await;
    b.rig.put_cube(scrambled("R U"));
    wait(1000).await;
    b.rig.close();
    wait(100).await;
    assert_eq!(b.blocked(), None);
    assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
}

#[tokio::test(start_paused = true)]
async fn whoever_comes_back_gets_light_again() {
    // By moving something in the light of the room, by pressing Start, or by asking for something.
    for how in 0..3 {
        let mut b = Bench::open(MemoryStore::calibrated()).await;
        wait(300_000).await;
        assert_eq!(lit_for(&b).await, 0, "nothing blinks in the dark");
        match how {
            0 => b.rig.truth().scene = 200,
            1 => {
                b.rig.status(|s| s.inputs.start_pressed = true);
                b.rig.status(|s| s.inputs.start_pressed = false);
            }
            _ => assert_eq!(b.machine.act(Action::Solve).await.unwrap_err().code, "lid_open"),
        }
        wait(1500).await;
        assert!(lit_for(&b).await > 110_000, "{how}");
        b.rig.put_cube(scrambled("R U"));
        wait(1000).await;
        b.rig.close();
        wait(100).await;
        assert_eq!(b.run(Action::Solve).await.outcome, Outcome::Done);
    }
}

#[tokio::test(start_paused = true)]
async fn after_twenty_minutes_the_lights_stay_off() {
    let b = Bench::open(MemoryStore::calibrated()).await;
    for n in 0..20 * 6 {
        b.rig.truth().scene = if n % 2 == 0 { 200 } else { 0 };
        assert!(n > 118 || b.rig.truth().lit, "after {n} times 10 s");
        wait(10_000).await;
    }
    wait(5000).await;
    b.rig.truth().scene = 200;
    assert_eq!(lit_for(&b).await, 0);
    // The next opening starts afresh.
    b.rig.close();
    wait(100).await;
    b.rig.open();
    wait(100).await;
    assert!(lit_for(&b).await > 110_000);
}

/// The lid was opened in the middle of a turn, and closed again.
#[tokio::test(start_paused = true)]
async fn a_cube_that_nobody_took_out_lies_as_before_however_crooked_it_is() {
    for (what, taken_out, blocked) in
        [("left alone", false, None), ("taken out", true, Some("layers_crooked"))]
    {
        let b = Bench::ready(scrambled("R")).await;
        assert_eq!(b.blocked(), None);
        b.rig.truth().layers_in_the_way = true;
        b.rig.open();
        wait(2000).await;
        if taken_out {
            let cube = b.rig.truth().loading;
            b.rig.truth().loading = Seen::Empty;
            wait(1000).await;
            b.rig.truth().loading = cube;
            wait(2000).await;
        }
        b.rig.close();
        wait(300).await;
        assert_eq!(b.blocked().as_deref(), blocked, "{what}");
    }
}

/// By then somebody may have swapped it.
#[tokio::test(start_paused = true)]
async fn a_cube_that_was_seen_too_late_has_to_be_shown() {
    let b = Bench::ready(scrambled("R")).await;
    let cube = std::mem::replace(&mut b.rig.truth().loading, Seen::Unclear);
    b.rig.open();
    wait(2500).await;
    b.rig.truth().loading = cube;
    b.rig.truth().layers_in_the_way = true;
    wait(1000).await;
    b.rig.close();
    wait(300).await;
    assert_eq!(b.blocked().as_deref(), Some("layers_crooked"));
}

#[tokio::test(start_paused = true)]
async fn slow_pictures_in_the_dark_do_not_pile_up() {
    let b = Bench::open(MemoryStore::calibrated()).await;
    wait(150_000).await;
    b.rig.truth().picture_ms = 10_000;
    b.rig.truth().light_log.clear();
    wait(100_000).await;
    let taken = b.rig.truth().light_log.len();
    assert!((9..=11).contains(&taken), "{taken} pictures in 100 s, of 10 s each");
    // Afterwards it goes on looking, and notices if something moves.
    b.rig.truth().picture_ms = 100;
    wait(15_000).await;
    b.rig.truth().scene = 200;
    wait(1500).await;
    assert!(lit_for(&b).await > 110_000);
}
