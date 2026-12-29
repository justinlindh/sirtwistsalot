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
    /// Speed, how the machine is, and its web address.
    Settings,
    /// The network that the machine is in, or its own.
    Wifi,
    /// Where to stop solving.
    Part,
    Practice,
    /// The cases of a kind.
    Pick,
    Timer,
    /// The times of the chosen session, and the other sessions.
    Times,
    Play,
    Patterns,
    /// The library of famous solves.
    Famous,
    /// What the machine has just shown.
    Shown,
    /// A person against a solve of the library.
    Beat,
    /// A person against the machine.
    Race,
    /// The machine copies a smart cube.
    Puppet,
    /// The machine repeats a solve that somebody did with a smart cube.
    Yourself,
    /// Two people, a cube each, the same scramble.
    Duel,
    /// Comes up by itself after a while without a touch or a run.
    Idle,
}

/// Where a page is. The strip at the left edge leads to each of these.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenPlace {
    /// It covers everything, the strip included.
    Nowhere,
    Home,
    Practice,
    Timer,
    Play,
}

impl ScreenPage {
    pub(crate) fn place(self) -> ScreenPlace {
        use ScreenPage as P;
        match self {
            P::Home | P::Settings | P::Wifi | P::Part => ScreenPlace::Home,
            P::Practice | P::Pick => ScreenPlace::Practice,
            P::Timer | P::Times => ScreenPlace::Timer,
            P::Play
            | P::Patterns
            | P::Famous
            | P::Shown
            | P::Beat
            | P::Race
            | P::Puppet
            | P::Yourself
            | P::Duel => ScreenPlace::Play,
            P::Startup | P::Silent | P::Mismatch | P::Running | P::Idle => ScreenPlace::Nowhere,
        }
    }

    /// The first page of its place.
    pub(crate) fn is_top(self) -> bool {
        matches!(self, ScreenPage::Home | ScreenPage::Practice | ScreenPage::Timer | ScreenPage::Play)
    }
}

/// What can be tapped.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenAct {
    GoHome,
    GoPractice,
    GoTimer,
    GoPlay,
    OpenSettings,
    OpenWifi,
    OpenPart,
    OpenPick,
    OpenTimes,
    OpenPatterns,
    OpenFamous,
    OpenRace,
    OpenPuppet,
    OpenYourself,
    OpenDuel,
    /// An entry of the times that has its turns.
    OpenTime,
    Solve,
    Scramble,
    /// An entry of the patterns.
    Pattern,
    /// An entry of the speeds.
    Speed,
    Stop,
    /// The message at the bottom.
    Word,
    /// A finger has come down where it starts the timer once it lifts.
    Rest,
    Race,
    /// How fast the machine goes in a race, by its place on the page.
    Level,
    /// One cube or two.
    Cubes,
    OtherCube,
    Skip,
    Puppet,
    /// The next round of a duel.
    Duel,
    SecondCube,
    LeaveDuel,
    /// An entry of the times.
    Delete,
    /// Takes back the last deletion.
    Undo,
    /// An entry of the sessions.
    Session,
    NewSession,
    /// What was used last.
    Again,
    /// Where to stop, by its place on the page.
    Stage,
    /// What to practice, by its place on the page.
    Set,
    NextCase,
    /// Says which case it is, or no longer.
    Which,
    /// An entry of the cases.
    Case,
    ClearCases,
    /// Opens the machine's own Wi-Fi.
    UseOwnNet,
    /// How to look at the library, by its place on the page.
    Way,
    /// An entry of the groups.
    Group,
    /// An entry of the solves.
    FamousSolve,
    /// Says how to add one.
    AddSolve,
    /// Shows where the results are from, in place of the chosen solve.
    Notice,
    Surprise,
    Watch,
    Slow,
    /// Twice as fast.
    Fast,
    Beat,
    /// Shows the same once more.
    Repeat,
    /// The machine's way instead of the person's, or the other way round, or another surprise.
    Other,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenWord {
    /// There is none.
    Nothing,
    /// Why something didn't work.
    Refusal,
    Mat,
    SmartCube,
    /// The machine's own Wi-Fi is open.
    Wifi,
}

/// What the buttons of a duel do.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenDuel {
    /// There is none yet.
    Begin,
    /// The machine turns for it.
    Turning,
    SecondCube,
    /// The clocks are the two players' own.
    Ready,
    /// At least one of them runs.
    Running,
    /// This round is over.
    Again,
}

/// One player.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DuelLook {
    pub name: [u8; 33],
    pub time: [u8; 18],
    /// What to do, or what measures this side.
    pub hint: [u8; 33],
    pub clock: ScreenTimer,
    pub has_won: bool,
}

impl DuelLook {
    pub const EMPTY: DuelLook =
        DuelLook { name: [0; 33], time: [0; 18], hint: [0; 33], clock: ScreenTimer::Ready, has_won: false };
}

/// What the main button of a race does.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenRace {
    Race,
    Again,
    NewScramble,
    OtherCube,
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
    Times,
    Cases,
    Groups,
    Solves,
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

/// A list, without its rows. `chosen` is the place of the present one, or -1.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListState {
    pub is_known: bool,
    pub revision: u16,
    pub count: u16,
    pub chosen: i32,
}

impl ListState {
    pub const NONE: ListState = ListState { is_known: false, revision: 0, count: 0, chosen: -1 };
}

/// One row of a list. The texts may be empty.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowLook {
    pub name: [u8; 49],
    pub note: [u8; 25],
    pub time: [u8; 18],
    pub has_picture: bool,
    /// Nine stickers of a cube's front, as in `Look`.
    pub picture: [u8; 9],
    /// It was just deleted, and can be taken back.
    pub deleted: bool,
    pub picked: bool,
    /// Some of what it stands for is picked.
    pub partly: bool,
    /// It came since last week.
    pub is_new: bool,
    /// What sets a solve apart. `is_first` if that is a record of its own.
    pub tag: [u8; 17],
    pub is_first: bool,
    /// The machine can show it turn for turn.
    pub plays: bool,
}

impl RowLook {
    pub const EMPTY: RowLook = RowLook {
        name: [0; 49],
        note: [0; 25],
        time: [0; 18],
        has_picture: false,
        picture: [0; 9],
        deleted: false,
        picked: false,
        partly: false,
        is_new: false,
        tag: [0; 17],
        is_first: false,
        plays: false,
    };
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
    pub place: ScreenPlace,
    /// Not the first page of its place.
    pub is_inside: bool,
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
    /// A message at the bottom of the page, which goes by itself. `word_about` says what it is about.
    pub word: [u8; 194],
    pub word_about: ScreenWord,
    /// There as long as the page is, if there is no message.
    pub aside: [u8; 65],
    pub aside_is_new: bool,
    /// Large, instead of the time of a run, and what stands below it.
    pub big_word: [u8; 9],
    pub under: [u8; 65],
    /// Colors by place, as U, R, F, D, L, B from 0 on. Only with `has_cube`.
    pub cube: [u8; 54],
    pub has_cube: bool,
    /// By how many degrees each side still has to turn clockwise, until the cube looks like that. In the same order.
    pub behind: [i16; 6],
    pub steps_done: u8,
    pub steps: u8,
    pub has_time: bool,
    /// Of the present run or the last one, in words. So is the machine's best.
    pub time: [u8; 25],
    pub best: [u8; 25],
    pub has_best: bool,
    pub tips: ScreenTips,
    pub patterns: ListState,
    pub speeds: ListState,
    pub sessions: ListState,
    pub times: ListState,
    pub cases: ListState,
    pub groups: ListState,
    pub solves: ListState,
    /// Changes whenever a row does, so that the pages ask for them again.
    pub rows: u32,
    pub address: [u8; 97],
    pub duel: ScreenDuel,
    /// Such as `2 : 1`.
    pub duel_score: [u8; 17],
    pub duel_words: [u8; 145],
    /// Once both are done.
    pub duel_scramble: [u8; 97],
    pub duelists: [DuelLook; 2],
    /// The solve that the machine can repeat. Its bars are in `splits`.
    pub has_yourself: bool,
    pub yourself_time: [u8; 18],
    pub yourself_words: [u8; 49],
    /// Why it took the machine longer.
    pub yourself_took: [u8; 97],
    pub has_wifi: bool,
    /// Its own network is open, so the address leads nowhere for whoever isn't in it.
    pub own_net_open: bool,
    pub can_open_own_net: bool,
    /// It has an address, so its page can be opened from another device.
    pub is_reachable: bool,
    pub wifi_title: [u8; 65],
    pub wifi_text: [u8; 145],
    /// Why the latest try didn't work.
    pub wifi_failed: [u8; 97],
    pub own_net: [u8; 33],
    pub own_password: [u8; 64],
    /// The text of a QR code that lets a phone join.
    pub own_code: [u8; 161],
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
    pub timer_digits: [u8; 18],
    /// How far the machine is by now in a race, in thousandths, and what stands above that.
    pub has_bar: bool,
    pub bar: u16,
    pub bar_words: [u8; 97],
    /// The time of each level, and the chosen one by its place on the page.
    pub levels: [[u8; 17]; 4],
    pub level: u8,
    pub two_cubes: bool,
    pub race: ScreenRace,
    pub race_words: [u8; 97],
    pub race_hint: [u8; 49],
    /// The next race can begin, even while the machine still finishes its cube.
    pub can_race: bool,
    /// The machine turns beside this page.
    pub turns_beside: bool,
    /// The last races, oldest first.
    pub races: u8,
    pub won: [bool; 10],
    pub won_text: [u8; 33],
    pub can_skip: bool,
    /// A smart cube runs the clock, or will with its first turn.
    pub stops_by_itself: bool,
    /// Something else does, such as a mat.
    pub runs_elsewhere: bool,
    pub cube_is_ready: bool,
    /// In a race, the machine's time.
    pub timer_machine: [u8; 17],
    /// Whose time that is, if it isn't the machine's.
    pub rival: [u8; 41],
    /// What there is to say about the last time, or about the next. May be empty.
    pub timer_words: [u8; 97],
    /// Where the time of the last solve went. `parts` says how many there are.
    pub splits: [SplitRow; 8],
    pub parts: u8,
    /// Where new times go.
    pub session_name: [u8; 33],
    pub your_solves: u32,
    pub your_best: [u8; 25],
    /// Without a unit, or a dash if there is none.
    pub your_numbers: [[u8; 17]; 3],
    /// The same in one line, as far as there are any.
    pub your_averages: [u8; 97],
    /// What to practice, by its place on the page, and how many of its cases are picked. 0 means all.
    pub set: u8,
    pub picked: u8,
    /// About the cube that the machine has left to a person, or how to get one. The title may be their time.
    pub left_title: [u8; 49],
    pub left_text: [u8; 145],
    pub left_is_time: bool,
    /// Somebody could ask which case it is.
    pub can_tell: bool,
    /// The way to look at the library, by its place on the page.
    pub way: u8,
    pub can_surprise: bool,
    /// How to add a solve stands where the chosen one would.
    pub adding: bool,
    /// The same for where the results are from.
    pub telling: bool,
    /// The chosen solve, or the one that was just shown.
    pub has_solve: bool,
    pub solve_who: [u8; 41],
    pub solve_place: [u8; 65],
    pub solve_time: [u8; 17],
    pub solve_turns: [u8; 49],
    pub solve_by: [u8; 50],
    pub solve_sign: [u8; 25],
    pub solve_has_turns: bool,
    pub solve_has_scramble: bool,
    pub notice: [u8; 241],
    /// The smart cube in the hand, and the one in the machine. The rest is as with `cube` and `behind`.
    pub has_hand: bool,
    pub hand: [u8; 54],
    pub hand_behind: [i16; 6],
    pub has_inside: bool,
    pub inside: [u8; 54],
    pub inside_behind: [i16; 6],
    pub puppet_is_on: bool,
    pub puppet_words: [u8; 97],
    /// How far the one in the machine is behind.
    pub puppet_state: [u8; 25],
    /// The third button after a solve was shown.
    pub other: [u8; 17],
    pub has_other: bool,
    /// What was used last was to beat a solve.
    pub can_beat_again: bool,
    pub has_again: bool,
    pub again_name: [u8; 33],
    pub again_note: [u8; 25],
    /// Whether the Pi has said how the machine is. The rest needs that.
    pub health_known: bool,
    pub is_healthy: bool,
    pub health_words: [u8; 97],
    pub health: [HealthRow; 8],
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
    whole(view.cube.as_ref()?)
}

pub(crate) fn whole(cube: &heapless::Vec<Face, 54>) -> Option<[u8; 54]> {
    let faces = <&[Face; 54]>::try_from(cube.as_slice()).ok()?;
    Some(faces.map(|f| f.index() as u8))
}

impl Look {
    pub const EMPTY: Look = Look {
        page: ScreenPage::Startup,
        place: ScreenPlace::Nowhere,
        is_inside: false,
        mode: ScreenMode::Blocked,
        ring: ScreenRing::Dark,
        ring_blinks: false,
        light: 100,
        mock: false,
        can_start: false,
        asking: false,
        title: [0; 49],
        detail: [0; 97],
        word: [0; 194],
        word_about: ScreenWord::Nothing,
        aside: [0; 65],
        aside_is_new: false,
        big_word: [0; 9],
        under: [0; 65],
        cube: [0; 54],
        has_cube: false,
        behind: [0; 6],
        steps_done: 0,
        steps: 0,
        has_time: false,
        time: [0; 25],
        best: [0; 25],
        has_best: false,
        tips: ScreenTips::Claw,
        patterns: ListState::NONE,
        speeds: ListState::NONE,
        sessions: ListState::NONE,
        times: ListState::NONE,
        cases: ListState::NONE,
        groups: ListState::NONE,
        solves: ListState::NONE,
        rows: 0,
        address: [0; 97],
        duel: ScreenDuel::Begin,
        duel_score: [0; 17],
        duel_words: [0; 145],
        duel_scramble: [0; 97],
        duelists: [DuelLook::EMPTY; 2],
        has_yourself: false,
        yourself_time: [0; 18],
        yourself_words: [0; 49],
        yourself_took: [0; 97],
        has_wifi: false,
        own_net_open: false,
        can_open_own_net: false,
        is_reachable: false,
        wifi_title: [0; 65],
        wifi_text: [0; 145],
        wifi_failed: [0; 97],
        own_net: [0; 33],
        own_password: [0; 64],
        own_code: [0; 161],
        updating: false,
        updated_percent: 0,
        start_has_steps: false,
        start_steps: [ScreenStep::Waiting; 6],
        start_seconds: [0; 6],
        start_trouble: false,
        start_title: [0; 97],
        start_text: [0; 97],
        timer: ScreenTimer::Ready,
        timer_digits: [0; 18],
        has_bar: false,
        bar: 0,
        bar_words: [0; 97],
        levels: [[0; 17]; 4],
        level: 0,
        two_cubes: false,
        race: ScreenRace::Race,
        race_words: [0; 97],
        race_hint: [0; 49],
        can_race: false,
        turns_beside: false,
        races: 0,
        won: [false; 10],
        won_text: [0; 33],
        can_skip: false,
        stops_by_itself: false,
        runs_elsewhere: false,
        cube_is_ready: false,
        timer_machine: [0; 17],
        rival: [0; 41],
        timer_words: [0; 97],
        splits: [SplitRow::EMPTY; 8],
        parts: 0,
        session_name: [0; 33],
        your_solves: 0,
        your_best: [0; 25],
        your_numbers: [[0; 17]; 3],
        your_averages: [0; 97],
        set: 0,
        picked: 0,
        left_title: [0; 49],
        left_text: [0; 145],
        left_is_time: false,
        can_tell: false,
        way: 0,
        can_surprise: false,
        adding: false,
        telling: false,
        has_solve: false,
        solve_who: [0; 41],
        solve_place: [0; 65],
        solve_time: [0; 17],
        solve_turns: [0; 49],
        solve_by: [0; 50],
        solve_sign: [0; 25],
        solve_has_turns: false,
        solve_has_scramble: false,
        notice: [0; 241],
        has_hand: false,
        hand: [0; 54],
        hand_behind: [0; 6],
        has_inside: false,
        inside: [0; 54],
        inside_behind: [0; 6],
        puppet_is_on: false,
        puppet_words: [0; 97],
        puppet_state: [0; 25],
        other: [0; 17],
        has_other: false,
        can_beat_again: false,
        has_again: false,
        again_name: [0; 33],
        again_note: [0; 25],
        health_known: false,
        is_healthy: false,
        health_words: [0; 97],
        health: [HealthRow::EMPTY; 8],
        signs: false,
        mats: 0,
        has_smart_cube: false,
        cube_battery: -1,
        cube_battery_low: false,
        idle_clock: [0; 9],
        idle_trouble: [0; 49],
    };

    pub(crate) fn fill(&mut self, view: &View, time_ms: Option<u32>) {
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
        words::copy(&mut self.big_word, &view.word);
        words::copy(&mut self.under, &view.aside);
        self.can_skip = view.can_skip;
        words::copy(&mut self.time, &words::time(time_ms));
        words::copy(&mut self.best, &words::time(view.best_ms));
        self.has_best = view.best_ms.is_some();
        self.tips = view.tips.into();
    }
}
