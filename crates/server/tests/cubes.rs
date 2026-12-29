//! Smart cubes together with the machine: the whole mock, with real packets and real pictures.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::broadcast::error::TryRecvError;
use tokio::sync::{broadcast, mpsc};
use tokio::time::{Instant, sleep, timeout};
use twist_api::{
    Action, DuelPhase, DuelStart, Event as Page, MockAction, MockFault, MockModel, MockSmartAction as Act,
    PracticeSet, RaceLevel, RacePhase, RaceStart, RepeatPace, SmartClockPhase, Stage, TimeSource, Tips,
};
use twist_cube::{Cube, notation};
use twist_machine::brains::{Planner, RealPlanner, RealReader};
use twist_machine::calibration::{PROVEN, STEPS};
use twist_machine::fakes::{FakePlanner, MemoryStore};
use twist_machine::orientation::Orientation;
use twist_machine::{Machine, Parts, wall_clock};
use twist_practice::stages::Goal;
use twist_protocol::FromPico;
use twist_server::cubes::{Cubes, NoRadio};
use twist_server::duel::Duels;
use twist_server::hands::ClockId;
use twist_server::mock;
use twist_server::puppet;
use twist_server::race::Races;
use twist_server::receivers::Receivers;
use twist_server::solves::Clocks;
use twist_server::store::SqliteStore;
use twist_server::{Panel, hands, play, solves};
use twist_smartcube::Address;
use twist_smartcube::events::{Event, What};
use twist_smartcube::keeper::Why;
use twist_smartcube::packet::Generation;
use twist_smartcube::pretend::Pretend;
use twist_smartcube::radio::{Found, Link, Radio, RadioError};
use twist_types::{Amount, Face, Turn};

const I3: Address = Address([0xC0, 0, 0, 0, 0, 1]);
const CARRY: Address = Address([0xC0, 0, 0, 0, 0, 2]);

/// Until the machine has seen how the cube lies, however long the pictures take.
async fn ready(machine: &Machine) {
    let began = Instant::now();
    while let Some(why) = machine.snapshot().machine.blocked {
        assert!(began.elapsed() < Duration::from_secs(30), "not ready: {why:?}");
        sleep(Duration::from_millis(5)).await;
    }
}

struct Bench {
    panel: Arc<dyn Panel>,
    machine: Machine,
    cubes: Cubes,
    store: Arc<SqliteStore>,
    /// While it's on, no packet of a smart cube arrives.
    deaf: Arc<AtomicBool>,
}

/// The mock's radio, which can be made deaf.
struct Ears {
    radio: Arc<dyn Radio>,
    deaf: Arc<AtomicBool>,
}

#[async_trait]
impl Radio for Ears {
    async fn look(&self, found: mpsc::Sender<Found>) -> RadioError {
        self.radio.look(found).await
    }

    async fn connect(&self, cube: &Found) -> Result<Link, RadioError> {
        let mut link = self.radio.connect(cube).await?;
        let (pass_on, packets) = mpsc::channel(256);
        let mut heard = std::mem::replace(&mut link.packets, packets);
        let deaf = self.deaf.clone();
        tokio::spawn(async move {
            while let Some(packet) = heard.recv().await {
                if !deaf.load(Ordering::SeqCst) && pass_on.send(packet).await.is_err() {
                    return;
                }
            }
        });
        Ok(link)
    }
}

static PLANNER: LazyLock<Arc<dyn Planner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

/// A time of day that goes with the simulated time.
fn simulated(from: i64) -> impl Fn() -> i64 {
    let start = Instant::now();
    move || from + start.elapsed().as_millis() as i64
}

fn machine(mock: &mock::Mock, rest_s: u32, planner: Arc<dyn Planner>) -> Machine {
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
        planner,
        reader: Arc::new(RealReader),
        store: Arc::new(store),
        clock: Arc::new(simulated(wall_clock()())),
    })
    .unwrap()
}

impl Bench {
    fn new(folder: &Path) -> Self {
        Bench::with(folder, 10, Arc::new(FakePlanner))
    }

    /// With this rest during endurance runs, in seconds. The fake planner knows only a few turns.
    fn with(folder: &Path, rest_s: u32, planner: Arc<dyn Planner>) -> Self {
        let mock = mock::start(1.0).unwrap();
        let machine = machine(&mock, rest_s, planner);
        let deaf = Arc::new(AtomicBool::new(false));
        let radio = Arc::new(Ears { radio: mock.radio.clone(), deaf: deaf.clone() });
        let store = Arc::new(SqliteStore::open(folder, "test").unwrap());
        // The real radio beside it is missing, as on a computer without one.
        let radios = Receivers::new(Vec::new(), Some(Arc::new(NoRadio))).radios(Some(radio));
        let cubes = Cubes::start(radios, machine.clone(), store.clone());
        Bench { panel: mock.panel, machine, cubes, store, deaf }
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
        ready(&self.machine).await;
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
    solves::follow(&b.cubes, b.store.clone(), |_, _| {});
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

impl Bench {
    /// Somebody has this cube in the hand, mixed by the machine, and its clock is ready.
    async fn mixed(&self, model: MockModel, action: Action) -> Clocks {
        hands::follow(self.machine.clone(), self.store.clone());
        let (clocks, _) = solves::follow(&self.cubes, self.store.clone(), |_, _| {});
        let mut events = self.cubes.events();
        self.turn(model, "R R'").await;
        until(&mut events, is).await;
        sleep(Duration::from_secs(2)).await;
        self.smart(model, Act::PutIn).await;
        self.close_up().await;
        self.run(action).await;
        sleep(Duration::from_secs(1)).await;
        assert_eq!(phase(&clocks), None);
        self.act(MockAction::Lid { closed: false }).await;
        self.act(MockAction::Lever { closed: false }).await;
        self.act(MockAction::TakeCube).await;
        sleep(Duration::from_secs(5)).await;
        assert_eq!(phase(&clocks), Some(SmartClockPhase::Ready));
        clocks
    }

    /// Turns by hand one after the other, with this pause in ms after each, which can't be
    /// shorter than 160. Packets of those with a number in
    /// `lost` don't arrive. Says how long it took from the first turn to the last.
    async fn solve_by_hand(&self, model: MockModel, turns: &[&str], pause: u64, lost: &[usize]) -> u32 {
        let (mut began, mut last) = (None, Instant::now());
        for (i, turn) in turns.iter().enumerate() {
            self.deaf.store(lost.contains(&i), Ordering::SeqCst);
            last = Instant::now();
            began.get_or_insert(last);
            self.turn(model, turn).await;
            // The packet takes a moment.
            sleep(Duration::from_millis(40)).await;
            self.deaf.store(false, Ordering::SeqCst);
            sleep(Duration::from_millis(pause)).await;
        }
        sleep(Duration::from_secs(2)).await;
        (last - began.unwrap()).as_millis() as u32
    }
}

fn phase(clocks: &Clocks) -> Option<SmartClockPhase> {
    clocks.now().first().map(|c| c.phase)
}

async fn solve_with_losses(model: MockModel, lost: &[usize]) {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path());
    let clocks = b.mixed(model, Action::SetScramble { text: "R U2 F' L D B".into() }).await;
    let turns = ["B'", "D'", "L'", "F", "U2", "R'"];
    let truth = b.solve_by_hand(model, &turns, 260, lost).await;
    let [time] = &b.store.newest_times(9).unwrap()[..] else { panic!("no time") };
    println!("{model:?} {lost:?}: {} ms of {truth}, unsure {}", time.ms, time.unsure_ms);
    assert!(time.ms.abs_diff(truth) <= time.unsure_ms + 10);
    assert!(time.unsure_ms <= 700 && (time.unsure_ms > 0 || !lost.contains(&5)));
    assert_eq!(time.turns.len(), 7);
    let [clock] = &clocks.now()[..] else { panic!("one clock") };
    assert_eq!((clock.phase, clock.ms), (SmartClockPhase::Stopped, time.ms));
    assert_eq!((clock.unsure_ms, clock.time), (time.unsure_ms, Some(time.id)));
}

#[test]
fn a_solve_is_timed_even_if_its_first_or_last_turn_gets_lost() {
    for model in [MockModel::GanI3, MockModel::GanICarry4] {
        for lost in [&[][..], &[0], &[0, 1], &[3], &[5], &[0, 5]] {
            // Each with a runtime of its own, so that nothing of the one before goes on.
            let runtime =
                tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build();
            runtime.unwrap().block_on(solve_with_losses(model, lost));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_slip_on_taking_it_out_starts_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path());
    let model = MockModel::GanI3;
    let clocks = b.mixed(model, Action::SetScramble { text: "R U2 F' L D B".into() }).await;
    b.solve_by_hand(model, &["U", "U'"], 100, &[]).await;
    assert_eq!(phase(&clocks), Some(SmartClockPhase::Ready));
    sleep(Duration::from_secs(9)).await;
    let truth = b.solve_by_hand(model, &["B'", "D'", "L'", "F", "U2", "R'"], 260, &[]).await;
    let time = &b.store.newest_times(9).unwrap()[0];
    assert!(time.ms.abs_diff(truth) <= 10 && time.turns.len() == 7);
    assert!(time.look_ms.unwrap() > 15_000);
}

#[tokio::test(start_paused = true)]
async fn a_solve_goes_on_after_the_connection_was_lost() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path());
    let model = MockModel::GanICarry4;
    let clocks = b.mixed(model, Action::SetScramble { text: "R U2 F' L D B".into() }).await;
    let began = Instant::now();
    b.turn(model, "B' D'").await;
    sleep(Duration::from_millis(500)).await;
    b.smart(model, Act::CutOff).await;
    b.turn(model, "L'").await;
    sleep(Duration::from_secs(8)).await;
    assert_eq!(phase(&clocks), Some(SmartClockPhase::Running));
    b.turn(model, "F U2 R'").await;
    sleep(Duration::from_secs(2)).await;
    // The last turn is two turns after the last words.
    let truth = (began.elapsed() - Duration::from_millis(2000 - 360)).as_millis() as u32;
    let time = &b.store.newest_times(9).unwrap()[0];
    println!("{} ms of {truth}, unsure {}", time.ms, time.unsure_ms);
    assert!(time.ms.abs_diff(truth) <= time.unsure_ms && time.unsure_ms > 0);
    assert_eq!((time.turns.len(), time.splits.len()), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn a_case_is_timed_until_it_is_done_and_says_how_long_somebody_looked() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::with(folder.path(), 10, PLANNER.clone());
    let model = MockModel::GanI3;
    let practice = |set, id: &str| Action::Practice {
        set,
        cases: vec![id.into()],
        color: Some(Face::D),
        handover: None,
    };
    let clocks = b.mixed(model, practice(PracticeSet::Oll, "27")).await;
    // From any of the four sides, one of these does it.
    let cube: Cube = b.real(model).parse().unwrap();
    let ways = ["", "y", "y2", "y'"].map(|way| {
        let text = format!("{way} R U R' U R U2 R'");
        notation::parse(&text).unwrap().turns
    });
    let way = ways.iter().find(|w| Goal::Oll.is_reached(&cube.turned(w.iter().copied()))).unwrap();
    let turns: Vec<String> = way.iter().map(ToString::to_string).collect();
    let turns: Vec<&str> = turns.iter().map(String::as_str).collect();
    let truth = b.solve_by_hand(model, &turns, 160, &[]).await;
    assert_eq!(phase(&clocks), Some(SmartClockPhase::Stopped));
    let cases = b.store.times_of_case("OLL 27", 9).unwrap();
    let time = b.store.time(cases[0].id).unwrap().unwrap();
    assert!(time.ms.abs_diff(truth) <= 10, "{} ms of {truth}", time.ms);
    assert!((5000..5400).contains(&time.look_ms.unwrap()), "{:?}", time.look_ms);
    assert_eq!(time.splits, []);
}

#[tokio::test(start_paused = true)]
async fn a_whole_solve_comes_in_four_parts() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::with(folder.path(), 10, PLANNER.clone());
    let model = MockModel::GanI3;
    let solve = "F2 D' R2 D U R U R' L' U' L U2 B U B' U L U L' U' L U L' \
                 F R U R' U' F' U2 R U R' U' R' F R2 U' R' U' R U R' F'";
    let scramble = back(solve).join(" ");
    let clocks = b.mixed(model, Action::SetScramble { text: scramble }).await;
    b.solve_by_hand(model, &solve.split_whitespace().collect::<Vec<_>>(), 160, &[]).await;
    let [clock] = &clocks.now()[..] else { panic!("one clock") };
    let names: Vec<_> = clock.splits.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Cross", "F2L", "OLL", "PLL"]);
    assert_eq!(clock.splits.iter().map(|s| s.ms).sum::<u32>(), clock.ms);
    let time = &b.store.newest_times(1).unwrap()[0];
    assert_eq!((&time.splits, clock.turns), (&clock.splits, 44));

    // Back in the machine, it's repeated with the same pauses.
    b.smart(model, Act::PutIn).await;
    b.close_up().await;
    let again = play::again(time, RepeatPace::Quarter).unwrap();
    let mut runs = b.machine.subscribe().1;
    b.machine.act(again).await.unwrap();
    let end = async {
        loop {
            match runs.recv().await.unwrap() {
                Page::RunEnded(run) if run.part_of.is_none() => return run,
                _ => {}
            }
        }
    };
    let run = timeout(Duration::from_secs(120), end).await.unwrap();
    assert_eq!(run.outcome, twist_api::Outcome::Done, "{:?}", run.problem);
    let took = run.times.clock.unwrap();
    println!("{} ms, repeated in {} ms", time.ms, took.ms);
    assert!(took.ms.abs_diff(4 * time.ms) <= 50);
    // The mock tells how the cube is a moment later.
    sleep(Duration::from_millis(200)).await;
    assert_eq!(b.real(model), Cube::solved().to_string());
}

/// The turns of a scramble backwards.
fn back(scramble: &str) -> Vec<String> {
    let turns = notation::parse(scramble).unwrap().turns;
    turns.iter().rev().map(|t| t.inverse().to_string()).collect()
}

#[tokio::test(start_paused = true)]
async fn the_first_turn_of_a_smart_cube_starts_a_race_and_solving_it_ends_that() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path());
    hands::follow(b.machine.clone(), b.store.clone());
    let races = Races::start(b.machine.clone(), b.store.clone());
    solves::follow(&b.cubes, b.store.clone(), races.cubes_clock());
    let phase = |p: RacePhase| {
        let races = races.clone();
        async move {
            let wait = async {
                while races.now().now.is_none_or(|r| r.phase != p) {
                    sleep(Duration::from_millis(1)).await;
                }
            };
            timeout(Duration::from_secs(200), wait)
                .await
                .unwrap_or_else(|_| panic!("never {p:?}: {:?}", races.now()));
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
    let scramble = ready.scramble.unwrap();
    println!("scramble {scramble}");
    let turns = back(&scramble);

    let mut runs = b.machine.subscribe().1;
    let began = Instant::now();
    b.turn(MockModel::GanI3, &turns[..2].join(" ")).await;
    phase(RacePhase::Going).await;
    let heard = began.elapsed();
    while !matches!(runs.recv().await.unwrap(), Page::Run(run) if run.stage == Stage::Check) {}
    let took = began.elapsed();
    println!("Heard of after {heard:?}, and the machine is done after {took:?}");
    assert!(took.abs_diff(Duration::from_secs(60)) < Duration::from_millis(400), "{took:?}");
    b.turn(MockModel::GanI3, &turns[2..].join(" ")).await;
    let result = phase(RacePhase::Done).await.result.unwrap();
    assert_eq!(result.won, Some(false));
    let [time] = &b.store.newest_times(9).unwrap()[..] else { panic!("one time") };
    assert_eq!((time.source, time.ms, time.machine_ms), (TimeSource::SmartCube, result.ms, Some(60_000)));
}

/// Both solve at the same time, one with a smart cube more than the other.
#[tokio::test(start_paused = true)]
async fn two_smart_cubes_in_a_duel_keep_their_times_apart() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::with(folder.path(), 10, PLANNER.clone());
    hands::follow(b.machine.clone(), b.store.clone());
    let mats = tokio::sync::watch::channel(Vec::new()).1;
    let duels = Duels::start(b.machine.clone(), b.store.clone(), b.cubes.clone(), mats);
    let to_duel = duels.clone();
    let tell = move |address, clock| to_duel.clock(ClockId::Cube(address), clock);
    solves::follow(&b.cubes, b.store.clone(), tell);
    let mut events = b.cubes.events();
    for model in [MockModel::GanI3, MockModel::GanICarry4] {
        b.turn(model, "R R'").await;
        sleep(Duration::from_secs(6)).await;
        // The second one has to be chosen while the first is connected.
        if model == MockModel::GanICarry4 {
            assert!(b.cubes.take(CARRY).await);
        }
        until(&mut events, is).await;
    }
    sleep(Duration::from_secs(2)).await;
    let until_phase = async |phase: DuelPhase| {
        while duels.now().is_none_or(|d| d.phase != Some(phase)) {
            sleep(Duration::from_millis(20)).await;
        }
    };
    b.smart(MockModel::GanI3, Act::PutIn).await;
    b.close_up().await;
    duels.begin(DuelStart::default()).await.unwrap();
    until_phase(DuelPhase::Swap).await;
    b.act(MockAction::Lid { closed: false }).await;
    b.act(MockAction::Lever { closed: false }).await;
    b.smart(MockModel::GanICarry4, Act::PutIn).await;
    b.close_up().await;
    duels.swapped().await.unwrap();
    until_phase(DuelPhase::Ready).await;
    b.act(MockAction::Lid { closed: false }).await;
    b.act(MockAction::Lever { closed: false }).await;
    b.act(MockAction::TakeCube).await;
    sleep(Duration::from_secs(3)).await;
    let scramble = b.store.in_hand(i64::MAX).unwrap().given.scramble.unwrap();
    let turns = back(&scramble);
    b.turn(MockModel::GanI3, &turns[..5].join(" ")).await;
    sleep(Duration::from_millis(700)).await;
    b.turn(MockModel::GanICarry4, &turns.join(" ")).await;
    sleep(Duration::from_secs(5)).await;
    b.turn(MockModel::GanI3, &turns[5..].join(" ")).await;
    until_phase(DuelPhase::Done).await;
    let duel = duels.now().unwrap();
    let ms = duel.sides.each_ref().map(|s| s.ms.unwrap());
    println!("{ms:?}");
    assert_eq!((duel.winner, duel.sides[1].wins), (Some(1), 1));
    assert!(ms[0] > 5_700 && ms[1] < 5_000);
    assert_eq!(b.store.times(9).unwrap().solves, 0);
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
    let b = Bench::with(folder.path(), 400, Arc::new(FakePlanner));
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

impl Bench {
    async fn alike(&self, model: MockModel) -> Duration {
        let began = Instant::now();
        let inside = || self.panel.state().borrow().cube.clone().unwrap();
        let hand = || {
            let hand: Cube = self.real(model).parse().unwrap();
            let state = self.panel.state();
            let way = Orientation::new(state.borrow().up, state.borrow().front).unwrap();
            way.load(&hand).to_string()
        };
        while inside() != hand() {
            assert!(began.elapsed() < Duration::from_secs(40), "never alike");
            sleep(Duration::from_millis(5)).await;
        }
        began.elapsed()
    }
}

#[tokio::test(start_paused = true)]
async fn the_machine_follows_a_smart_cube_and_never_takes_it_for_the_one_inside() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::with(folder.path(), 10, PLANNER.clone());
    let model = MockModel::GanICarry4;
    assert_eq!(puppet::start(&b.machine, &b.cubes).await.unwrap_err().code, "no_smart_cube");
    let mut events = b.cubes.events();
    // They begin differently.
    b.turn(model, "R U F'").await;
    until(&mut events, is).await;
    b.act(MockAction::PutCube { scrambled: true, up: None, front: None }).await;
    b.close_up().await;
    puppet::start(&b.machine, &b.cubes).await.unwrap();
    b.alike(model).await;
    // Middle turns come right through the centers, and turning the whole cube does nothing.
    b.turn(model, "M E' R2 S x M2 L U' y D F").await;
    sleep(Duration::from_secs(3)).await;
    b.alike(model).await;
    // Some packets get lost, and then the connection.
    b.smart(model, Act::LosePackets { on: true }).await;
    b.turn(model, "R U R' U' R' F R2 U' R' U' R U R' F'").await;
    sleep(Duration::from_secs(4)).await;
    b.alike(model).await;
    b.smart(model, Act::LosePackets { on: false }).await;
    b.smart(model, Act::CutOff).await;
    b.turn(model, "B L").await;
    sleep(Duration::from_secs(5)).await;
    println!("alike {:?} after the connection was lost", Duration::from_secs(5) + b.alike(model).await);
    assert!(b.machine.snapshot().run.is_some());
    assert!(!b.cubes.describe().connected[0].in_machine);
    sleep(Duration::from_secs(35)).await;
    let last = b.machine.snapshot().last_run.unwrap();
    assert_eq!(last.outcome, twist_api::Outcome::Done, "{:?}", last.problem);
    b.turn(model, "R").await;
    sleep(Duration::from_secs(3)).await;
    assert!(b.machine.snapshot().run.is_none());
}

/// From a cube's packet to the first pulse of the motor, in real time: everything that the Pi does on the way. The
/// mock's Pico looks for messages every 2 ms, which is part of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_motor_begins_almost_at_once_after_the_packet() {
    let folder = tempfile::tempdir().unwrap();
    let mock = mock::start(1.0).unwrap();
    let store = Arc::new(SqliteStore::open(folder.path(), "test").unwrap());
    let (radio, mut given) = Wire::new(I3);
    let cube = radio.cube.clone();
    let machine = machine(&mock, 10, PLANNER.clone());
    let cubes = Cubes::start(vec![radio], machine.clone(), store);
    let mut events = cubes.events();
    let packets = timeout(Duration::from_secs(20), given.recv()).await.unwrap().unwrap();
    until(&mut events, is).await;
    mock.panel.act(MockAction::PutCube { scrambled: false, up: None, front: None }).await.unwrap();
    sleep(Duration::from_millis(1500)).await;
    mock.panel.act(MockAction::Lever { closed: true }).await.unwrap();
    mock.panel.act(MockAction::Lid { closed: true }).await.unwrap();
    ready(&machine).await;
    let mut pico = mock.link.events();
    puppet::start(&machine, &cubes).await.unwrap();
    while machine.snapshot().run.is_none_or(|r| r.stage != Stage::Turn) {
        sleep(Duration::from_millis(5)).await;
    }
    sleep(Duration::from_millis(200)).await;
    let mut delays = Vec::new();
    for n in 0..60u64 {
        let turn = Turn::new(Face::ALL[n as usize % 6], Amount::Cw);
        let packet = cube.lock().unwrap().turn(turn, 500 * (n + 1));
        let sent = Instant::now();
        packets.send(packet).await.unwrap();
        while !matches!(pico.recv().await.unwrap(), FromPico::StepBegun { .. }) {}
        delays.push(sent.elapsed());
        while !matches!(pico.recv().await.unwrap(), FromPico::StepDone { .. }) {}
    }
    delays.sort();
    println!("from packet to motor: {:?} in the middle, {:?} for 95 of 100", delays[30], delays[56]);
    // Generous, for a busy computer.
    assert!(delays[30] < Duration::from_millis(20));
}

/// A radio with one cube, whose packets arrive the moment that they are sent.
struct Wire {
    address: Address,
    cube: Arc<Mutex<Pretend>>,
    /// Gets the end for the packets once somebody connects.
    give: Mutex<Option<mpsc::Sender<mpsc::Sender<Vec<u8>>>>>,
}

impl Wire {
    fn new(address: Address) -> (Arc<Self>, mpsc::Receiver<mpsc::Sender<Vec<u8>>>) {
        let (give, given) = mpsc::channel(1);
        let cube = Arc::new(Mutex::new(Pretend::new(Generation::Two, address, Cube::solved())));
        (Arc::new(Wire { address, cube, give: Mutex::new(Some(give)) }), given)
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
        let (address, cube) = (self.address, self.cube.clone());
        let closed = tokio::spawn(async move {
            while let Some(command) = commands.recv().await {
                let answer = cube.lock().unwrap().answer(&command);
                if let Ok(Some(answer)) = answer {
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
    let cube = radio.cube.clone();
    let cubes = Cubes::start(vec![radio], machine(&mock, 10, Arc::new(FakePlanner)), store);
    let (mut events, mut pages) = (cubes.events(), cubes.subscribe().1);
    let packets = timeout(Duration::from_secs(20), given.recv()).await.unwrap().unwrap();
    until(&mut events, is).await;

    let mut delays = Vec::new();
    for n in 0..200u64 {
        let turn = Turn::new(Face::ALL[n as usize % 6], Amount::Cw);
        let packet = cube.lock().unwrap().turn(turn, 10 * (n + 1));
        let sent = Instant::now();
        packets.send(packet).await.unwrap();
        let turned =
            until(&mut events, |e| if let What::Turned(t) = &e.what { Some(*t) } else { None }).await;
        delays.push(sent.elapsed());
        assert_eq!((turned.turn, turned.cube), (turn, cube.lock().unwrap().believed));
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
    let cubes = Cubes::start(radios, machine(&mock, 10, Arc::new(FakePlanner)), store);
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
    let cubes = Cubes::start(vec![Arc::new(NoRadio)], machine(&mock, 10, Arc::new(FakePlanner)), store);
    sleep(Duration::from_secs(20)).await;
    assert_eq!(cubes.describe(), twist_api::SmartCubes::default());
    cubes.close().await;
}
