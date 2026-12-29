//! What the pages show, in a form that C can read.
use twist_screen::{Mode, Step, View};
use twist_types::{Face, Ring, Tips};

use crate::{can_start, words};

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenPage {
    /// Until the program on the Pi runs, and once the machine shuts down.
    Startup,
    /// Nothing heard for a while from a Pi whose program did run.
    Silent,
    /// The Pi and the screen need the same version.
    Mismatch,
    Home,
    Running,
    More,
    Patterns,
    Speed,
    Times,
    Connect,
    Timer,
    /// The last times that were taken by hand.
    Yours,
    /// Where new times go.
    Sessions,
    Health,
    /// Comes up by itself after a while without a touch or a run.
    Idle,
}

/// What can be tapped.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenAct {
    OpenMore,
    OpenPatterns,
    OpenSpeed,
    OpenTimes,
    OpenConnect,
    Back,
    Solve,
    Scramble,
    /// An entry of the patterns.
    Pattern,
    /// An entry of the speeds.
    Speed,
    Stop,
    /// Closes the notice.
    Dismiss,
    OpenTimer,
    OpenYours,
    OpenHealth,
    /// A finger has come down where it starts the timer once it lifts.
    Rest,
    Race,
    /// Deletes the time on the timer's page.
    DeleteLast,
    /// An entry of the last times.
    Delete,
    /// Takes back the last deletion.
    Undo,
    OpenSessions,
    /// An entry of the sessions.
    Session,
    /// The notice about a mat or a smart cube.
    News,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenGadget {
    Mat,
    SmartCube,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenTimer {
    Ready,
    /// A finger is down, but not for long enough.
    Resting,
    /// The timer starts when the finger lifts.
    Armed,
    Solving,
    Solved,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenHealth {
    /// Neither good nor bad.
    Plain,
    Good,
    Bad,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenList {
    Patterns,
    Speeds,
    Sessions,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenMode {
    Blocked,
    Ready,
    Reading,
    Planning,
    Turning,
    Checking,
    Done,
    Failed,
}

impl From<Mode> for ScreenMode {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Blocked => ScreenMode::Blocked,
            Mode::Ready => ScreenMode::Ready,
            Mode::Reading => ScreenMode::Reading,
            Mode::Planning => ScreenMode::Planning,
            Mode::Turning => ScreenMode::Turning,
            Mode::Checking => ScreenMode::Checking,
            Mode::Done => ScreenMode::Done,
            Mode::Failed => ScreenMode::Failed,
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenRing {
    Dark,
    Blue,
    Purple,
    White,
    Green,
    Red,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenTips {
    Claw,
    Corner,
}

impl From<Tips> for ScreenTips {
    fn from(tips: Tips) -> Self {
        match tips {
            Tips::Claw => ScreenTips::Claw,
            Tips::Corner => ScreenTips::Corner,
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenStep {
    Waiting,
    UnderWay,
    Done,
    Trouble,
}

impl From<Step> for ScreenStep {
    fn from(step: Step) -> Self {
        match step {
            Step::Waiting => ScreenStep::Waiting,
            Step::UnderWay => ScreenStep::UnderWay,
            Step::Done => ScreenStep::Done,
            Step::Trouble => ScreenStep::Trouble,
        }
    }
}

/// A list to choose from. `count` is 0 while it isn't whole.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListState {
    pub revision: u16,
    pub count: u8,
}

/// A time that was taken by hand.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolveRow {
    pub time: [u8; 25],
    /// The machine's time for the same scramble, or the case that was practiced, or nothing.
    pub about: [u8; 49],
}

/// A part of a solve, as a bar.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitRow {
    pub name: [u8; 13],
    pub time: [u8; 17],
    /// Of the longest part, in percent. Looking comes before turning.
    pub looking: u8,
    pub turning: u8,
}

impl SplitRow {
    pub const EMPTY: SplitRow = SplitRow { name: [0; 13], time: [0; 17], looking: 0, turning: 0 };
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HealthRow {
    pub state: ScreenHealth,
    pub name: [u8; 25],
    pub value: [u8; 49],
}

impl HealthRow {
    pub const EMPTY: HealthRow = HealthRow { state: ScreenHealth::Plain, name: [0; 25], value: [0; 49] };
}

/// Everything on the pages. All text is UTF-8 and ends in a zero.
#[repr(C)]
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub page: ScreenPage,
    pub mode: ScreenMode,
    pub ring: ScreenRing,
    pub ring_blinks: bool,
    /// How bright the panel is to look, in percent. With 0 there is nothing to see, so nothing to draw.
    pub light: u8,
    pub mock: bool,
    /// Whether a choice can be made now.
    pub can_start: bool,
    /// A request has been without an answer for a moment.
    pub asking: bool,
    pub title: [u8; 49],
    pub detail: [u8; 97],
    /// Covers the page until it is dismissed.
    pub notice: bool,
    pub notice_message: [u8; 97],
    pub notice_fix: [u8; 97],
    /// Colors by place, as U, R, F, D, L, B from 0 on. Only with `has_cube`.
    pub cube: [u8; 54],
    pub has_cube: bool,
    pub steps_done: u8,
    pub steps: u8,
    pub has_time: bool,
    /// Of the present run or the last one, in words. So are the two below.
    pub time: [u8; 25],
    pub best: [u8; 25],
    pub average: [u8; 25],
    pub has_best: bool,
    pub solves: u32,
    pub tips: ScreenTips,
    /// The present entry of the speeds, or -1.
    pub speed: i16,
    pub speed_name: [u8; 33],
    pub patterns: ListState,
    pub speeds: ListState,
    pub address: [u8; 97],
    /// A new program for the screen is coming in.
    pub updating: bool,
    pub updated_percent: u8,
    /// Whether the startup page has its list. Without it the machine is shutting down.
    pub start_has_steps: bool,
    /// Power, Raspberry Pi, memory card, program, motors and cameras.
    pub start_steps: [ScreenStep; 6],
    /// How long each has been under way, or 0 while that isn't worth a word.
    pub start_seconds: [u16; 6],
    /// The two texts are what happened, and what to do about it.
    pub start_trouble: bool,
    pub start_title: [u8; 97],
    pub start_text: [u8; 97],
    pub timer: ScreenTimer,
    pub timer_digits: [u8; 17],
    /// The machine's time to compare with, and what kind of time that is. Both may be empty.
    pub timer_machine: [u8; 17],
    pub timer_machine_name: [u8; 25],
    /// What there is to say about the last time, or about the next.
    pub timer_words: [u8; 97],
    /// Why there can't be a race now, or nothing.
    pub timer_why: [u8; 97],
    /// Where the time of the last solve went. `parts` says how many there are.
    pub splits: [SplitRow; 8],
    pub parts: u8,
    pub can_delete: bool,
    pub can_undo: bool,
    /// Where new times go, by name and by entry of the sessions. The entry is -1 if it isn't known.
    pub session: i16,
    pub session_name: [u8; 33],
    pub sessions: ListState,
    /// The last times that were taken by hand, newest first.
    pub yours: ListState,
    pub your_solves: u32,
    pub your_last: [u8; 25],
    pub your_best: [u8; 25],
    pub your_average: [u8; 25],
    /// The averages and the best in one line, as far as there are any.
    pub your_averages: [u8; 97],
    /// Whether the Pi has said how the machine is. The rest needs that.
    pub health_known: bool,
    pub is_healthy: bool,
    pub health_words: [u8; 97],
    pub health: [HealthRow; 8],
    /// A mat or a smart cube has come, or was lost. This goes by itself, and nothing waits for it.
    pub news: bool,
    pub news_about: ScreenGadget,
    pub news_name: [u8; 17],
    pub news_text: [u8; 33],
    /// What is connected, while there is room on the page to say so.
    pub signs: bool,
    pub mats: u8,
    pub has_smart_cube: bool,
    /// In percent, or -1 while it isn't known.
    pub cube_battery: i16,
    pub cube_battery_low: bool,
    /// The time of day, or nothing if it isn't known.
    pub idle_clock: [u8; 9],
    /// What is wrong with the machine, if it needs somebody.
    pub idle_trouble: [u8; 49],
}

/// Only a whole cube has a place for every color.
pub(crate) fn cube_of(view: &View) -> Option<[u8; 54]> {
    let faces = <&[Face; 54]>::try_from(view.cube.as_deref()?).ok()?;
    Some(faces.map(|f| f.index() as u8))
}

impl Look {
    pub const EMPTY: Look = Look {
        page: ScreenPage::Startup,
        mode: ScreenMode::Blocked,
        ring: ScreenRing::Dark,
        ring_blinks: false,
        light: 100,
        mock: false,
        can_start: false,
        asking: false,
        title: [0; 49],
        detail: [0; 97],
        notice: false,
        notice_message: [0; 97],
        notice_fix: [0; 97],
        cube: [0; 54],
        has_cube: false,
        steps_done: 0,
        steps: 0,
        has_time: false,
        time: [0; 25],
        best: [0; 25],
        average: [0; 25],
        has_best: false,
        solves: 0,
        tips: ScreenTips::Claw,
        speed: -1,
        speed_name: [0; 33],
        patterns: ListState { revision: 0, count: 0 },
        speeds: ListState { revision: 0, count: 0 },
        address: [0; 97],
        updating: false,
        updated_percent: 0,
        start_has_steps: false,
        start_steps: [ScreenStep::Waiting; 6],
        start_seconds: [0; 6],
        start_trouble: false,
        start_title: [0; 97],
        start_text: [0; 97],
        timer: ScreenTimer::Ready,
        timer_digits: [0; 17],
        timer_machine: [0; 17],
        timer_machine_name: [0; 25],
        timer_words: [0; 97],
        timer_why: [0; 97],
        splits: [SplitRow::EMPTY; 8],
        parts: 0,
        can_delete: false,
        can_undo: false,
        session: -1,
        session_name: [0; 33],
        sessions: ListState { revision: 0, count: 0 },
        yours: ListState { revision: 0, count: 0 },
        your_solves: 0,
        your_last: [0; 25],
        your_best: [0; 25],
        your_average: [0; 25],
        your_averages: [0; 97],
        health_known: false,
        is_healthy: false,
        health_words: [0; 97],
        health: [HealthRow::EMPTY; 8],
        news: false,
        news_about: ScreenGadget::Mat,
        news_name: [0; 17],
        news_text: [0; 33],
        signs: false,
        mats: 0,
        has_smart_cube: false,
        cube_battery: -1,
        cube_battery_low: false,
        idle_clock: [0; 9],
        idle_trouble: [0; 49],
    };

    /// `speed` is the name of the present one, if its list is here.
    pub(crate) fn fill(&mut self, view: &View, time_ms: Option<u32>, speed: Option<&str>) {
        self.mode = view.mode.into();
        (self.ring, self.ring_blinks) = match view.ring {
            Ring::Dark => (ScreenRing::Dark, false),
            Ring::Blue => (ScreenRing::Blue, false),
            Ring::BlueBlink => (ScreenRing::Blue, true),
            Ring::Purple => (ScreenRing::Purple, false),
            Ring::White => (ScreenRing::White, false),
            Ring::Green => (ScreenRing::Green, false),
            Ring::Red => (ScreenRing::Red, false),
        };
        self.mock = view.mock;
        self.can_start = can_start(view.mode);
        words::copy(&mut self.title, &view.title);
        words::copy(&mut self.detail, &view.detail);
        if let Some(cube) = cube_of(view) {
            self.has_cube = true;
            self.cube = cube;
        }
        self.steps = view.steps;
        self.steps_done = view.steps_done.min(view.steps);
        self.has_time = time_ms.is_some();
        words::copy(&mut self.time, &words::time(time_ms));
        words::copy(&mut self.best, &words::time(view.best_ms));
        self.has_best = view.best_ms.is_some();
        words::copy(&mut self.average, &words::time(view.average_of_5_ms));
        self.solves = view.solves;
        self.tips = view.tips.into();
        if let (Some(index), Some(name)) = (view.speed, speed) {
            self.speed = i16::from(index);
            words::copy(&mut self.speed_name, name);
        }
    }
}
