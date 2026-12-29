//! Smart cubes together with the machine: the whole mock, with real packets and real pictures.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::broadcast::error::TryRecvError;
use tokio::sync::{broadcast, mpsc};
use tokio::time::{Instant, sleep, timeout};
use twist_api::{
    Action, Event as Page, MockAction, MockFault, MockModel, MockSmartAction as Act, RaceLevel, RacePhase,
    RaceStart, Stage, TimeSource, Tips,
};
use twist_cube::{Cube, notation};
use twist_machine::brains::RealReader;
use twist_machine::calibration::{PROVEN, STEPS};
use twist_machine::fakes::{FakePlanner, MemoryStore};
use twist_machine::{Machine, Parts, wall_clock};
use twist_server::cubes::{Cubes, NoRadio};
use twist_server::mock;
use twist_server::race::Races;
use twist_server::receivers::Receivers;
use twist_server::store::SqliteStore;
use twist_server::{Panel, hands, solves};
use twist_smartcube::Address;
use twist_smartcube::events::{Event, What};
use twist_smartcube::keeper::Why;
use twist_smartcube::packet::Generation;
use twist_smartcube::pretend::Pretend;
use twist_smartcube::radio::{Found, Link, Radio, RadioError};
use twist_types::{Amount, Face, Turn};

const I3: Address = Address([0xC0, 0, 0, 0, 0, 1]);
const CARRY: Address = Address([0xC0, 0, 0, 0, 0, 2]);

struct Bench {
    panel: Arc<dyn Panel>,
    machine: Machine,
    cubes: Cubes,
    store: Arc<SqliteStore>,
}

/// A time of day that goes with the simulated time.
fn simulated(from: i64) -> impl Fn() -> i64 {
    let start = Instant::now();
    move || from + start.elapsed().as_millis() as i64
}

fn machine(mock: &mock::Mock, rest_s: u32) -> Machine {
    let store = MemoryStore::calibrated();
    {
        let mut memory = store.memory();
        memory.settings[0].values.insert("endurance.rest_s".into(), rest_s.into());
        let data = memory.calibration.as_mut().unwrap();
        data.vision = mock.vision.clone();
        for step in STEPS {
            data.finish(step, Tips::Claw, 0, String::new());
        }
        (data.set_mut(Tips::Claw).good_runs, data.set_mut(Tips::Claw).slack) = (PROVEN, None);
    }
    Machine::start(Parts {
        link: mock.link.clone(),
        cameras: mock.cameras.clone(),
        planner: Arc::new(FakePlanner),
        reader: Arc::new(RealReader),
        store: Arc::new(store),
        clock: Arc::new(simulated(wall_clock()())),
    })
    .unwrap()
}

impl Bench {
    fn new(folder: &Path) -> Self {
        Bench::resting(folder, 10)
    }

    /// With this rest during endurance runs, in seconds.
    fn resting(folder: &Path, rest_s: u32) -> Self {
        let mock = mock::start(1.0).unwrap();
        let machine = machine(&mock, rest_s);
        let store = Arc::new(SqliteStore::open(folder, "test").unwrap());
        // The real radio beside it is missing, as on a computer without one.
        let radios = Receivers::new(Vec::new(), Some(Arc::new(NoRadio))).radios(Some(mock.radio.clone()));
        let cubes = Cubes::start(radios, machine.clone(), store.clone());
        Bench { panel: mock.panel, machine, cubes, store }
    }

    async fn act(&self, action: MockAction) {
        self.panel.act(action).await.unwrap();
    }

    async fn smart(&self, model: MockModel, act: Act) {
        self.act(MockAction::SmartCube { model, act }).await;
    }

    async fn turn(&self, model: MockModel, text: &str) {
        self.smart(model, Act::Turn { text: text.into() }).await;
    }

    async fn close_up(&self) {
        sleep(Duration::from_millis(1500)).await;
        self.act(MockAction::Lever { closed: true }).await;
        self.act(MockAction::Lid { closed: true }).await;
        sleep(Duration::from_millis(1500)).await;
    }

    async fn solve(&self) {
        self.run(Action::Solve).await;
    }

    async fn run(&self, action: Action) {
        let mut events = self.machine.subscribe().1;
        self.machine.act(action).await.unwrap();
        let end = async {
            loop {
                if let Ok(Page::RunEnded(run)) = events.recv().await {
                    assert_eq!(run.outcome, twist_api::Outcome::Done, "{:?}", run.problem);
                    return;
                }
            }
        };
        timeout(Duration::from_secs(60), end).await.unwrap();
    }

    fn real(&self, model: MockModel) -> String {
        let state = self.panel.state();
        let smart = state.borrow().smart.clone();
        smart.into_iter().find(|s| s.model == model).unwrap().cube
    }
}

async fn until<T>(events: &mut broadcast::Receiver<Event>, fits: impl Fn(&Event) -> Option<T>) -> T {
    let wait = async {
        loop {
            if let Some(found) = fits(&events.recv().await.unwrap()) {
                return found;
            }
        }
    };
    timeout(Duration::from_secs(20), wait).await.expect("nothing like that came in time")
}

fn is(event: &Event) -> Option<Cube> {
    if let What::Is(cube) = event.what { Some(cube) } else { None }
}

fn in_machine(event: &Event) -> Option<bool> {
    if let What::InMachine(inside) = event.what { Some(inside) } else { None }
}

#[tokio::test(start_paused = true)]
async fn the_cameras_correct_a_cube_that_is_wrong_about_itself() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path());
    let mut events = b.cubes.events();
    b.turn(MockModel::GanI3, "R U2 F' L D").await;
    until(&mut events, is).await;
    sleep(Duration::from_secs(2)).await;
    b.smart(MockModel::GanI3, Act::Confuse).await;
    b.turn(MockModel::GanI3, "B").await;
    until(&mut events, is).await;
    sleep(Duration::from_secs(1)).await;
    assert_ne!(b.cubes.describe().connected[0].cube, b.real(MockModel::GanI3));

    b.smart(MockModel::GanI3, Act::PutIn).await;
    b.close_up().await;
    b.solve().await;
    assert!(until(&mut events, in_machine).await);
    assert_eq!(until(&mut events, is).await, Cube::solved());
    until(&mut events, |e| (e.what == What::Solved).then_some(())).await;
    let now = &b.cubes.describe().connected[0];
    assert!(now.in_machine);
    assert_eq!(now.cube, b.real(MockModel::GanI3));

    // Outside again, it goes on from there. So does the next start of the program.
    b.act(MockAction::Lid { closed: false }).await;
    assert!(!until(&mut events, in_machine).await);
    b.act(MockAction::Lever { closed: false }).await;
    b.act(MockAction::TakeCube).await;
    b.turn(MockModel::GanI3, "R U").await;
    sleep(Duration::from_secs(1)).await;
    let after = Cube::solved().turned(notation::parse("R U").unwrap().turns).to_string();
    assert_eq!(b.cubes.describe().connected[0].cube, after);
    b.cubes.close().await;
    sleep(Duration::from_millis(200)).await;
    let saved = b.store.smart_cubes().unwrap();
    assert_eq!((saved.len(), saved[0].address), (1, I3));
    assert!(!saved[0].differences[0].is_none());
}

#[tokio::test(start_paused = true)]
async fn a_solve_of_what_the_machine_has_mixed_is_kept_with_its_turns() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path());
    hands::follow(b.machine.clone(), b.store.clone());
    solves::follow(&b.cubes, b.store.clone(), Races::start(b.machine.clone(), b.store.clone()));
    let mut events = b.cubes.events();
    // Mixing and solving it by hand is nobody's time.
    b.turn(MockModel::GanI3, "R U2 F'").await;
    until(&mut events, is).await;
    b.turn(MockModel::GanI3, "F U2 R'").await;
    until(&mut events, |e| (e.what == What::Solved).then_some(())).await;
    sleep(Duration::from_secs(2)).await;
    b.smart(MockModel::GanI3, Act::PutIn).await;
    b.close_up().await;
    b.run(Action::SetScramble { text: "R U2 F' L D B".into() }).await;
    sleep(Duration::from_secs(1)).await;
    b.act(MockAction::Lid { closed: false }).await;
    b.act(MockAction::Lever { closed: false }).await;
    b.act(MockAction::TakeCube).await;
    sleep(Duration::from_secs(5)).await;
    assert_eq!(b.store.times(9).unwrap().solves, 0);

    b.turn(MockModel::GanI3, "B' D' L'").await;
    sleep(Duration::from_secs(2)).await;
    b.turn(MockModel::GanI3, "F U2 R'").await;
    until(&mut events, |e| (e.what == What::Solved).then_some(())).await;
    sleep(Duration::from_millis(500)).await;
    let [time] = &b.store.newest_times(9).unwrap()[..] else { panic!("one time") };
    assert_eq!((time.source, time.scramble.as_deref()), (TimeSource::SmartCube, Some("R U2 F' L D B")));
    let turns: Vec<_> = time.turns.iter().map(|t| t.turn.as_str()).collect();
    assert!(
        turns == ["B'", "D'", "L'", "F", "U", "U", "R'"]
            || turns == ["B'", "D'", "L'", "F", "U'", "U'", "R'"]
    );
    assert_eq!((time.turns[0].ms, time.turns[6].ms), (0, time.ms));
    assert!((2000..5000).contains(&time.ms), "{}", time.ms);
}

/// The turns of a scramble backwards.
fn back(scramble: &str) -> Vec<String> {
    let turns = notation::parse(scramble).unwrap().turns;
    turns.iter().rev().map(|t| t.inverse().to_string()).collect()
}

#[tokio::test(start_paused = true)]
async fn the_first_turn_of_a_smart_cube_starts_a_race_and_solving_it_ends_that() {
    for loses_packets in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let b = Bench::new(folder.path());
        hands::follow(b.machine.clone(), b.store.clone());
        let races = Races::start(b.machine.clone(), b.store.clone());
        solves::follow(&b.cubes, b.store.clone(), races.clone());
        let phase = |p: RacePhase| {
            let races = races.clone();
            async move {
                let wait = async {
                    while races.now().now.is_none_or(|r| r.phase != p) {
                        sleep(Duration::from_millis(1)).await;
                    }
                };
                timeout(Duration::from_secs(200), wait).await.unwrap_or_else(|_| panic!("never {p:?}"));
                races.now().now.unwrap()
            }
        };
        let mut events = b.cubes.events();
        b.turn(MockModel::GanI3, "R R'").await;
        until(&mut events, is).await;
        sleep(Duration::from_secs(2)).await;
        b.smart(MockModel::GanI3, Act::PutIn).await;
        b.close_up().await;
        races.race(RaceStart { level: RaceLevel::Even, two_cubes: true }).await.unwrap();
        phase(RacePhase::Swap).await;
        b.act(MockAction::Lid { closed: false }).await;
        b.act(MockAction::Lever { closed: false }).await;
        b.act(MockAction::TakeCube).await;
        b.act(MockAction::PutCube { scrambled: false, up: None, front: None }).await;
        b.close_up().await;
        races.swapped().await.unwrap();
        let ready = phase(RacePhase::Ready).await;
        let turns = back(&ready.scramble.unwrap());

        b.smart(MockModel::GanI3, Act::LosePackets { on: loses_packets }).await;
        let mut runs = b.machine.subscribe().1;
        let began = Instant::now();
        b.turn(MockModel::GanI3, &turns[..2].join(" ")).await;
        phase(RacePhase::Going).await;
        let heard = began.elapsed();
        while !matches!(runs.recv().await.unwrap(), Page::Run(run) if run.stage == Stage::Check) {}
        let took = began.elapsed();
        println!(
            "packets lost: {loses_packets}. Heard of after {heard:?}, and the machine is done after {took:?}"
        );
        assert!(took.abs_diff(Duration::from_secs(60)) < Duration::from_millis(400), "{took:?}");
        b.turn(MockModel::GanI3, &turns[2..].join(" ")).await;
        let result = phase(RacePhase::Done).await.result.unwrap();
        assert_eq!(result.won, Some(false));
        let [time] = &b.store.newest_times(9).unwrap()[..] else { panic!("one time") };
        assert_eq!((time.source, time.ms, time.machine_ms), (TimeSource::SmartCube, result.ms, Some(60_000)));
    }
}

#[tokio::test(start_paused = true)]
async fn a_cube_in_the_hand_stays_its_own_while_the_machine_solves_another() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path());
    let mut events = b.cubes.events();
    b.turn(MockModel::GanICarry4, "R U F").await;
    until(&mut events, is).await;
    b.act(MockAction::PutCube { scrambled: false, up: None, front: None }).await;
    b.act(MockAction::TurnByHand { text: "R U2 F' L D".into() }).await;
    b.close_up().await;
    b.turn(MockModel::GanICarry4, "D B2 L' U R D'").await;
    b.solve().await;
    sleep(Duration::from_secs(2)).await;
    let now = &b.cubes.describe().connected[0];
    assert!(!now.in_machine);
    assert_eq!(now.cube, b.real(MockModel::GanICarry4));
}

#[tokio::test(start_paused = true)]
async fn the_machine_never_notices_that_bluetooth_is_gone() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path());
    let mut events = b.cubes.events();
    b.turn(MockModel::GanI3, "R").await;
    until(&mut events, is).await;
    b.act(MockAction::PutCube { scrambled: false, up: None, front: None }).await;
    b.act(MockAction::TurnByHand { text: "R U2 F' L D".into() }).await;
    b.close_up().await;
    b.act(MockAction::Fault { fault: MockFault::NoBluetooth, on: true }).await;
    b.solve().await;
    sleep(Duration::from_secs(10)).await;
    let now = b.cubes.describe();
    assert!(!now.radio && now.connected.is_empty() && now.known.len() == 1);
    assert!(b.machine.snapshot().machine.blocked.is_none());
}

#[tokio::test(start_paused = true)]
async fn cubes_are_chosen_forgotten_and_set_right_by_hand() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path());
    let mut events = b.cubes.events();
    assert!(!b.cubes.take(I3).await && !b.cubes.forget(I3).await && !b.cubes.solved(I3, 0));
    b.turn(MockModel::GanI3, "R").await;
    b.turn(MockModel::GanICarry4, "R").await;
    sleep(Duration::from_secs(5)).await;
    let nearby = b.cubes.describe().nearby;
    assert_eq!(nearby.iter().map(|c| c.model.as_str()).collect::<Vec<_>>(), ["GAN i3", "GAN i Carry 4"]);

    assert!(b.cubes.take(CARRY).await && b.cubes.take(I3).await);
    until(&mut events, is).await;
    until(&mut events, is).await;
    // The one turned last comes first.
    for (model, id) in [(MockModel::GanI3, I3), (MockModel::GanICarry4, CARRY)] {
        b.turn(model, "U").await;
        sleep(Duration::from_secs(1)).await;
        let now = b.cubes.describe();
        assert_eq!((now.connected.len(), &now.connected[0].id), (2, &id.to_string()));
    }
    assert!(b.cubes.solved(CARRY, 0));
    assert_eq!(b.cubes.describe().connected[0].cube, Cube::solved().to_string());

    assert!(b.cubes.forget(CARRY).await);
    sleep(Duration::from_secs(1)).await;
    let now = b.cubes.describe();
    assert_eq!((now.connected.len(), now.known.len()), (1, 0));
    b.cubes.close().await;
    sleep(Duration::from_millis(200)).await;
    assert!(b.store.smart_cubes().unwrap().iter().any(|c| c.address == CARRY && c.forgotten));
}

#[tokio::test(start_paused = true)]
async fn a_cube_inside_is_kept_through_the_rests_of_an_endurance_run() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::resting(folder.path(), 400);
    let mut events = b.cubes.events();
    b.turn(MockModel::GanICarry4, "R R'").await;
    until(&mut events, is).await;
    sleep(Duration::from_secs(2)).await;
    b.smart(MockModel::GanICarry4, Act::PutIn).await;
    b.close_up().await;
    // Enough for the machine to know which cube it has.
    for text in ["R U F", "F' U' R'"] {
        b.run(Action::Turns { text: text.into() }).await;
        sleep(Duration::from_secs(1)).await;
    }
    assert!(b.cubes.describe().connected[0].in_machine);
    let mut runs = b.machine.subscribe().1;
    b.machine.act(Action::Endurance { rounds: Some(2), minutes: None }).await.unwrap();
    let began = Instant::now();
    let end = async {
        loop {
            match runs.recv().await {
                Ok(Page::RunEnded(run)) if run.part_of.is_none() => return run.outcome,
                _ => {}
            }
        }
    };
    let gone = |e: &Event| if let What::Gone(why) = e.what { Some(why) } else { None };
    let outcome = timeout(Duration::from_secs(900), end).await.unwrap();
    assert_eq!(outcome, twist_api::Outcome::Done);
    assert!(began.elapsed() > Duration::from_secs(400));
    loop {
        match events.try_recv() {
            Ok(event) => assert_eq!(gone(&event), None),
            Err(TryRecvError::Empty) => break,
            Err(e) => panic!("{e}"),
        }
    }
    // Once the run is over, it's as free as any other cube.
    let last = async {
        loop {
            if let Some(why) = events.recv().await.ok().as_ref().and_then(gone) {
                return why;
            }
        }
    };
    assert_eq!(timeout(Duration::from_secs(330), last).await.unwrap(), Why::LetGo);
    assert!(b.cubes.describe().connected.is_empty() && b.cubes.describe().known.len() == 1);
}

/// A radio with one cube, whose packets arrive the moment that they are sent.
struct Wire {
    address: Address,
    /// Gets the end for the packets once somebody connects.
    give: std::sync::Mutex<Option<mpsc::Sender<mpsc::Sender<Vec<u8>>>>>,
}

impl Wire {
    fn new(address: Address) -> (Arc<Self>, mpsc::Receiver<mpsc::Sender<Vec<u8>>>) {
        let (give, given) = mpsc::channel(1);
        (Arc::new(Wire { address, give: std::sync::Mutex::new(Some(give)) }), given)
    }
}

#[async_trait]
impl Radio for Wire {
    async fn look(&self, found: mpsc::Sender<Found>) -> RadioError {
        let cube = Found { address: self.address, name: "GANi3".into(), signal: None, connected: false };
        let _ = found.send(cube).await;
        std::future::pending().await
    }

    async fn connect(&self, _: &Found) -> Result<Link, RadioError> {
        let give = self.give.lock().unwrap().take().ok_or(RadioError::Timeout)?;
        let (packets, inbox) = mpsc::channel(64);
        let (outbox, mut commands) = mpsc::channel::<Vec<u8>>(16);
        let answers = packets.clone();
        let address = self.address;
        let closed = tokio::spawn(async move {
            let cube = Pretend::new(Generation::Two, address, Cube::solved());
            while let Some(command) = commands.recv().await {
                if let Ok(Some(answer)) = cube.answer(&command) {
                    let _ = answers.send(answer).await;
                }
            }
        });
        let _ = give.send(packets).await;
        Ok(Link {
            generation: Generation::Two,
            addresses: vec![address],
            packets: inbox,
            commands: outbox,
            closed,
        })
    }
}

/// From a packet to the event, in real time: decrypting, mending, correcting and handing on. The radio's part
/// comes on top.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_becomes_an_event_almost_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let mock = mock::start(1.0).unwrap();
    let store = Arc::new(SqliteStore::open(folder.path(), "test").unwrap());
    let (radio, mut given) = Wire::new(I3);
    let cubes = Cubes::start(vec![radio], machine(&mock, 10), store);
    let (mut events, mut pages) = (cubes.events(), cubes.subscribe().1);
    let packets = timeout(Duration::from_secs(20), given.recv()).await.unwrap().unwrap();
    until(&mut events, is).await;

    let mut cube = Pretend::new(Generation::Two, I3, Cube::solved());
    let mut delays = Vec::new();
    for n in 0..200u64 {
        let turn = Turn::new(Face::ALL[n as usize % 6], Amount::Cw);
        let packet = cube.turn(turn, 10 * (n + 1));
        let sent = Instant::now();
        packets.send(packet).await.unwrap();
        let turned =
            until(&mut events, |e| if let What::Turned(t) = &e.what { Some(*t) } else { None }).await;
        delays.push(sent.elapsed());
        assert_eq!((turned.turn, turned.cube), (turn, cube.believed));
        while !matches!(pages.recv().await.unwrap(), Page::SmartTurn { .. }) {}
        sleep(Duration::from_millis(5)).await;
    }
    delays.sort();
    println!("from packet to event: {:?} in the middle, {:?} at most", delays[100], delays[199]);
    // Generous, for a busy computer. Puppet has a quarter of a second for everything.
    assert!(delays[100] < Duration::from_millis(10));
}

/// Somebody plays with the mock panel, and then turns a cube of their own.
#[tokio::test(start_paused = true)]
async fn a_real_cube_never_waits_for_a_mock_one() {
    let folder = tempfile::tempdir().unwrap();
    let mock = mock::start(1.0).unwrap();
    let store = Arc::new(SqliteStore::open(folder.path(), "test").unwrap());
    let own = Address([0xAB, 1, 2, 3, 4, 5]);
    let (real, mut given) = Wire::new(own);
    let radios = Receivers::new(Vec::new(), Some(real)).radios(Some(mock.radio.clone()));
    let cubes = Cubes::start(radios, machine(&mock, 10), store);
    let turn = || MockAction::SmartCube { model: MockModel::GanI3, act: Act::Turn { text: "R".into() } };
    let begun = Instant::now();
    let _packets = loop {
        mock.panel.act(turn()).await.unwrap();
        if let Ok(packets) = timeout(Duration::from_secs(1), given.recv()).await {
            break packets;
        }
        assert!(begun.elapsed() < Duration::from_secs(10), "it waits: {:?}", cubes.describe());
    };
    for _ in 0..5 {
        mock.panel.act(turn()).await.unwrap();
        sleep(Duration::from_secs(1)).await;
    }
    // The mock one is there as well.
    let connected: Vec<_> = cubes.describe().connected.into_iter().map(|c| c.id).collect();
    assert!(connected.len() == 2 && connected.contains(&own.to_string()), "{connected:?}");
}

#[tokio::test(start_paused = true)]
async fn without_a_radio_there_is_nothing_to_see() {
    let folder = tempfile::tempdir().unwrap();
    let mock = mock::start(1.0).unwrap();
    let store = Arc::new(SqliteStore::open(folder.path(), "test").unwrap());
    let cubes = Cubes::start(vec![Arc::new(NoRadio)], machine(&mock, 10), store);
    sleep(Duration::from_secs(20)).await;
    assert_eq!(cubes.describe(), twist_api::SmartCubes::default());
    cubes.close().await;
}
