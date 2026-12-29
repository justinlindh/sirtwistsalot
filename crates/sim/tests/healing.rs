//! The whole software on a mock machine that wears, slips and changes its light, with nobody touching the
//! calibration. Each test prints its seed.
//!
//! The long ones count how many runs in a row end well:
//! `cargo test -p twist-sim --test healing -- --ignored --nocapture --test-threads 2`, with `SEED` and `RUNS`
//! in the environment to choose others.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use rand::{Rng, SeedableRng, rngs::StdRng};
use tokio::sync::broadcast::Receiver;
use tokio::time::sleep;
use twist_api::{Action, Event, MockFault, Outcome, RunSummary, SafetyState};
use twist_cube::{Cube, Face};
use twist_machine::brains::{Planner, RealPlanner, RealReader};
use twist_machine::calibration::Slack;
use twist_machine::fakes::MemoryStore;
use twist_machine::{Machine, Parts};
use twist_sim::cameras::{self, MockCameras};
use twist_sim::pico::MockPico;
use twist_sim::world::SharedWorld;
use twist_types::Tips;

static PLANNER: LazyLock<Arc<dyn Planner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

type Shades = [[f32; 3]; 6];
const COLORED_PLASTIC: Shades = [
    [0.86, 0.87, 0.86],
    [0.60, 0.026, 0.038],
    [0.020, 0.44, 0.105],
    [0.86, 0.72, 0.022],
    [0.90, 0.185, 0.020],
    [0.012, 0.125, 0.52],
];

/// What goes wrong little by little.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wear {
    Nothing,
    /// Every tip creeps around its shaft, each at its own rate of up to so many degrees per run.
    Creep(f32),
    /// The slack between tips and faces grows by so many degrees per run, up to so many in all.
    Slack(f32, f32),
    /// One tip slips back on its shaft by so many degrees with every turn.
    LooseTip(f32),
    /// The light and the cube's colors wander, by up to this share per run and in all.
    Colors(f32, f32),
    /// Another cube goes in every few runs, whose shades differ by up to this share.
    SecondCube(f32),
    /// Every motor loses its place above this top speed.
    Slips(f32),
}

struct Bench {
    world: SharedWorld,
    machine: Machine,
    store: MemoryStore,
    events: Receiver<Event>,
    rng: StdRng,
    wear: Wear,
    rates: [f32; 6],
    tint: [f32; 3],
    fade: Shades,
    cubes: [Option<Shades>; 2],
    notices: BTreeMap<String, u32>,
}

/// Up to `most` more or less, as a factor.
fn other_shades(rng: &mut StdRng, most: f32) -> Shades {
    COLORED_PLASTIC.map(|color| {
        let pale = rng.random_range(0.0..1.0) * most * 0.1;
        color.map(|c| (c * (rng.random_range(-1.0..1.0) * most).exp() + pale).min(0.92))
    })
}

impl Bench {
    /// As after the guided steps, with this speed profile.
    async fn new(tips: Tips, profile: &str, wear: Wear, seed: u64) -> Self {
        let mut rng = StdRng::seed_from_u64(seed);
        let world = SharedWorld::default();
        {
            let mut w = world.lock();
            w.fit(tips);
            if let Wear::Slips(speed) = wear {
                w.slip_speed = speed;
            }
            if let Wear::LooseTip(degrees) = wear {
                w.loose_mount[rng.random_range(0..6)] = degrees;
            }
        }
        let store = match tips {
            Tips::Claw => MemoryStore::calibrated(),
            Tips::Corner => MemoryStore::with_corner_tips(),
        };
        {
            let mut memory = store.memory();
            memory.settings[0].values.insert("motion.profile".into(), profile.into());
            let data = memory.calibration.as_mut().unwrap();
            data.vision = cameras::calibration(tips);
            data.set_mut(tips).good_speed = 0.0;
            // What the Square step measures with the slack as drawn.
            data.set_mut(tips).slack = Some(match tips {
                Tips::Claw => Slack { overshoot_deg: 3.5, return_deg: 3.5 },
                Tips::Corner => Slack { overshoot_deg: 7.5, return_deg: 13.0 },
            });
        }
        let machine = Machine::start(Parts {
            link: MockPico::start(world.clone()),
            cameras: Arc::new(MockCameras::with_seed(world.clone(), seed)),
            planner: PLANNER.clone(),
            reader: Arc::new(RealReader),
            store: Arc::new(store.clone()),
            clock: Arc::new(|| 0),
        })
        .unwrap();
        let events = machine.subscribe().1;
        let most = if let Wear::Creep(most) = wear { most } else { 0.0 };
        let rates = [(); 6].map(|()| rng.random_range(-1.0..=1.0) * most);
        let shades =
            if let Wear::SecondCube(most) = wear { Some(other_shades(&mut rng, most)) } else { None };
        let mut bench = Bench {
            world,
            machine,
            store,
            events,
            rng,
            wear,
            rates,
            tint: [0.0; 3],
            fade: [[0.0; 3]; 6],
            cubes: [None, shades],
            notices: BTreeMap::new(),
        };
        bench.load(Cube::solved(), None).await;
        bench
    }

    /// Takes out what is inside, puts in a cube any way round, closes everything and taps Start.
    async fn load(&mut self, cube: Cube, shades: Option<Shades>) {
        {
            let mut w = self.world.lock();
            (w.lid_closed, w.lever_closed) = (false, false);
        }
        sleep(Duration::from_millis(1500)).await;
        {
            let mut w = self.world.lock();
            for i in 0..6 {
                // The tips stay as they are, and every face of the new cube is square.
                let tip = w.turning[i] + w.tip_error[i];
                (w.turning[i], w.tip_error[i]) = (0.0, tip - (tip / 90.0).round() * 90.0);
            }
            (w.cube, w.shades) = (Some(cube), shades);
            let up = Face::ALL[self.rng.random_range(0..6)];
            let sides: Vec<Face> =
                Face::ALL.into_iter().filter(|f| *f != up && *f != up.opposite()).collect();
            (w.up, w.front) = (up, sides[self.rng.random_range(0..4)]);
        }
        sleep(Duration::from_millis(2500)).await;
        {
            let mut w = self.world.lock();
            (w.lid_closed, w.lever_closed) = (true, true);
        }
        sleep(Duration::from_millis(2000)).await;
    }

    fn wear(&mut self) {
        let mut w = self.world.lock();
        let rng = &mut self.rng;
        match self.wear {
            Wear::Creep(_) => (0..6).for_each(|i| w.mount[i] += self.rates[i]),
            Wear::Slack(by, most) => {
                let usual = if w.tips == Tips::Claw { 7.0 } else { 11.0 };
                w.play = (w.play + by).min(usual + most);
            }
            Wear::Colors(by, most) => {
                let mut wander =
                    |v: &mut f32| *v = (*v + rng.random_range(-1.0..1.2) * by).clamp(-most, most);
                self.tint.iter_mut().for_each(&mut wander);
                self.fade.iter_mut().flatten().for_each(&mut wander);
                w.light = self.tint.map(f32::exp);
                let fade = self.fade;
                w.shades = Some(std::array::from_fn(|c| {
                    std::array::from_fn(|i| (COLORED_PLASTIC[c][i] * fade[c][i].exp()).min(0.95))
                }));
            }
            _ => {}
        }
    }

    /// A tap or a click, whatever it takes to begin.
    async fn start(&mut self, action: Action) -> RunSummary {
        self.events = self.machine.subscribe().1;
        let waits = match self.machine.act(action.clone()).await {
            Ok(waits) => waits.is_some(),
            Err(p) => {
                return RunSummary {
                    id: 0,
                    started_at: 0,
                    action,
                    outcome: Outcome::Failed,
                    turns: 0,
                    times: Default::default(),
                    profile: String::new(),
                    problem: Some(p),
                    part_of: None,
                };
            }
        };
        if waits {
            self.world.lock().start_pressed = true;
            sleep(Duration::from_millis(150)).await;
            self.world.lock().start_pressed = false;
        }
        loop {
            match self.events.recv().await {
                Ok(Event::RunEnded(run)) => return run,
                Ok(Event::Machine(m)) => {
                    if let Some(p) = m.notice {
                        *self.notices.entry(p.code).or_default() += 1;
                    }
                }
                _ => {}
            }
        }
    }

    /// Scrambles and solves in turn until something needs a person. Says how many runs went well.
    async fn runs(&mut self, most: u32) -> (u32, Option<RunSummary>) {
        let mut seconds = Vec::new();
        for n in 0..most {
            if let Wear::SecondCube(_) = self.wear
                && n > 0
                && n % 6 == 0
            {
                let shades = self.cubes[(n / 6) as usize % 2];
                let cube = self.world.lock().cube.unwrap();
                self.load(cube, shades).await;
            }
            self.wear();
            let action = if n % 2 == 0 { Action::Scramble { cube: None } } else { Action::Solve };
            let run = self.start(action).await;
            let solved = self.world.lock().cube.is_some_and(|c| c.is_solved());
            if run.outcome != Outcome::Done || solved != (n % 2 == 1) {
                self.report(&seconds);
                return (n, Some(run));
            }
            seconds.push(run.times.total_ms.unwrap_or(0) as f32 / 1000.0);
            if let Some(p) = run.problem {
                *self.notices.entry(format!("after a run: {}", p.code)).or_default() += 1;
            }
            while self.machine.snapshot().machine.safety == SafetyState::Moving {
                sleep(Duration::from_millis(50)).await;
            }
        }
        self.report(&seconds);
        (most, None)
    }

    fn report(&self, seconds: &[f32]) {
        let mut sorted = seconds.to_vec();
        sorted.sort_by(f32::total_cmp);
        let at = |share: f32| sorted.get((sorted.len() as f32 * share) as usize).copied().unwrap_or_default();
        println!(
            "    seconds per run: half below {:.1}, nine in ten below {:.1}, longest {:.1}. Notices: {:?}. Jams in the mock: {}",
            at(0.5),
            at(0.9),
            sorted.last().copied().unwrap_or_default(),
            self.notices,
            self.world.lock().jams
        );
        let memory = self.store.memory();
        let mut lines: BTreeMap<String, u32> = BTreeMap::new();
        for line in
            memory.runs.iter().flat_map(|r| &r.log).filter(|l| l.level != "info" || l.text.contains('°'))
        {
            let text: String = line.text.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect();
            *lines.entry(text).or_default() += 1;
        }
        for (text, count) in lines {
            println!("    {count:4} × {text}");
        }
    }
}

fn from_env(name: &str, usual: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(usual)
}

async fn soak(name: &str, tips: Tips, profile: &str, wear: Wear) {
    let (seed, runs) = (from_env("SEED", 1), from_env("RUNS", 200) as u32);
    let count = from_env("SEEDS", 3);
    for seed in seed..seed + count {
        let mut bench = Bench::new(tips, profile, wear, seed).await;
        let (good, end) = bench.runs(runs).await;
        let end = end.map_or("all of them".into(), |r| {
            let p = r.problem.map_or(format!("{:?}", r.outcome), |p| {
                format!("{}: {} {}", p.code, p.message, p.fix.unwrap_or_default())
            });
            format!("then {p}")
        });
        println!("RESULT {name}, {tips:?}, {profile}, {wear:?}, seed {seed}: {good} of {runs} runs, {end}");
    }
}

/// Runs without a person until something ends them. Nothing may be shown on the way.
async fn quietly(tips: Tips, profile: &str, wear: Wear, seed: u64, runs: u32) -> (Bench, u32, String) {
    println!("seed {seed}");
    let mut bench = Bench::new(tips, profile, wear, seed).await;
    let (good, end) = bench.runs(runs).await;
    bench.machine.flush().await;
    // Said while it happens, and gone afterwards.
    bench.notices.remove("finding_square");
    assert_eq!(bench.notices, BTreeMap::new());
    (bench, good, end.and_then(|r| r.problem).map_or(String::new(), |p| p.code))
}

#[tokio::test(start_paused = true)]
async fn tips_that_creep_are_followed() {
    let (bench, good, end) = quietly(Tips::Corner, "Corner tips", Wear::Creep(0.2), 5, 16).await;
    assert_eq!((good, &*end), (16, ""));
    let most = bench.world.lock().mount.map(f32::abs).into_iter().fold(0.0, f32::max);
    assert!(most > 2.0, "only {most}");
}

#[tokio::test(start_paused = true)]
async fn a_speed_that_is_too_much_is_left_and_remembered() {
    let (bench, good, end) = quietly(Tips::Claw, "Fast", Wear::Slips(1500.0), 6, 8).await;
    assert_eq!((good, &*end), (8, ""));
    let memory = bench.store.memory();
    let profiles: Vec<&str> = memory.runs.iter().map(|r| &*r.summary.profile).collect();
    assert_eq!(profiles[0], "Fast");
    assert!(profiles[1..].iter().all(|p| p.starts_with("Fast, held to ")), "{profiles:?}");
    // What was chosen stays chosen.
    assert_eq!(bench.machine.snapshot().settings.values["motion.profile"], "Fast");
}

#[tokio::test(start_paused = true)]
async fn a_tip_that_slips_with_every_turn_is_put_right_or_named() {
    let (_, good, end) = quietly(Tips::Corner, "Corner tips", Wear::LooseTip(3.0), 7, 3).await;
    assert!(good == 3 || ["loose_tip", "motor_slips", "jam"].contains(&&*end), "{good} {end}");
}

#[tokio::test(start_paused = true)]
async fn a_motor_that_turns_nothing_ends_the_run_and_says_so() {
    let mut bench = Bench::new(Tips::Claw, "Careful", Wear::Nothing, 8).await;
    bench.world.lock().faults.push(MockFault::StallMotor { face: Face::R });
    let run = bench.start(Action::Turns { text: "R U".into() }).await;
    bench.report(&[]);
    let p = run.problem.unwrap();
    println!("{} {}", p.message, p.fix.unwrap_or_default());
    assert_ne!(run.outcome, Outcome::Done);
    assert!(["motor_slips", "wrong_result", "jam"].contains(&&*p.code), "{}", p.code);
}

macro_rules! soaks {
    ($($name:ident: $tips:expr, $profile:expr, $wear:expr;)*) => {$(
        #[tokio::test(start_paused = true)]
        #[ignore = "takes minutes"]
        async fn $name() {
            soak(stringify!($name), $tips, $profile, $wear).await;
        }
    )*};
}

soaks! {
    soak_nothing_claw: Tips::Claw, "Careful", Wear::Nothing;
    soak_nothing_corner: Tips::Corner, "Corner tips", Wear::Nothing;
    soak_creep_claw: Tips::Claw, "Careful", Wear::Creep(0.15);
    soak_creep_corner: Tips::Corner, "Corner tips", Wear::Creep(0.15);
    soak_slack_claw: Tips::Claw, "Careful", Wear::Slack(0.05, 4.0);
    soak_slack_corner: Tips::Corner, "Corner tips", Wear::Slack(0.05, 4.0);
    soak_loose_claw: Tips::Claw, "Careful", Wear::LooseTip(0.3);
    soak_loose_corner: Tips::Corner, "Corner tips", Wear::LooseTip(0.3);
    soak_colors: Tips::Claw, "Careful", Wear::Colors(0.02, 0.4);
    soak_second_cube: Tips::Claw, "Careful", Wear::SecondCube(0.35);
    soak_slips_careful: Tips::Claw, "Careful", Wear::Slips(600.0);
    soak_slips_fast: Tips::Claw, "Fast", Wear::Slips(1500.0);
}
