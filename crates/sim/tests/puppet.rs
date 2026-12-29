//! Puppet on the mock machine: it follows a hand, through its own pictures and with the real vision code and
//! solver. The clock is simulated. Each test prints its seed.
//!
//! `cargo test -p twist-sim --test puppet -- --ignored --nocapture` prints how far the motors are behind the hand,
//! at each speed and with both kinds of tips.

use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use rand::seq::IndexedRandom;
use rand::{Rng, SeedableRng, rngs::StdRng};
use tokio::sync::{broadcast, mpsc};
use tokio::time::{Instant, sleep};
use twist_api::{Event, MockFault, Outcome, RunSummary, SafetyState, Stage};
use twist_cube::{Cube, Step};
use twist_machine::brains::{Planner, RealPlanner, RealReader};
use twist_machine::calibration::{PROVEN, Slack};
use twist_machine::fakes::MemoryStore;
use twist_machine::hardware::MotionLink;
use twist_machine::orientation::Orientation;
use twist_machine::{Hand, HandNews, Machine, Parts};
use twist_protocol::FromPico;
use twist_sim::cameras::{self, MockCameras};
use twist_sim::pico::MockPico;
use twist_sim::world::SharedWorld;
use twist_types::{Amount, Face, Tips, Turn};

static PLANNER: LazyLock<Arc<dyn Planner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

fn seeded() -> (u64, StdRng) {
    let seed = rand::rng().random();
    println!("seed {seed}");
    (seed, StdRng::seed_from_u64(seed))
}

fn some_turn(rng: &mut StdRng) -> Turn {
    Turn::new(*Face::ALL.choose(rng).unwrap(), *[Amount::Cw, Amount::Ccw].choose(rng).unwrap())
}

/// The cube in somebody's hand, held the usual way.
struct Mine {
    cube: Cube,
    tell: mpsc::UnboundedSender<HandNews>,
}

impl Mine {
    fn new(cube: Cube) -> (Self, Hand) {
        let (tell, news) = mpsc::unbounded_channel();
        (Mine { cube, tell }, Hand { cube, news })
    }

    fn turn(&mut self, turn: Turn) {
        self.cube.turn(turn);
        let _ = self.tell.send(HandNews::Turned(turn));
    }
}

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
    machine: Machine,
    pico: Arc<MockPico>,
    events: broadcast::Receiver<Event>,
}

impl Bench {
    /// Set up, with a scrambled cube inside, some way round, and everything closed.
    async fn new(tips: Tips, profile: &str, rng: &mut StdRng) -> Self {
        let world = SharedWorld::default();
        world.lock().fit(tips);
        let store = match tips {
            Tips::Claw => MemoryStore::calibrated(),
            Tips::Corner => MemoryStore::with_corner_tips(),
        };
        {
            let mut memory = store.memory();
            memory.settings[0].values.insert("motion.profile".into(), profile.into());
            let data = memory.calibration.as_mut().unwrap();
            data.vision = cameras::calibration(tips);
            let set = data.set_mut(tips);
            (set.good_runs, set.good_speed) = (PROVEN, 9000.0);
            set.slack = Some(match tips {
                Tips::Claw => Slack { overshoot_deg: 3.5, return_deg: 3.5 },
                Tips::Corner => Slack { overshoot_deg: 7.5, return_deg: 13.0 },
            });
        }
        let pico = MockPico::start(world.clone());
        let machine = Machine::start(Parts {
            link: pico.clone(),
            cameras: Arc::new(MockCameras::with_seed(world.clone(), rng.random())),
            planner: PLANNER.clone(),
            reader: Arc::new(RealReader),
            store: Arc::new(store),
            clock: Arc::new(|| 0),
        })
        .unwrap();
        sleep(Duration::from_millis(500)).await;
        {
            let mut w = world.lock();
            let ways: Vec<_> = Orientation::all().collect();
            (w.up, w.front) = *ways.choose(rng).unwrap();
            let way = Orientation::new(w.up, w.front).unwrap();
            w.cube = Some(way.load(&Cube::random(rng)));
        }
        sleep(Duration::from_millis(2000)).await;
        let events = machine.subscribe().1;
        let b = Bench { world, machine, pico, events };
        b.close(true).await;
        b
    }

    async fn close(&self, closed: bool) {
        {
            let mut w = self.world.lock();
            (w.lid_closed, w.lever_closed) = (closed, closed);
        }
        match closed {
            true => ready(&self.machine).await,
            false => sleep(Duration::from_millis(2000)).await,
        }
    }

    /// Somebody takes the cube out, straightens its layers and puts it back. The machine can't make out a cube
    /// with two opposite faces far into a turn.
    async fn straighten(&self) {
        {
            let mut w = self.world.lock();
            for i in 0..6 {
                let tip = std::mem::take(&mut w.turning[i]) + w.tip_error[i];
                w.tip_error[i] = tip - 90.0 * (tip / 90.0).round();
            }
        }
        sleep(Duration::from_millis(2000)).await;
    }

    /// The cube in the machine, held the usual way.
    fn inside(&self) -> Cube {
        let w = self.world.lock();
        Orientation::new(w.up, w.front).unwrap().unload(&w.cube.unwrap())
    }

    async fn follows(&self, hand: Hand) {
        self.machine.follow(hand).await.unwrap();
        while self.machine.snapshot().run.is_none_or(|r| r.stage != Stage::Turn) {
            sleep(Duration::from_millis(5)).await;
        }
    }

    /// How long until both cubes are alike.
    async fn alike(&self, mine: &Mine) -> Duration {
        let began = Instant::now();
        while self.inside() != mine.cube {
            assert!(began.elapsed() < Duration::from_secs(60), "never alike");
            sleep(Duration::from_millis(1)).await;
        }
        began.elapsed()
    }

    async fn ended(&mut self) -> RunSummary {
        loop {
            if let Event::RunEnded(run) = self.events.recv().await.unwrap() {
                return run;
            }
        }
    }

    async fn nothing_moves(&self) {
        let look = || {
            let w = self.world.lock();
            (w.cube, w.turning)
        };
        let before = look();
        for _ in 0..300 {
            sleep(Duration::from_millis(10)).await;
            assert!(look() == before);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_cube_inside_does_what_the_hand_does() {
    for (tips, profile) in [(Tips::Claw, "Careful"), (Tips::Claw, "Full"), (Tips::Corner, "Standard tips")] {
        let (_, mut rng) = seeded();
        let mut b = Bench::new(tips, profile, &mut rng).await;
        // Both begin somewhere, and the hand doesn't wait for the machine.
        let (mut mine, hand) = Mine::new(Cube::random(&mut rng));
        b.machine.follow(hand).await.unwrap();
        for _ in 0..8 {
            mine.turn(some_turn(&mut rng));
            sleep(Duration::from_millis(rng.random_range(50..400))).await;
        }
        println!("{tips:?}, {profile}: alike after {:?}", b.alike(&mine).await);
        for _ in 0..6 {
            for _ in 0..rng.random_range(1..12) {
                mine.turn(some_turn(&mut rng));
                sleep(Duration::from_millis(rng.random_range(60..500))).await;
            }
            b.alike(&mine).await;
            sleep(Duration::from_secs(2)).await;
            // Everybody sees that they are.
            let puppet = b.machine.snapshot().run.unwrap().puppet.unwrap();
            assert_eq!((puppet.cube, puppet.behind), (mine.cube.to_string(), Some(0)));
            sleep(Duration::from_millis(rng.random_range(0..3000))).await;
        }
        let turns = b.machine.snapshot().run.unwrap().steps_done;
        let began = Instant::now();
        let run = b.ended().await;
        assert_eq!(run.outcome, Outcome::Done, "{:?}", run.problem);
        // It ends by itself, once nobody has turned anything for half a minute.
        let waited = began.elapsed().as_secs_f32();
        assert!((24.0..31.5).contains(&waited), "{waited}");
        assert!(b.inside() == mine.cube && turns > 0);
        assert_eq!(b.machine.snapshot().machine.safety, SafetyState::Ready);
    }
}

#[tokio::test(start_paused = true)]
async fn turns_lost_on_the_way_are_caught_up_with() {
    let (_, mut rng) = seeded();
    let mut b = Bench::new(Tips::Claw, "Fast", &mut rng).await;
    let (mut mine, hand) = Mine::new(b.inside());
    b.follows(hand).await;
    for _ in 0..5 {
        for _ in 0..rng.random_range(0..8) {
            mine.turn(some_turn(&mut rng));
            sleep(Duration::from_millis(rng.random_range(20..200))).await;
        }
        // Nobody hears of these.
        for _ in 0..rng.random_range(1..12) {
            mine.cube.turn(some_turn(&mut rng));
        }
        mine.tell.send(HandNews::Is(mine.cube)).unwrap();
        mine.turn(some_turn(&mut rng));
        println!("alike again after {:?}", b.alike(&mine).await);
    }
    // The cube goes to sleep.
    mine.tell.send(HandNews::Gone).unwrap();
    let began = Instant::now();
    assert_eq!(b.ended().await.outcome, Outcome::Done);
    assert!(began.elapsed() < Duration::from_secs(3));
}

#[tokio::test(start_paused = true)]
async fn a_motor_that_misses_a_turn_is_noticed_in_the_next_pause() {
    let (_, mut rng) = seeded();
    let mut b = Bench::new(Tips::Claw, "Careful", &mut rng).await;
    let (mut mine, hand) = Mine::new(b.inside());
    b.follows(hand).await;
    let fault = MockFault::StallMotor { face: Face::R };
    b.world.lock().faults.push(fault);
    // One of these is the machine's right side, whichever color is there.
    for face in Face::ALL {
        mine.turn(Turn::new(face, Amount::Cw));
        sleep(Duration::from_millis(500)).await;
    }
    assert!(b.inside() != mine.cube);
    b.world.lock().faults.clear();
    println!("alike after {:?}", b.alike(&mine).await);
    mine.turn(some_turn(&mut rng));
    b.alike(&mine).await;
    assert_eq!(b.ended().await.outcome, Outcome::Done);
}

#[tokio::test(start_paused = true)]
async fn whatever_stops_the_machine_ends_it_and_no_turn_begins_it_again() {
    let (_, mut rng) = seeded();
    let mut b = Bench::new(Tips::Claw, "Careful", &mut rng).await;
    for how in ["lid", "lever", "stop", "start"] {
        let (mut mine, hand) = Mine::new(b.inside());
        b.follows(hand).await;
        for _ in 0..4 {
            mine.turn(some_turn(&mut rng));
            sleep(Duration::from_millis(rng.random_range(50..300))).await;
        }
        match how {
            "lid" => b.world.lock().lid_closed = false,
            "lever" => b.world.lock().lever_closed = false,
            "stop" => b.machine.stop().await,
            _ => b.world.lock().start_pressed = true,
        }
        let run = b.ended().await;
        assert_eq!(run.outcome, Outcome::Stopped, "{how}");
        sleep(Duration::from_millis(50)).await;
        let turning = |mine: &mut Mine| (0..3).for_each(|_| mine.turn(Turn::new(Face::U, Amount::Cw)));
        turning(&mut mine);
        b.nothing_moves().await;
        b.world.lock().start_pressed = false;
        b.close(false).await;
        b.straighten().await;
        b.close(true).await;
        turning(&mut mine);
        b.nothing_moves().await;
    }
}

/// Every step that the Pico began, with the moment of its first pulse, and when the last one was done.
async fn note_steps(
    mut pico: broadcast::Receiver<FromPico>,
    steps: Arc<Mutex<Vec<(Instant, Step)>>>,
    done: Arc<Mutex<Instant>>,
) {
    while let Ok(event) = pico.recv().await {
        match event {
            FromPico::StepBegun { what, .. } => steps.lock().unwrap().push((Instant::now(), what)),
            FromPico::StepDone { .. } => *done.lock().unwrap() = Instant::now(),
            _ => {}
        }
    }
}

#[tokio::test(start_paused = true)]
#[ignore = "prints numbers"]
async fn how_far_behind_the_motors_are() {
    println!("From the news of a turn to the first pulse of the motor that does it, in ms");
    for (tips, profile) in
        [(Tips::Claw, "Careful"), (Tips::Claw, "Fast"), (Tips::Claw, "Full"), (Tips::Corner, "Standard tips")]
    {
        let mut rng = StdRng::seed_from_u64(5);
        for per_second in [0.5, 1.0, 2.0, 5.0, 10.0] {
            let mut b = Bench::new(tips, profile, &mut rng).await;
            let start = b.inside();
            let (mut mine, hand) = Mine::new(start);
            b.follows(hand).await;
            let way = {
                let w = b.world.lock();
                Orientation::new(w.up, w.front).unwrap()
            };
            let (steps, done) = (Arc::default(), Arc::new(Mutex::new(Instant::now())));
            tokio::spawn(note_steps(b.pico.events(), Arc::clone(&steps), done.clone()));
            sleep(Duration::from_millis(500)).await;
            let mut made: Vec<(Instant, Cube)> = Vec::new();
            let mut last: Option<Turn> = None;
            while made.len() < 60 {
                // Nobody turns one side back at once.
                let turn = some_turn(&mut rng);
                if last.is_some_and(|l| l.face == turn.face) {
                    continue;
                }
                last = Some(turn);
                sleep(Duration::from_secs_f32(1.0 / per_second)).await;
                mine.turn(turn);
                made.push((Instant::now(), mine.cube));
            }
            b.alike(&mine).await;
            sleep(Duration::from_secs(1)).await;
            // A turn has begun with the first step that leads to it or past it.
            let (mut delays, mut next, mut cube) = (Vec::new(), 0, way.load(&start));
            for (at, step) in steps.lock().unwrap().iter() {
                cube.step(*step);
                let now = way.unload(&cube);
                if let Some(n) = (next..made.len()).find(|n| made[*n].1 == now) {
                    let since = |(made, _): &(Instant, Cube)| at.saturating_duration_since(*made).as_millis();
                    delays.extend(made[next..=n].iter().map(since));
                    next = n + 1;
                }
            }
            delays.sort_unstable();
            let behind = done.lock().unwrap().saturating_duration_since(made[made.len() - 1].0);
            let part = |share: usize| delays[(delays.len() - 1) * share / 100];
            println!(
                "{profile:>13}, {per_second:>4} turns a second: {:>5} in the middle, {:>5} for 95 of 100. \
                 {behind:.2?} after the last turn, the last step is done",
                part(50),
                part(95),
            );
            mine.tell.send(HandNews::Gone).unwrap();
            assert_eq!(b.ended().await.outcome, Outcome::Done);
        }
    }
}
