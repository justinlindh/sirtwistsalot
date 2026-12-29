//! The person at the mock machine: lid, lever, buttons, faults and scenarios.

use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use rand::Rng;
use rand::seq::IndexedRandom;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use twist_api::{
    Face, MockAction, MockFault, MockScenario, MockSmartAction, MockSmartCube, MockState, Problem, Ring,
    SafetyState, Tips,
};
use twist_cube::{Amount, Cube, Turn, notation};

use crate::mat::MockMat;
use crate::pico::{FIVE_VOLTS_US, MockPico};
use crate::smart::SmartCubes;
use crate::world::{SharedWorld, World};

/// How often the page hears of changes that the machine makes by itself.
const LOOK: Duration = Duration::from_millis(50);
const SCRIPT_LOOK: Duration = Duration::from_millis(5);

/// Performs every [`MockAction`] on the mock machine, and tells how it looks.
pub struct MockMachine {
    world: SharedWorld,
    pico: Arc<MockPico>,
    mat: Arc<MockMat>,
    smart: SmartCubes,
    state: watch::Sender<MockState>,
    script: Mutex<Option<Script>>,
    /// To hand to scripts, which outlive the call that starts them.
    me: Weak<MockMachine>,
}

struct Script {
    id: String,
    task: JoinHandle<()>,
}

impl MockMachine {
    /// Must be called inside a Tokio runtime. `world` is the one that the Pico and the cameras share.
    pub fn start(world: SharedWorld, pico: Arc<MockPico>) -> Arc<Self> {
        let (mat, smart) = (MockMat::new(), SmartCubes::start(world.clone()));
        let state = watch::channel(describe(&world.snapshot(), &mat, smart.describe(), None)).0;
        let machine = Arc::new_cyclic(|me| MockMachine {
            world,
            pico,
            mat,
            smart,
            state,
            script: Mutex::new(None),
            me: me.clone(),
        });
        tokio::spawn(watch_world(Arc::downgrade(&machine)));
        machine
    }

    pub fn state(&self) -> watch::Receiver<MockState> {
        self.state.subscribe()
    }

    pub fn mat(&self) -> Arc<MockMat> {
        self.mat.clone()
    }

    /// The smart cubes, and the radio that hears them.
    pub fn smart(&self) -> SmartCubes {
        self.smart.clone()
    }

    pub fn scenarios() -> Vec<MockScenario> {
        let describe = |s: &Scenario| MockScenario {
            id: s.id.to_owned(),
            name: s.name.to_owned(),
            about: s.about.to_owned(),
        };
        SCENARIOS.iter().map(describe).collect()
    }

    /// Does one thing. Scenarios go on by themselves afterwards, until they end or a hand gets in the way.
    pub fn act(&self, action: MockAction) -> Result<(), Problem> {
        match &action {
            MockAction::Scenario { id } => self.play(id)?,
            MockAction::Demo => self.play(DEMO)?,
            MockAction::Speed { .. }
            | MockAction::StartTrouble { .. }
            | MockAction::Mat { .. }
            | MockAction::SmartCube { .. }
            | MockAction::Carry { .. } => {
                self.perform(&action)?;
            }
            _ => {
                self.stop_script();
                self.perform(&action)?;
            }
        }
        self.publish();
        Ok(())
    }

    fn perform(&self, action: &MockAction) -> Result<(), Problem> {
        match action {
            MockAction::Drain => {
                self.pico.board(|b| b.drain());
                return Ok(());
            }
            MockAction::Mat { action } => {
                self.mat.act(action);
                return Ok(());
            }
            _ => {}
        }
        let mut world = self.world.lock();
        match action {
            MockAction::Lid { closed } => world.lid_closed = *closed,
            MockAction::Lever { closed } => world.lever_closed = *closed,
            MockAction::Heat { tripped } => world.heat_tripped = *tripped,
            MockAction::Power { on } => world.switch(*on),
            MockAction::Start { pressed } => world.start_pressed = *pressed,
            MockAction::TakeCube => {
                within_reach(&world)?;
                self.smart.take_out(&mut world);
                take_cube(&mut world);
            }
            MockAction::PutCube { scrambled, up, front } => {
                within_reach(&world)?;
                let (up, front) = orientation(*up, *front)?;
                self.smart.take_out(&mut world);
                put_cube(&mut world, if *scrambled { scrambled_cube() } else { Cube::solved() });
                (world.up, world.front) = (up, front);
            }
            MockAction::FitTips { tips } => {
                within_reach(&world)?;
                if world.cube.is_some() {
                    let message = "The cube is in the way of the tips.";
                    return Err(problem("cube_inside", message, "Take it out first."));
                }
                world.fit(*tips);
            }
            MockAction::TipFilament { filament } => {
                within_reach(&world)?;
                world.filament = *filament;
            }
            MockAction::TurnByHand { text } => {
                within_reach(&world)?;
                let parsed = notation::parse(text).map_err(|e| bad_turns(&e))?;
                if world.cube.is_none() {
                    return Err(problem("no_cube", "There is no cube in the machine.", "Put one in first."));
                }
                parsed.turns.into_iter().for_each(|t| world.turn(t));
            }
            MockAction::SmartCube { model, act } => {
                if matches!(act, MockSmartAction::PutIn) {
                    within_reach(&world)?;
                    let (up, front) = orientation(None, None)?;
                    self.smart.take_out(&mut world);
                    put_cube(&mut world, Cube::solved());
                    (world.up, world.front) = (up, front);
                }
                self.smart.act(&mut world, *model, act).map_err(|e| bad_turns(&e))?;
            }
            MockAction::Fault { fault, on } => {
                world.faults.retain(|f| f != fault);
                if *on {
                    world.faults.push(fault.clone());
                }
            }
            MockAction::Speed { factor } => {
                if !factor.is_finite() {
                    return Err(problem("bad_speed", "That isn't a speed.", "Choose one from 0.1 to 50."));
                }
                world.speed = factor.clamp(0.1, 50.0);
            }
            MockAction::RestartPi | MockAction::ShutDownPi if !world.pi_on => {
                let message = "The Raspberry Pi is off.";
                return Err(problem("pi_off", message, "Switch the power off and on again."));
            }
            MockAction::RestartPi => world.start_pi(),
            MockAction::ShutDownPi => world.pi_on = false,
            MockAction::StartTrouble { trouble } => world.start_trouble = *trouble,
            MockAction::Carry { away } => world.away = *away,
            // Done above, or played by `act` and never part of a script.
            MockAction::Drain | MockAction::Mat { .. } | MockAction::Scenario { .. } | MockAction::Demo => {}
        }
        Ok(())
    }

    fn publish(&self) {
        let playing = self.script().as_ref().map(|s| s.id.clone());
        let state = describe(&self.world.snapshot(), &self.mat, self.smart.describe(), playing);
        self.state.send_if_modified(|old| {
            let changed = key(old) != key(&state);
            *old = state;
            changed
        });
    }

    // ---- Scenarios ----

    fn script(&self) -> MutexGuard<'_, Option<Script>> {
        self.script.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn stop_script(&self) {
        if let Some(script) = self.script().take() {
            script.task.abort();
            // It may have been holding the button.
            self.world.lock().start_pressed = false;
        }
    }

    fn play(&self, id: &str) -> Result<(), Problem> {
        let scenario = SCENARIOS.iter().find(|s| s.id == id).ok_or_else(|| {
            problem("no_such_scenario", "There is no such scenario.", "Choose one from the list.")
        })?;
        self.stop_script();
        // Held while the task starts, so that it can't end before it's written down.
        let mut script = self.script();
        let me = self.me.clone();
        let task = tokio::spawn(async move {
            'script: for part in scenario.script {
                for line in *part {
                    if !follow(&me, line).await {
                        break 'script;
                    }
                }
            }
            if let Some(machine) = me.upgrade() {
                machine.script().take();
                machine.publish();
            }
        });
        *script = Some(Script { id: id.to_owned(), task });
        Ok(())
    }

    /// Someone who sets up a machine that works, whatever state it was left in, and opens it.
    fn tidy_up(&self) {
        let mut world = self.world.lock();
        world.faults.clear();
        world.lid_closed = false;
        world.lever_closed = false;
        world.heat_tripped = false;
        world.start_pressed = false;
    }

    fn sees(&self, sight: Sight) -> bool {
        let Some(status) = self.pico.status() else { return false };
        match sight {
            Sight::Ready => status.safety == SafetyState::Ready,
            Sight::Turning => status.motors_on && self.world.lock().turning.iter().any(|t| t.abs() > 20.0),
            Sight::KnowsCornerTips => self.pico.board(|b| b.believed_tips()) == Tips::Corner,
            Sight::Still => status.safety != SafetyState::Moving,
            Sight::Green => status.ring == Ring::Green,
            Sight::Red => status.ring == Ring::Red,
            Sight::Blue => status.ring == Ring::Blue,
        }
    }
}

/// Does one line of a script. False if the machine never got to where the script could go on.
async fn follow(me: &Weak<MockMachine>, line: &Line) -> bool {
    let (sight, ms) = match line {
        Line::Do(action) => {
            let Some(machine) = me.upgrade() else { return false };
            let done = machine.perform(action);
            machine.publish();
            return done.is_ok();
        }
        Line::TidyUp => {
            let Some(machine) = me.upgrade() else { return false };
            machine.tidy_up();
            let square = machine.pico.status().is_some_and(|s| s.square_known);
            if !square {
                machine.world.lock().power_on = false;
                machine.pico.board(|b| {
                    // Long enough for the Pico to go off.
                    b.advance(FIVE_VOLTS_US);
                    b.set_up_again();
                });
            }
            let mut world = machine.world.lock();
            world.power_on = true;
            if !world.pi_on {
                world.start_pi();
            }
            drop(world);
            machine.publish();
            return true;
        }
        Line::EraseFlash => {
            let Some(machine) = me.upgrade() else { return false };
            machine.pico.board(|b| b.erase_flash());
            return true;
        }
        Line::Wait(ms) => (None, *ms),
        Line::Until(sight, ms) => (Some(*sight), *ms),
    };
    // On the machine's own clock, so a script works at any speed.
    let mut end = None;
    loop {
        {
            let Some(machine) = me.upgrade() else { return false };
            if sight.is_some_and(|s| machine.sees(s)) {
                return true;
            }
            let now = machine.pico.now();
            if now >= *end.get_or_insert(now + u64::from(ms) * 1000) {
                return sight.is_none();
            }
        }
        tokio::time::sleep(SCRIPT_LOOK).await;
    }
}

async fn watch_world(machine: Weak<MockMachine>) {
    let mut look = tokio::time::interval(LOOK);
    loop {
        look.tick().await;
        let Some(machine) = machine.upgrade() else { return };
        machine.publish();
    }
}

fn describe(world: &World, mat: &MockMat, smart: Vec<MockSmartCube>, scenario: Option<String>) -> MockState {
    MockState {
        lid_closed: world.lid_closed,
        lever_closed: world.lever_closed,
        heat_tripped: world.heat_tripped,
        power_on: world.power_on,
        cube: world.cube.map(|c| c.to_string()),
        up: world.up,
        front: world.front,
        tips: world.tips,
        filament: world.filament,
        faults: world.faults.clone(),
        speed: world.speed,
        scenario,
        pi_on: world.pi_on,
        start_trouble: world.start_trouble,
        away: world.away,
        mat: mat.look(),
        smart,
    }
}

/// Everything in a state, to compare two of them.
fn key(s: &MockState) -> impl PartialEq + '_ {
    let switches = (s.lid_closed, s.lever_closed, s.heat_tripped, s.power_on);
    // A running display changes all the time, and the page counts along by itself.
    let mat = twist_api::MockMat { ms: if s.mat.running { 0 } else { s.mat.ms }, ..s.mat.clone() };
    let cubes = (&s.cube, s.up, s.front, s.tips, s.filament, &s.smart);
    (switches, cubes, &s.faults, s.speed, &s.scenario, s.pi_on, s.start_trouble, s.away, mat)
}

fn problem(code: &str, message: &str, fix: &str) -> Problem {
    Problem { code: code.to_owned(), message: message.to_owned(), fix: Some(fix.to_owned()) }
}

fn bad_turns(e: &notation::NotationError) -> Problem {
    problem("bad_turns", &e.message, "Write turns such as R U2 F'.")
}

fn within_reach(world: &World) -> Result<(), Problem> {
    if world.lid_closed {
        return Err(problem("lid_closed", "The lid is closed.", "Open it to reach the cube."));
    }
    if world.lever_closed {
        return Err(problem("lever_closed", "The lever holds the cube.", "Pull it out first."));
    }
    Ok(())
}

/// The angle to the nearest quarter turn, since the tips look the same after each.
fn from_square(degrees: f32) -> f32 {
    degrees - (degrees / 90.0).round() * 90.0
}

/// Which faces of the cube lie up and in front. Picks what isn't given.
fn orientation(up: Option<Face>, front: Option<Face>) -> Result<(Face, Face), Problem> {
    let mut fitting = Vec::new();
    for u in Face::ALL.into_iter().filter(|u| up.is_none_or(|up| up == *u)) {
        for f in Face::ALL.into_iter().filter(|f| front.is_none_or(|front| front == *f)) {
            if u != f && u != f.opposite() {
                fitting.push((u, f));
            }
        }
    }
    fitting.choose(&mut rand::rng()).copied().ok_or_else(|| {
        problem(
            "bad_orientation",
            "Those two faces aren't next to each other.",
            "Choose two that share an edge, such as white and green.",
        )
    })
}

/// The tips stay as they are. Without a face, `turning` is the angle of the bare tip.
fn take_cube(world: &mut World) {
    world.cube = None;
    for i in 0..6 {
        world.turning[i] = from_square(world.turning[i] + world.tip_error[i]);
        world.tip_error[i] = 0.0;
    }
}

fn put_cube(world: &mut World, cube: Cube) {
    take_cube(world);
    // Every face of the new cube is square, whatever the tips are.
    world.tip_error = std::mem::take(&mut world.turning);
    world.cube = Some(cube);
}

/// Turned by hand for long enough that any state is about as likely as any other.
fn scrambled_cube() -> Cube {
    let mut rng = rand::rng();
    let amounts = [Amount::Cw, Amount::Half, Amount::Ccw];
    let turns = (0..100).map(|_| {
        let amount = *amounts.choose(&mut rng).unwrap_or(&Amount::Cw);
        Turn::new(Face::ALL[rng.random_range(0..6)], amount)
    });
    Cube::solved().turned(turns)
}

struct Scenario {
    id: &'static str,
    name: &'static str,
    about: &'static str,
    /// In parts, since most begin alike.
    script: &'static [&'static [Line]],
}

enum Line {
    Do(MockAction),
    /// Clears every fault, opens lid and lever, and makes sure that square is known.
    TidyUp,
    EraseFlash,
    /// Milliseconds on the machine's clock.
    Wait(u32),
    /// Gives up after so many milliseconds, and ends the script.
    Until(Sight, u32),
}

/// What the person at the machine waits for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sight {
    Ready,
    /// The software knows that corner tips are fitted.
    KnowsCornerTips,
    /// A face is on its way.
    Turning,
    Still,
    Green,
    Red,
    Blue,
}

use Line::{Do, EraseFlash, TidyUp, Until, Wait};
use MockAction::{Fault, FitTips, Lever, Lid, Power, PutCube, Start, TakeCube};

const DEMO: &str = "demo";
const OPEN: Line = Do(Lid { closed: false });
const CLOSE: Line = Do(Lid { closed: true });
const LEVER_IN: Line = Do(Lever { closed: true });
const SCRAMBLED: Line = Do(PutCube { scrambled: true, up: None, front: None });
const PRESS: Line = Do(Start { pressed: true });
const RELEASE: Line = Do(Start { pressed: false });
const GO_ON: u32 = 60_000;

/// Loads a scrambled cube any way round, and leaves enough time for the loading photos.
const LOAD: &[Line] = &[TidyUp, SCRAMBLED, Wait(1500), LEVER_IN, CLOSE, Until(Sight::Ready, 5000), Wait(300)];
const TAP: &[Line] = &[PRESS, Wait(150), RELEASE];
const HOLD: &[Line] = &[PRESS, Wait(1500), RELEASE];
/// Reading, planning and turning take their time.
const TURNING: &[Line] = &[Until(Sight::Turning, GO_ON)];
const OPEN_AND_CLOSE: &[Line] = &[OPEN, Wait(2000), CLOSE];

static SCENARIOS: [Scenario; 11] = [
    Scenario {
        id: DEMO,
        name: "Demo",
        about: "Loads a scrambled cube any way round, closes everything and presses Start.",
        script: &[&[Until(Sight::Still, GO_ON)], LOAD, TAP],
    },
    Scenario {
        id: "first_power_up",
        name: "First power-up",
        about: "A machine that was never set up. It has no cube, and doesn't know where square is.",
        script: &[&[
            Do(Power { on: false }),
            OPEN,
            Do(Lever { closed: false }),
            Do(TakeCube),
            Wait(500),
            EraseFlash,
            Wait(1000),
            Do(Power { on: true }),
        ]],
    },
    Scenario {
        id: "solve_again",
        name: "Solve, scramble and solve again",
        about: "Three runs in a row with the lid shut: a tap, a hold and another tap.",
        script: &[
            LOAD,
            TAP,
            &[Until(Sight::Green, GO_ON), Wait(1500)],
            HOLD,
            TURNING,
            &[Until(Sight::Blue, GO_ON), Wait(1500)],
            TAP,
            TURNING,
            &[Until(Sight::Green, GO_ON)],
        ],
    },
    Scenario {
        id: "corner_tips",
        name: "Standard tips and an ordinary cube",
        about: "Swaps the tips and solves a cube without robot caps, slowly. The machine sees which tips it has.",
        script: &[
            &[
                Until(Sight::Still, GO_ON),
                TidyUp,
                Do(TakeCube),
                Do(FitTips { tips: Tips::Corner }),
                Until(Sight::KnowsCornerTips, GO_ON),
            ],
            LOAD,
            TAP,
            TURNING,
            &[Until(Sight::Green, GO_ON)],
        ],
    },
    Scenario {
        id: "lid_opened",
        name: "Lid opened during a turn",
        about: "The motors stop at once. Closing the lid alone starts nothing.",
        script: &[LOAD, TAP, TURNING, OPEN_AND_CLOSE],
    },
    Scenario {
        id: "start_stops",
        name: "Start pressed during a turn",
        about: "The motors stop at once. The next press solves the cube from where it stands.",
        script: &[
            LOAD,
            TAP,
            TURNING,
            TAP,
            &[Until(Sight::Red, 5000), Wait(2000)],
            TAP,
            &[Until(Sight::Green, GO_ON)],
        ],
    },
    Scenario {
        id: "motor_fuse",
        name: "MOTORS fuse blows",
        about: "The motors lose their power during a turn. After a new fuse, the lid must be opened and closed.",
        script: &[
            LOAD,
            TAP,
            TURNING,
            &[Do(Fault { fault: MockFault::MotorFuse, on: true }), Until(Sight::Red, 5000), Wait(3000)],
            &[Do(Fault { fault: MockFault::MotorFuse, on: false }), Wait(2000)],
            OPEN_AND_CLOSE,
        ],
    },
    Scenario {
        id: "switch_stuck",
        name: "Motor switch stuck",
        about: "The motors keep their power with the lid open. Only pulling the plug helps.",
        script: &[
            LOAD,
            &[
                Do(Fault { fault: MockFault::SwitchStuck, on: true }),
                OPEN,
                Until(Sight::Red, 10_000),
                Wait(3000),
                Do(Power { on: false }),
                Do(Fault { fault: MockFault::SwitchStuck, on: false }),
                Wait(3000),
                Do(Power { on: true }),
            ],
        ],
    },
    Scenario {
        id: "driver_fault",
        name: "Motor driver trips",
        about: "A driver reports a fault during a turn. Opening the lid resets it.",
        script: &[
            LOAD,
            TAP,
            TURNING,
            &[Do(Fault { fault: MockFault::DriverFault, on: true }), Until(Sight::Red, 1000), Wait(4000)],
            OPEN_AND_CLOSE,
        ],
    },
    Scenario {
        id: "link_frozen",
        name: "Pi and Pico lose touch",
        about: "The Pico finishes the turn in progress and stops, without being told.",
        script: &[
            LOAD,
            TAP,
            TURNING,
            &[
                Do(Fault { fault: MockFault::LinkFrozen, on: true }),
                Until(Sight::Still, 10_000),
                Wait(4000),
                Do(Fault { fault: MockFault::LinkFrozen, on: false }),
            ],
        ],
    },
    Scenario {
        id: "power_cut",
        name: "Power cut during a turn",
        about: "The plug is pulled and put back. The machine starts again, and knows that it was interrupted.",
        script: &[
            LOAD,
            TAP,
            TURNING,
            &[Do(Power { on: false }), Wait(4000), Do(Power { on: true }), Wait(10_000)],
            OPEN_AND_CLOSE,
        ],
    },
];
