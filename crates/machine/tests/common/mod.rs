#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::broadcast;
use tokio::time::{sleep, timeout};
use twist_api::{Action, Event, Problem, RunSummary, Settings};
use twist_cube::Cube;
use twist_machine::Machine;
use twist_machine::brains::Planner;
use twist_machine::fakes::{FakePlanner, MemoryStore, Rig};
use twist_types::Press;

pub struct Bench {
    pub rig: Rig,
    pub store: MemoryStore,
    pub machine: Machine,
    pub events: broadcast::Receiver<Event>,
}

pub async fn wait(ms: u64) {
    sleep(Duration::from_millis(ms)).await;
}

pub fn scrambled(text: &str) -> Cube {
    Cube::solved().turned(FakePlanner.parse(text).unwrap().turns)
}

pub fn turns(text: &str) -> Action {
    Action::Turns { text: text.into() }
}

impl Bench {
    /// Lid open, nothing inside.
    pub async fn open(store: MemoryStore) -> Bench {
        let rig = Rig::default();
        let machine = rig.machine(Arc::new(store.clone()));
        let events = machine.subscribe().1;
        wait(100).await;
        Bench { rig, store, machine, events }
    }

    /// Calibrated, with this cube loaded and the lid closed.
    pub async fn ready(cube: Cube) -> Bench {
        let b = Bench::open(MemoryStore::calibrated()).await;
        b.load(cube).await;
        assert_eq!(b.blocked(), None);
        b
    }

    pub async fn armed(cube: Cube) -> Bench {
        let mut b = Bench::ready(cube).await;
        b.arm().await;
        b.events = b.machine.subscribe().1;
        b
    }

    /// As if Start had been pressed not long ago.
    pub async fn arm(&self) {
        self.rig.status(|s| {
            s.safety = twist_types::SafetyState::Armed;
            s.armed_ms_left = 300_000;
        });
        wait(100).await;
    }

    pub async fn load(&self, cube: Cube) {
        self.rig.open();
        self.rig.put_cube(cube);
        wait(1200).await;
        self.rig.close();
        wait(100).await;
    }

    pub fn blocked(&self) -> Option<String> {
        self.machine.snapshot().machine.blocked.map(|p| p.code)
    }

    pub fn truth(&self) -> Cube {
        self.rig.truth().cube.unwrap()
    }

    pub async fn set(&self, key: &str, value: serde_json::Value) -> Result<Settings, Problem> {
        let mut s = self.machine.snapshot().settings;
        s.values.insert(key.into(), value);
        self.machine.save_settings(s).await
    }

    pub async fn ended(&mut self) -> RunSummary {
        let end = async {
            loop {
                if let Event::RunEnded(summary) = self.events.recv().await.unwrap() {
                    return summary;
                }
            }
        };
        timeout(Duration::from_secs(3600), end).await.expect("the run ends")
    }

    pub async fn run(&mut self, action: Action) -> RunSummary {
        assert!(self.machine.act(action).await.unwrap().is_none(), "should start at once");
        self.ended().await
    }

    pub async fn press(&mut self, press: Press) -> RunSummary {
        self.rig.press(press);
        self.ended().await
    }
}

pub fn code(problem: &Option<Problem>) -> &str {
    problem.as_ref().map_or("", |p| &p.code)
}

pub fn kind(action: &Action) -> &'static str {
    match action {
        Action::Solve => "solve",
        Action::Scramble { .. } => "scramble",
        Action::SetScramble { .. } => "set_scramble",
        Action::SetState { .. } => "set_state",
        Action::Pattern { .. } => "pattern",
        Action::Turns { .. } => "turns",
        Action::Endurance { .. } => "endurance",
    }
}
