//! Runs with a clock on the mock machine, through its pictures and with the real vision code. Times are taken
//! from the faces themselves, on the simulated clock. Each test prints its seed.
//!
//! `cargo test -p twist-sim --test pacing -- --ignored --nocapture` prints how fast a person's turns can be
//! repeated with each kind of tips at each speed.

use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use rand::seq::IndexedRandom;
use rand::{Rng, SeedableRng, rngs::StdRng};
use tokio::time::{Instant, sleep};
use twist_api::{Action, Event, Outcome, Plan, RepeatPace, RunSummary, SafetyState, Stage, Timing};
use twist_cube::{Cube, notation};
use twist_machine::brains::{Planner, RealPlanner, RealReader};
use twist_machine::calibration::{PROVEN, Slack};
use twist_machine::fakes::MemoryStore;
use twist_machine::{Early, Machine, Parts};
use twist_sim::cameras::{self, MockCameras};
use twist_sim::pico::MockPico;
use twist_sim::world::SharedWorld;
use twist_types::Tips;

static PLANNER: LazyLock<Arc<dyn Planner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

/// When something in the machine last turned from standstill, and when it last moved.
#[derive(Clone, Copy, Default)]
struct Motion {
    first: Option<Instant>,
    last: Option<Instant>,
    /// The turns are done, and what moves now only corrects something.
    over: bool,
}

struct Bench {
    world: SharedWorld,
    machine: Machine,
    motion: Arc<Mutex<Motion>>,
}

const CLAW_SPEEDS: [&str; 4] = ["First run", "Careful", "Fast", "Full"];

/// Until the machine has seen how the cube lies, however long the pictures take.
async fn ready(machine: &Machine) {
    let began = Instant::now();
    while let Some(why) = machine.snapshot().machine.blocked {
        assert!(began.elapsed() < Duration::from_secs(30), "not ready: {why:?}");
        sleep(Duration::from_millis(5)).await;
    }
}

impl Bench {
    /// Set up, with a scrambled cube inside and everything closed.
    async fn new(tips: Tips, profile: &str, seed: u64) -> Self {
        Bench::with(tips, profile, seed, PROVEN).await
    }

    /// With tips that have done so many good runs.
    async fn with(tips: Tips, profile: &str, seed: u64, good_runs: u32) -> Self {
        println!("{tips:?}, {profile}, seed {seed}");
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
            data.set_mut(tips).good_runs = good_runs;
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
            store: Arc::new(store),
            clock: Arc::new(|| 0),
        })
        .unwrap();
        sleep(Duration::from_millis(500)).await;
        world.lock().cube = Some(Cube::random(&mut StdRng::seed_from_u64(seed)));
        sleep(Duration::from_millis(2000)).await;
        {
            let mut w = world.lock();
            (w.lid_closed, w.lever_closed) = (true, true);
        }
        ready(&machine).await;
        let motion = Arc::new(Mutex::new(Motion::default()));
        tokio::spawn(watch(world.clone(), motion.clone()));
        Bench { world, machine, motion }
    }

    async fn run(&self, action: Action) -> RunSummary {
        let events = self.machine.subscribe().1;
        self.machine.act(action).await.unwrap();
        self.ended(events).await
    }

    async fn ended(&self, mut events: tokio::sync::broadcast::Receiver<Event>) -> RunSummary {
        loop {
            match events.recv().await.unwrap() {
                Event::RunEnded(run) => {
                    while self.machine.snapshot().machine.safety == SafetyState::Moving {
                        sleep(Duration::from_millis(20)).await;
                    }
                    return run;
                }
                // The next turn is the first one with a clock.
                Event::Run(run) if run.countdown.is_some() => {
                    *self.motion.lock().unwrap() = Motion::default()
                }
                Event::Run(run) if run.stage == Stage::Check => self.motion.lock().unwrap().over = true,
                _ => {}
            }
        }
    }

    /// From the first to the last movement since the countdown.
    fn moved_for(&self) -> Duration {
        let Motion { first, last, .. } = *self.motion.lock().unwrap();
        last.unwrap() - first.unwrap()
    }

    fn cube(&self) -> Cube {
        self.world.lock().cube.unwrap()
    }
}

async fn watch(world: SharedWorld, motion: Arc<Mutex<Motion>>) {
    let look = || {
        let w = world.lock();
        (w.turning, w.tip_error)
    };
    let mut before = look();
    loop {
        sleep(Duration::from_millis(1)).await;
        let now = look();
        let old = std::mem::replace(&mut before, now);
        // A finished quarter turn counts from zero again. In the wait after it, the tips only come to rest.
        let far = |new: f32, old: f32| ((new - old + 45.0).rem_euclid(90.0) - 45.0).abs();
        let turned = (0..6).any(|i| far(now.0[i], old.0[i]).max(far(now.1[i], old.1[i])) > 0.06);
        let mut m = motion.lock().unwrap();
        if turned && !m.over {
            m.first.get_or_insert(Instant::now());
            m.last = Some(Instant::now());
        }
    }
}

/// Turns as people write them, so many without those of the whole cube.
fn some_turns(rng: &mut StdRng, count: usize, middle: f64) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut last = ' ';
    while words.iter().filter(|w| !w.starts_with(['x', 'y', 'z'])).count() < count {
        let letters = match rng.random_range(0.0..1.0) {
            r if r < middle => "MES",
            r if r < middle + 0.05 => "xyz",
            r if r < middle + 0.12 => "rlufdb",
            _ => "RLUFDB",
        };
        let letter = *letters.chars().collect::<Vec<_>>().choose(rng).unwrap();
        if letter.eq_ignore_ascii_case(&last) {
            continue;
        }
        last = letter;
        let suffix = ["", "", "'", "'", "2"].choose(rng).unwrap();
        words.push(format!("{letter}{suffix}"));
    }
    words.join(" ")
}

fn repeat(scramble: &str, turns: &str, ms: Option<u32>, pace: RepeatPace) -> Action {
    Action::Repeat {
        name: "Ada".into(),
        scramble: scramble.into(),
        turns: Some(turns.into()),
        turns_by: None,
        total_ms: ms,
        done_ms: None,
        pace,
    }
}

/// What the cube has to look like after a repeated solve, with white up and green in front.
fn after(scramble: &str, turns: &str) -> Cube {
    Cube::solved().turned(notation::parse(&format!("{scramble}\n{turns}")).unwrap().turns)
}

/// Every count of turns that matters, from the shortest time to minutes.
async fn ends_in_time(tips: Tips, profile: &str, seed: u64) {
    let mut rng = StdRng::seed_from_u64(seed);
    let b = Bench::new(tips, profile, seed).await;
    for count in [1, 2, 3, 21, 64] {
        for longer in [1.0, 1.02, 1.6, 9.0] {
            let turns = some_turns(&mut rng, count, 0.0);
            let shortest = b.machine.preview(repeat("", &turns, None, RepeatPace::Real)).await.unwrap();
            let ms = (shortest.timing.unwrap().total_ms as f32 * longer).ceil() as u32;
            let run = b.run(repeat("", &turns, Some(ms), RepeatPace::Real)).await;
            assert_eq!(run.outcome, Outcome::Done, "{:?}", run.problem);
            assert_eq!(b.cube(), after("", &turns), "{turns}");
            let clock = run.times.clock.unwrap();
            assert!(clock.ms.abs_diff(ms) <= 50 && !clock.limited, "{count} turns in {ms}: {clock:?}");
            println!("    {count} turns, wanted {ms} ms, took {} ms", clock.ms);
            // A single turn comes at the end of its time.
            if count > 1 {
                // The motor's last way to its own square may leave the tip alone.
                let moved = b.moved_for().as_millis() as u32;
                assert!((ms.saturating_sub(90)..=ms + 50).contains(&moved), "{count} turns in {ms}: {moved}");
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn robot_tips_end_in_time_at_the_speed_fast() {
    ends_in_time(Tips::Claw, "Fast", 501).await;
}

#[tokio::test(start_paused = true)]
async fn robot_tips_end_in_time_at_the_speed_full() {
    ends_in_time(Tips::Claw, "Full", 502).await;
}

#[tokio::test(start_paused = true)]
async fn robot_tips_end_in_time_at_the_speed_first_run() {
    ends_in_time(Tips::Claw, "First run", 503).await;
}

#[tokio::test(start_paused = true)]
async fn standard_tips_end_in_time() {
    ends_in_time(Tips::Corner, "Standard tips", 504).await;
}

#[tokio::test(start_paused = true)]
async fn more_turns_than_fit_in_one_message_end_in_time() {
    let mut rng = StdRng::seed_from_u64(505);
    let b = Bench::new(Tips::Claw, "Fast", 505).await;
    let turns = some_turns(&mut rng, 150, 0.1);
    for ms in [25_000, 60_000] {
        let run = b.run(repeat("", &turns, Some(ms), RepeatPace::Real)).await;
        let clock = run.times.clock.unwrap();
        assert!(clock.ms.abs_diff(ms) <= 50, "{clock:?}");
        assert_eq!(b.cube(), after("", &turns));
    }
}

#[tokio::test(start_paused = true)]
async fn looks_at_new_tips_fit_between_the_turns() {
    let b = Bench::with(Tips::Claw, "Fast", 506, 0).await;
    let turns = some_turns(&mut StdRng::seed_from_u64(506), 20, 0.0);
    let run = b.run(repeat("", &turns, Some(20_000), RepeatPace::Real)).await;
    let clock = run.times.clock.unwrap();
    println!("    wanted 20000 ms, took {} ms", clock.ms);
    assert!(clock.ms.abs_diff(20_000) <= 50 && !clock.limited, "{clock:?}");
    // There is no room for them here, so it takes longer and says so.
    let run = b.run(repeat("", &turns, Some(2_500), RepeatPace::Real)).await;
    let clock = run.times.clock.unwrap();
    assert!(clock.limited && clock.ms > 2_550, "{clock:?}");
    assert_eq!(b.cube(), after("", &turns));
}

/// A solve as a smart cube tells it: quick turns in a row, and pauses to look.
fn with_pauses(rng: &mut StdRng, count: usize) -> (String, Vec<u32>) {
    let (mut turns, mut done, mut last) = (Vec::new(), Vec::new(), ' ');
    while turns.len() < count {
        let face = *['R', 'U', 'F', 'D', 'L', 'B'].choose(rng).unwrap();
        // Two opposite faces right after each other would be a middle turn.
        if "RL UD FB".split(' ').any(|pair| pair.contains(face) && pair.contains(last)) {
            continue;
        }
        last = face;
        turns.push(format!("{face}{}", ["", "'", "2"].choose(rng).unwrap()));
        let looks = rng.random_bool(0.12);
        let pause = if looks { rng.random_range(700..2200) } else { rng.random_range(110..260) };
        done.push(done.last().map_or(0, |before| before + pause));
    }
    (turns.join(" "), done)
}

#[tokio::test(start_paused = true)]
async fn a_solve_is_repeated_with_the_persons_own_pauses() {
    for (tips, profile, seed) in [
        (Tips::Claw, "Full", 521),
        (Tips::Claw, "Fast", 522),
        (Tips::Claw, "Careful", 523),
        (Tips::Corner, "Standard tips", 524),
    ] {
        let mut rng = StdRng::seed_from_u64(seed);
        let b = Bench::new(tips, profile, seed).await;
        for (pace, by) in [(RepeatPace::Real, 1.0), (RepeatPace::Quarter, 4.0), (RepeatPace::Double, 0.5)] {
            let scramble = some_turns(&mut rng, 20, 0.0);
            let (turns, done) = with_pauses(&mut rng, 55);
            let ms = *done.last().unwrap();
            let action = Action::Repeat {
                name: "Your solve".into(),
                scramble: scramble.clone(),
                turns: Some(turns.clone()),
                turns_by: None,
                total_ms: Some(ms),
                done_ms: Some(done.clone()),
                pace,
            };
            let mut events = b.machine.subscribe().1;
            let ends = tokio::spawn(async move {
                let (mut began, mut ends) = (None, Vec::new());
                loop {
                    match events.recv().await.unwrap() {
                        Event::Run(run) if run.stage == Stage::Turn && !run.preparing => {
                            began = Some(Instant::now());
                        }
                        Event::StepDone { .. } if began.is_some() => ends.push(Instant::now()),
                        Event::RunEnded(run) if run.part_of.is_none() => return ends,
                        _ => {}
                    }
                }
            });
            let run = b.run(action).await;
            assert_eq!(run.outcome, Outcome::Done, "{:?}", run.problem);
            let clock = run.times.clock.unwrap();
            let ends = ends.await.unwrap();
            assert_eq!(ends.len(), done.len());
            // Measured backwards from a turn that was in time, since the first one can't be done before it begins.
            let wanted = |n: usize| Duration::from_millis(u64::from(done[n])).mul_f32(by);
            let first = (0..ends.len()).map(|n| ends[n] - wanted(n)).min().unwrap();
            let mut late: Vec<u128> =
                (0..ends.len()).map(|n| (ends[n] - wanted(n) - first).as_millis()).collect();
            late.sort_unstable();
            println!(
                "    {pace:?}: a solve of {:.1} s took {:.1} s. A turn was {} ms late in the middle, {} ms for 95 \
                 of 100",
                ms as f32 * by / 1000.0,
                clock.ms as f32 / 1000.0,
                late[late.len() / 2],
                late[late.len() * 95 / 100],
            );
            let quickest = match profile {
                "Full" => 0.5,
                "Fast" => 1.0,
                "Careful" => 4.0,
                _ => f32::INFINITY,
            };
            if by >= quickest {
                assert!(!clock.limited && clock.ms.abs_diff((ms as f32 * by) as u32) <= 50, "{clock:?}");
                assert!(late[late.len() * 95 / 100] < 100);
            }
            assert_eq!(clock.limited, clock.ms > clock.wanted_ms.unwrap() + 50);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_persons_solve_is_repeated_turn_for_turn() {
    for (tips, profile, seed) in [(Tips::Claw, "Fast", 511), (Tips::Corner, "Standard tips", 512)] {
        let mut rng = StdRng::seed_from_u64(seed);
        let b = Bench::new(tips, profile, seed).await;
        let way =
            twist_machine::orientation::Orientation::from_api(b.machine.snapshot().orientation.unwrap())
                .unwrap();
        for (pace, ms) in
            [(RepeatPace::Real, 14_000), (RepeatPace::Quarter, 56_000), (RepeatPace::Double, 7_000)]
        {
            let scramble = some_turns(&mut rng, 20, 0.0);
            let turns = some_turns(&mut rng, 30, 0.2);
            let mut events = b.machine.subscribe().1;
            let run = b.run(repeat(&scramble, &turns, Some(14_000), pace)).await;
            assert_eq!(run.outcome, Outcome::Done, "{:?}", run.problem);
            assert_eq!(b.cube(), way.load(&after(&scramble, &turns)), "{scramble} // {turns}");
            let clock = run.times.clock.unwrap();
            if tips == Tips::Claw {
                assert!(clock.ms.abs_diff(ms) <= 50 && !clock.limited, "{clock:?}");
            }

            // What everybody hears: the plan as the person wrote it, and each step as it's done.
            let (mut plan, mut steps) = (None::<Plan>, 0);
            while let Ok(event) = events.try_recv() {
                match event {
                    Event::Run(run) if !run.preparing => plan = run.plan.or(plan),
                    Event::StepDone { step, .. } if plan.is_some() => steps = step,
                    _ => {}
                }
            }
            let plan = plan.unwrap();
            let written: Vec<&str> = plan.written.iter().map(|w| w.text.as_str()).collect();
            assert_eq!(written, turns.split(' ').collect::<Vec<_>>());
            assert_eq!(plan.written.iter().map(|w| w.steps).sum::<u32>(), steps);
            for (w, text) in plan.written.iter().zip(&written) {
                let expected = match text.chars().next().unwrap() {
                    'x' | 'y' | 'z' => 0,
                    'M' | 'E' | 'S' if tips == Tips::Corner => 2,
                    _ => 1,
                };
                assert_eq!(w.steps, expected, "{text}");
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_armed_solve_starts_within_150_ms_and_ends_in_time() {
    for (tips, profile, ms) in [(Tips::Claw, "Fast", 12_000), (Tips::Corner, "Standard tips", 60_000)] {
        let b = Bench::new(tips, profile, 521).await;
        // As much as a mat may take to say that its clock runs.
        for late in [0, 100, 250].map(Duration::from_millis) {
            b.run(Action::Scramble { cube: None }).await;
            b.machine.arm(Action::SolveIn { total_ms: Some(ms) }).await.unwrap();
            sleep(Duration::from_secs(200)).await;
            *b.motion.lock().unwrap() = Motion::default();
            let (events, asked) = (b.machine.subscribe().1, Instant::now());
            b.machine.begin(asked - late).await.unwrap();
            let run = b.ended(events).await;
            assert_eq!(run.outcome, Outcome::Done, "{:?}", run.problem);
            assert!(b.cube().is_solved());
            let Motion { first, last, .. } = *b.motion.lock().unwrap();
            let (wait, all) = (first.unwrap() - asked, last.unwrap() - asked);
            println!("    started after {wait:?}, done after {all:?}");
            assert!(wait <= Duration::from_millis(150), "{wait:?}");
            // It has caught up with a start that it heard of late.
            let clock = run.times.clock.unwrap();
            assert!(
                (all + late).abs_diff(Duration::from_millis(ms.into())) <= Duration::from_millis(50),
                "{all:?}"
            );
            assert!(clock.ms.abs_diff(ms) <= 50 && !clock.limited, "{clock:?}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_opened_lid_ends_the_wait_and_nothing_moves() {
    let b = Bench::new(Tips::Claw, "Fast", 522).await;
    b.machine.arm(Action::SolveIn { total_ms: Some(9_000) }).await.unwrap();
    b.world.lock().lid_closed = false;
    sleep(Duration::from_millis(100)).await;
    b.world.lock().lid_closed = true;
    sleep(Duration::from_secs(3)).await;
    let before = b.cube();
    assert!(b.machine.armed().borrow().is_none());
    assert!(b.machine.begin(Instant::now()).await.is_err());
    sleep(Duration::from_secs(20)).await;
    assert_eq!(b.cube(), before);
}

#[tokio::test(start_paused = true)]
async fn a_solve_can_be_skipped_or_hurried_at_any_moment() {
    let mut rng = StdRng::seed_from_u64(531);
    let b = Bench::new(Tips::Claw, "Fast", 531).await;
    for n in 0..12 {
        b.run(Action::Scramble { cube: None }).await;
        let events = b.machine.subscribe().1;
        b.machine.act(Action::SolveIn { total_ms: Some(60_000) }).await.unwrap();
        sleep(Duration::from_millis(rng.random_range(0..30_000))).await;
        let (early, asked) = (if n % 2 == 0 { Early::Skip } else { Early::Hurry }, Instant::now());
        b.machine.end_early(early).await;
        if early == Early::Hurry {
            // Asking twice changes nothing.
            sleep(Duration::from_millis(rng.random_range(0..40))).await;
            b.machine.end_early(early).await;
        }
        let run = b.ended(events).await;
        assert!(asked.elapsed() < Duration::from_secs(5), "{early:?} took {:?}", asked.elapsed());
        let done = if early == Early::Skip { Outcome::Stopped } else { Outcome::Done };
        assert_eq!((run.outcome, run.problem.is_none()), (done, true), "{early:?}: {:?}", run.problem);
        assert!(early == Early::Skip || b.cube().is_solved());
        assert!(run.times.turn_ms.unwrap_or(0) <= run.times.total_ms.unwrap_or(0), "{:?}", run.times);
        let status = b.machine.snapshot().machine;
        assert!(status.square_known && status.blocked.is_none(), "{early:?}: {:?}", status.blocked);
    }
}

/// How far a turn begins from its even place at most, as a share of the time between two turns.
fn unevenness(plan: &Plan, timing: &Timing) -> f32 {
    let mut first = 0;
    let mut begins = Vec::new();
    for (place, w) in plan.written.iter().enumerate() {
        if w.steps > 0 {
            begins.push((place as f32, timing.starts_ms[first] as f32));
        }
        first += w.steps as usize;
    }
    let ((from, _), (to, end)) = (begins[0], begins[begins.len() - 1]);
    let gap = end / (to - from);
    begins.iter().map(|(place, at)| ((place - from) * gap - at).abs() / gap).fold(0.0, f32::max)
}

#[tokio::test(start_paused = true)]
#[ignore = "prints a table"]
async fn how_fast_a_persons_turns_can_be_repeated() {
    const PICKS: u64 = 200;
    let speeds = CLAW_SPEEDS
        .map(|s| (Tips::Claw, s))
        .into_iter()
        .chain([(Tips::Corner, "Standard tips"), (Tips::Corner, "First run")]);
    for (tips, profile) in speeds {
        let b = Bench::new(tips, profile, 541).await;
        for (kind, middle) in [("face and wide turns", 0.0), ("a quarter of them middle turns", 0.25)] {
            for count in [30, 45, 60] {
                let (mut times, mut evenness) = (Vec::new(), Vec::new());
                for seed in 0..PICKS {
                    let turns = some_turns(&mut StdRng::seed_from_u64(seed), count, middle);
                    let ask = |ms| b.machine.preview(repeat("", &turns, ms, RepeatPace::Real));
                    let ms = ask(None).await.unwrap().timing.unwrap().total_ms;
                    times.push(ms as f32 / 1000.0);
                    let off = [1.1, 1.5, 2.0].map(|by| (ms as f32 * by) as u32);
                    let mut row = [0.0; 3];
                    for (slot, ms) in row.iter_mut().zip(off) {
                        let plan = ask(Some(ms)).await.unwrap();
                        *slot = unevenness(&plan, plan.timing.as_ref().unwrap());
                    }
                    evenness.push(row);
                }
                times.sort_by(f32::total_cmp);
                let mean = |i: usize| evenness.iter().map(|e| e[i]).sum::<f32>() / PICKS as f32;
                println!(
                    "    {count} turns, {kind}: {:.2} s, from {:.2} to {:.2}. A turn is late by {:.1}, {:.1} and {:.1} turns at most with 10, 50 and 100% more time",
                    times[times.len() / 2],
                    times[0],
                    times[times.len() - 1],
                    mean(0),
                    mean(1),
                    mean(2),
                );
            }
        }
    }
}
