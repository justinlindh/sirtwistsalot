//! The physical truth of the mock machine. The simulated Pico moves it and the cameras look at it.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use twist_api::{Face, Filament, MockFault, MockStartTrouble, Tips};
use twist_cube::{Cube, Turn};

#[derive(Clone, Debug)]
pub struct World {
    /// The cube at the last square position of every face. `None` when the machine is empty.
    pub cube: Option<Cube>,
    /// How far each face has turned since then, clockwise in degrees, in `Face::MOTORS` order.
    pub turning: [f32; 6],
    /// How far each tip stands beyond its face, clockwise in degrees, in `Face::MOTORS` order.
    pub tip_error: [f32; 6],
    /// The cube was put in the wrong way round.
    pub loaded_wrong: bool,
    /// The cube's own faces that lie up and in front. `cube` doesn't depend on them: it is always as seen
    /// from the machine.
    pub up: Face,
    pub front: Face,
    /// The cube's pieces are solid colored plastic, instead of black with stickers.
    pub stickerless: bool,
    pub lid_closed: bool,
    pub lever_closed: bool,
    pub heat_tripped: bool,
    pub power_on: bool,
    /// The Raspberry Pi hasn't been shut down since the power came on.
    pub pi_on: bool,
    /// How often it was started.
    pub pi_starts: u32,
    pub start_trouble: Option<MockStartTrouble>,
    /// Somewhere else, where the machine knows no Wi-Fi.
    pub away: bool,
    pub start_pressed: bool,
    pub lights_on: bool,
    /// Each camera is plugged in where the other one should be.
    pub cables_swapped: bool,
    pub faults: Vec<MockFault>,
    /// Simulated seconds per real second.
    pub speed: f32,
    /// A motor told to accelerate faster than this loses its place, in degrees per second squared.
    pub slip_accel: f32,
    /// The same for a top speed, in degrees per second.
    pub slip_speed: f32,
    /// How far each tip has turned on its motor's shaft since its square was stored, clockwise in degrees, in
    /// `Face::MOTORS` order.
    pub mount: [f32; 6],
    /// How far each tip slips back on its shaft with every turn, in degrees.
    pub loose_mount: [f32; 6],
    /// How bright the light is in red, green and blue, 1 when new.
    pub light: [f32; 3],
    /// How much light each color of the cube reflects, if it isn't one of the usual cubes. Linear, in the order
    /// U R F D L B.
    pub shades: Option<[[f32; 3]; 6]>,
    /// Motors with their wires swapped, which turn the other way, in `Face::MOTORS` order.
    pub wired_backwards: [bool; 6],
    /// The tips that are really on the motors, whatever the software believes.
    pub tips: Tips,
    pub filament: Filament,
    /// The light of the room that gets in, as a share of the machine's own.
    pub room_light: f32,
    /// Slack between a tip and its face, from side to side in degrees.
    pub play: f32,
    /// Slack between a motor's hub and its tip, from side to side in degrees.
    pub hub_play: f32,
    /// A rubber ring carries each tip along with its hub until something holds the tip back. Without one, a tip
    /// stays where it is until the hub pushes it.
    pub ring_carries: bool,
    /// How often a motor ran into a face that couldn't turn.
    pub jams: u32,
    /// Turns of the cube, for a smart one that is inside. Only the last few, if nobody takes them.
    pub turned: VecDeque<Turn>,
}

const TURNS_KEPT: usize = 64;

/// Slack as drawn: tip to face, then hub to tip.
const fn slack(tips: Tips) -> (f32, f32) {
    match tips {
        Tips::Claw => (7.0, 0.0),
        Tips::Corner => (11.0, 4.0),
    }
}

impl Default for World {
    /// Lid and lever open, powered, and empty.
    fn default() -> Self {
        World {
            cube: None,
            turning: [0.0; 6],
            tip_error: [0.0; 6],
            loaded_wrong: false,
            up: Face::U,
            front: Face::F,
            stickerless: true,
            lid_closed: false,
            lever_closed: false,
            heat_tripped: false,
            power_on: true,
            pi_on: true,
            pi_starts: 1,
            start_trouble: None,
            away: false,
            start_pressed: false,
            lights_on: false,
            cables_swapped: false,
            faults: Vec::new(),
            speed: 1.0,
            slip_accel: 260_000.0,
            slip_speed: f32::INFINITY,
            mount: [0.0; 6],
            loose_mount: [0.0; 6],
            light: [1.0; 3],
            shades: None,
            wired_backwards: [false; 6],
            tips: Tips::Claw,
            filament: Filament::AsDrawn,
            room_light: 0.0012,
            play: slack(Tips::Claw).0,
            hub_play: slack(Tips::Claw).1,
            ring_carries: true,
            jams: 0,
            turned: VecDeque::new(),
        }
    }
}

impl World {
    pub fn loop_closed(&self) -> bool {
        self.lid_closed && self.lever_closed && !self.heat_tripped
    }

    /// The machine's switch. The Pi starts whenever the power comes on.
    pub fn switch(&mut self, on: bool) {
        if !on {
            (self.power_on, self.pi_on) = (false, false);
        } else if !self.power_on {
            self.power_on = true;
            self.start_pi();
        }
    }

    /// Also while it runs, which is a restart.
    pub fn start_pi(&mut self) {
        self.pi_on = true;
        self.pi_starts += 1;
    }

    /// Turns the cube, if there is one. The turn is relative to the machine.
    pub fn turn(&mut self, turn: Turn) {
        let Some(cube) = &mut self.cube else { return };
        cube.turn(turn);
        self.turned.push_back(turn);
        if self.turned.len() > TURNS_KEPT {
            self.turned.pop_front();
        }
    }

    /// Puts these tips on the motors.
    pub fn fit(&mut self, tips: Tips) {
        self.tips = tips;
        (self.play, self.hub_play) = slack(tips);
        (self.mount, self.loose_mount) = ([0.0; 6], [0.0; 6]);
    }

    pub fn has(&self, fault: &MockFault) -> bool {
        self.faults.contains(fault)
    }
}

#[derive(Clone, Default)]
pub struct SharedWorld(Arc<Mutex<World>>);

impl SharedWorld {
    pub fn new(world: World) -> Self {
        SharedWorld(Arc::new(Mutex::new(world)))
    }

    pub fn lock(&self) -> MutexGuard<'_, World> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn snapshot(&self) -> World {
        self.lock().clone()
    }
}
