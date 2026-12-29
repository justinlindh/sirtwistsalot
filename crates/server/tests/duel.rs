//! Duels on the mock machine, with two mats that speak the real protocol. The clocks are simulated.

use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use tokio::time::{Instant, sleep};
use twist_api::{Duel, DuelPhase, DuelStart, MockAction, MockMatAction, MockMatKind, TimeSource};
use twist_machine::brains::{Planner, RealPlanner, RealReader};
use twist_machine::fakes::MemoryStore;
use twist_machine::orientation::Orientation;
use twist_machine::store::Store;
use twist_machine::{Clock, Machine, Parts};
use twist_server::cubes::Cubes;
use twist_server::duel::Duels;
use twist_server::hands::{self, ClockId};
use twist_server::mats;
use twist_server::race::PersonClock;
use twist_server::store::SqliteStore;
use twist_server::store::times::NewTime;
use twist_sim::cameras::{self, MockCameras};
use twist_sim::machine::MockMachine;
use twist_sim::mat::MockMat;
use twist_sim::pico::MockPico;
use twist_sim::world::SharedWorld;
use twist_types::Tips;

static PLANNER: LazyLock<Arc<dyn Planner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

/// Until the machine has seen how the cube lies, however long the pictures take.
async fn ready(machine: &Machine) {
    let began = Instant::now();
    while let Some(why) = machine.snapshot().machine.blocked {
        assert!(began.elapsed() < Duration::from_secs(30), "not ready: {why:?}");
        sleep(Duration::from_millis(5)).await;
    }
}

struct Bench {
    hands: Arc<MockMachine>,
    machine: Machine,
    store: Arc<SqliteStore>,
    duels: Duels,
    mats: [Arc<MockMat>; 2],
    clock: Clock,
}

impl Bench {
    async fn new(folder: &Path) -> Self {
        let world = SharedWorld::default();
        let store = Arc::new(SqliteStore::open(folder, "test").unwrap());
        {
            let ready = MemoryStore::calibrated();
            let mut ready = ready.memory();
            ready.calibration.as_mut().unwrap().vision = cameras::calibration(Tips::Claw);
            store.save_calibration(ready.calibration.as_ref().unwrap(), 1).unwrap();
            store.save_settings(&ready.settings[0], 1, &[]).unwrap();
        }
        let link = MockPico::start(world.clone());
        let began = Instant::now();
        let clock: Clock = Arc::new(move || 1_700_000_000_000 + began.elapsed().as_millis() as i64);
        let machine = Machine::start(Parts {
            link: link.clone(),
            cameras: Arc::new(MockCameras::with_seed(world.clone(), 7)),
            planner: PLANNER.clone(),
            reader: Arc::new(RealReader),
            store: store.clone(),
            clock: clock.clone(),
        })
        .unwrap();
        hands::follow(machine.clone(), store.clone());
        let mats = [MockMat::new(), MockMat::new()];
        let shown = mats::start(
            mats.iter().map(|m| m.clone() as _).collect(),
            mats::keep_in(store.clone()),
            clock.clone(),
        );
        let cubes = Cubes::start(Vec::new(), machine.clone(), store.clone());
        let duels = Duels::start(machine.clone(), store.clone(), cubes, shown);
        let b = Bench { hands: MockMachine::start(world, link), machine, store, duels, mats, clock };
        sleep(Duration::from_secs(2)).await;
        b.other_cube().await;
        b
    }

    async fn lid(&self, closed: bool) {
        self.hands.act(MockAction::Lid { closed }).unwrap();
        self.hands.act(MockAction::Lever { closed }).unwrap();
        match closed {
            true => ready(&self.machine).await,
            false => sleep(Duration::from_millis(1500)).await,
        }
    }

    async fn other_cube(&self) {
        self.lid(false).await;
        self.hands.act(MockAction::TakeCube).unwrap();
        self.hands.act(MockAction::PutCube { scrambled: true, up: None, front: None }).unwrap();
        sleep(Duration::from_millis(1500)).await;
        self.lid(true).await;
    }

    fn duel(&self) -> Duel {
        self.duels.now().expect("there is a duel")
    }

    async fn until(&self, phase: DuelPhase) -> Duel {
        let began = Instant::now();
        while self.duels.now().and_then(|d| d.phase) != Some(phase) {
            assert!(began.elapsed() < Duration::from_secs(300), "no {phase:?}: {:?}", self.duels.now());
            sleep(Duration::from_millis(5)).await;
        }
        self.duel()
    }

    /// Both cubes get the same scramble, and are out.
    async fn mixed(&self, players: Option<[&str; 2]>) -> String {
        let players = players.map(|names| names.map(String::from));
        self.duels.begin(DuelStart { players }).await.unwrap();
        assert_eq!(self.until(DuelPhase::Swap).await.scramble, None);
        let first = self.inside().await;
        self.other_cube().await;
        self.duels.swapped().await.unwrap();
        assert_eq!(self.until(DuelPhase::Ready).await.scramble, None, "nobody may see it yet");
        assert_eq!(self.inside().await, first, "both get the same");
        self.lid(false).await;
        self.hands.act(MockAction::TakeCube).unwrap();
        first
    }

    /// The cube in the machine, held the usual way.
    async fn inside(&self) -> String {
        // The mock tells how it is a moment later.
        sleep(Duration::from_millis(200)).await;
        let state = self.hands.state();
        let state = state.borrow();
        let way = Orientation::new(state.up, state.front).unwrap();
        way.unload(&state.cube.as_ref().unwrap().parse().unwrap()).to_string()
    }
}

/// Hands on, hands off, and on again after so long.
async fn solve_on(mat: Arc<MockMat>, waits: u64, takes: u64) {
    let hands = |on: bool| mat.act(&MockMatAction::Touch { hands: [on; 2] });
    mat.act(&MockMatAction::Reset);
    sleep(Duration::from_millis(300 + waits)).await;
    hands(true);
    sleep(Duration::from_millis(1000)).await;
    hands(false);
    sleep(Duration::from_millis(takes)).await;
    hands(true);
    sleep(Duration::from_millis(200)).await;
    hands(false);
}

#[tokio::test(start_paused = true)]
async fn ten_rounds_on_two_mats_without_a_time_on_the_wrong_side() {
    let seed = rand::rng().random();
    println!("seed {seed}");
    let mut rng = StdRng::seed_from_u64(seed);
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path()).await;
    b.mats.iter().for_each(|m| m.act(&MockMatAction::Plug { plugged: true }));
    // They may be of different makes.
    b.mats[1].act(&MockMatAction::Swap { to: MockMatKind::StartStop, thousandths: false });
    sleep(Duration::from_secs(1)).await;
    let mut wins = [0; 2];
    for round in 0..10 {
        b.mixed((round == 0).then_some(["Ada", "  "])).await;
        // Now and then nearly at the same moment, both at the start and at the end.
        let takes = [0, 1].map(|_| rng.random_range(2_000..9_000));
        let takes = if round % 3 == 0 { [takes[0], takes[0] + rng.random_range(0..60)] } else { takes };
        let waits = [0, 1].map(|_| rng.random_range(0..if round % 2 == 0 { 40 } else { 3000 }));
        tokio::join!(
            solve_on(b.mats[0].clone(), waits[0], takes[0]),
            solve_on(b.mats[1].clone(), waits[1], takes[1])
        );
        let duel = b.until(DuelPhase::Done).await;
        assert_eq!(duel.sides.each_ref().map(|s| s.player.as_str()), ["Ada", "Player 2"]);
        assert_eq!(duel.sides.each_ref().map(|s| s.clock.as_deref()), [Some("Mat 1"), Some("Mat 2")]);
        let ms = duel.sides.each_ref().map(|s| s.ms.unwrap());
        for (n, ms) in ms.iter().enumerate() {
            assert!(ms.abs_diff(takes[n] as u32) <= 20, "round {round}: {ms} ms instead of {}", takes[n]);
            assert_eq!(*ms, b.mats[n].look().ms);
        }
        let winner = match (ms[0] / 10).cmp(&(ms[1] / 10)) {
            std::cmp::Ordering::Less => Some(0),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(1),
        };
        if let Some(n) = winner {
            wins[usize::from(n)] += 1;
        }
        assert_eq!((duel.winner, duel.sides.each_ref().map(|s| s.wins)), (winner, wins));
        assert!(duel.scramble.is_some());
        b.other_cube().await;
    }
    // They are kept with their names, apart from anybody's own times.
    let mine = b.store.times(50).unwrap();
    assert_eq!((mine.solves, mine.sessions.len()), (0, 2));
    let duels = mine.sessions.iter().find(|s| s.name == "Duels").unwrap();
    assert_eq!(duels.solves, 20);
    b.store.choose_session(duels.id).unwrap();
    let all = b.store.times(50).unwrap().times;
    let ada = all.iter().filter(|t| t.player.as_deref() == Some("Ada")).count();
    assert_eq!((ada, all.len()), (10, 20));
    assert!(b.store.time(all[0].id).unwrap().unwrap().scramble.is_some());
    b.duels.leave();
    sleep(Duration::from_millis(10)).await;
    assert_eq!(b.duels.now(), None);
}

#[tokio::test(start_paused = true)]
async fn a_mat_and_the_page_measure_one_side_each() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path()).await;
    b.mats[1].act(&MockMatAction::Plug { plugged: true });
    sleep(Duration::from_secs(1)).await;
    b.mixed(None).await;
    // The first player taps on the page.
    b.duels.clock(ClockId::Page(0), PersonClock::Started { ago: Duration::ZERO });
    solve_on(b.mats[1].clone(), 0, 3000).await;
    assert!(b.duel().sides[0].running_ms.unwrap() > 4000 && b.duel().sides[1].clock.is_some());
    // A slip of the finger, and once more.
    b.duels.clock(ClockId::Page(0), PersonClock::Stopped);
    sleep(Duration::from_secs(4)).await;
    assert_eq!(b.duel().sides[0].running_ms, None);
    b.duels.clock(ClockId::Page(0), PersonClock::Started { ago: Duration::ZERO });
    sleep(Duration::from_millis(2500)).await;
    b.duels.clock(ClockId::Page(0), PersonClock::Stopped);
    let new = NewTime { clock: Some(ClockId::Page(0)), ..NewTime::new(TimeSource::Page, (b.clock)(), 2500) };
    b.store.add_time(&new).unwrap();
    let duel = b.until(DuelPhase::Done).await;
    assert_eq!((duel.winner, duel.sides[0].ms), (Some(0), Some(2500)));
    // Once a time is deleted, its round doesn't count.
    let id = b.store.hands().pair.as_ref().unwrap().sides[0].time.unwrap();
    b.store.keep_time(id, false).unwrap();
    sleep(Duration::from_millis(50)).await;
    assert_eq!(b.duel().sides[0].wins, 0);
}

#[tokio::test(start_paused = true)]
async fn other_runs_and_the_wrong_cube_do_no_harm() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path()).await;
    assert_eq!(b.duels.swapped().await.unwrap_err().code, "not_now");
    b.duels.begin(DuelStart::default()).await.unwrap();
    b.until(DuelPhase::Swap).await;
    // Nobody has changed the cube.
    b.duels.swapped().await.unwrap();
    sleep(Duration::from_secs(5)).await;
    let duel = b.until(DuelPhase::Swap).await;
    assert!(duel.note.unwrap().contains("first cube"));
    // Somebody solves it instead. The round is off, and the duel stays.
    b.machine.act(twist_api::Action::Solve).await.unwrap();
    sleep(Duration::from_secs(20)).await;
    assert_eq!((b.duel().phase, b.store.hands().pair.is_none()), (None, true));
    b.mixed(None).await;
}
