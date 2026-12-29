//! Messages between the Pi and the touchscreen. They travel in the frames of `twist_protocol::frame`.
//!
//! The screen chooses and shows things. The Pi treats all that it sends as unchecked input, and works the
//! same without it.
#![no_std]

use heapless::{String, Vec};
use serde::{Deserialize, Serialize};
use twist_types::{Face, Ring, Tips};

/// Raised on any change to these messages. On a mismatch only [`ToScreen::Hello`], [`FromScreen::Hello`],
/// [`ToScreen::Progress`] and the update messages count, so their form must never change.
pub const PROTOCOL_VERSION: u16 = 12;

/// The Pi repeats the view and its progress this often, even if nothing changed.
pub const VIEW_EVERY_MS: u32 = 1000;
/// Either side takes the other for gone after this long without a message.
pub const SILENCE_MS: u32 = 3500;
/// Bytes of a new program in one message.
pub const CHUNK: usize = 256;
/// Rows of a list in one message.
pub const ROWS: usize = 4;
/// Parts of a solve.
pub const SPLITS: usize = 8;

pub type Name = String<32>;
pub type Case = String<18>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)] // There is no heap on the screen's side to box a view on.
pub enum ToScreen {
    /// First, and as the answer to the screen's own.
    Hello {
        protocol: u16,
        version: Name,
    },
    /// A new program for the screen follows, for this chip revision. It keeps the old one until the new one
    /// has started and talked to the Pi.
    UpdateBegin {
        bytes: u32,
        crc: u32,
    },
    UpdateChunk {
        offset: u32,
        bytes: Vec<u8, CHUNK>,
    },
    UpdateEnd,
    View(View),
    /// How long a list is now. Sent for each of them after the greeting, on every change, and every few seconds
    /// in case one got lost. The screen asks for the rows that it needs.
    Table(Table),
    /// Where a browser finds the machine, for the QR code.
    Address {
        url: String<96>,
    },
    /// To the message with this sequence number.
    Answer {
        to: u16,
        refused: Option<Refused>,
    },
    /// Without a greeting, since whoever sends it while the Pi starts can't hear the screen.
    Progress(Progress),
    /// After the greeting, on every change, and every few seconds in case one got lost. So is the next.
    Yours(Yours),
    Health(Health),
    /// Follows [`Yours`] if its newest time has any.
    Splits(Splits),
    /// After the greeting, on every change, and every few seconds in case one got lost.
    Gadgets(Gadgets),
    /// The answer to [`FromScreen::Want`].
    Rows(Rows),
    /// After the greeting, on every change, and every few seconds in case one got lost. So is the next.
    Practice(Practice),
    /// What was used last, to use it again. `None` while there is nothing.
    Again(Option<Again>),
    /// The library of famous solves, where somebody looks at it now.
    Famous(Famous),
    /// What the World Cube Association asks to be shown with its results.
    Notice(String<240>),
    /// What the last run has shown. `None` once something else has happened to the cube.
    Shown(Option<Shown>),
    /// Races against the machine, and against a solve that somebody did.
    Contest(Contest),
    /// The clock of a smart cube that the machine has mixed.
    CubeClock(CubeClock),
    /// The smart cube in somebody's hand, with each of its turns, and the one that follows it.
    Puppet(Puppet),
    /// `None` on a computer whose network isn't the program's business.
    Wifi(Option<Wifi>),
    /// The solve with a smart cube that the machine can repeat. `None` while there is none.
    Yourself(Option<Yourself>),
    /// Two people against each other. `None` while there is no duel.
    Duel(Option<Duel>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Duel {
    pub sides: [DuelSide; 2],
    /// `None` after a round that didn't come to an end.
    pub phase: Option<DuelPhase>,
    /// Only once both are done, so that nobody gets a head start.
    pub scramble: String<96>,
    /// 0 or 1, once both are done. `None` for a draw.
    pub winner: Option<u8>,
    /// Something that both should know.
    pub note: String<96>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuelSide {
    pub player: String<32>,
    pub wins: u16,
    /// What measures this side, such as `Mat 1`, once it has begun.
    pub clock: String<16>,
    /// Its clock runs since so long. The screen counts on by itself.
    pub running_ms: Option<u32>,
    /// How long this side took.
    pub ms: Option<u32>,
    pub near: Near,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DuelPhase {
    /// The machine mixes the first player's cube.
    Scramble,
    /// The second player's cube has to go in.
    Swap,
    /// That gets the same scramble.
    Other,
    /// Each clock starts and stops by itself.
    Ready,
    Done,
}

/// The last one, or the one that was picked from the times.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Yourself {
    pub id: u32,
    pub ms: u32,
    pub near: Near,
    pub turns: u16,
    /// Nothing in its session was faster.
    pub is_best: bool,
    pub parts: Vec<Split, SPLITS>,
    /// What the machine took to show it just now, if that was longer.
    pub took_ms: Option<u32>,
}

/// How fast a person's own solve is repeated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pace {
    /// With all of its pauses.
    Real,
    /// Four times as slow.
    Slow,
    Double,
}

/// The Wi-Fi of the machine. The networks themselves are chosen on the web page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wifi {
    pub now: Net,
    /// The network that it's in or is getting into.
    pub name: String<32>,
    pub ip: String<45>,
    /// The machine's own network, as soon as it's known.
    pub own: Option<OwnNet>,
    pub own_open: bool,
    /// Somebody wants it here, so it stays.
    pub own_chosen: bool,
    /// Why the latest try to get into a network didn't work.
    pub failed: String<96>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Net {
    /// The Wi-Fi of the machine doesn't answer.
    Missing,
    /// In none. It looks for one that it knows.
    Alone,
    Joining,
    Joined,
    Own,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnNet {
    pub name: String<32>,
    pub password: String<63>,
    /// The text of a QR code that lets a phone join.
    pub code: String<160>,
}

/// Both cubes are held with white on top and green in front, whatever way they really are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Puppet {
    /// The machine follows the hand now.
    pub is_on: bool,
    /// `None` without a smart cube outside of the machine.
    pub hand: Option<Vec<Face, 54>>,
    /// `None` until the machine has read it.
    pub inside: Option<Vec<Face, 54>>,
    /// Turns until both are alike. `None` while the machine looks for the way.
    pub behind: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CubeClock {
    #[default]
    Off,
    /// It starts with the first turn.
    Ready,
    /// For so long. The screen counts on by itself.
    Running { ms: u32 },
}

/// How well a time is known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Near {
    #[default]
    Exact,
    /// It may be off by some hundredths, such as after a turn that got lost on its way from a smart cube.
    Tenths,
    Seconds,
}

/// The ways to look at the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    Records,
    Players,
    Competitions,
    Years,
    /// Those that people added here, and the best one with a smart cube.
    Yours,
}

/// [`List::Groups`] and [`List::Solves`] have the rest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Famous {
    pub way: Way,
    /// How many solves came since last week.
    pub new: u16,
    /// There is one with turns, so a surprise can be played.
    pub can_surprise: bool,
    /// The chosen one.
    pub solve: Option<Solve>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Solve {
    /// Tells it from every other one, for a tap on its buttons.
    pub number: u32,
    pub who: String<40>,
    /// The competition and the year.
    pub place: String<64>,
    pub ms: u32,
    /// As cubers count them. `None` while nobody has written them down.
    pub turns: Option<u16>,
    /// Who did. It has to stand wherever the turns are shown.
    pub by: String<40>,
    /// Such as `First under 5`.
    pub sign: String<24>,
    /// There is a scramble, so it can be beaten.
    pub has_scramble: bool,
    /// After the scramble.
    pub cube: Option<Vec<Face, 54>>,
    /// What the machine needs for it, if that's more than the person did.
    pub takes_ms: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum How {
    /// In the time that it took.
    Watch,
    /// At a quarter of that speed.
    Slow,
    /// The machine's own turns.
    Own,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    /// The [`Solve::number`] that it's about.
    pub number: u32,
    pub how: How,
    /// The machine has picked it.
    pub surprise: bool,
    pub who: String<40>,
    /// What the solve took, and what the machine took to show it if that is longer.
    pub ms: u32,
    pub real_ms: Option<u32>,
    pub turns: u16,
    pub by: String<40>,
    /// The machine's own turns and their time.
    pub own: Option<(u16, u32)>,
    pub has_turns: bool,
}

/// How fast the machine goes in a race.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    Even,
    Easy,
    Hard,
    Full,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contest {
    /// What the machine would take now, in the order of [`Level`].
    pub levels_ms: [u32; 4],
    /// Even is about this person already.
    pub knows_you: bool,
    /// The last ten races. True where the person has won, and the newest last.
    pub won: Vec<bool, 10>,
    /// What was chosen last.
    pub level: Level,
    pub two_cubes: bool,
    pub now: Option<Heat>,
}

/// The race that is on, or just over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heat {
    pub against: Against,
    pub two_cubes: bool,
    pub phase: Phase,
    /// The time to beat.
    pub rival_ms: u32,
    /// The machine can't be as fast as the level says.
    pub limited: bool,
    /// How long the person's clock has been running, whatever clock that is.
    pub clock_ms: Option<u32>,
    /// Such as why the machine isn't in it.
    pub note: String<96>,
    pub result: Option<HeatResult>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Against {
    Machine(Level),
    /// Whose solve it is.
    Solve(String<40>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeatResult {
    pub ms: u32,
    /// `None` if the person was alone.
    pub won: Option<bool>,
    /// What Even is from now on, if this race has changed it.
    pub even_ms: Option<u32>,
}

/// What there is to practice, and what the machine has left to a person.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Practice {
    /// The one that was chosen last. [`List::Cases`] has its cases.
    pub set: Set,
    /// How many cases of it are picked. 0 means all of them.
    pub picked: u8,
    /// `None` once something else has happened to the cube.
    pub left: Option<Left>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Set {
    Pll,
    Oll,
    F2l,
    Cross,
    LastLayer,
}

/// How far to solve. The rest is left to a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stop {
    Cross,
    OnePair,
    TwoPairs,
    ThreePairs,
    F2l,
    Oll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeftBy {
    Set(Set),
    Stop(Stop),
}

/// A cube that a person goes on with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Left {
    /// Tells one from the next.
    pub run: u32,
    pub by: LeftBy,
    /// Such as `Ja` or `21`, for a set that has cases. The screen says it only if asked.
    pub case: Option<String<8>>,
    /// The colors on top and in front, if it's held as it should be, and all of its colors then.
    pub up: Face,
    pub front: Face,
    pub cube: Vec<Face, 54>,
    /// Once the person has solved it.
    pub solved: Option<Solved>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Solved {
    pub ms: u32,
    pub near: Near,
    /// Of all with this case.
    pub solves: u32,
    pub best_ms: Option<u32>,
    pub average_of_5_ms: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Again {
    pub name: String<32>,
    pub note: String<24>,
    pub page: AgainPage,
}

/// Where it goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgainPage {
    Home,
    Practice,
    Part,
    Timer,
    /// What the run has shown.
    Shown,
    Beat,
    Race,
    Puppet,
    Yourself,
    Duel,
}

/// A list, without what is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table {
    pub list: List,
    /// Never means two things.
    pub revision: u16,
    pub count: u16,
    /// The present one, if it's among them.
    pub chosen: Option<u16>,
    /// What the list is about, such as the session of the times. While that stays the same, the rows from before
    /// may be shown until the new ones are here.
    pub about: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rows {
    pub list: List,
    pub revision: u16,
    /// The place of the first one in the list.
    pub from: u16,
    pub rows: Vec<Row, ROWS>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// What the Pi calls it, where that matters to the screen.
    pub id: u32,
    pub name: String<48>,
    pub note: String<24>,
    pub ms: Option<u32>,
    pub near: Near,
    pub picture: Option<Picture>,
    pub mark: Mark,
    pub tag: Option<Tag>,
    /// The machine can show it turn for turn.
    pub plays: bool,
}

/// What sets a solve apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tag {
    /// The first one under so many seconds.
    FirstUnder(u8),
    OneHanded,
    /// Of five solves.
    Average,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    #[default]
    Plain,
    Picked,
    /// Some of what it stands for is picked.
    Partly,
    /// It came since last week.
    New,
}

/// The front of a cube.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture(u32);

impl Picture {
    pub fn new(stickers: [Face; 9]) -> Self {
        Picture(stickers.iter().rev().fold(0, |all, f| all << 3 | f.index() as u32))
    }

    /// `None` if no cube looks like that.
    pub fn stickers(self) -> Option<[Face; 9]> {
        let mut out = [Face::U; 9];
        for (i, face) in out.iter_mut().enumerate() {
            *face = *Face::ALL.get((self.0 >> (3 * i) & 7) as usize)?;
        }
        Some(out)
    }
}

/// What a person has done by hand, in the chosen session.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Yours {
    pub solves: u32,
    pub best_ms: Option<u32>,
    pub average_of_5_ms: Option<u32>,
    pub average_of_12_ms: Option<u32>,
    /// What the Pi calls the session, and people.
    pub session: u32,
    pub name: Name,
    pub newest: Option<ByHand>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByHand {
    pub id: u32,
    pub ms: u32,
    pub near: Near,
    /// What the machine took for the same scramble, if this was a race.
    pub machine_ms: Option<u32>,
    /// Such as `PLL T`. Practice doesn't count for the best and the averages.
    pub case: Option<Case>,
}

/// Speed mats and smart cubes. The screen decides what of it is worth a word.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gadgets {
    /// One for each jack.
    pub mats: [Mat; 2],
    /// Also those that have gone lately, with the reason. The one that came last comes first.
    pub cubes: Vec<SmartCube, 3>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mat {
    #[default]
    Absent,
    There,
    /// It times a solve.
    Running,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartCube {
    pub id: u32,
    /// Such as `GAN i3`.
    pub name: String<16>,
    /// In percent. It comes a moment after the cube.
    pub battery: Option<u8>,
    pub at: Whereabouts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Whereabouts {
    Here,
    /// Here, and in the middle of a solve that counts.
    Solving,
    Asleep,
    /// Nobody has turned it for a while, so the Pi let go of it.
    LetGo,
    Lost,
}

/// Where the time of a solve went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Splits {
    /// Of the time that they belong to.
    pub id: u32,
    pub parts: Vec<Split, SPLITS>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Split {
    pub name: String<12>,
    pub ms: u32,
    /// How much of that passed before its first turn.
    pub look_ms: Option<u32>,
}

/// How the machine is, for those who want to know.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Health {
    /// Of the Raspberry Pi, in degrees Celsius. The motors have no sensors.
    pub temperature_c: Option<i16>,
    /// The Pi has seen its supply sag since it started.
    pub low_power: bool,
    pub controller: Controller,
    pub motor_mv: u16,
    /// Lid, lever and heat switch are all closed, so the motors should have power.
    pub loop_closed: bool,
    pub top_camera: bool,
    pub lower_camera: bool,
    pub runs: u32,
    pub turns: u32,
    pub free_mb: u32,
    pub version: Name,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Controller {
    Answers,
    /// It has another program than the one that belongs to this version.
    OtherProgram,
    Missing,
}

/// How the machine's start or end goes on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)] // As above.
pub enum Progress {
    Starting(Starting),
    /// The Pi goes down and comes back by itself.
    Restarting,
    ShuttingDown,
    /// The Pi's last word: nothing is written to the memory card anymore.
    SwitchOff,
}

/// The steps from the Pi's first word to a machine that can be used. More than one may be under way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Starting {
    pub card: Step,
    pub program: Step,
    pub motors: Step,
    pub cameras: Step,
    /// What is being done, if there is more to say than the name of the step.
    pub about: String<48>,
    /// Comes with a step that is in trouble.
    pub trouble: Option<Trouble>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    Waiting,
    UnderWay,
    Done,
    Trouble,
}

/// What happened during the start, and what to do about it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trouble {
    pub message: String<96>,
    pub fix: String<96>,
}

impl Starting {
    /// While the Pi looks after its memory card.
    pub fn card(about: &str) -> Self {
        Starting {
            card: Step::UnderWay,
            program: Step::Waiting,
            motors: Step::Waiting,
            cameras: Step::Waiting,
            about: cut(about),
            trouble: None,
        }
    }

    /// From then on until the program can speak for itself.
    pub fn program(about: &str) -> Self {
        Starting { card: Step::Done, program: Step::UnderWay, ..Starting::card(about) }
    }

    /// A program that gives up at its start. Whoever started it tries again.
    pub fn program_failed() -> Self {
        Starting::program("").failed(
            "The program on the Raspberry Pi doesn't start.",
            "It keeps trying. If that doesn't help, install it again.",
        )
    }

    /// The step under way, or the first one if there are more, is in trouble instead.
    pub fn failed(mut self, message: &str, fix: &str) -> Self {
        let steps = [&mut self.card, &mut self.program, &mut self.motors, &mut self.cameras];
        if let Some(step) = steps.into_iter().find(|s| **s == Step::UnderWay) {
            *step = Step::Trouble;
        }
        self.about.clear();
        self.trouble = Some(Trouble { message: cut(message), fix: cut(fix) });
        self
    }
}

/// As much of the text as there is room for.
fn cut<const N: usize>(text: &str) -> String<N> {
    let mut out = String::new();
    for c in text.chars() {
        if out.push(c).is_err() {
            break;
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FromScreen {
    /// At every start, and until the Pi answers. `chip` is the revision times 100, such as 301.
    Hello {
        protocol: u16,
        version: Name,
        chip: u16,
    },
    /// The next byte that it expects, or that the update failed.
    Update {
        next: Result<u32, ()>,
    },
    Heartbeat,
    /// Starts at once.
    Choose(Choice),
    /// A convenience like the web page's. It cuts no power by itself, as the lid does.
    Stop,
    SetSpeed(Pick),
    /// A cube solved by hand, timed by the screen. It repeats this until there is an answer. `number` tells
    /// a repeat from the next one.
    ByHand {
        number: u16,
        ms: u32,
        /// How long ago it ended. The Pi may have been away.
        ago_ms: u32,
        /// Whose it is in a duel, 0 or 1.
        side: Option<u8>,
    },
    /// Leaves one of [`List::Times`] out of everything, or takes it back in.
    Keep {
        id: u32,
        keep: bool,
    },
    /// An entry of [`List::Sessions`].
    SetSession(Pick),
    NewSession,
    /// Chooses what to practice, for a time when nothing can turn.
    SetPractice(Set),
    /// Picks an entry of [`List::Cases`], or no longer.
    PickCase(Pick),
    /// Picks none, which means all.
    ClearCases,
    /// Ends the duel with its score.
    LeaveDuel,
    /// Opens the machine's own Wi-Fi, to stay.
    UseOwnNet,
    /// One of [`List::Times`] that has its turns, for [`ToScreen::Yourself`].
    PickTime(u32),
    LookBy(Way),
    /// An entry of [`List::Groups`].
    PickGroup(Pick),
    /// An entry of [`List::Solves`].
    PickSolve(Pick),
    /// Picks any solve, for a time when none can be played.
    PickAny,
    SetRace {
        level: Level,
        two_cubes: bool,
    },
    /// Ends the machine's part of a race. It gets no answer.
    Skip,
    /// The screen's own clock has started or stopped so long ago. The time comes with [`FromScreen::ByHand`].
    Clock {
        running: bool,
        ago_ms: u32,
        /// Whose it is in a duel, 0 or 1.
        side: Option<u8>,
    },
    /// The rows from this one on. It gets no [`ToScreen::Answer`], but the rows, or the new table if the list
    /// has changed.
    Want {
        list: List,
        revision: u16,
        from: u16,
    },
}

/// An entry of a list, and which version of the list it was picked from. The Pi refuses an old one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub revision: u16,
    pub index: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum List {
    Patterns,
    Speeds,
    /// Those with times, the last used first.
    Sessions,
    /// Of the chosen session, newest first.
    Times,
    /// Of the chosen set, or groups of them where there are many.
    Cases,
    /// Of the present way to look at the library. Empty if that has none.
    Groups,
    /// Of the chosen group.
    Solves,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    Solve,
    Scramble,
    Pattern(Pick),
    /// Against the machine, at the level that was chosen last.
    Race,
    /// In a race with two cubes, the person's other cube is in the machine now.
    OtherCube,
    /// A scramble for the timer.
    Next,
    Practice(Set),
    SolveUpTo(Stop),
    Again,
    /// The solve with this [`Solve::number`].
    Play(How, u32),
    /// Brings its scramble, so that a person can beat it.
    Beat(u32),
    Surprise,
    /// Follows the smart cube in somebody's hand.
    Puppet,
    /// Repeats the solve with this [`Yourself::id`].
    Yourself(Pace, u32),
    /// The next round of a duel, or the first one.
    Duel,
    /// In a duel, the second player's cube is in the machine now.
    SecondCube,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    /// Since midnight, where the machine stands.
    pub minute: u16,
    /// Whether people there count the hours up to twelve.
    pub twelve: bool,
}

/// Why nothing came of it, and what to do about that.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Refused {
    pub message: String<96>,
    pub fix: String<96>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// No run can start. `title` and `detail` say why, and what to do.
    Blocked,
    Ready,
    Reading,
    Planning,
    Turning,
    Checking,
    /// The last run reached its goal.
    Done,
    /// The last run did not.
    Failed,
}

/// Everything that changes on the screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub mode: Mode,
    /// So that the screen shows the same color as the button.
    pub ring: Ring,
    pub title: String<48>,
    pub detail: String<96>,
    /// Colors by their place in the machine, in the usual order of the 54. `None` while unknown.
    pub cube: Option<Vec<Face, 54>>,
    pub steps_done: u8,
    pub steps: u8,
    /// Of the run going on, or else of the last one. The screen counts on by itself while `counting`.
    pub time_ms: Option<u32>,
    pub counting: bool,
    pub tips: Tips,
    /// The machine's own.
    pub best_ms: Option<u32>,
    /// Shown as a small mark, so that nobody takes the mock for the machine.
    pub mock: bool,
    /// The program runs, but still waits for the motor controller or a camera. [`Progress`] says more.
    pub starting: bool,
    /// `None` while the Pi doesn't know the time for certain.
    pub clock: Option<Clock>,
    /// Large, instead of the time: 3, 2, 1, or the present turn in slow motion.
    pub word: String<8>,
    /// Below the time, such as who worked out the turns.
    pub aside: String<64>,
    /// The person needn't wait for the machine's part of the race.
    pub can_skip: bool,
}

#[cfg(test)]
mod tests {
    extern crate std;

    use twist_protocol::frame::{Decoder, MAX_FRAME, encode};

    use super::*;

    fn full<const N: usize>() -> String<N> {
        core::iter::repeat_n('x', N).collect()
    }

    fn round_trip(message: ToScreen) {
        let frame = encode(7, &message).unwrap();
        assert!(frame.len() <= MAX_FRAME);
        let mut decoder = Decoder::new();
        let got = frame.iter().find_map(|b| decoder.push::<ToScreen>(*b)).unwrap().unwrap();
        assert_eq!((got.seq, got.message), (7, message));
    }

    #[test]
    fn the_largest_messages_fit_in_a_frame() {
        round_trip(ToScreen::View(View {
            mode: Mode::Checking,
            ring: Ring::White,
            title: full(),
            detail: full(),
            cube: Some(core::iter::repeat_n(Face::B, 54).collect()),
            steps_done: u8::MAX,
            steps: u8::MAX,
            time_ms: Some(u32::MAX),
            counting: true,
            tips: Tips::Corner,
            best_ms: Some(u32::MAX),
            mock: true,
            starting: true,
            clock: Some(Clock { minute: u16::MAX, twelve: true }),
            word: full(),
            aside: full(),
            can_skip: true,
        }));
        let solve = ByHand {
            id: u32::MAX,
            ms: u32::MAX,
            near: Near::Seconds,
            machine_ms: Some(u32::MAX),
            case: Some(full()),
        };
        round_trip(ToScreen::Yours(Yours {
            solves: u32::MAX,
            best_ms: Some(u32::MAX),
            average_of_5_ms: Some(u32::MAX),
            average_of_12_ms: Some(u32::MAX),
            session: u32::MAX,
            name: full(),
            newest: Some(solve),
        }));
        let row = Row {
            id: u32::MAX,
            name: full(),
            note: full(),
            ms: Some(u32::MAX),
            near: Near::Seconds,
            picture: Some(Picture(u32::MAX)),
            mark: Mark::Partly,
            tag: Some(Tag::FirstUnder(u8::MAX)),
            plays: true,
        };
        round_trip(ToScreen::Rows(Rows {
            list: List::Times,
            revision: u16::MAX,
            from: u16::MAX,
            rows: core::iter::repeat_n(row, ROWS).collect(),
        }));
        let cube = SmartCube { id: u32::MAX, name: full(), battery: Some(u8::MAX), at: Whereabouts::Lost };
        round_trip(ToScreen::Gadgets(Gadgets {
            mats: [Mat::Running; 2],
            cubes: core::iter::repeat_n(cube, 3).collect(),
        }));
        round_trip(ToScreen::Practice(Practice {
            set: Set::LastLayer,
            picked: u8::MAX,
            left: Some(Left {
                run: u32::MAX,
                by: LeftBy::Stop(Stop::Oll),
                case: Some(full()),
                up: Face::B,
                front: Face::B,
                cube: core::iter::repeat_n(Face::B, 54).collect(),
                solved: Some(Solved {
                    ms: u32::MAX,
                    near: Near::Seconds,
                    solves: u32::MAX,
                    best_ms: Some(u32::MAX),
                    average_of_5_ms: Some(u32::MAX),
                }),
            }),
        }));
        round_trip(ToScreen::Again(Some(Again { name: full(), note: full(), page: AgainPage::Timer })));
        round_trip(ToScreen::Famous(Famous {
            way: Way::Yours,
            new: u16::MAX,
            can_surprise: true,
            solve: Some(Solve {
                number: u32::MAX,
                who: full(),
                place: full(),
                ms: u32::MAX,
                turns: Some(u16::MAX),
                by: full(),
                sign: full(),
                has_scramble: true,
                cube: Some(core::iter::repeat_n(Face::B, 54).collect()),
                takes_ms: Some(u32::MAX),
            }),
        }));
        round_trip(ToScreen::CubeClock(CubeClock::Running { ms: u32::MAX }));
        let cube = || Some(core::iter::repeat_n(Face::B, 54).collect());
        round_trip(ToScreen::Puppet(Puppet {
            is_on: true,
            hand: cube(),
            inside: cube(),
            behind: Some(u8::MAX),
        }));
        let split = Split { name: full(), ms: u32::MAX, look_ms: Some(u32::MAX) };
        round_trip(ToScreen::Yourself(Some(Yourself {
            id: u32::MAX,
            ms: u32::MAX,
            near: Near::Seconds,
            turns: u16::MAX,
            is_best: true,
            parts: core::iter::repeat_n(split.clone(), SPLITS).collect(),
            took_ms: Some(u32::MAX),
        })));
        let side = DuelSide {
            player: full(),
            wins: u16::MAX,
            clock: full(),
            running_ms: Some(u32::MAX),
            ms: Some(u32::MAX),
            near: Near::Seconds,
        };
        round_trip(ToScreen::Duel(Some(Duel {
            sides: [side.clone(), side],
            phase: Some(DuelPhase::Done),
            scramble: full(),
            winner: Some(1),
            note: full(),
        })));
        round_trip(ToScreen::Wifi(Some(Wifi {
            now: Net::Own,
            name: full(),
            ip: full(),
            own: Some(OwnNet { name: full(), password: full(), code: full() }),
            own_open: true,
            own_chosen: true,
            failed: full(),
        })));
        round_trip(ToScreen::Notice(full()));
        round_trip(ToScreen::Shown(Some(Shown {
            number: u32::MAX,
            how: How::Own,
            surprise: true,
            who: full(),
            ms: u32::MAX,
            real_ms: Some(u32::MAX),
            turns: u16::MAX,
            by: full(),
            own: Some((u16::MAX, u32::MAX)),
            has_turns: true,
        })));
        round_trip(ToScreen::Contest(Contest {
            levels_ms: [u32::MAX; 4],
            knows_you: true,
            won: core::iter::repeat_n(true, 10).collect(),
            level: Level::Full,
            two_cubes: true,
            now: Some(Heat {
                against: Against::Solve(full()),
                two_cubes: true,
                phase: Phase::Done,
                rival_ms: u32::MAX,
                limited: true,
                clock_ms: Some(u32::MAX),
                note: full(),
                result: Some(HeatResult { ms: u32::MAX, won: Some(true), even_ms: Some(u32::MAX) }),
            }),
        }));
        round_trip(ToScreen::Splits(Splits {
            id: u32::MAX,
            parts: core::iter::repeat_n(split, SPLITS).collect(),
        }));
        round_trip(ToScreen::Health(Health {
            temperature_c: Some(i16::MIN),
            low_power: true,
            controller: Controller::Missing,
            motor_mv: u16::MAX,
            loop_closed: true,
            top_camera: true,
            lower_camera: true,
            runs: u32::MAX,
            turns: u32::MAX,
            free_mb: u32::MAX,
            version: full(),
        }));
        round_trip(ToScreen::Progress(Progress::Starting(Starting {
            about: full(),
            trouble: Some(Trouble { message: full(), fix: full() }),
            ..Starting::card("")
        })));
        round_trip(ToScreen::Answer {
            to: u16::MAX,
            refused: Some(Refused { message: full(), fix: full() }),
        });
        round_trip(ToScreen::UpdateChunk {
            offset: u32::MAX,
            bytes: core::iter::repeat_n(0, CHUNK).collect(),
        });
    }

    #[test]
    fn a_picture_keeps_every_sticker() {
        let stickers = [0, 1, 2, 3, 4, 5, 5, 0, 3].map(|i| Face::ALL[i]);
        assert_eq!(Picture::new(stickers).stickers(), Some(stickers));
        assert_eq!(Picture(7).stickers(), None);
    }

    fn bytes(message: ToScreen) -> std::vec::Vec<u8> {
        postcard::to_stdvec(&message).unwrap()
    }

    /// Screens and Pis of any version have to understand these.
    #[test]
    fn what_counts_between_all_versions_keeps_its_form() {
        let version = || "1.2".try_into().unwrap();
        assert_eq!(bytes(ToScreen::Hello { protocol: 300, version: version() }), b"\x00\xAC\x02\x031.2");
        assert_eq!(bytes(ToScreen::UpdateBegin { bytes: 5, crc: 6 }), [1, 5, 6]);
        let chunk = Vec::from_slice(&[7, 8]).unwrap();
        assert_eq!(bytes(ToScreen::UpdateChunk { offset: 9, bytes: chunk }), [2, 9, 2, 7, 8]);
        assert_eq!(bytes(ToScreen::UpdateEnd), [3]);
        let hello = FromScreen::Hello { protocol: 2, version: version(), chip: 301 };
        assert_eq!(postcard::to_stdvec(&hello).unwrap(), b"\x00\x02\x031.2\xAD\x02");
        assert_eq!(postcard::to_stdvec(&FromScreen::Update { next: Ok(4) }).unwrap(), [1, 0, 4]);

        let progress = |p| bytes(ToScreen::Progress(p));
        assert_eq!(progress(Progress::Starting(Starting::card("ab"))), b"\x08\x00\x01\x00\x00\x00\x02ab\x00");
        let failed = Starting::program("ab").failed("c", "de");
        assert_eq!(progress(Progress::Starting(failed)), b"\x08\x00\x02\x03\x00\x00\x00\x01\x01c\x02de");
        assert_eq!(progress(Progress::Restarting), [8, 1]);
        assert_eq!(progress(Progress::ShuttingDown), [8, 2]);
        assert_eq!(progress(Progress::SwitchOff), [8, 3]);
    }
}
