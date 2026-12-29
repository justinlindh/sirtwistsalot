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
    Waiting,
    Running,
    More,
    Patterns,
    Speed,
    /// Asks before the other tips count as fitted.
    Tips,
    Times,
    Connect,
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
    FitClaw,
    FitCorner,
    ConfirmTips,
    Cancel,
    Stop,
    /// Closes the notice.
    Dismiss,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenList {
    Patterns,
    Speeds,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenMode {
    Blocked,
    Ready,
    Waiting,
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
            Mode::Waiting => ScreenMode::Waiting,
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

/// Everything on the pages. All text is UTF-8 and ends in a zero.
#[repr(C)]
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub page: ScreenPage,
    pub mode: ScreenMode,
    pub ring: ScreenRing,
    pub ring_blinks: bool,
    pub dimmed: bool,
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
    pub solves: u32,
    /// Seconds until the waiting choice lapses.
    pub waiting_s: u32,
    pub tips: ScreenTips,
    /// The tips that the question is about.
    pub asked_tips: ScreenTips,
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
}

impl Look {
    pub const EMPTY: Look = Look {
        page: ScreenPage::Startup,
        mode: ScreenMode::Blocked,
        ring: ScreenRing::Dark,
        ring_blinks: false,
        dimmed: false,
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
        solves: 0,
        waiting_s: 0,
        tips: ScreenTips::Claw,
        asked_tips: ScreenTips::Claw,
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
    };

    /// `elapsed` is the time since the view came. `speed` is the name of the present one, if its list is here.
    pub(crate) fn fill(&mut self, view: &View, time_ms: Option<u32>, elapsed: u32, speed: Option<&str>) {
        self.mode = view.mode.into();
        (self.ring, self.ring_blinks) = match view.ring {
            Ring::Dark => (ScreenRing::Dark, false),
            Ring::Blue => (ScreenRing::Blue, false),
            Ring::BlueBlink => (ScreenRing::Blue, true),
            Ring::Purple => (ScreenRing::Purple, false),
            Ring::WhiteBlink => (ScreenRing::White, true),
            Ring::White => (ScreenRing::White, false),
            Ring::Green => (ScreenRing::Green, false),
            Ring::Red => (ScreenRing::Red, false),
        };
        self.mock = view.mock;
        self.can_start = can_start(view.mode);
        words::copy(&mut self.title, &view.title);
        words::copy(&mut self.detail, &view.detail);
        // Only a whole cube has a place for every color.
        if let Some(faces) = view.cube.as_deref().and_then(|c| <&[Face; 54]>::try_from(c).ok()) {
            self.has_cube = true;
            self.cube = faces.map(|f| f.index() as u8);
        }
        self.steps = view.steps;
        self.steps_done = view.steps_done.min(view.steps);
        self.has_time = time_ms.is_some();
        words::copy(&mut self.time, &words::time(time_ms));
        words::copy(&mut self.best, &words::time(view.best_ms));
        words::copy(&mut self.average, &words::time(view.average_of_5_ms));
        self.solves = view.solves;
        self.waiting_s = view.waiting_ms.saturating_sub(elapsed).div_ceil(1000);
        self.tips = view.tips.into();
        if let (Some(index), Some(name)) = (view.speed, speed) {
            self.speed = i16::from(index);
            words::copy(&mut self.speed_name, name);
        }
    }
}
