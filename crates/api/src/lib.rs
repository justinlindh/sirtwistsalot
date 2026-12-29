//! Every type the web page sees. The TypeScript types are generated from these.
//!
//! Cubes travel as 54 letters in the order U R F D L B. Turns travel as text, such as `R2`.
//! Times are milliseconds, and moments are Unix milliseconds.
//!
//! A cube may be put in any way round, so its letters can mean two things. Each field says which:
//!
//! - *The usual way*: held with white on top and green in front. U is white, R red, F green, D yellow,
//!   L orange and B blue.
//! - *Relative to the machine*: U is whatever color the upper center has, and so on. [`Orientation`]
//!   says which color that is.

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
        /// The last known cube, relative to the machine. `None` until one has been read.
        pub cube: Option<String>,
        /// Which way round the cube is in the machine. `None` while unknown.
        pub orientation: Option<Orientation>,
        pub run: Option<RunProgress>,
        pub last_run: Option<RunSummary>,
        pub reading: Option<Reading>,
        pub settings: Settings,
        pub calibration: Calibration,
        /// The speed mats that are plugged in. Usually none.
        pub mats: Vec<Mat>,
        pub duel: Option<Duel>,
        pub smart_cubes: SmartCubes,
        pub smart_clocks: Vec<SmartClock>,
        pub race: Race,
        pub mock: Option<MockState>,
    }

    /// Races against the machine, and the one that is on.
    #[derive(Default, PartialEq, Eq)]
    pub struct Race {
        /// How long the machine would take now at each level.
        pub levels: Vec<LevelTime>,
        /// The chosen session has a time or a race, so Even is about this person.
        pub knows_you: bool,
        /// The last ten in the chosen session, oldest first. True where the person won.
        pub won: Vec<bool>,
        pub now: Option<RaceNow>,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum RaceLevel {
        /// The person wins about half of the races.
        Even,
        Easy,
        Hard,
        /// As fast as the machine goes.
        Full,
    }

    #[derive(Copy, PartialEq, Eq)]
    pub struct LevelTime {
        pub level: RaceLevel,
        pub ms: u32,
    }

    #[derive(PartialEq, Eq)]
    pub struct RaceNow {
        pub against: Rival,
        /// Both go at once. Otherwise the machine goes first, or isn't in it.
        pub two_cubes: bool,
        pub phase: RacePhase,
        /// In ordinary notation, as soon as it's known.
        pub scramble: Option<String>,
        /// The time to beat.
        pub rival_ms: u32,
        /// That is as fast as speed, tips and calibration allow, and slower than the level.
        pub limited: bool,
        /// Since when the person's clock has been running, when this was sent.
        pub clock_ms: Option<u32>,
        /// Such as why the machine isn't in it.
        pub note: Option<String>,
        pub result: Option<RaceResult>,
    }

    /// Whose time is to be beaten.
    #[serde(tag = "kind", rename_all = "snake_case")]
    #[derive(PartialEq, Eq)]
    pub enum Rival {
        Machine { level: RaceLevel },
        /// A solve that somebody did, by its name.
        Solve { name: String },
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum RacePhase {
        /// The machine scrambles the cube.
        Scramble,
        /// With one cube, the machine solves it. The person may skip this.
        Machine,
        /// With one cube, the person gets the same scramble.
        Again,
        /// With two cubes, the person takes this one, and puts in the other.
        Swap,
        /// The other cube gets the same scramble.
        Other,
        /// It starts with the person's clock.
        Ready,
        /// The person's clock runs.
        Going,
        Done,
    }

    #[derive(PartialEq, Eq)]
    pub struct RaceResult {
        pub ms: u32,
        /// `None` if the person was alone.
        pub won: Option<bool>,
        /// What Even is from now on, if this race has changed it.
        pub even_ms: Option<u32>,
    }

    /// The clock of the web page, for a race.
    pub struct PageClock {
        pub running: bool,
        /// What it shows, once it has stopped.
        pub ms: Option<u32>,
    }

    pub struct RaceStart {
        pub level: RaceLevel,
        #[serde(default)]
        pub two_cubes: bool,
    }

    /// A solve to beat.
    pub struct BeatStart {
        pub name: String,
        pub scramble: String,
        pub ms: u32,
    }

    /// Two people, two cubes and the same scramble. It stays until somebody leaves.
    #[derive(PartialEq, Eq)]
    pub struct Duel {
        pub sides: [DuelSide; 2],
        /// `None` between two rounds that didn't come to an end.
        pub phase: Option<DuelPhase>,
        /// Only once both are done, so that nobody gets a head start.
        pub scramble: Option<String>,
        /// 0 or 1, once both are done. `None` for a draw.
        pub winner: Option<u8>,
        /// Something that both should know.
        pub note: Option<String>,
    }

    #[derive(PartialEq, Eq)]
    pub struct DuelSide {
        pub player: String,
        pub wins: u32,
        /// What measures this side, such as `Mat 1`, once it has begun.
        pub clock: Option<String>,
        /// Its clock runs since so long.
        pub running_ms: Option<u32>,
        /// How long this side took.
        pub ms: Option<u32>,
        /// As in `Time`.
        pub unsure_ms: u32,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum DuelPhase {
        /// The machine mixes the first cube.
        Scramble,
        /// The first cube is for the first player. The other one has to go in.
        Swap,
        /// The other cube gets the same scramble.
        Other,
        /// Both have theirs. Each clock starts and stops by itself.
        Ready,
        Done,
    }

    /// Begins a round, or the first one.
    #[derive(Default)]
    pub struct DuelStart {
        /// Left out for the same two as before.
        #[serde(default)]
        pub players: Option<[String; 2]>,
    }

    /// A clock that the web page itself runs for one side.
    pub struct DuelClock {
        /// 0 or 1.
        pub side: u8,
        pub running: bool,
        /// How long it ran, once it has stopped.
        pub ms: Option<u32>,
    }

    /// A speed mat, and what its display shows.
    #[derive(PartialEq, Eq)]
    pub struct Mat {
        /// Which jack it's in, from 1.
        pub jack: u8,
        pub phase: MatPhase,
        pub ms: u32,
        /// Whether it counts thousandths. If not, it counts hundredths.
        pub thousandths: bool,
    }

    /// Many mats don't tell about hands, so `hands` and `ready` may never come.
    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum MatPhase {
        Reset,
        Hands,
        Ready,
        Running,
        /// A time stands on the display. It may be an old one.
        Stopped,
    }

    /// Which way round a cube is in the machine: the colors that point up and to the front, by their
    /// usual letters.
    #[derive(Copy, PartialEq, Eq)]
    pub struct Orientation {
        pub up: Face,
        pub front: Face,
    }

    pub struct Mode {
        pub mock_motion: bool,
        pub mock_cameras: bool,
        /// The touchscreen is the one in the mock panel.
        pub mock_screen: bool,
        /// The smart cubes are those in the mock panel.
        pub mock_smart_cubes: bool,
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
        pub square_known: bool,
        /// The tips on the motors, as the pictures last showed them.
        pub tips: Tips,
        /// Why no run can start now. `None` when one can.
        pub blocked: Option<Problem>,
        /// Something the user should know that doesn't stop a run.
        pub notice: Option<Problem>,
    }

    /// Something the user should know, and what to do about it. Also the body of every API error.
    #[derive(PartialEq)]
    pub struct Problem {
        /// Fixed name, such as `lid_open`.
        pub code: String,
        pub message: String,
        pub fix: Option<String>,
    }

    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum Action {
        Solve,
        /// `cube` is the picked scramble, the usual way. Leave it out to have one picked. To run one that
        /// was previewed, send back the action of its plan.
        Scramble { cube: Option<String> },
        /// The result is a solved cube with `text` applied, whatever the cube looks like now.
        SetScramble { text: String },
        /// `cube` is the usual way.
        SetState { cube: String },
        Pattern { id: String },
        /// Do exactly these turns. `R` turns the motor on the machine's right, whatever its color.
        Turns { text: String },
        /// Read, solve and check in a loop. Stops at the first limit reached.
        Endurance { rounds: Option<u32>, minutes: Option<u32> },
        /// Solve in this time, from the first turn to the end of the last. Without one, as fast as it goes.
        SolveIn { total_ms: Option<u32> },
        /// Bring the cube to `scramble`, count down, and do `turns` as a person did them. Without turns, the
        /// machine solves it its own way.
        Repeat {
            /// Of the solve, such as who did it.
            name: String,
            scramble: String,
            /// May have wide turns, middle ones, and ones of the whole cube.
            turns: Option<String>,
            /// Who worked out the turns. Show the name wherever they are played.
            #[serde(default)]
            turns_by: Option<String>,
            /// How long the person took. Without it, as fast as it goes.
            total_ms: Option<u32>,
            /// When the person had done each turn, measured from the first one. Without it, the turns are spread
            /// evenly over the time.
            #[serde(default)]
            done_ms: Option<Vec<u32>>,
            #[serde(default)]
            pace: RepeatPace,
        },
        /// One of these cases, or of the whole set if there are none, whatever the cube looks like now.
        /// Everything else about the cube is random. `color` is the cross, by its usual letter, and `None`
        /// picks one. `handover` is filled in once the run begins.
        Practice {
            set: PracticeSet,
            #[serde(default)]
            cases: Vec<String>,
            color: Option<Face>,
            #[serde(default)]
            handover: Option<Handover>,
        },
        /// Follow a smart cube in somebody's hand. `POST /api/puppet` begins it.
        Puppet,
        /// Solve until this much is done and no more, and leave the rest to a person. If more than that is
        /// done already, the result is a random cube that is solved up to there. `color` is as in `Practice`.
        /// `handover` is filled in once the cube has been read.
        SolveUpTo {
            stage: SolveStage,
            color: Option<Face>,
            #[serde(default)]
            handover: Option<Handover>,
        },
    }

    /// How a solve is repeated.
    #[serde(rename_all = "snake_case")]
    #[derive(Copy, Default, PartialEq, Eq)]
    pub enum RepeatPace {
        /// In the person's own time.
        #[default]
        Real,
        /// In four times as long.
        Quarter,
        /// In half the time.
        Double,
    }

    /// Repeats a solve that was done with a smart cube.
    pub struct Watch {
        #[serde(default)]
        pub pace: RepeatPace,
    }

    /// When the steps of a run with a given time happen.
    #[derive(PartialEq, Eq)]
    pub struct Timing {
        /// What was asked for, from the first turn to the end of the last.
        pub wanted_ms: Option<u32>,
        /// What it takes. Longer than wanted if speed, tips and calibration allow no less.
        pub total_ms: u32,
        /// When each step begins.
        pub starts_ms: Vec<u32>,
        pub limited: bool,
    }

    /// A turn as a person writes it.
    #[derive(PartialEq, Eq)]
    pub struct RepeatedTurn {
        /// In its short form, such as `r'`, `M2` or `x`.
        pub text: String,
        /// How many steps of the plan it takes. None if it turns the whole cube, which moves no motor.
        pub steps: u32,
        /// How the person holds the cube afterwards.
        pub hold: Orientation,
    }

    /// How long a run with a given time really took.
    #[derive(Copy, PartialEq, Eq)]
    pub struct Clocked {
        /// From the first turn to the end of the last.
        pub ms: u32,
        pub wanted_ms: Option<u32>,
        /// It couldn't be as fast as wanted.
        pub limited: bool,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum SolveStage {
        Cross,
        OnePair,
        TwoPairs,
        ThreePairs,
        F2l,
        Oll,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum PracticeSet {
        Pll,
        Oll,
        LastLayer,
        F2l,
        Cross,
    }

    /// What a run leaves for a person to go on with.
    pub struct Handover {
        /// Such as `PLL T`, or the name of the set if that has no cases, or `After F2L`.
        pub case: String,
        /// The usual way.
        pub cube: String,
        /// How to hold it, with the last layer on top. It's the closest to how the cube lies in the machine.
        pub hold: Orientation,
    }

    /// One case, to choose it.
    pub struct PracticeCase {
        /// Such as `T` or `21`.
        pub id: String,
        /// Held with the last layer on top, so U is the color opposite the cross. For the first two layers,
        /// only the cross, the pairs and the pieces of the pair in front on the right mean anything.
        pub cube: String,
    }

    /// Everything the Practice page needs.
    pub struct Practice {
        pub pll: Vec<PracticeCase>,
        pub oll: Vec<PracticeCase>,
        pub f2l: Vec<PracticeCase>,
        pub choice: PracticeChoice,
    }

    /// What was chosen last. It stays until somebody changes it, on whichever screen.
    #[serde(default)]
    #[derive(PartialEq)]
    pub struct PracticeChoice {
        pub set: PracticeSet,
        /// The chosen cases of each set. None means all of them.
        pub pll: Vec<String>,
        pub oll: Vec<String>,
        pub f2l: Vec<String>,
        /// The cross, by its usual letter. `None` is a random one each time.
        pub color: Option<Face>,
        /// Where to stop solving.
        pub stage: SolveStage,
    }

    pub struct Plan {
        /// As it was asked for, and with the picked scramble filled in. Send it back to run this plan.
        pub action: Action,
        /// The cube the plan starts from, the usual way. `None` if it must be read first.
        pub start: Option<String>,
        /// The result, the usual way.
        pub goal: Option<String>,
        /// Turns grouped by what moves at the same time, relative to the machine. Empty until the cube
        /// has been read.
        pub steps: Vec<Vec<String>>,
        /// The typical sequence from solved to the goal, for scrambles. For a cube held the usual way.
        pub scramble: Option<String>,
        pub estimated_ms: Option<u32>,
        /// Such as how to hold the cube, if the typed turns rotated it.
        pub note: Option<String>,
        /// Only for a solve in a given time, or one that repeats a person's.
        pub timing: Option<Timing>,
        /// The steps as a person wrote them, in the same order. Empty if nobody did.
        pub written: Vec<RepeatedTurn>,
    }

    pub struct Pattern {
        pub id: String,
        pub name: String,
        /// The usual way.
        pub cube: String,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum Stage {
        Read,
        Plan,
        /// Everything is ready, and `countdown` says when it starts.
        Countdown,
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
        /// Still bringing the cube to the scramble of a solve that is to be repeated.
        pub preparing: bool,
        /// Seconds until the first turn: 3, 2, 1.
        pub countdown: Option<u32>,
        /// While the machine follows a cube in the hand, once it has seen its own.
        pub puppet: Option<Puppet>,
    }

    /// How far the machine has got with following the hand.
    #[derive(PartialEq, Eq)]
    pub struct Puppet {
        /// The cube inside, held the usual way, once the turns under way are done.
        pub cube: String,
        /// Turns until both cubes are alike, with those under way. `None` while the machine looks for the way.
        pub behind: Option<u32>,
    }

    #[derive(Default)]
    pub struct StageTimes {
        pub read_ms: Option<u32>,
        pub plan_ms: Option<u32>,
        pub turn_ms: Option<u32>,
        pub check_ms: Option<u32>,
        /// From the start signal to the last turn standing still.
        pub total_ms: Option<u32>,
        /// Only for a solve in a given time, or one that repeats a person's.
        pub clock: Option<Clocked>,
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
        /// Which way round the cube was in the machine. `None` if it wasn't known.
        pub orientation: Option<Orientation>,
        /// The usual way.
        pub start: Option<String>,
        /// The usual way.
        pub goal: Option<String>,
        /// Relative to the machine.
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

    #[derive(Default)]
    pub struct Statistics {
        pub solves: u32,
        pub success_rate: Option<f32>,
        pub best_ms: Option<u32>,
        pub mean_ms: Option<u32>,
        /// Without the best and the worst, as at competitions.
        pub average_of_5_ms: Option<u32>,
        pub average_of_12_ms: Option<u32>,
    }

    /// One cube solved by hand, whatever measured it.
    #[derive(PartialEq)]
    pub struct Time {
        #[ts(type = "number")]
        pub id: i64,
        /// When it ended.
        #[ts(type = "number")]
        pub at: i64,
        /// As it was measured, without any penalty.
        pub ms: u32,
        /// By how much `ms` may be wrong, either way. More than 0 if a smart cube's first or last turn got lost on
        /// its way.
        pub unsure_ms: u32,
        /// From opening the machine to the first turn. Only a smart cube tells.
        pub look_ms: Option<u32>,
        /// The one that was chosen when it ended.
        #[ts(type = "number")]
        pub session: i64,
        pub source: TimeSource,
        /// In ordinary notation. `None` if it isn't certain that the cube came from the machine.
        pub scramble: Option<String>,
        /// Such as `PLL T`, if it was practice.
        pub case: Option<String>,
        /// Eight at most. Empty if unknown.
        pub splits: Vec<Split>,
        /// Empty without a smart cube.
        pub turns: Vec<TimedTurn>,
        /// Nothing sets it yet.
        pub penalty: Option<Penalty>,
        /// Who it was, in a duel.
        pub player: Option<String>,
        /// What the machine took for the same scramble, if this was a race.
        pub machine_ms: Option<u32>,
    }

    /// One line of a list of times.
    #[derive(PartialEq)]
    pub struct TimeSummary {
        #[ts(type = "number")]
        pub id: i64,
        #[ts(type = "number")]
        pub at: i64,
        pub ms: u32,
        /// As in `Time`.
        pub unsure_ms: u32,
        pub source: TimeSource,
        pub penalty: Option<Penalty>,
        /// As in `Time`.
        pub player: Option<String>,
    }

    /// Times that belong together, such as those with one cube.
    #[derive(PartialEq, Eq)]
    pub struct Session {
        #[ts(type = "number")]
        pub id: i64,
        pub name: String,
        /// Without practice, like everything about a session.
        pub solves: u32,
    }

    /// The chosen session, and what there is besides it.
    #[derive(PartialEq)]
    pub struct TimesOverview {
        #[ts(type = "number")]
        pub session: i64,
        /// The one used last comes first.
        pub sessions: Vec<Session>,
        pub solves: u32,
        pub best_ms: Option<u32>,
        /// Of 5, 12, 50 and 100, as far as there are enough times.
        pub averages: Vec<Average>,
        /// The last 100, oldest first.
        pub graph: Vec<TimePoint>,
        /// The newest first, as many as were asked for.
        pub times: Vec<TimeSummary>,
        /// Of all sessions, by the name of the case.
        pub practice: Vec<PracticedCase>,
    }

    /// As cubers count it, without the best and the worst: 5% at each end, rounded up. `None` if more solves
    /// than that didn't count.
    #[derive(Copy, PartialEq, Eq)]
    pub struct Average {
        pub of: u32,
        pub now_ms: Option<u32>,
        pub best_ms: Option<u32>,
    }

    /// With any penalty. `None` for a solve that didn't count.
    #[derive(PartialEq, Eq)]
    pub struct TimePoint {
        #[ts(type = "number")]
        pub id: i64,
        #[ts(type = "number")]
        pub at: i64,
        pub ms: Option<u32>,
        /// Of this one and the 11 before it.
        pub average_of_12_ms: Option<u32>,
    }

    #[derive(PartialEq, Eq)]
    pub struct PracticedCase {
        pub case: String,
        pub solves: u32,
        pub best_ms: Option<u32>,
        pub average_of_5_ms: Option<u32>,
        pub average_of_12_ms: Option<u32>,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum TimeSource {
        Touchscreen,
        Mat,
        SmartCube,
        /// The clock of the web page, in a race.
        Page,
        Typed,
    }

    /// A part of a solve, such as the cross.
    #[derive(PartialEq, Eq)]
    pub struct Split {
        pub name: String,
        /// How long this part took.
        pub ms: u32,
        /// How much of that passed before its first turn. The rest was turning.
        pub look_ms: Option<u32>,
    }

    #[derive(PartialEq, Eq)]
    pub struct TimedTurn {
        /// Such as `R'`.
        pub turn: String,
        /// When it was done, measured from the first turn.
        pub ms: u32,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum Penalty {
        PlusTwo,
        Dnf,
    }

    pub struct Reading {
        #[ts(type = "number")]
        pub id: i64,
        #[ts(type = "number")]
        pub at: i64,
        /// All 54, by their place in the machine, in the same order as a cube's letters.
        pub stickers: Vec<StickerReading>,
        /// Relative to the machine. `None` if the stickers don't make a possible cube.
        pub cube: Option<String>,
        pub problem: Option<Problem>,
    }

    pub struct StickerReading {
        /// The color itself by its usual letter, however the cube was put in.
        pub color: Option<Face>,
        /// Measured color after correction, 0 to 1.
        pub rgb: [f32; 3],
        /// Distance to white, red, green, yellow, orange and blue, however the cube was put in.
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
        /// Place in the machine, like in [`Reading`].
        pub index: u8,
        /// The color itself by its usual letter, like in [`StickerReading`].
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
        /// How far to turn past square, because the face lags behind the motor. With zero here and in
        /// `return_deg`, the values measured for the fitted tips are used.
        #[serde(default)]
        pub overshoot_deg: f32,
        /// How far to come back after that, so that the tip stands square.
        #[serde(default)]
        pub return_deg: f32,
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
        /// What a profile uses whose own overshoot and return are both zero: the values measured for the
        /// fitted tips, or the usual ones until they have been measured.
        pub slack: Slack,
    }

    #[derive(Copy, PartialEq)]
    pub struct Slack {
        pub overshoot_deg: f32,
        pub return_deg: f32,
        pub measured: bool,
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

    /// Famous solves, and those of the people here.
    pub struct Library {
        /// Without scrambles and turns, in no particular order.
        pub solves: Vec<SolveSummary>,
        /// How many of them are new since last week.
        pub new: u32,
        /// What the World Cube Association asks to be shown with its results.
        pub notice: String,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum SolveSource {
        /// The library that everybody has.
        Famous,
        /// Somebody typed it in here.
        Own,
        /// The best one that a smart cube has seen here.
        SmartCube,
    }

    /// The highest that it was, even if it's beaten by now.
    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum RecordKind {
        World,
        African,
        Asian,
        European,
        NorthAmerican,
        Oceanian,
        SouthAmerican,
        National,
    }

    #[derive(PartialEq)]
    pub struct SolveSummary {
        /// Stays the same for good.
        pub id: String,
        pub source: SolveSource,
        pub player: String,
        pub ms: u32,
        /// Only for famous ones, like the next two.
        pub competition: Option<String>,
        /// Such as `2018-11-24`.
        pub date: Option<String>,
        /// Only if nobody knows the day of the solve. Then these two are the first and the last day of the
        /// competition.
        pub until: Option<String>,
        /// When it was solved with a smart cube, or typed in.
        #[ts(type = "number | null")]
        pub at: Option<i64>,
        pub one_handed: bool,
        /// Of five solves. There are never turns for it.
        pub average: bool,
        pub record: Option<RecordKind>,
        /// It was the first one under so many seconds.
        pub first_under: Option<u32>,
        /// How many there are, as cubers count them. `None` while nobody has given them to the library.
        pub turns: Option<u32>,
        pub has_scramble: bool,
        /// It came, or its turns did, since last week.
        pub is_new: bool,
    }

    /// Everything about one of them.
    #[derive(PartialEq)]
    pub struct FamousSolve {
        pub summary: SolveSummary,
        /// Why it's known, in a line.
        pub why: Option<String>,
        /// Such as `Final`.
        pub round: Option<String>,
        /// Which of the five in that round.
        pub attempt: Option<u8>,
        /// Of an average, in order.
        pub average_of: Vec<u32>,
        /// The average that this solve is a part of, if that is what it's known for.
        pub part_of_average_ms: Option<u32>,
        /// The page of the competition's results.
        pub results: Option<String>,
        /// A page about this solve.
        pub link: Option<String>,
        pub scramble: Option<String>,
        /// The cube after the scramble, the usual way.
        pub start: Option<String>,
        /// Empty if there are none. They end in a solved cube.
        pub turns: Vec<WrittenTurn>,
        /// Who worked out the turns. Show the name wherever the turns are shown or played.
        pub turns_by: Option<String>,
    }

    /// A turn as somebody made it, and what the outer sides do for it.
    #[derive(PartialEq, Eq)]
    pub struct WrittenTurn {
        /// Such as `R2`, `r'`, `M` or `y`.
        pub name: String,
        /// Of the cube held the usual way. Two for a middle layer, and none for turning the whole cube.
        pub turns: Vec<String>,
        /// How the person holds the cube afterwards.
        pub hold: Orientation,
        /// When it was done, measured from the first turn. Only a smart cube knows.
        pub ms: Option<u32>,
    }

    /// How the machine can show a solve of the library.
    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum PlayHow {
        /// Turn for turn, in the time that it took.
        Watch,
        /// The same at a quarter of the speed.
        Slow,
        /// The machine's own turns, as fast as it goes.
        Own,
    }

    pub struct Play {
        pub how: PlayHow,
    }

    /// How long the machine would take now to show a solve.
    #[derive(Copy, PartialEq, Eq)]
    pub struct PlayTimes {
        pub watch: PlayTime,
        pub slow: PlayTime,
    }

    #[derive(Copy, PartialEq, Eq)]
    pub struct PlayTime {
        pub ms: u32,
        /// It can't go as fast as it should.
        pub limited: bool,
    }

    /// Whether typed turns solve a typed scramble.
    #[derive(PartialEq, Eq)]
    pub struct SolveCheck {
        pub solved: bool,
        /// A plain sentence, on what's wrong or missing if it isn't solved.
        pub message: String,
        /// For a typing mistake: how many characters come before it, and whether it's in the scramble.
        pub at: Option<u32>,
        pub in_scramble: bool,
    }

    pub struct SystemInfo {
        pub version: String,
        pub firmware: Option<String>,
        pub firmware_matches: bool,
        #[ts(type = "number")]
        pub uptime_s: u64,
        pub temperature_c: Option<f32>,
        pub power_warning: bool,
        /// Whether the machine may be switched off at any moment. `None` if it can't be known.
        pub power_safe: Option<bool>,
        #[ts(type = "number")]
        pub free_bytes: u64,
        pub link_errors: u32,
        pub camera_restarts: u32,
        /// `None` while no touchscreen is connected. Nothing else depends on it.
        pub screen: Option<ScreenInfo>,
        /// For real speed mats and smart cubes. Empty if they are switched off.
        pub receivers: Vec<Receiver>,
    }

    /// Listens for things that come and go.
    #[derive(PartialEq, Eq)]
    pub struct Receiver {
        pub name: String,
        /// Why it can't listen now. Nothing else depends on it.
        pub trouble: Option<String>,
    }

    pub struct ScreenInfo {
        /// Of the screen's own program.
        pub version: String,
        /// False if that program is too old or too new to work with this version.
        pub matches: bool,
        /// While it gets a new program, how much of that it has, 0 to 1.
        pub updating: Option<f32>,
    }

    /// The machine's Wi-Fi. No password leaves the machine but that of its own network, which is there to be
    /// shown.
    pub struct Wifi {
        pub now: WifiNow,
        /// A network cable connects the machine.
        pub cable: bool,
        /// What can be heard, the strongest first, and each name once.
        pub nearby: Vec<WifiNetwork>,
        /// The names of the networks that the machine joins by itself, near or not. The latest one that
        /// somebody chose comes first.
        pub known: Vec<String>,
        /// Why the latest try to join one didn't work. It goes with the next try.
        pub failed: Option<WifiFailure>,
        /// Where a browser finds the machine, in whatever network they both are.
        pub url: String,
        /// The machine's address in the present network.
        pub ip: Option<String>,
        pub own: WifiOwn,
    }

    /// The network that the machine opens itself, when it finds none that it knows or when somebody wants it.
    pub struct WifiOwn {
        pub name: String,
        /// `None` until it's known, shortly after the start.
        pub password: Option<String>,
        /// The text of a QR code that lets a phone join.
        pub code: Option<String>,
        /// Somebody wants it here, so it stays until somebody chooses another one.
        pub chosen: bool,
    }

    #[serde(tag = "kind", rename_all = "snake_case")]
    #[derive(PartialEq, Eq)]
    pub enum WifiNow {
        /// This machine's Wi-Fi doesn't answer.
        Missing,
        /// In no network. It looks for one that it knows.
        Alone,
        /// Somebody has chosen this one. After about 30 seconds without success it goes back.
        Joining { name: String },
        /// `strength` is 0 to 100.
        Joined { name: String, strength: u8 },
        /// It has opened its own network.
        Own,
    }

    #[derive(PartialEq, Eq)]
    pub struct WifiNetwork {
        pub name: String,
        /// 0 to 100.
        pub strength: u8,
        pub lock: WifiLock,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum WifiLock {
        Open,
        Password,
        /// It wants something else, such as a user name, so the machine can't join it.
        Other,
    }

    #[derive(PartialEq)]
    pub struct WifiFailure {
        pub name: String,
        pub problem: Problem,
    }

    pub struct WifiForget {
        pub name: String,
    }

    pub struct LogLine {
        #[ts(type = "number")]
        pub at: i64,
        /// `debug`, `info`, `warn` or `error`.
        pub level: String,
        pub source: String,
        pub text: String,
    }

    /// The smart cubes that this machine knows of. Nothing else depends on them.
    #[derive(Default, PartialEq)]
    pub struct SmartCubes {
        /// False without Bluetooth.
        pub radio: bool,
        /// The one turned last comes first.
        pub connected: Vec<SmartCube>,
        /// Those that are asleep or away.
        pub known: Vec<SmartCubeName>,
        /// Others that are awake, for somebody to choose from.
        pub nearby: Vec<SmartCubeName>,
    }

    /// The clock of a smart cube with which somebody solves what the machine has mixed. It runs by itself.
    #[derive(PartialEq, Eq)]
    pub struct SmartClock {
        /// Of the cube.
        pub id: String,
        pub phase: SmartClockPhase,
        pub ms: u32,
        /// As in `Time`.
        pub unsure_ms: u32,
        /// The number of the time that was kept.
        #[ts(type = "number | null")]
        pub time: Option<i64>,
        /// As in `Time`.
        pub splits: Vec<Split>,
        /// How many there were, with a half turn as one. 0 if they aren't all known, so the machine can't repeat
        /// them.
        pub turns: u32,
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum SmartClockPhase {
        /// The first turn starts it.
        Ready,
        Running,
        Stopped,
    }

    #[derive(PartialEq, Eq)]
    pub struct SmartCubeName {
        pub id: String,
        /// Such as `GAN i3`.
        pub model: String,
        /// As it calls itself, to tell two of a kind apart.
        pub name: String,
    }

    #[derive(PartialEq)]
    pub struct SmartCube {
        pub id: String,
        pub model: String,
        pub name: String,
        /// The usual way.
        pub cube: String,
        /// In percent. `None` until it has said so.
        pub battery: Option<u8>,
        /// How it's held, as in `SmartHeld`. `None` without a gyroscope.
        pub held: Option<[f32; 4]>,
        /// The machine is turning it, or has done so since the lid was closed.
        pub in_machine: bool,
    }

    pub struct MockState {
        pub lid_closed: bool,
        pub lever_closed: bool,
        pub heat_tripped: bool,
        pub power_on: bool,
        /// The true cube in the machine, which the software never sees. `None` when empty. As in the rest of
        /// the program, a letter stands for the face of the machine whose center has that color.
        pub cube: Option<String>,
        /// The cube's own faces that lie up and in front, U for white and F for green.
        pub up: Face,
        pub front: Face,
        /// The tips that are really on the motors.
        pub tips: Tips,
        pub filament: Filament,
        pub faults: Vec<MockFault>,
        pub speed: f32,
        pub scenario: Option<String>,
        /// Whether the Raspberry Pi runs or starts. Only the touchscreen can tell, since the program itself
        /// always goes on here.
        pub pi_on: bool,
        /// What goes wrong whenever it starts.
        pub start_trouble: Option<MockStartTrouble>,
        /// The machine is somewhere else, where it knows no Wi-Fi.
        pub away: bool,
        pub mat: MockMat,
        /// The smart cubes that the person at the machine owns.
        pub smart: Vec<MockSmartCube>,
    }

    /// The speed mat in the mock panel.
    #[derive(PartialEq, Eq)]
    pub struct MockMat {
        pub plugged: bool,
        pub kind: MockMatKind,
        pub thousandths: bool,
        /// The wire damages some of what it carries.
        pub noisy: bool,
        /// On the left and the right pad.
        pub hands: [bool; 2],
        /// The green light.
        pub ready: bool,
        pub running: bool,
        /// On the display. While it runs, only as of the last change of anything else.
        pub ms: u32,
    }

    /// What it tells over its wire.
    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum MockMatKind {
        /// Hands, ready, running and stopped.
        Full,
        /// Running and stopped.
        StartStop,
        TimeOnly,
    }

    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum MockMatAction {
        Plug { plugged: bool },
        /// Which hands are on it from now on.
        Touch { hands: [bool; 2] },
        Reset,
        /// Another mat, with its display at zero.
        Swap { to: MockMatKind, thousandths: bool },
        Noise { on: bool },
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq, Hash)]
    pub enum MockModel {
        GanI3,
        GanICarry4,
    }

    #[derive(PartialEq, Eq)]
    pub struct MockSmartCube {
        pub model: MockModel,
        /// As it really is, the usual way.
        pub cube: String,
        pub awake: bool,
        pub connected: bool,
        pub in_machine: bool,
        /// Every fifth packet or so gets lost.
        pub loses_packets: bool,
        pub battery: u8,
    }

    /// What a person does with a smart cube, or what happens to it.
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum MockSmartAction {
        /// Turns wake it.
        Turn { text: String },
        /// Hold it another way, picked at random.
        Hold,
        /// Into the machine, any way round.
        PutIn,
        Sleep,
        /// The connection breaks. It comes back by itself.
        CutOff,
        LosePackets { on: bool },
        /// From now on it's wrong about what solved is.
        Confuse,
        Battery { percent: u8 },
    }

    #[serde(rename_all = "snake_case")]
    #[derive(Copy, PartialEq, Eq)]
    pub enum MockStartTrouble {
        PiSlow,
        PiSilent,
        CardSlow,
        CardFails,
        CardSilent,
        ProgramSlow,
        ProgramFails,
        ProgramSilent,
        MotorsSlow,
        MotorsMissing,
        CamerasSlow,
        CamerasMissing,
    }

    #[serde(tag = "kind", rename_all = "snake_case")]
    #[derive(PartialEq)]
    pub enum MockFault {
        StallMotor {
            face: Face,
        },
        DriverFault,
        /// The MOTORS fuse has blown.
        MotorFuse,
        SwitchStuck,
        CameraUnplugged { camera: CameraId },
        /// It delivers black pictures.
        CameraCovered { camera: CameraId },
        DimLights,
        DeadLights,
        MisreadSticker { index: u8 },
        /// One motor has a tip of the other kind.
        OddTip { face: Face },
        LinkFrozen,
        /// The Bluetooth adapter is unplugged.
        NoBluetooth,
    }

    /// What the tips are printed in.
    #[serde(rename_all = "snake_case")]
    #[derive(Copy, Default, PartialEq, Eq)]
    pub enum Filament {
        /// Orange claws and yellow corner tips.
        #[default]
        AsDrawn,
        /// Matte PETG, like the next four.
        Black,
        White,
        AvocadoGreen,
        Violet,
        BabyBlue,
        /// Translucent light blue PETG.
        ClearBlue,
        /// Black ABS, which shines a little.
        BlackAbs,
    }

    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum MockAction {
        Lid { closed: bool },
        Lever { closed: bool },
        Heat { tripped: bool },
        Power { on: bool },
        /// Leave it switched off until the motors' capacitors are empty, which takes a while.
        Drain,
        /// Down and up are separate, so that holding works.
        Start { pressed: bool },
        TakeCube,
        /// `up` and `front` are the cube's own faces, U for white and F for green. What is left out is
        /// picked at random.
        PutCube { scrambled: bool, up: Option<Face>, front: Option<Face> },
        TurnByHand { text: String },
        /// Swap the tips on all six motors. Doesn't change what the software believes is fitted.
        FitTips { tips: Tips },
        /// Swap them for ones of the same kind, printed in something else.
        TipFilament { filament: Filament },
        Fault { fault: MockFault, on: bool },
        Speed { factor: f32 },
        /// As the buttons on the System page do on the real machine. The power stays on.
        RestartPi,
        ShutDownPi,
        /// From the next start of the Raspberry Pi on.
        StartTrouble { trouble: Option<MockStartTrouble> },
        /// Take the machine somewhere else, where it knows no Wi-Fi, or bring it home.
        Carry { away: bool },
        Scenario { id: String },
        Mat { action: MockMatAction },
        /// Load a scrambled cube, close everything and press Start.
        Demo,
        /// The first thing done with a cube takes it out of its box.
        SmartCube { model: MockModel, act: MockSmartAction },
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
        Run(RunProgress),
        /// `step` counts the finished steps. `cube` is relative to the machine, and empty while unknown.
        StepDone { #[ts(type = "number")] run: i64, step: u32, cube: String },
        RunEnded(RunSummary),
        /// Relative to the machine.
        Cube(Option<String>),
        /// Comes before any `reading` or `cube` that depends on it, and never during a run. A reading from
        /// before no longer applies.
        Orientation(Option<Orientation>),
        Reading(Reading),
        Settings(Settings),
        Calibration(Calibration),
        Mats(Vec<Mat>),
        /// `None` once somebody has left.
        Duel(Option<Duel>),
        SmartCubes(SmartCubes),
        SmartClocks(Vec<SmartClock>),
        /// A quarter turn of a smart cube, given by its color. `cube` is the result, the usual way.
        SmartTurn { id: String, turn: String, cube: String },
        /// How a smart cube is held: the rotation x, y, z, w that takes it there. Its red side points along x,
        /// white along y and green along z.
        SmartHeld { id: String, way: [f32; 4] },
        Mock(MockState),
        Log(LogLine),
        /// Something about times or sessions is different. Ask for them again.
        TimesChanged,
        /// The same for the library of famous solves.
        FamousChanged,
        Race(Race),
        /// The same for what was chosen to practice.
        PracticeChanged,
    }
}

impl Default for PracticeChoice {
    fn default() -> Self {
        PracticeChoice {
            set: PracticeSet::Pll,
            pll: Vec::new(),
            oll: Vec::new(),
            f2l: Vec::new(),
            color: Some(Face::U),
            stage: SolveStage::F2l,
        }
    }
}

/// Asks the machine to join a network.
#[derive(Clone, Deserialize, TS)]
#[ts(export)]
pub struct WifiJoin {
    pub name: String,
    /// Left out for a network without one, and for one that the machine knows.
    pub password: Option<String>,
    /// The network doesn't tell its name, so it has to be asked for.
    #[serde(default)]
    pub hidden: bool,
}

/// Without the password, so that it can't get into the log.
impl std::fmt::Debug for WifiJoin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WifiJoin")
            .field("name", &self.name)
            .field("hidden", &self.hidden)
            .finish_non_exhaustive()
    }
}
