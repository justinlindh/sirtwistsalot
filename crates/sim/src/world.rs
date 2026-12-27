//! The physical truth of the mock machine. The simulated Pico moves it and the cameras look at it.

use std::sync::{Arc, Mutex, MutexGuard};

use twist_api::MockFault;
use twist_cube::Cube;

#[derive(Clone, Debug)]
pub struct World {
    /// The cube at the last square position of every face. `None` when the machine is empty.
    pub cube: Option<Cube>,
    /// How far each face has turned since then, clockwise in degrees, in `Face::MOTORS` order.
    pub turning: [f32; 6],
    /// How far each tip stands from square, clockwise in degrees, in `Face::MOTORS` order.
    pub tip_error: [f32; 6],
    /// The cube was put in the wrong way round.
    pub loaded_wrong: bool,
    pub lid_closed: bool,
    pub lever_closed: bool,
    pub heat_tripped: bool,
    pub stop_pressed: bool,
    pub power_on: bool,
    pub start_pressed: bool,
    pub lights_on: bool,
    pub faults: Vec<MockFault>,
    /// Simulated seconds per real second.
    pub speed: f32,
    /// A motor told to accelerate faster than this loses its place, in degrees per second squared.
    pub slip_accel: f32,
    /// Motors with their wires swapped, which turn the other way, in `Face::MOTORS` order.
    pub wired_backwards: [bool; 6],
}

impl Default for World {
    /// Lid and lever open, powered, and empty.
    fn default() -> Self {
        World {
            cube: None,
            turning: [0.0; 6],
            tip_error: [0.0; 6],
            loaded_wrong: false,
            lid_closed: false,
            lever_closed: false,
            heat_tripped: false,
            stop_pressed: false,
            power_on: true,
            start_pressed: false,
            lights_on: false,
            faults: Vec::new(),
            speed: 1.0,
            slip_accel: 260_000.0,
            wired_backwards: [false; 6],
        }
    }
}

impl World {
    pub fn loop_closed(&self) -> bool {
        self.lid_closed && self.lever_closed && !self.heat_tripped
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
