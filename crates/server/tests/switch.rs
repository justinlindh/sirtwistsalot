//! The mock's power switch and its Raspberry Pi: the machine's part of the program ends and begins with them, while
//! the server and whoever listens to it go on.

use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use tokio::sync::broadcast::Receiver;
use tokio::time::{Instant, sleep};
use twist_api::{
    Action, DuelStart, Event, MockAction, Outcome, RaceLevel, RacePhase, RaceStart, RunSummary, Stage,
};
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
use twist_sim::world::SharedWorld;
use twist_types::Tips;

static PLANNER: LazyLock<Arc<dyn Planner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

struct Bench {
    world: SharedWorld,
    hands: Arc<MockMachine>,
    machine: Machine,
    store: Arc<SqliteStore>,
    races: Races,
    duels: Duels,
}

impl Bench {
    /// A scrambled cube is inside, and everything is closed.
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
        let shown = mats::start(Vec::new(), mats::keep_in(store.clone()), clock);
        let cubes = Cubes::start(Vec::new(), machine.clone(), store.clone());
        let races = Races::start(machine.clone(), store.clone());
        let duels = Duels::start(machine.clone(), store.clone(), cubes, shown);
        let pi = pi::start(world.clone());
        tokio::spawn(mock::live_by(pi, machine.clone(), store.clone(), races.clone(), duels.clone()));
        let b = Bench { hands: MockMachine::start(world.clone(), link), world, machine, store, races, duels };
        sleep(Duration::from_secs(2)).await;
        b.act(MockAction::PutCube { scrambled: true, up: None, front: None });
        sleep(Duration::from_millis(1500)).await;
        b.close(true).await;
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
        sleep(Duration::from_millis(300)).await;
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

/// The motor drivers haven't surely forgotten where they were. Only the lid resets them, and that is enough.
#[tokio::test(start_paused = true)]
async fn after_a_short_time_without_power_the_lid_is_opened_once() {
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
    sleep(Duration::from_secs(1)).await;
    let why = b.machine.snapshot().machine.blocked.unwrap();
    println!("{} {}", why.message, why.fix.unwrap());
    assert_eq!(why.code, "off_briefly");
    // The lever stays where it is.
    b.act(MockAction::Lid { closed: false });
    sleep(Duration::from_secs(1)).await;
    b.act(MockAction::Lid { closed: true });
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
