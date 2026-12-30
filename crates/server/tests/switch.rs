//! The mock's power switch and its Raspberry Pi: the machine's part of the program ends and begins with them, while
//! the server and whoever listens to it go on.

use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use tokio::sync::broadcast::Receiver;
use tokio::time::{Instant, sleep};
use twist_api::{
    Action, DuelStart, Event, MockAction, Outcome, RaceLevel, RacePhase, RaceStart, RunSummary, Stage,
};
use twist_cube::{Amount, Cube, Face, Turn};
use twist_machine::brains::{Planner, RealPlanner, RealReader};
use twist_machine::fakes::MemoryStore;
use twist_machine::store::Store;
use twist_machine::{Clock, Machine, Parts};
use twist_server::cubes::Cubes;
use twist_server::duel::Duels;
use twist_server::race::Races;
use twist_server::store::SqliteStore;
use twist_server::{hands, mats, mock};
use twist_sim::cameras::{self, MockCameras};
use twist_sim::machine::MockMachine;
use twist_sim::pi;
use twist_sim::pico::MockPico;
use twist_sim::world::{SharedWorld, World};
use twist_types::Tips;

static PLANNER: LazyLock<Arc<dyn Planner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

struct Bench {
    world: SharedWorld,
    pico: Arc<MockPico>,
    hands: Arc<MockMachine>,
    machine: Machine,
    store: Arc<SqliteStore>,
    races: Races,
    duels: Duels,
}

impl Bench {
    /// A scrambled cube is inside, and everything is closed.
    async fn new(folder: &Path) -> Self {
        let b = Bench::empty(folder, Tips::Claw).await;
        b.act(MockAction::PutCube { scrambled: true, up: None, front: None });
        sleep(Duration::from_millis(1500)).await;
        b.close(true).await;
        b
    }

    async fn empty(folder: &Path, tips: Tips) -> Self {
        let world = SharedWorld::default();
        world.lock().fit(tips);
        let store = Arc::new(SqliteStore::open(folder, "test").unwrap());
        {
            let ready = match tips {
                Tips::Claw => MemoryStore::calibrated(),
                Tips::Corner => MemoryStore::with_corner_tips(),
            };
            let mut ready = ready.memory();
            let data = ready.calibration.as_mut().unwrap();
            data.vision = cameras::calibration(tips);
            // As on a new machine, which goes by how the tips are drawn.
            data.set_mut(tips).slack = None;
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
        let shown = mats::start(Vec::new(), mats::keep_in(store.clone()), clock);
        let cubes = Cubes::start(Vec::new(), machine.clone(), store.clone());
        let races = Races::start(machine.clone(), store.clone());
        let duels = Duels::start(machine.clone(), store.clone(), cubes, shown);
        let pi = pi::start(world.clone());
        tokio::spawn(mock::live_by(pi, machine.clone(), store.clone(), races.clone(), duels.clone()));
        let hands = MockMachine::start(world.clone(), link.clone());
        let b = Bench { hands, pico: link, world, machine, store, races, duels };
        sleep(Duration::from_secs(2)).await;
        b
    }

    fn act(&self, action: MockAction) {
        self.hands.act(action).unwrap();
    }

    async fn close(&self, closed: bool) {
        self.act(MockAction::Lever { closed });
        self.act(MockAction::Lid { closed });
        if closed {
            self.until("ready", |b| b.why().is_none()).await;
        }
        sleep(Duration::from_millis(1500)).await;
    }

    fn why(&self) -> Option<String> {
        self.machine.snapshot().machine.blocked.map(|p| p.code)
    }

    async fn until(&self, what: &str, done: impl Fn(&Self) -> bool) {
        let began = Instant::now();
        while !done(self) {
            assert!(began.elapsed() < Duration::from_secs(60), "never {what}: {:?}", self.why());
            sleep(Duration::from_millis(5)).await;
        }
    }

    /// Until a run turns.
    async fn turns(&self) {
        let turning = |b: &Self| b.machine.snapshot().run.is_some_and(|r| r.stage == Stage::Turn);
        self.until("turning", turning).await;
        // With the 5 ms for which the mock's Pico outlasts the switch, the motors stop after 300 ms of turning.
        sleep(Duration::from_millis(295)).await;
    }

    async fn power(&self, on: bool) {
        self.act(MockAction::Power { on });
        sleep(Duration::from_millis(100)).await;
    }

    /// Off for long enough that the drivers forget, and on again until the program runs.
    async fn off_and_on(&self) {
        let before = self.machine.restarts();
        self.power(false).await;
        sleep(Duration::from_secs(20)).await;
        self.power(true).await;
        self.until("back", |b| b.machine.restarts() > before).await;
    }
}

async fn ended(events: &mut Receiver<Event>) -> RunSummary {
    loop {
        if let Event::RunEnded(run) = events.recv().await.unwrap() {
            return run;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_machine_goes_with_the_power_and_begins_anew_with_it() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path()).await;
    // Whoever follows the machine hears of everything, before and after.
    let mut events = b.machine.subscribe().1;
    b.machine.act(Action::Solve).await.unwrap();
    b.turns().await;
    b.power(false).await;
    let run = ended(&mut events).await;
    assert_eq!((run.outcome, run.problem.unwrap().code.as_str()), (Outcome::Failed, "interrupted"));
    let now = b.machine.snapshot();
    assert!(now.run.is_none() && now.cube.is_none() && now.orientation.is_none());
    assert_eq!(b.machine.act(Action::Solve).await.unwrap_err().code, "switched_off");

    sleep(Duration::from_secs(20)).await;
    b.power(true).await;
    assert_eq!(b.machine.act(Action::Solve).await.unwrap_err().code, "starting");
    b.until("back", |b| b.machine.restarts() == 1).await;
    assert_eq!(b.machine.snapshot().last_run.unwrap().problem.unwrap().code, "interrupted");
    // It knows the cube again, whatever was done of the run, and nobody has to open anything.
    b.until("ready", |b| b.why().is_none()).await;
    b.machine.act(Action::Solve).await.unwrap();
    assert_eq!(ended(&mut events).await.outcome, Outcome::Done);
    assert!(b.world.lock().cube.unwrap().is_solved());
}

/// The motor supply hasn't emptied by then, but the drivers were reset with the loop's 5 V.
#[tokio::test(start_paused = true)]
async fn after_a_short_time_without_power_nobody_has_to_open_anything() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path()).await;
    let mut events = b.machine.subscribe().1;
    b.machine.act(Action::Solve).await.unwrap();
    b.turns().await;
    b.power(false).await;
    ended(&mut events).await;
    sleep(Duration::from_secs(3)).await;
    b.power(true).await;
    b.until("back", |b| b.machine.restarts() == 1).await;
    b.until("ready", |b| b.why().is_none()).await;
    b.machine.act(Action::Solve).await.unwrap();
    assert_eq!(ended(&mut events).await.outcome, Outcome::Done);
}

/// Nothing was turning, so the cube is the one from before, and nobody has to open anything.
#[tokio::test(start_paused = true)]
async fn a_machine_that_was_at_rest_is_ready_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path()).await;
    b.off_and_on().await;
    b.until("ready", |b| b.why().is_none()).await;
    let mut events = b.machine.subscribe().1;
    b.machine.act(Action::Solve).await.unwrap();
    assert_eq!(ended(&mut events).await.outcome, Outcome::Done);
    assert!(b.world.lock().cube.unwrap().is_solved());
}

/// The program is told to end, so it stops the run and stores what it knows. The motors keep their power.
#[tokio::test(start_paused = true)]
async fn a_restart_of_the_pi_ends_a_run_tidily() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path()).await;
    let mut events = b.machine.subscribe().1;
    b.machine.act(Action::Solve).await.unwrap();
    b.turns().await;
    b.act(MockAction::RestartPi);
    let run = ended(&mut events).await;
    assert_eq!(run.outcome, Outcome::Stopped);
    b.until("starting", |b| b.why().as_deref() == Some("starting")).await;
    b.until("back", |b| b.machine.restarts() == 1).await;
    let stored = b.store.load().unwrap().last_run.unwrap();
    assert_eq!((stored.id, stored.outcome), (run.id, Outcome::Stopped));

    b.act(MockAction::ShutDownPi);
    b.until("off", |b| b.why().as_deref() == Some("shut_down")).await;
}

/// As with a real start, only a race whose machine part is over goes on.
#[tokio::test(start_paused = true)]
async fn races_and_duels_go_with_the_power() {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::new(folder.path()).await;
    let players = ["Ann".to_string(), "Ben".to_string()];
    b.duels.begin(DuelStart { players: Some(players) }).await.unwrap();
    b.turns().await;
    b.off_and_on().await;
    assert!(b.duels.now().is_none());
    b.close(false).await;
    b.close(true).await;

    let race = || b.races.now().now;
    let start = || RaceStart { level: RaceLevel::Full, two_cubes: false };
    b.races.race(start()).await.unwrap();
    b.turns().await;
    b.off_and_on().await;
    assert!(race().is_none(), "the machine wasn't done");
    b.close(false).await;
    b.close(true).await;

    b.races.race(start()).await.unwrap();
    b.until("your turn", |b| b.races.now().now.is_some_and(|r| r.phase == RacePhase::Ready)).await;
    let before = race().unwrap();
    b.off_and_on().await;
    sleep(Duration::from_millis(500)).await;
    let now = race().expect("the race goes on");
    assert_eq!((now.phase, now.scramble, now.rival_ms), (RacePhase::Ready, before.scramble, before.rival_ms));
}

/// What came of a power cut.
struct After {
    /// The motors were on when it came.
    turning: bool,
    /// What the machine asks for once it's back, or when the cube is to be solved.
    asks: Option<String>,
    /// The world as the cut left it.
    left: World,
    /// What was stored.
    known: String,
}

fn scrambled(rng: &mut StdRng) -> Cube {
    let amounts = [Amount::Cw, Amount::Half, Amount::Ccw];
    Cube::solved().turned(
        (0..60).map(|_| Turn::new(Face::ALL[rng.random_range(0..6)], amounts[rng.random_range(0..3)])),
    )
}

/// When the power goes.
#[derive(Clone, Copy, Debug)]
enum Cut {
    /// So long after the motors went on.
    After(Duration),
    /// As soon as this side has turned by between so many degrees and so many.
    Between(Face, f32, f32),
}

/// Does this to a cube that lies this way, cuts the power, and has the cube solved afterwards.
async fn cut(tips: Tips, cube: Cube, (up, front): (Face, Face), action: Action, when: Cut) -> After {
    let folder = tempfile::tempdir().unwrap();
    let b = Bench::empty(folder.path(), tips).await;
    {
        let mut w = b.world.lock();
        w.cube = Some(cube);
        (w.up, w.front) = (up, front);
    }
    sleep(Duration::from_millis(1500)).await;
    b.close(true).await;
    let on = || b.pico.status().is_some_and(|s| s.motors_on);
    let mut events = b.machine.subscribe().1;
    b.machine.act(action).await.unwrap();
    b.until("moving", |_| on()).await;
    match when {
        Cut::After(time) => sleep(time).await,
        Cut::Between(side, from, to) => {
            while !(from..to).contains(&b.world.lock().turning[side.motor()]) {
                assert!(on(), "{side:?} was never between {from}° and {to}°");
                sleep(Duration::from_millis(1)).await;
            }
        }
    }
    let turning = on();
    b.power(false).await;
    let left = b.world.snapshot();
    sleep(Duration::from_secs(20)).await;
    let known = format!("{:?}", b.store.load().unwrap().cube);
    b.power(true).await;
    b.until("back", |b| b.machine.restarts() == 1).await;
    b.until("settled", |b| !matches!(b.why().as_deref(), Some("starting" | "looking"))).await;
    sleep(Duration::from_secs(5)).await;
    let mut asks = b.why();
    if asks.is_none() {
        while events.try_recv().is_ok() {}
        b.machine.act(Action::Solve).await.unwrap();
        let run = ended(&mut events).await;
        asks = run.problem.map(|p| p.code);
        assert_eq!(run.outcome == Outcome::Done, b.world.lock().cube.unwrap().is_solved());
        assert!(run.outcome == Outcome::Done || asks.is_some());
    }
    After { turning, asks, left, known }
}

/// Just off square, the corners of a side begin to cover the stickers beside it. Near the middle of a turn they hide
/// the most lines. And a corner tip that is almost 20° off can look like a claw. With these cubes that matters.
#[tokio::test(start_paused = true)]
async fn a_power_cut_at_a_bad_angle_leaves_nothing_to_do() {
    use Face::{F, L, R, U};
    for (tips, cube, way, text, side, from, to) in [
        (Tips::Claw, "LUFFUBULFLDLFRLFFBBDULFRUFDRLRRDUURRDDRBLBBBFDRBUBUDDL", (U, F), "U2", U, 80.0, 81.5),
        (Tips::Claw, "LRRDUFUUFDUBDRBUBDFRLDFLFUFRLRLDRLUBBFLLLRBFDUFUDBBRBD", (U, F), "L2", L, 46.0, 48.0),
        (
            Tips::Corner,
            "BBRUUFUUBLLULRFRRFLLDUFDDBBFDUFDDUULDBBLLRLRRFRRDBBDFF",
            (L, U),
            "R'",
            R,
            -67.0,
            -66.0,
        ),
    ] {
        let (action, when) = (Action::Turns { text: text.into() }, Cut::Between(side, from, to));
        let it = cut(tips, cube.parse().unwrap(), way, action, when).await;
        println!("{text}, {when:?}: {:.1?}", it.left.turning);
        assert_eq!(it.asks, None, "{tips:?}, {text}, {when:?}");
    }
}

/// `CUTS` in all, shared by `PARTS` programs that each have their own `PART`. `SEED` repeats a round, `TIPS=corner`
/// takes those, and `FROM` and `TO` choose other milliseconds after the motors went on.
#[tokio::test(start_paused = true)]
#[ignore = "takes minutes: cargo test -p twist-server --test switch -- --ignored --nocapture random_moment"]
async fn a_power_cut_at_a_random_moment_leaves_nothing_to_do() {
    let from_env =
        |name: &str, usual: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(usual);
    let (tips, lasts) = match std::env::var("TIPS").as_deref() {
        Ok("corner") => (Tips::Corner, 26_000),
        _ => (Tips::Claw, 4000),
    };
    let seed = from_env("SEED", rand::rng().random_range(0..1_000_000));
    let ways: Vec<_> = twist_vision::orientation::all().collect();
    let (mut asked, mut seen, mut over) = (0, 0, 0);
    for n in (from_env("PART", 0)..from_env("CUTS", 40)).step_by(from_env("PARTS", 1) as usize) {
        let rng = &mut StdRng::seed_from_u64(seed.wrapping_mul(1_000_003).wrapping_add(n));
        let (cube, way) = (scrambled(rng), ways[rng.random_range(0..ways.len())]);
        let after = Duration::from_millis(rng.random_range(from_env("FROM", 0)..from_env("TO", lasts)));
        let it = cut(tips, cube, way, Action::Solve, Cut::After(after)).await;
        over += u32::from(!it.turning);
        seen += 1;
        if let Some(why) = it.asks {
            asked += 1;
            println!(
                "cut {n}, {tips:?}, lying {way:?}, after {after:?}: {why}, sides at {:.1?}",
                it.left.turning
            );
            println!("  {} instead of {}", it.left.cube.unwrap(), it.known);
        }
    }
    println!(
        "seed {seed}, {tips:?}: {asked} of {seen} cuts left something to do, {over} came after the last turn"
    );
    assert_eq!(asked, 0);
}
