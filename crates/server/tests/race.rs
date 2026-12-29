//! Races on the mock machine, through its pictures, with the real vision code, solver and database. The clocks
//! are simulated.

use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use tokio::time::{Instant, sleep};
use twist_api::{
    Action, BeatStart, Event, Mat, MatPhase, MockAction, Outcome, PlayHow, Race, RaceLevel, RaceNow,
    RacePhase, RaceStart, Rival, Time, TimeSource,
};
use twist_cube::{Cube, notation};
use twist_machine::brains::{Planner, RealPlanner, RealReader};
use twist_machine::calibration::Slack;
use twist_machine::fakes::MemoryStore;
use twist_machine::store::Store;
use twist_machine::{Clock, Machine, Parts};
use twist_server::famous::{Famous, mock};
use twist_server::hands;
use twist_server::play;
use twist_server::race::{PersonClock, Races};
use twist_server::store::SqliteStore;
use twist_server::store::times::NewTime;
use twist_sim::cameras::{self, MockCameras};
use twist_sim::machine::MockMachine;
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
    world: SharedWorld,
    hands: Arc<MockMachine>,
    machine: Machine,
    store: Arc<SqliteStore>,
    races: Races,
    clock: Clock,
    /// When the first tip moved since this was last emptied.
    turned: Arc<Mutex<Option<Instant>>>,
}

fn clock(from: i64) -> Clock {
    let began = Instant::now();
    Arc::new(move || from + began.elapsed().as_millis() as i64)
}

impl Bench {
    async fn new(folder: &Path, tips: Tips) -> Bench {
        let world = SharedWorld::default();
        world.lock().fit(tips);
        let b = Bench::at(folder, tips, world, 1_700_000_000_000).await;
        b.other_cube().await;
        b
    }

    /// With the program started at this time of day, on the machine as it is.
    async fn at(folder: &Path, tips: Tips, world: SharedWorld, time: i64) -> Bench {
        let store = Arc::new(SqliteStore::open(folder, "test").unwrap());
        if store.load().unwrap().calibration.is_none() {
            let ready = match tips {
                Tips::Claw => MemoryStore::calibrated(),
                Tips::Corner => MemoryStore::with_corner_tips(),
            };
            let mut ready = ready.memory();
            let data = ready.calibration.as_mut().unwrap();
            data.vision = cameras::calibration(tips);
            data.set_mut(tips).slack = Some(match tips {
                Tips::Claw => Slack { overshoot_deg: 3.5, return_deg: 3.5 },
                Tips::Corner => Slack { overshoot_deg: 7.5, return_deg: 13.0 },
            });
            store.save_calibration(data, 1).unwrap();
            store.save_settings(&ready.settings[0], 1, &[]).unwrap();
        }
        let link = MockPico::start(world.clone());
        let clock = clock(time);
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
        let races = Races::start(machine.clone(), store.clone());
        let turned = Arc::new(Mutex::new(None));
        tokio::spawn(watch(world.clone(), turned.clone()));
        let b = Bench {
            hands: MockMachine::start(world.clone(), link),
            world,
            machine,
            store,
            races,
            clock,
            turned,
        };
        sleep(Duration::from_secs(2)).await;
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

    /// Takes out whatever is inside, puts in another scrambled cube and closes up.
    async fn other_cube(&self) {
        self.lid(false).await;
        self.hands.act(MockAction::TakeCube).unwrap();
        self.hands.act(MockAction::PutCube { scrambled: true, up: None, front: None }).unwrap();
        // The machine sees which way round it lies.
        sleep(Duration::from_millis(1500)).await;
        self.lid(true).await;
    }

    async fn race(&self, level: RaceLevel, two_cubes: bool) {
        self.races.race(RaceStart { level, two_cubes }).await.unwrap();
    }

    fn now(&self) -> RaceNow {
        self.races.now().now.expect("there is a race")
    }

    fn phase(&self) -> Option<RacePhase> {
        self.races.now().now.map(|r| r.phase)
    }

    async fn until(&self, phase: RacePhase) -> RaceNow {
        let began = Instant::now();
        while self.phase() != Some(phase) {
            assert!(began.elapsed() < Duration::from_secs(1000), "no {phase:?} but {:?}", self.phase());
            sleep(Duration::from_millis(5)).await;
        }
        self.now()
    }

    /// Until the race with two cubes waits for the person.
    async fn both_ready(&self, level: RaceLevel) -> RaceNow {
        self.race(level, true).await;
        self.until(RacePhase::Swap).await;
        self.other_cube().await;
        self.races.swapped().await.unwrap();
        self.until(RacePhase::Ready).await
    }

    /// Solves a cube by hand in this time, with a clock that says when it starts and stops.
    async fn solve(&self, source: TimeSource, ms: u32) -> Time {
        self.races.clock(source, START);
        sleep(Duration::from_millis(ms.into())).await;
        self.races.clock(source, PersonClock::Stopped);
        self.time(source, ms).await
    }

    /// As a clock that only says how long it took.
    async fn time(&self, source: TimeSource, ms: u32) -> Time {
        let (store, new) = (self.store.clone(), NewTime::new(source, (self.clock)(), ms));
        let time = tokio::task::spawn_blocking(move || store.add_time(&new)).await.unwrap().unwrap();
        sleep(Duration::from_millis(50)).await;
        time
    }

    /// The session has an average of this.
    async fn knows(&self, ms: u32) {
        for n in 0..5 {
            self.store.add_time(&NewTime::new(TimeSource::Typed, n * 100_000, ms)).unwrap();
        }
        sleep(Duration::from_millis(100)).await;
    }

    fn cube(&self) -> Cube {
        self.world.lock().cube.unwrap()
    }

    async fn nothing_moves(&self, time: Duration) {
        let before = self.cube();
        sleep(time).await;
        assert_eq!(self.cube(), before);
    }

    fn even(&self) -> u32 {
        self.races.now().levels.iter().find(|l| l.level == RaceLevel::Even).unwrap().ms
    }
}

async fn watch(world: SharedWorld, turned: Arc<Mutex<Option<Instant>>>) {
    loop {
        let moves = {
            let w = world.lock();
            (0..6).any(|i| (w.turning[i] + w.tip_error[i]).abs() > 0.5)
        };
        if moves {
            turned.lock().unwrap().get_or_insert(Instant::now());
        }
        sleep(Duration::from_millis(1)).await;
    }
}

/// The wait after the last turn, at the speed Careful.
const SETTLE: Duration = Duration::from_millis(60);
const START: PersonClock = PersonClock::Started { ago: Duration::ZERO };

fn folder() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[tokio::test(start_paused = true)]
async fn on_one_cube_the_machine_goes_first_and_the_person_gets_the_same_scramble() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    let before: Race = b.races.now();
    assert!(!before.knows_you && before.won.is_empty() && before.now.is_none());
    assert_eq!(before.levels.iter().map(|l| l.ms).collect::<Vec<_>>()[..3], [60_000, 72_000, 48_000]);

    b.race(RaceLevel::Even, false).await;
    assert_eq!(b.phase(), Some(RacePhase::Scramble));
    b.until(RacePhase::Machine).await;
    let scramble = b.world.lock().cube;
    let ready = b.until(RacePhase::Ready).await;
    assert_eq!(b.world.lock().cube, scramble, "the same scramble");
    assert_eq!((ready.rival_ms, ready.limited), (60_000, false));
    let runs = b.store.runs(None, None, 10).unwrap().runs;
    let solve = runs.iter().find(|r| matches!(r.action, Action::SolveIn { .. })).unwrap();
    assert!(solve.times.clock.unwrap().ms.abs_diff(60_000) <= 50);
    assert_eq!(b.store.statistics().unwrap().solves, 0, "it's no best time of the machine's");

    // Any clock will do, also one that only hands in its time, like the touchscreen's.
    b.lid(false).await;
    sleep(Duration::from_secs(9)).await;
    let time = b.time(TimeSource::Touchscreen, 8_210).await;
    let done = b.until(RacePhase::Done).await;
    let result = done.result.unwrap();
    assert_eq!((result.ms, result.won, result.even_ms), (8_210, Some(true), Some(8_210)));
    assert_eq!((time.machine_ms, time.scramble), (Some(60_000), ready.scramble));
    let after = b.races.now();
    assert!(after.knows_you && after.won == [true] && b.even() == 8_200);

    // Deleting the time undoes the race, which waits again.
    b.store.keep_time(time.id, false).unwrap();
    b.until(RacePhase::Ready).await;
    assert_eq!((b.even(), b.races.now().won), (60_000, vec![]));
    b.store.keep_time(time.id, true).unwrap();
    b.until(RacePhase::Done).await;
    assert_eq!((b.even(), b.races.now().won), (8_200, vec![true]));
}

#[tokio::test(start_paused = true)]
async fn the_machines_part_can_be_skipped() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    // While it solves, and while it still scrambles.
    for phase in [RacePhase::Machine, RacePhase::Scramble] {
        b.race(RaceLevel::Easy, false).await;
        b.until(phase).await;
        sleep(Duration::from_millis(900)).await;
        let asked = Instant::now();
        b.races.skip().await.unwrap();
        let ready = b.until(RacePhase::Ready).await;
        assert!(asked.elapsed() < Duration::from_secs(12), "{:?}", asked.elapsed());
        assert_eq!(ready.rival_ms, 72_000, "its time stays the one to beat");
        assert!(b.machine.snapshot().machine.blocked.is_none());
        let way =
            twist_machine::orientation::Orientation::from_api(b.machine.snapshot().orientation.unwrap());
        let turns = notation::parse(&ready.scramble.unwrap()).unwrap().turns;
        assert_eq!(b.cube(), way.unwrap().load(&Cube::solved().turned(turns)));
    }
}

#[tokio::test(start_paused = true)]
async fn with_two_cubes_the_machine_starts_with_the_persons_clock() {
    for (tips, source) in [
        (Tips::Claw, TimeSource::Mat),
        (Tips::Claw, TimeSource::SmartCube),
        (Tips::Corner, TimeSource::Page),
        (Tips::Corner, TimeSource::Touchscreen),
    ] {
        let folder = folder();
        let b = Bench::new(folder.path(), tips).await;
        let ready = b.both_ready(RaceLevel::Even).await;
        assert_eq!((ready.rival_ms, ready.limited), (60_000, false), "{ready:?}");
        b.nothing_moves(Duration::from_secs(120)).await;

        b.turned.lock().unwrap().take();
        let (events, began) = (b.machine.subscribe().1, Instant::now());
        b.races.clock(source, START);
        // Another clock for the same solve changes nothing.
        b.races.clock(TimeSource::SmartCube, START);
        sleep(Duration::from_secs(1)).await;
        let first = b.turned.lock().unwrap().expect("a tip moves") - began;
        println!("{tips:?} with {source:?}: the first tip moves after {first:?}");
        assert!(first <= Duration::from_millis(150), "{first:?}");
        assert!(b.now().clock_ms.unwrap().abs_diff(1000) < 10 && b.now().phase == RacePhase::Going);

        // The machine is done before the person is, exactly in its time.
        let mut events = events;
        while !matches!(events.recv().await.unwrap(), Event::Run(run) if run.stage == twist_api::Stage::Check)
        {
        }
        let took = began.elapsed();
        assert!(took.abs_diff(Duration::from_secs(60)) < Duration::from_millis(200), "{took:?}");
        sleep(Duration::from_secs(5)).await;
        assert!(b.cube().is_solved());
        b.races.clock(source, PersonClock::Stopped);
        let time = b.time(source, 66_000).await;
        let result = b.until(RacePhase::Done).await.result.unwrap();
        assert_eq!((result.ms, result.won), (66_000, Some(false)));
        assert_eq!((time.machine_ms, time.scramble), (Some(60_000), ready.scramble));
    }
}

#[tokio::test(start_paused = true)]
async fn a_mat_starts_and_stops_a_race_by_itself() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    let (tell, mats) = tokio::sync::watch::channel(Vec::new());
    b.races.listen_to_mats(mats);
    let mat = |phase, ms| vec![Mat { jack: 1, phase, ms, thousandths: true }];
    b.both_ready(RaceLevel::Even).await;
    // Hands on the mat are no start.
    for phase in [MatPhase::Reset, MatPhase::Hands, MatPhase::Ready] {
        tell.send_replace(mat(phase, 0));
        b.nothing_moves(Duration::from_secs(2)).await;
    }
    // The first frame that shows the clock running comes a moment after the hands have left, and takes 83 ms.
    let began = Instant::now() - Duration::from_millis(112 + 83);
    let mut events = b.machine.subscribe().1;
    for ms in (112..9_000).step_by(112) {
        tell.send_replace(mat(MatPhase::Running, ms));
        sleep(Duration::from_millis(112)).await;
        assert_eq!(b.phase(), Some(RacePhase::Going));
        assert!(b.now().clock_ms.unwrap().abs_diff(began.elapsed().as_millis() as u32) <= 1);
    }
    // The machine's time counts from the hands as well.
    while !matches!(events.recv().await.unwrap(), Event::Run(run) if run.stage == twist_api::Stage::Check) {}
    let took = began.elapsed() - SETTLE;
    println!("the machine is done {took:?} after the hands have left the mat");
    assert!(took.abs_diff(Duration::from_secs(60)) <= Duration::from_millis(50), "{took:?}");
    tell.send_replace(mat(MatPhase::Stopped, 61_000));
    b.time(TimeSource::Mat, 61_000).await;
    assert_eq!(b.until(RacePhase::Done).await.result.unwrap().won, Some(false));

    b.both_ready(RaceLevel::Even).await;
    tell.send_replace(mat(MatPhase::Reset, 0));
    tell.send_replace(mat(MatPhase::Running, 112));
    sleep(Duration::from_secs(9)).await;
    tell.send_replace(mat(MatPhase::Stopped, 9_000));
    b.time(TimeSource::Mat, 9_000).await;
    let result = b.until(RacePhase::Done).await.result.unwrap();
    assert_eq!((result.ms, result.won), (9_000, Some(true)));
    // The machine is still at it, but nobody has to wait for that. A new race waits for the next start, whatever
    // the display still shows.
    assert!(b.machine.snapshot().run.is_some());
    b.both_ready(RaceLevel::Easy).await;
    tell.send_replace(mat(MatPhase::Reset, 0));
    b.nothing_moves(Duration::from_secs(5)).await;
    assert_eq!(b.phase(), Some(RacePhase::Ready));
}

#[tokio::test(start_paused = true)]
async fn once_the_person_is_done_the_machine_hurries() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    b.both_ready(RaceLevel::Even).await;
    b.solve(TimeSource::Mat, 14_000).await;
    let result = b.until(RacePhase::Done).await.result.unwrap();
    assert_eq!((result.won, result.even_ms), (Some(true), Some(14_000)));
    sleep(Duration::from_secs(6)).await;
    assert!(b.cube().is_solved() && b.machine.snapshot().run.is_none());
    // So the next one can begin at once.
    b.race(RaceLevel::Even, false).await;
    assert_eq!(b.until(RacePhase::Machine).await.rival_ms, 14_000);
}

#[tokio::test(start_paused = true)]
async fn with_the_lid_open_the_person_is_alone() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    b.both_ready(RaceLevel::Even).await;
    b.lid(false).await;
    let now = b.now();
    assert_eq!(now.phase, RacePhase::Swap);
    assert!(now.note.unwrap().contains("open"));
    let time = b.solve(TimeSource::Mat, 4_000).await;
    let done = b.until(RacePhase::Done).await;
    let result = done.result.unwrap();
    assert_eq!((result.ms, result.won, result.even_ms), (4_000, None, None));
    assert!(done.note.unwrap().contains("alone"));
    assert_eq!(time.machine_ms, None);
    assert!(time.scramble.is_some(), "the time is kept like any other");
    assert!(b.races.now().won.is_empty());
}

#[tokio::test(start_paused = true)]
async fn closing_the_lid_again_moves_nothing_until_somebody_asks() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    b.both_ready(RaceLevel::Even).await;
    b.lid(false).await;
    b.lid(true).await;
    b.races.clock(TimeSource::Mat, START);
    b.nothing_moves(Duration::from_secs(30)).await;
    assert_eq!(b.phase(), Some(RacePhase::Going));

    // A new race with the other cube works as before.
    let folder = self::folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    b.both_ready(RaceLevel::Even).await;
    b.lid(false).await;
    b.lid(true).await;
    b.races.swapped().await.unwrap();
    b.until(RacePhase::Ready).await;
}

/// A smart cube asks at its first turn which scramble it had. It can come at any moment after the swap.
#[tokio::test(start_paused = true)]
async fn the_persons_scramble_is_known_at_every_moment_of_the_swap() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    b.race(RaceLevel::Even, true).await;
    let scramble = b.until(RacePhase::Swap).await.scramble;
    b.other_cube().await;
    let races = b.races.clone();
    let swap = tokio::spawn(async move { races.swapped().await });
    while b.phase() != Some(RacePhase::Ready) {
        assert_eq!(
            b.store.in_hand((b.clock)()).and_then(|h| h.given.scramble),
            scramble,
            "in {:?}",
            b.phase()
        );
        // Every task gets one step.
        tokio::task::yield_now().await;
        if swap.is_finished() {
            sleep(Duration::from_millis(5)).await;
        }
    }
    swap.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn the_wrong_cube_is_noticed() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    b.race(RaceLevel::Even, true).await;
    b.until(RacePhase::Swap).await;
    sleep(Duration::from_secs(1)).await;
    // Nobody has opened the machine.
    assert_eq!(b.races.swapped().await.unwrap_err().code, "same_cube");
    // Somebody has, but the scrambled cube is still in it.
    b.lid(false).await;
    b.lid(true).await;
    if b.races.swapped().await.is_ok() {
        sleep(Duration::from_secs(5)).await;
        let now = b.now();
        assert_eq!(now.phase, RacePhase::Swap);
        assert!(now.note.unwrap().contains("yours"));
    }
    b.other_cube().await;
    b.races.swapped().await.unwrap();
    b.until(RacePhase::Ready).await;
}

#[tokio::test(start_paused = true)]
async fn after_ten_minutes_the_machine_waits_no_more() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    b.both_ready(RaceLevel::Even).await;
    b.nothing_moves(Duration::from_secs(605)).await;
    let now = b.now();
    assert_eq!(now.phase, RacePhase::Swap);
    assert!(now.note.is_some());
    b.races.clock(TimeSource::Mat, START);
    b.nothing_moves(Duration::from_secs(60)).await;
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_the_race_at_any_moment() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    use RacePhase::*;
    for (two_cubes, phase) in
        [(false, Scramble), (false, Machine), (false, Again), (true, Other), (true, Going)]
    {
        b.race(RaceLevel::Even, two_cubes).await;
        if two_cubes {
            b.until(Swap).await;
            b.other_cube().await;
            b.races.swapped().await.unwrap();
        }
        if phase == Going {
            b.until(Ready).await;
            b.races.clock(TimeSource::Mat, START);
        }
        b.until(phase).await;
        sleep(Duration::from_millis(700)).await;
        b.machine.stop().await;
        sleep(Duration::from_millis(200)).await;
        if phase == Going {
            // The person's clock runs on, without the machine.
            assert_eq!(b.phase(), Some(Going));
            assert!(b.now().note.unwrap().contains("alone"));
            b.races.clock(TimeSource::Mat, PersonClock::Stopped);
            sleep(Duration::from_secs(4)).await;
        }
        assert_eq!(b.phase(), None, "{phase:?}");
        b.nothing_moves(Duration::from_secs(20)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn any_other_run_ends_a_race_that_waits() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    b.both_ready(RaceLevel::Even).await;
    // One press of Start solves, race or not.
    b.hands.act(MockAction::Start { pressed: true }).unwrap();
    sleep(Duration::from_millis(100)).await;
    b.hands.act(MockAction::Start { pressed: false }).unwrap();
    sleep(Duration::from_secs(12)).await;
    assert!(b.cube().is_solved());
    assert_eq!(b.phase(), None);
}

#[tokio::test(start_paused = true)]
async fn a_slip_of_the_finger_leaves_one_cube_races_waiting() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    b.knows(10_000).await;
    b.race(RaceLevel::Hard, false).await;
    b.until(RacePhase::Ready).await;
    b.lid(false).await;
    b.races.clock(TimeSource::Mat, START);
    sleep(Duration::from_millis(300)).await;
    assert_eq!(b.phase(), Some(RacePhase::Going));
    b.races.clock(TimeSource::Mat, PersonClock::Stopped);
    sleep(Duration::from_secs(4)).await;
    assert_eq!(b.phase(), Some(RacePhase::Ready));
    b.solve(TimeSource::Mat, 9_000).await;
    let result = b.until(RacePhase::Done).await.result.unwrap();
    assert_eq!((result.won, result.even_ms), (Some(false), None), "only Even moves Even");
    assert_eq!(b.races.now().won, [false]);
}

#[tokio::test(start_paused = true)]
async fn a_limited_machine_says_its_real_time() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Corner).await;
    b.knows(9_000).await;
    let full = b.races.now().levels[3].ms;
    assert!((15_000..35_000).contains(&full), "{full}");
    assert!(b.races.now().levels.iter().all(|l| l.ms == full));
    let ready = b.both_ready(RaceLevel::Even).await;
    assert!(ready.limited && ready.rival_ms.abs_diff(full) < 5_000, "{ready:?}");
    // Even stays with the person, not with these tips.
    b.solve(TimeSource::Mat, 8_900).await;
    let result = b.until(RacePhase::Done).await.result.unwrap();
    assert_eq!((result.won, result.even_ms), (Some(true), Some(8_640)));
}

#[tokio::test(start_paused = true)]
async fn somebodys_solve_can_be_beaten() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    let start = BeatStart { name: "Ada".into(), scramble: "R U F2 D'".into(), ms: 5_340 };
    b.races.beat(start).await.unwrap();
    let ready = b.until(RacePhase::Ready).await;
    assert!(matches!(&ready.against, Rival::Solve { name } if name == "Ada"));
    b.lid(false).await;
    let time = b.solve(TimeSource::SmartCube, 5_330).await;
    let result = b.until(RacePhase::Done).await.result.unwrap();
    assert_eq!((result.won, result.even_ms), (Some(true), None));
    assert_eq!((time.scramble.as_deref(), time.machine_ms), (Some("R U F2 D'"), None));
    assert!(b.races.now().won.is_empty(), "the machine wasn't in it");
}

#[tokio::test(start_paused = true)]
async fn the_solves_of_the_library_can_be_watched_and_beaten() {
    // One with time to spare, one that is far too quick, and one with many middle turns.
    let some = ["boris-the-unhurried", "pip-squeakley", "professor-mumbles"];
    for (tips, slow) in [(Tips::Claw, false), (Tips::Corner, true)] {
        let folder = folder();
        let b = Bench::new(folder.path(), tips).await;
        let famous = Famous::open(b.store.clone(), b.clock.clone(), mock::lists()).unwrap();
        let ids: Vec<String> = famous.library().unwrap().solves.into_iter().map(|s| s.id).collect();
        for name in some {
            let id = ids.iter().find(|id| id.contains(name)).unwrap();
            let solve = famous.one(id).unwrap().unwrap();
            let times = play::times(&b.machine, &solve).await.unwrap();
            assert_eq!(times.watch.limited, slow || name != some[0], "{name}");
            for (how, time) in
                [(PlayHow::Watch, Some(times.watch)), (PlayHow::Slow, Some(times.slow)), (PlayHow::Own, None)]
            {
                let mut events = b.machine.subscribe().1;
                b.machine.act(play::action(&solve, how).unwrap()).await.unwrap();
                let (mut written, mut steps) = (Vec::new(), 0);
                let run = loop {
                    match events.recv().await.unwrap() {
                        Event::RunEnded(run) => break run,
                        Event::Run(run) if !run.preparing => {
                            written = run.plan.map_or(written, |p| p.written)
                        }
                        Event::StepDone { step, .. } => steps = step,
                        _ => {}
                    }
                };
                if how != PlayHow::Own {
                    assert!(written.iter().map(|w| &w.text).eq(solve.turns.iter().map(|t| &t.name)));
                    assert_eq!(written.iter().map(|w| w.steps).sum::<u32>(), steps);
                }
                let clock = run.times.clock.unwrap();
                println!("{tips:?}, {name}, {how:?}: {} ms, took {clock:?}", solve.summary.ms);
                assert_eq!(run.outcome, Outcome::Done, "{:?}", run.problem);
                assert!(b.cube().is_solved());
                // What it said before is what it took.
                let expected = time.map_or((clock.ms, false), |t| (t.ms, t.limited));
                assert!(clock.ms.abs_diff(expected.0) <= 50 && clock.limited == expected.1, "{expected:?}");
                let Action::Repeat { turns_by, .. } = &run.action else { panic!("{:?}", run.action) };
                assert_eq!(turns_by, &solve.turns_by.clone().filter(|_| how != PlayHow::Own));
            }
            b.races.beat(play::to_beat(&solve).unwrap()).await.unwrap();
            let ready = b.until(RacePhase::Ready).await;
            assert_eq!((ready.rival_ms, ready.scramble), (solve.summary.ms, solve.scramble));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_better_clock_corrects_the_time_of_a_race() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    b.knows(10_000).await;
    b.both_ready(RaceLevel::Even).await;
    b.races.clock(TimeSource::Mat, START);
    sleep(Duration::from_millis(10_050)).await;
    b.races.clock(TimeSource::SmartCube, PersonClock::Stopped);
    b.time(TimeSource::SmartCube, 9_900).await;
    assert_eq!(b.until(RacePhase::Done).await.result.unwrap().won, Some(true));
    // The hands come down after the last turn, and the mat's time counts.
    b.time(TimeSource::Mat, 10_060).await;
    let result = b.now().result.unwrap();
    assert_eq!((result.ms, result.won, result.even_ms), (10_060, Some(false), Some(10_417)));
    assert_eq!((b.races.now().won, b.even()), (vec![false], 10_400));
}

#[tokio::test(start_paused = true)]
async fn a_race_that_waits_for_the_person_survives_a_restart() {
    let folder = folder();
    let b = Bench::new(folder.path(), Tips::Claw).await;
    b.race(RaceLevel::Easy, false).await;
    let before = b.until(RacePhase::Ready).await;
    sleep(Duration::from_secs(1)).await;
    let (end, world) = ((b.clock)(), b.world.clone());
    drop(b);
    sleep(Duration::from_secs(1)).await;

    let b = Bench::at(folder.path(), Tips::Claw, world.clone(), end + 30_000).await;
    let after = b.now();
    assert_eq!((after.phase, &after.scramble, after.rival_ms), (RacePhase::Ready, &before.scramble, 72_000));
    b.lid(false).await;
    let time = b.solve(TimeSource::Touchscreen, 5_000).await;
    assert_eq!((time.scramble, time.machine_ms), (before.scramble, Some(72_000)));
    assert_eq!(b.until(RacePhase::Done).await.result.unwrap().won, Some(true));
    drop(b);
    sleep(Duration::from_secs(1)).await;

    let b = Bench::at(folder.path(), Tips::Claw, world, end + 100_000).await;
    assert_eq!(b.phase(), None);
    assert_eq!(b.races.now().won, [true], "and what is known of the person");
}
