//! Every type the web page sees. The TypeScript types are generated from these.
//!
//! Cubes travel as 54 letters in the order U R F D L B. Turns travel as text, such as `R2`.
//! Times are milliseconds, and moments are Unix milliseconds.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
pub use twist_types::{Activity, Face, Inputs, Press, Ring, SafetyState, StopReason, Tips};

macro_rules! api {
    ($($(#[$meta:meta])* $vis:vis $kind:ident $name:ident $body:tt)*) => {$(
        #[derive(Clone, Debug, Serialize, Deserialize, TS)]
        #[ts(export)]
        $(#[$meta])*
        $vis $kind $name $body
    )*};
}

api! {
    /// Everything the page needs to draw itself. Sent on connecting.
    pub struct State {
        pub mode: Mode,
        pub machine: MachineStatus,
        /// The last known cube. `None` until one has been read.
        pub cube: Option<String>,
        pub run: Option<RunProgress>,
        pub waiting: Option<WaitingAction>,
        pub last_run: Option<RunSummary>,
        pub reading: Option<Reading>,
        pub settings: Settings,
        pub calibration: Calibration,
        pub mock: Option<MockState>,
    }

    pub struct Mode {
        pub mock_motion: bool,
        pub mock_cameras: bool,
        pub version: String,
    }

    pub struct MachineStatus {
        pub link_up: bool,
        pub top_camera_up: bool,
        pub lower_camera_up: bool,
        pub inputs: Inputs,
        pub safety: SafetyState,
        pub ring: Ring,
        pub motors_on: bool,
        pub lights_on: bool,
        pub armed_ms_left: u32,
        pub square_known: bool,
        /// Why no run can start now. `None` when one can.
        pub blocked: Option<Problem>,
        /// True until the red button has been tested today.
        pub stop_test_due: bool,
    }

    /// Something the user should know, and what to do about it. Also the body of every API error.
    pub struct Problem {
        /// Fixed name, such as `lid_open`.
        pub code: String,
        pub message: String,
        pub fix: Option<String>,
    }

    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum Action {
        Solve,
        /// `cube` repeats a scramble that was previewed. Without it, a new one is picked.
        Scramble { cube: Option<String> },
        /// The result is a solved cube with `text` applied, whatever the cube looks like now.
        SetScramble { text: String },
        SetState { cube: String },
        Pattern { id: String },
        /// Do exactly these turns.
        Turns { text: String },
        /// Read, solve and check in a loop. Stops at the first limit reached.
        Endurance { rounds: Option<u32>, minutes: Option<u32> },
    }

    pub struct Plan {
        pub action: Action,
        /// The cube the plan starts from. `None` if it must be read first.
        pub start: Option<String>,
        pub goal: Option<String>,
        /// Turns grouped by what moves at the same time. Empty until the cube has been read.
        pub steps: Vec<Vec<String>>,
        /// The typical sequence from solved to the goal, for scrambles.
        pub scramble: Option<String>,
        pub estimated_ms: Option<u32>,
        /// Such as how to hold the cube, if the typed turns rotated it.
        pub note: Option<String>,
    }

    pub struct Pattern {
        pub id: String,
        pub name: String,
        pub cube: String,
    }

    pub struct WaitingAction {
        pub action: Action,
        pub ms_left: u32,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum Stage {
        Read,
        Plan,
        Turn,
        Check,
        Rest,
    }

    pub struct RunProgress {
        #[ts(type = "number")]
        pub id: i64,
        pub action: Action,
        pub stage: Stage,
        /// 1 on the first try, and more after a wrong result.
        pub attempt: u32,
        /// Endurance only, counted from 1.
        pub round: Option<u32>,
        pub plan: Option<Plan>,
        pub steps_done: u32,
        pub times: StageTimes,
    }

    #[derive(Default)]
    pub struct StageTimes {
        pub read_ms: Option<u32>,
        pub plan_ms: Option<u32>,
        pub turn_ms: Option<u32>,
        pub check_ms: Option<u32>,
        /// From the start signal to the last turn standing still.
        pub total_ms: Option<u32>,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum Outcome {
        Done,
        /// Finished, but the cube wasn't at its goal after every retry.
        Wrong,
        Stopped,
        Failed,
    }

    pub struct RunSummary {
        #[ts(type = "number")]
        pub id: i64,
        #[ts(type = "number")]
        pub started_at: i64,
        pub action: Action,
        pub outcome: Outcome,
        pub turns: u32,
        pub times: StageTimes,
        pub profile: String,
        pub problem: Option<Problem>,
        /// Which endurance run this belongs to.
        #[ts(type = "number | null")]
        pub part_of: Option<i64>,
    }

    pub struct RunDetail {
        pub summary: RunSummary,
        pub start: Option<String>,
        pub goal: Option<String>,
        pub steps: Vec<Vec<String>>,
        /// When each step finished, measured from the first movement.
        pub step_ms: Vec<u32>,
        pub reading: Option<Reading>,
        /// Paths of the pictures, relative to the server.
        pub pictures: Vec<String>,
        pub settings: BTreeMap<String, Value>,
        pub log: Vec<LogLine>,
    }

    pub struct RunPage {
        pub runs: Vec<RunSummary>,
        /// Pass as `before` to get the next page.
        #[ts(type = "number | null")]
        pub next: Option<i64>,
    }

    pub struct Statistics {
        pub solves: u32,
        pub success_rate: Option<f32>,
        pub best_ms: Option<u32>,
        pub mean_ms: Option<u32>,
        /// Without the best and the worst, as at competitions.
        pub average_of_5_ms: Option<u32>,
        pub average_of_12_ms: Option<u32>,
    }

    pub struct Reading {
        #[ts(type = "number")]
        pub id: i64,
        #[ts(type = "number")]
        pub at: i64,
        /// All 54, in the same order as a cube's letters.
        pub stickers: Vec<StickerReading>,
        /// `None` if the stickers don't make a possible cube.
        pub cube: Option<String>,
        pub problem: Option<Problem>,
    }

    pub struct StickerReading {
        pub color: Option<Face>,
        /// Measured color after correction, 0 to 1.
        pub rgb: [f32; 3],
        /// Distance to the reference colors U R F D L B.
        pub distances: [f32; 6],
        pub confidence: f32,
        /// Behind a tip, and worked out from the rest of its corner.
        pub hidden: bool,
        /// Set by the user.
        pub corrected: bool,
        pub camera: CameraId,
        /// Corners of its region in the picture, 0 to 1 across and down.
        pub outline: [[f32; 2]; 4],
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum CameraId {
        Top,
        Lower,
    }

    pub struct StickerCorrection {
        pub index: u8,
        pub color: Face,
    }

    pub struct Settings {
        /// Goes up by one with each save.
        #[ts(type = "number")]
        pub version: i64,
        /// By key, such as `solver.budget_ms`.
        pub values: BTreeMap<String, Value>,
        pub profiles: Vec<Profile>,
    }

    pub struct SettingsVersion {
        #[ts(type = "number")]
        pub version: i64,
        #[ts(type = "number")]
        pub saved_at: i64,
        /// Keys that differ from the version before.
        pub changed: Vec<String>,
    }

    /// Editable as part of [`Settings`]. Built-in ones can only be copied.
    pub struct Profile {
        pub name: String,
        pub builtin: bool,
        pub speed: f32,
        pub accel: f32,
        pub settle_ms: u16,
        pub backoff_deg: f32,
    }

    pub struct SettingDef {
        pub key: String,
        pub group: String,
        pub label: String,
        pub help: String,
        pub unit: Option<String>,
        pub kind: SettingKind,
        pub default: Value,
        /// Asked before saving a change, for settings that could damage the machine.
        pub confirm: Option<String>,
    }

    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum SettingKind {
        Number { min: f64, max: f64, step: f64 },
        Bool,
        Choice { options: Vec<ChoiceOption> },
    }

    pub struct ChoiceOption {
        pub value: String,
        pub label: String,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum CalibrationStep {
        Cutoffs,
        Directions,
        Square,
        Cameras,
        Colors,
        Speed,
    }

    pub struct Calibration {
        pub steps: Vec<CalibrationStatus>,
        pub active: Option<CalibrationSession>,
    }

    pub struct CalibrationStatus {
        pub step: CalibrationStep,
        #[ts(type = "number | null")]
        pub done_at: Option<i64>,
        pub result: Option<String>,
        /// Why it can't be started now.
        pub blocked: Option<Problem>,
    }

    /// The guided step in progress. The server decides each prompt and the page only shows it.
    pub struct CalibrationSession {
        pub step: CalibrationStep,
        pub prompt: String,
        /// Buttons to offer. The chosen `value` is sent back.
        pub choices: Vec<ChoiceOption>,
        pub progress: f32,
        /// For the camera step: four corners per face, 0 to 1 across and down, U R F D L B.
        pub corners: Option<Vec<[[f32; 2]; 4]>>,
        pub checks: Vec<CalibrationCheck>,
    }

    pub struct CalibrationCheck {
        pub label: String,
        /// `None` while it hasn't been seen.
        pub passed: Option<bool>,
    }

    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum CalibrationInput {
        Choose { value: String },
        Corners { corners: Vec<[[f32; 2]; 4]> },
        Cancel,
    }

    pub struct SystemInfo {
        pub version: String,
        pub firmware: Option<String>,
        pub firmware_matches: bool,
        #[ts(type = "number")]
        pub uptime_s: u64,
        pub temperature_c: Option<f32>,
        pub power_warning: bool,
        #[ts(type = "number")]
        pub free_bytes: u64,
        pub link_errors: u32,
        pub camera_restarts: u32,
    }

    pub struct LogLine {
        #[ts(type = "number")]
        pub at: i64,
        /// `debug`, `info`, `warn` or `error`.
        pub level: String,
        pub source: String,
        pub text: String,
    }

    pub struct MockState {
        pub lid_closed: bool,
        pub lever_closed: bool,
        pub heat_tripped: bool,
        pub stop_pressed: bool,
        pub power_on: bool,
        /// The true cube in the machine, which the software never sees. `None` when empty.
        pub cube: Option<String>,
        pub loaded_wrong: bool,
        pub faults: Vec<MockFault>,
        pub speed: f32,
        pub scenario: Option<String>,
    }

    #[serde(tag = "kind", rename_all = "snake_case")]
    #[derive(PartialEq)]
    pub enum MockFault {
        StallMotor {
            face: Face,
        },
        DriverFault,
        SwitchStuck,
        CameraUnplugged { camera: CameraId },
        DimLights,
        MisreadSticker { index: u8 },
        LinkFrozen,
    }

    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum MockAction {
        Lid { closed: bool },
        Lever { closed: bool },
        Heat { tripped: bool },
        StopButton { pressed: bool },
        Power { on: bool },
        /// Down and up are separate, so that holding works.
        Start { pressed: bool },
        TakeCube,
        PutCube { scrambled: bool, wrong_way: bool },
        TurnByHand { text: String },
        Fault { fault: MockFault, on: bool },
        Speed { factor: f32 },
        Scenario { id: String },
        /// Load a scrambled cube, close everything and press Start.
        Demo,
    }

    pub struct MockScenario {
        pub id: String,
        pub name: String,
        pub about: String,
    }

    /// Sent over the WebSocket.
    #[serde(tag = "event", content = "data", rename_all = "snake_case")]
    #[allow(clippy::large_enum_variant)]
    pub enum Event {
        State(State),
        Machine(MachineStatus),
        Waiting(Option<WaitingAction>),
        Run(RunProgress),
        StepDone { #[ts(type = "number")] run: i64, step: u32, cube: String },
        RunEnded(RunSummary),
        Cube(Option<String>),
        Reading(Reading),
        Settings(Settings),
        Calibration(Calibration),
        Mock(MockState),
        Log(LogLine),
    }
}
