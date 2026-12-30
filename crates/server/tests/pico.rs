//! The link to the real Pico, over a pretend serial port. At its far end is the mock's Pico, which runs the real
//! controller and speaks the real frames, on the real clock.

#[path = "../../pico/tests/bench/limit.rs"]
mod limit;
mod bench {
    pub mod wire;
}

use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bench::wire::{Pico, ms};
use tokio::sync::broadcast::Receiver;
use tokio::time::{Instant, timeout};
use twist_api::{Action, Event, Outcome, RunSummary};
use twist_cube::{Amount, Cube, Turn};
use twist_machine::brains::{RealPlanner, RealReader};
use twist_machine::calibration::{PROVEN, STEPS};
use twist_machine::fakes::MemoryStore;
use twist_machine::hardware::{LinkError, MotionLink};
use twist_machine::{Machine, Parts};
use twist_protocol::{Config, FromPico, PROTOCOL_VERSION, Refusal, ResetReason, ToPico};
use twist_server::pico::SerialPico;
use twist_sim::cameras::{self, MockCameras};
use twist_types::{Face, Tips};

async fn up(link: &SerialPico, wanted: bool) {
    let mut up = link.is_up();
    let wait = up.wait_for(|up| *up == wanted);
    timeout(Duration::from_secs(20), wait)
        .await
        .unwrap_or_else(|_| panic!("the link never got {wanted}"))
        .unwrap();
}

async fn next(events: &mut Receiver<FromPico>, wanted: impl Fn(&FromPico) -> bool) -> FromPico {
    let search = async {
        loop {
            let event = events.recv().await.unwrap();
            if wanted(&event) {
                return event;
            }
        }
    };
    timeout(Duration::from_secs(20), search).await.expect("the event never came")
}

async fn greet(link: &SerialPico) -> Result<(), LinkError> {
    link.send(ToPico::Hello { protocol: PROTOCOL_VERSION }).await?;
    let config =
        Config { tips: Tips::Claw, microsteps: 8, reversed: [false; 6], hold_ms: 1000, stuck_ms: 5000 };
    link.send(ToPico::Configure(config)).await
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_get_their_answers_and_news_comes_by_itself() {
    let pico = Pico::new();
    let link = SerialPico::start(pico.path());
    let mut events = link.events();
    up(&link, true).await;
    next(&mut events, |e| matches!(e, FromPico::Status(_))).await;
    assert_eq!(link.send(ToPico::Go).await, Err(LinkError::Mismatch), "nobody has said hello");
    greet(&link).await.unwrap();
    assert!(matches!(
        next(&mut events, |e| matches!(e, FromPico::HelloAck { .. })).await,
        FromPico::HelloAck { protocol: PROTOCOL_VERSION, .. }
    ));
    assert_eq!(
        link.send(ToPico::StartRun { run: 1, late_ms: 0 }).await,
        Err(LinkError::Refused(Refusal::NotReady))
    );
    // Many at once wait for each other.
    let all = (0..50).map(|_| {
        let link = link.clone();
        tokio::spawn(async move { link.send(ToPico::Heartbeat).await })
    });
    for sent in all {
        assert_eq!(sent.await.unwrap(), Ok(()));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cable_that_is_pulled_out_and_put_back() {
    let pico = Pico::new();
    let link = SerialPico::start(pico.path());
    up(&link, true).await;
    greet(&link).await.unwrap();

    // The wires from the Pi's pins. The port stays.
    pico.cable.cut.store(true, Relaxed);
    let began = Instant::now();
    assert_eq!(link.send(ToPico::Heartbeat).await, Err(LinkError::Silent));
    assert!(began.elapsed() < Duration::from_secs(1));
    up(&link, false).await;
    pico.cable.cut.store(false, Relaxed);
    up(&link, true).await;
    link.send(ToPico::Heartbeat).await.unwrap();

    // The port itself goes, and comes back later.
    for _ in 0..2 {
        pico.pull_out();
        up(&link, false).await;
        assert_eq!(link.send(ToPico::Heartbeat).await, Err(LinkError::Silent));
        ms(700).await;
        pico.plug_in();
        up(&link, true).await;
        greet(&link).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pico_that_restarts_says_so_and_wants_to_be_greeted() {
    let pico = Pico::new();
    let link = SerialPico::start(pico.path());
    up(&link, true).await;
    greet(&link).await.unwrap();
    let mut events = link.events();
    pico.world.lock().power_on = false;
    ms(100).await;
    pico.world.lock().power_on = true;
    let hello = next(&mut events, |e| matches!(e, FromPico::HelloAck { .. })).await;
    assert!(matches!(hello, FromPico::HelloAck { reset: ResetReason::PowerUp, .. }));
    assert_eq!(link.send(ToPico::Go).await, Err(LinkError::Mismatch));
    greet(&link).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_that_is_missing_at_first_is_found_later() {
    let pico = Pico::new();
    pico.pull_out();
    let link = SerialPico::start(pico.path());
    ms(200).await;
    assert!(!*link.is_up().borrow());
    assert_eq!(greet(&link).await, Err(LinkError::Silent));
    pico.plug_in();
    up(&link, true).await;
    greet(&link).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_noisy_cable_only_costs_time() {
    let pico = Pico::new();
    let link = SerialPico::start(pico.path());
    up(&link, true).await;
    greet(&link).await.unwrap();
    // Far worse than any real one.
    pico.cable.noise.store(500, Relaxed);
    let mut lost = 0;
    for _ in 0..200 {
        match link.send(ToPico::Lights { ms: 10 }).await {
            Ok(()) => {}
            // Damaged three times in a row.
            Err(LinkError::Silent) => lost += 1,
            other => panic!("damage passed for an answer: {other:?}"),
        }
    }
    println!("{lost} of 200 commands got no answer");
    assert!(lost <= 4);
}

static PLANNER: LazyLock<Arc<RealPlanner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

/// The whole software with real vision on the mock's pictures, and the Pico at the end of the wire.
fn machine(pico: &Pico) -> Machine {
    let store = MemoryStore::calibrated();
    {
        let mut memory = store.memory();
        let data = memory.calibration.as_mut().unwrap();
        data.vision = cameras::calibration(Tips::Claw);
        STEPS.into_iter().for_each(|step| data.finish(step, Tips::Claw, 0, String::new()));
        data.set_mut(Tips::Claw).good_runs = PROVEN;
    }
    Machine::start(Parts {
        link: SerialPico::start(pico.path()),
        cameras: Arc::new(MockCameras::with_seed(pico.world.clone(), 5)),
        planner: PLANNER.clone(),
        reader: Arc::new(RealReader),
        store: Arc::new(store),
        clock: Arc::new(|| 0),
    })
    .unwrap()
}

async fn load(pico: &Pico) {
    pico.lid(false);
    ms(500).await;
    let turns = [Face::R, Face::U, Face::F, Face::D, Face::L, Face::B, Face::R, Face::U];
    pico.world.lock().cube = Some(Cube::solved().turned(turns.map(|f| Turn::new(f, Amount::Cw))));
    ms(2000).await;
    pico.lid(true);
    ms(1500).await;
}

async fn end(events: &mut Receiver<Event>) -> RunSummary {
    let search = async {
        loop {
            if let Ok(Event::RunEnded(summary)) = events.recv().await {
                return summary;
            }
        }
    };
    timeout(Duration::from_secs(60), search).await.expect("the run ends")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_whole_machine_solves_over_the_wire_and_survives_a_cable_pulled_out_in_a_run() {
    let pico = Pico::new();
    let machine = machine(&pico);
    let mut events = machine.subscribe().1;
    load(&pico).await;
    machine.act(Action::Solve).await.unwrap();
    let run = end(&mut events).await;
    assert_eq!(run.outcome, Outcome::Done, "{:?}", run.problem);
    assert!(pico.world.lock().cube.unwrap().is_solved());

    // In the middle of a scramble.
    let turning = || pico.world.lock().turning.iter().any(|t| t.abs() > 20.0);
    machine.act(Action::Scramble { cube: None }).await.unwrap();
    while !turning() {
        ms(2).await;
    }
    pico.cable.cut.store(true, Relaxed);
    let run = end(&mut events).await;
    assert_ne!(run.outcome, Outcome::Done);
    println!("{:?}", run.problem);
    ms(1000).await;
    assert!(!turning(), "the Pico has finished the turn and stopped by itself");
    assert_eq!(pico.world.lock().jams, 0);

    // Back in, and the machine goes on after the lid was opened.
    pico.cable.cut.store(false, Relaxed);
    ms(1000).await;
    load(&pico).await;
    machine.act(Action::Solve).await.unwrap();
    let run = end(&mut events).await;
    assert_eq!(run.outcome, Outcome::Done, "{:?}", run.problem);
    assert!(pico.world.lock().cube.unwrap().is_solved());
}
