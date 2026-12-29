//! Simulated smart cubes, and the radio that finds them. They speak the packets of real ones.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use async_trait::async_trait;
use rand::Rng;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep, sleep_until};
use twist_api::{MockFault, MockModel, MockSmartAction, MockSmartCube};
use twist_cube::{Cube, Turn, notation};
use twist_machine::orientation::Orientation;
use twist_smartcube::Address;
use twist_smartcube::events::quarters;
use twist_smartcube::packet::Generation;
use twist_smartcube::pretend::Pretend;
use twist_smartcube::radio::{Found, Link, Radio, RadioError};

use crate::world::{SharedWorld, World};

const STEP: Duration = Duration::from_millis(5);
/// How often a cube says that it's there.
const CALL: Duration = Duration::from_millis(100);
const CONNECT: Duration = Duration::from_millis(400);
/// How long a packet is on its way.
const AIR: Duration = Duration::from_millis(15);
/// Between two turns of a hand, at normal speed.
const TURN: Duration = Duration::from_millis(180);
const AWAKE: Duration = Duration::from_secs(120);
/// How often a cube with a gyroscope tells how it's held.
const HELD: Duration = Duration::from_millis(50);
/// Out of 100, if it loses any.
const LOSS: u32 = 20;

/// One cube, in a hand or in the machine.
struct Toy {
    model: MockModel,
    address: Address,
    /// How it really is, the usual way.
    real: Cube,
    pretend: Pretend,
    awake_until: Instant,
    in_machine: bool,
    loses_packets: bool,
    connection: Option<mpsc::UnboundedSender<Sent>>,
    /// Turns that the hand has yet to make.
    todo: VecDeque<Turn>,
    next_turn: Instant,
    way: [f32; 4],
    towards: [f32; 4],
    next_held: Instant,
}

/// A packet on its way, with the time it arrives.
type Sent = (Instant, Vec<u8>);

fn generation(model: MockModel) -> Generation {
    match model {
        MockModel::GanI3 => Generation::Two,
        MockModel::GanICarry4 => Generation::Four,
    }
}

fn name(model: MockModel) -> &'static str {
    match model {
        MockModel::GanI3 => "GANi3-01",
        MockModel::GanICarry4 => "GANic4-02",
    }
}

impl Toy {
    fn new(model: MockModel) -> Self {
        let address = Address([0xC0, 0, 0, 0, 0, if model == MockModel::GanI3 { 1 } else { 2 }]);
        let now = Instant::now();
        let ahead = [0.0, 0.0, 0.0, 1.0];
        Toy {
            model,
            address,
            real: Cube::solved(),
            pretend: Pretend::new(generation(model), address, Cube::solved()),
            awake_until: now,
            in_machine: false,
            loses_packets: false,
            connection: None,
            todo: VecDeque::new(),
            next_turn: now,
            way: ahead,
            towards: ahead,
            next_held: now,
        }
    }

    fn awake(&self) -> bool {
        self.awake_until > Instant::now()
    }

    fn send(&mut self, packet: Vec<u8>) {
        let lost = self.loses_packets && rand::rng().random_range(0..100) < LOSS;
        if let Some(connection) = self.connection.as_ref().filter(|_| !lost)
            && connection.send((Instant::now() + AIR, packet)).is_err()
        {
            self.connection = None;
        }
    }

    /// Turns it, wherever it is. The usual way.
    fn turn(&mut self, turn: Turn, clock: u64) {
        self.awake_until = Instant::now() + AWAKE;
        for turn in quarters(turn) {
            self.real.turn(turn);
            let packet = self.pretend.turn(turn, clock);
            self.send(packet);
        }
    }

    /// Moves a little towards how it's meant to be held.
    fn swing(&mut self) {
        let dot: f32 = self.way.iter().zip(self.towards).map(|(a, b)| a * b).sum();
        // Both signs mean the same, and one of them is nearer.
        let sign = if dot < 0.0 { -1.0 } else { 1.0 };
        let mixed: [f32; 4] = std::array::from_fn(|i| self.way[i] * 0.7 + sign * self.towards[i] * 0.3);
        let length = mixed.iter().map(|v| v * v).sum::<f32>().sqrt();
        self.way = mixed.map(|v| v / length);
    }

    fn describe(&self) -> MockSmartCube {
        MockSmartCube {
            model: self.model,
            cube: self.real.to_string(),
            awake: self.awake(),
            connected: self.connection.is_some(),
            in_machine: self.in_machine,
            loses_packets: self.loses_packets,
            battery: self.pretend.battery,
        }
    }
}

struct Toys {
    toys: Mutex<Vec<Toy>>,
    world: SharedWorld,
    began: Instant,
}

/// All smart cubes of the person at the mock machine. It is also the radio that hears them.
#[derive(Clone)]
pub struct SmartCubes(Arc<Toys>);

/// How the cube lies in the machine.
fn lies(world: &World) -> Orientation {
    Orientation::new(world.up, world.front).unwrap_or_default()
}

impl SmartCubes {
    /// Must be called inside a Tokio runtime.
    pub fn start(world: SharedWorld) -> Self {
        let toys = Arc::new(Toys { toys: Mutex::default(), world, began: Instant::now() });
        tokio::spawn(live(Arc::downgrade(&toys)));
        SmartCubes(toys)
    }

    fn toys(&self) -> MutexGuard<'_, Vec<Toy>> {
        self.0.toys()
    }

    pub fn describe(&self) -> Vec<MockSmartCube> {
        self.toys().iter().map(Toy::describe).collect()
    }

    /// `world` is locked by the caller, always before the cubes are.
    pub fn act(
        &self,
        world: &mut World,
        model: MockModel,
        act: &MockSmartAction,
    ) -> Result<(), notation::NotationError> {
        let mut toys = self.toys();
        let toy = match toys.iter().position(|t| t.model == model) {
            Some(i) => &mut toys[i],
            None => {
                toys.push(Toy::new(model));
                let last = toys.len() - 1;
                &mut toys[last]
            }
        };
        match act {
            MockSmartAction::Turn { text } => {
                let turns = notation::parse(text)?.turns;
                toy.awake_until = Instant::now() + AWAKE;
                if !toy.in_machine {
                    toy.todo.extend(turns);
                }
            }
            MockSmartAction::Hold => {
                let mut rng = rand::rng();
                let way: [f32; 4] = std::array::from_fn(|_| rng.random_range(-1.0..1.0));
                let length = way.iter().map(|v| v * v).sum::<f32>().sqrt().max(0.1);
                toy.towards = way.map(|v| v / length);
                toy.awake_until = Instant::now() + AWAKE;
            }
            MockSmartAction::PutIn => {
                toy.todo.clear();
                toy.in_machine = true;
                world.cube = Some(lies(world).load(&toy.real));
            }
            MockSmartAction::Sleep => {
                toy.awake_until = Instant::now();
                let goodbye = toy.pretend.goodbye();
                toy.send(goodbye);
                toy.connection = None;
            }
            MockSmartAction::CutOff => toy.connection = None,
            MockSmartAction::LosePackets { on } => toy.loses_packets = *on,
            MockSmartAction::Confuse => {
                let mut rng = rand::rng();
                let turns: Vec<Turn> = (0..20)
                    .map(|_| {
                        Turn::new(twist_types::Face::ALL[rng.random_range(0..6)], twist_types::Amount::Cw)
                    })
                    .collect();
                toy.pretend.believed = toy.pretend.believed.turned(turns);
                // It only comes about while nobody listens, such as with an empty battery.
                toy.connection = None;
            }
            MockSmartAction::Battery { percent } => {
                toy.pretend.battery = (*percent).min(100);
                // Cubes say it when it's asked for, which is at the latest when they connect.
                toy.connection = None;
            }
        }
        Ok(())
    }

    /// Whatever is in the machine is taken out. A smart cube comes back into the hand. `world` is locked by the
    /// caller, as in [`SmartCubes::act`].
    pub fn take_out(&self, world: &mut World) {
        self.0.take_out(&mut self.toys(), world);
    }
}

impl Toys {
    fn toys(&self) -> MutexGuard<'_, Vec<Toy>> {
        self.toys.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The cube's own clock, in milliseconds.
    fn clock(&self) -> u64 {
        self.began.elapsed().as_millis() as u64
    }

    /// The smart cube in the machine makes the turns that the machine has done.
    fn follow_machine(&self, toys: &mut [Toy], world: &mut World) {
        let lies = lies(world);
        for turn in world.turned.drain(..) {
            for toy in toys.iter_mut().filter(|t| t.in_machine) {
                toy.turn(Turn::new(lies.color_at(turn.face), turn.amount), self.clock());
            }
        }
    }

    fn take_out(&self, toys: &mut [Toy], world: &mut World) {
        self.follow_machine(toys, world);
        toys.iter_mut().for_each(|t| t.in_machine = false);
    }

    fn step(&self) {
        let now = Instant::now();
        let clock = self.clock();
        let mut world = self.world.lock();
        let mut toys = self.toys();
        self.follow_machine(&mut toys, &mut world);
        let speed = world.speed;
        drop(world);
        for toy in toys.iter_mut() {
            if !toy.in_machine
                && toy.next_turn <= now
                && let Some(turn) = toy.todo.pop_front()
            {
                toy.turn(turn, clock);
                toy.next_turn = now + TURN.div_f32(speed);
            }
            if toy.connection.is_some() {
                // Nobody knows if real ones do that, and it's the harder case.
                toy.awake_until = toy.awake_until.max(now + AWAKE);
            }
            if toy.model == MockModel::GanI3 && toy.next_held <= now {
                toy.next_held = now + HELD;
                toy.swing();
                let held = toy.pretend.held(toy.way);
                toy.send(held);
            }
        }
    }
}

async fn live(toys: Weak<Toys>) {
    let mut step = tokio::time::interval(STEP);
    step.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        step.tick().await;
        let Some(toys) = toys.upgrade() else { return };
        toys.step();
    }
}

#[async_trait]
impl Radio for SmartCubes {
    async fn look(&self, found: mpsc::Sender<Found>) -> RadioError {
        loop {
            if self.unplugged() {
                return RadioError::Missing;
            }
            let calling: Vec<Found> = self
                .toys()
                .iter()
                .filter(|t| t.awake() && t.connection.is_none())
                .map(|t| Found {
                    address: t.address,
                    name: name(t.model).into(),
                    signal: Some(-55),
                    connected: false,
                })
                .collect();
            for cube in calling {
                if found.send(cube).await.is_err() {
                    return RadioError::Failed("nobody listens".into());
                }
            }
            sleep(CALL).await;
        }
    }

    async fn connect(&self, cube: &Found) -> Result<Link, RadioError> {
        sleep(CONNECT).await;
        if self.unplugged() {
            return Err(RadioError::Missing);
        }
        let (sender, on_their_way) = mpsc::unbounded_channel();
        let generation = {
            let mut toys = self.toys();
            let toy = toys.iter_mut().find(|t| t.address == cube.address && t.awake());
            let toy = toy.ok_or(RadioError::Timeout)?;
            toy.connection = Some(sender);
            generation(toy.model)
        };
        let (packets, inbox) = mpsc::channel(256);
        let (outbox, commands) = mpsc::channel(16);
        let (done, closed) = oneshot::channel::<()>();
        tokio::spawn(carry(self.clone(), cube.address, on_their_way, packets, commands, done));
        Ok(Link {
            generation,
            addresses: vec![cube.address],
            packets: inbox,
            commands: outbox,
            closed: tokio::spawn(async move { drop(closed.await) }),
        })
    }
}

impl SmartCubes {
    fn unplugged(&self) -> bool {
        self.0.world.lock().has(&MockFault::NoBluetooth)
    }
}

/// Brings packets there and commands back, until one side ends it.
async fn carry(
    cubes: SmartCubes,
    address: Address,
    mut on_their_way: mpsc::UnboundedReceiver<Sent>,
    packets: mpsc::Sender<Vec<u8>>,
    mut commands: mpsc::Receiver<Vec<u8>>,
    _done: oneshot::Sender<()>,
) {
    let mut look = tokio::time::interval(CALL);
    let of_toy = |act: &mut dyn FnMut(&mut Toy)| {
        cubes.toys().iter_mut().filter(|t| t.address == address).for_each(act);
    };
    loop {
        tokio::select! {
            sent = on_their_way.recv() => {
                let Some((at, packet)) = sent else { return };
                sleep_until(at).await;
                if packets.send(packet).await.is_err() {
                    break;
                }
            }
            command = commands.recv() => {
                let Some(command) = command else { break };
                of_toy(&mut |toy| match toy.pretend.answer(&command) {
                    Ok(Some(answer)) => toy.send(answer),
                    Ok(None) => {}
                    Err(_) => toy.connection = None,
                });
            }
            _ = look.tick() => if cubes.unplugged() || packets.is_closed() {
                break;
            }
        }
    }
    of_toy(&mut |toy| toy.connection = None);
}
