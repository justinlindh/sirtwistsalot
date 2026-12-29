extern crate std;

use std::{format, string::ToString, vec, vec::Vec as StdVec};

use rand::{Rng, SeedableRng, rngs::StdRng, seq::IndexedRandom};
use twist_protocol::frame::Frame;
use twist_screen::{
    Against, ByHand, Clock, Controller, Gadgets, Heat, HeatResult, Left, LeftBy, Level, Mat, Near, Phase,
    Picture, ROWS, Row, Rows, Set, SmartCube, Solve, Solved, Split, Starting, Stop, Trouble, Way,
    Whereabouts as W,
};
use twist_types::{Face, Ring, Tips};

use super::*;
use crate::ScreenAct as A;
use crate::ScreenPage as P;
use crate::update::TRIAL_MS;

mod cube_clock;
mod duel;
mod extras;
mod famous;
mod gadgets;
mod lists;
mod practice;
mod puppet;
mod race;
mod startup;
mod wifi;
mod yourself;

const SPEEDS: [&str; 3] = ["Careful", "Normal", "Fast"];
const SESSIONS: [&str; 2] = ["New cube", "One-handed"];
const CASES: [&str; 5] = ["Aa", "Ab", "E", "F", "Ga"];
const PATTERNS: [&str; 4] = ["Checkerboard", "Six spots", "Superflip", "Tetris"];

/// The screen with a stand-in for the Pi on the other end of the wire.
struct Desk {
    core: Core,
    now: u64,
    seq: u16,
    ears: Decoder,
    /// What the Pi has in its lists.
    lists: StdVec<(Table, StdVec<Row>)>,
}

fn row(name: &str) -> Row {
    Row { name: name.try_into().unwrap(), ..Row::default() }
}

fn view(mode: Mode) -> View {
    View {
        mode,
        ring: Ring::Blue,
        title: format!("{mode:?}").as_str().try_into().unwrap(),
        detail: heapless::String::new(),
        cube: None,
        steps_done: 0,
        steps: 0,
        time_ms: None,
        counting: false,
        tips: Tips::Claw,
        best_ms: None,
        mock: false,
        starting: false,
        clock: None,
        word: heapless::String::new(),
        aside: heapless::String::new(),
        can_skip: false,
    }
}

fn titled(mode: Mode, title: &str) -> View {
    View { title: title.try_into().unwrap(), ..view(mode) }
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap().trim_end_matches('\0')
}

impl Desk {
    /// Just started. Nobody has answered yet.
    fn alone() -> Desk {
        let mut core = Core::new();
        core.start(1000, "1.2.3".try_into().unwrap(), 301);
        Desk { core, now: 1000, seq: 0, ears: Decoder::new(), lists: vec![] }
    }

    /// Greeted, with lists and a view.
    fn ready() -> Desk {
        let mut desk = Desk::alone();
        desk.greet();
        desk.send(ToScreen::View(view(Mode::Ready)));
        desk.pass(GUARD_MS);
        desk.heard();
        assert_eq!(desk.page(), P::Home);
        desk
    }

    fn greet(&mut self) {
        self.send(ToScreen::Hello { protocol: PROTOCOL_VERSION, version: Name::new() });
        self.send(ToScreen::Address { url: "http://192.168.1.20".try_into().unwrap() });
        self.send_names(List::Patterns, 7, &PATTERNS, None);
        self.send_names(List::Speeds, 7, &SPEEDS, Some(1));
        self.send_names(List::Sessions, 7, &SESSIONS, Some(0));
        self.send_names(List::Cases, 7, &CASES, None);
        self.send(ToScreen::Practice(Practice { set: Set::Pll, picked: 0, left: None }));
    }

    fn send_names(&mut self, list: List, revision: u16, names: &[&str], chosen: Option<u16>) {
        let rows = names.iter().map(|n| row(n)).collect();
        self.send_table(list, revision, 0, rows, chosen);
    }

    /// Tells of a list that is new or has changed.
    fn send_table(&mut self, list: List, revision: u16, about: u32, rows: StdVec<Row>, chosen: Option<u16>) {
        let table = Table { list, revision, count: rows.len() as u16, chosen, about };
        self.lists.retain(|(t, _)| t.list != list);
        self.lists.push((table, rows));
        self.send(ToScreen::Table(table));
    }

    /// Answers what the screen wants to know of the lists, and gives everything else that it has said.
    fn serve(&mut self) -> StdVec<FromScreen> {
        let (wants, rest): (StdVec<_>, StdVec<_>) =
            self.heard().into_iter().partition(|m| matches!(m, FromScreen::Want { .. }));
        for want in wants {
            let FromScreen::Want { list, revision, from } = want else { unreachable!() };
            let (table, rows) = self.lists.iter().find(|(t, _)| t.list == list).cloned().unwrap();
            if table.revision == revision {
                let rows = rows.into_iter().skip(from.into()).take(ROWS).collect();
                self.send(ToScreen::Rows(Rows { list, revision, from, rows }));
            } else {
                self.send(ToScreen::Table(table));
            }
        }
        rest
    }

    /// The rows of a list as the page draws them, once they are here.
    fn rows(&mut self, list: List) -> StdVec<RowLook> {
        let count = |desk: &Desk| match list {
            List::Patterns => desk.look().patterns.count,
            List::Speeds => desk.look().speeds.count,
            List::Sessions => desk.look().sessions.count,
            List::Times => desk.look().times.count,
            List::Cases => desk.look().cases.count,
            List::Groups => desk.look().groups.count,
            List::Solves => desk.look().solves.count,
        };
        // Each look asks for what is missing.
        for _ in 0..count(self) {
            for i in 0..count(self) {
                self.core.row(self.now, list, i);
            }
            assert_eq!(self.serve(), []);
        }
        (0..count(self)).map(|i| self.core.row(self.now, list, i).unwrap()).collect()
    }

    fn send(&mut self, message: ToScreen) {
        self.seq += 1;
        let frame = frame::encode(self.seq, &message).unwrap();
        self.core.receive(self.now, &frame);
    }

    fn show(&mut self, mode: Mode) {
        self.send(ToScreen::View(view(mode)));
    }

    /// Lets time pass without a word from the Pi.
    fn pass(&mut self, ms: u64) {
        let end = self.now + ms;
        while self.now < end {
            self.now = end.min(self.now + 50);
            self.core.tick(self.now);
        }
    }

    /// Lets time pass while the Pi keeps repeating a view.
    fn pass_with(&mut self, ms: u64, view: &View) {
        for _ in 0..ms / 500 {
            self.pass(500);
            self.send(ToScreen::View(view.clone()));
        }
    }

    /// What the screen has sent since the last time.
    fn frames(&mut self) -> StdVec<Frame<FromScreen>> {
        let mut out = vec![];
        let mut some = [0; 7];
        loop {
            let n = self.core.take(&mut some);
            if n == 0 {
                return out;
            }
            out.extend(some[..n].iter().filter_map(|b| self.ears.push(*b)).map(Result::unwrap));
        }
    }

    /// The same, without heartbeats.
    fn heard(&mut self) -> StdVec<FromScreen> {
        self.frames().into_iter().map(|f| f.message).filter(|m| *m != FromScreen::Heartbeat).collect()
    }

    fn page(&self) -> P {
        self.core.page(self.now)
    }

    fn look(&self) -> Look {
        let mut look = Look::EMPTY;
        self.core.look(self.now, &mut look);
        look
    }

    fn tap(&mut self, act: A) {
        self.tap_entry(act, 0, 0);
    }

    fn tap_entry(&mut self, act: A, revision: u16, index: u16) {
        self.core.act(self.now, act, revision, index);
    }

    /// Taps through the pages, and checks that nothing goes out on the way.
    fn go(&mut self, acts: &[A]) {
        for act in acts {
            self.tap(*act);
        }
        assert_eq!(self.heard(), []);
    }

    /// Answers the only request that is out.
    fn answer(&mut self, refused: Option<Refused>) {
        let frames = self.frames();
        let [Frame { seq, .. }] = frames.as_slice() else { panic!("{frames:?}") };
        self.send(ToScreen::Answer { to: *seq, refused });
    }

    /// This is the only thing that has gone out, and it works.
    fn granted(&mut self, expected: FromScreen) {
        let mut frames = self.frames();
        frames.retain(|f| f.message != FromScreen::Heartbeat);
        let [Frame { seq, message }] = frames.as_slice() else { panic!("{frames:?}") };
        assert_eq!(*message, expected);
        self.send(ToScreen::Answer { to: *seq, refused: None });
    }

    /// What the message at the bottom says, if it's about something that didn't work.
    fn refusal(&self) -> Option<std::string::String> {
        let look = self.look();
        (look.word_about == ScreenWord::Refusal).then(|| text(&look.word).to_string())
    }
}

fn is_hello(message: &FromScreen) -> bool {
    matches!(message, FromScreen::Hello { .. })
}

fn hellos(messages: &[FromScreen]) -> usize {
    messages.iter().filter(|m| is_hello(m)).count()
}

// The greeting

#[test]
fn it_says_hello_until_the_pi_answers() {
    let mut desk = Desk::alone();
    assert_eq!(
        desk.heard(),
        [FromScreen::Hello { protocol: PROTOCOL_VERSION, version: "1.2.3".try_into().unwrap(), chip: 301 }]
    );
    desk.pass(3000);
    assert_eq!(hellos(&desk.heard()), 3);
    desk.greet();
    // Without a view the greeting may have reached only one of the two.
    desk.pass(1000);
    assert_eq!(hellos(&desk.heard()), 1);
    assert_eq!(desk.page(), P::Startup);
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Home);
    desk.pass(1000);
    assert_eq!(desk.heard(), []);
}

#[test]
fn it_sends_a_heartbeat_at_least_once_a_second() {
    let mut desk = Desk::ready();
    desk.frames();
    for _ in 0..10 {
        desk.pass_with(1000, &view(Mode::Ready));
        assert!(desk.frames().iter().any(|f| f.message == FromScreen::Heartbeat));
    }
}

#[test]
fn it_greets_a_pi_that_has_just_started_but_not_one_that_answers() {
    let mut desk = Desk::ready();
    desk.pass(1000);
    desk.heard();
    let hello = || ToScreen::Hello { protocol: PROTOCOL_VERSION, version: Name::new() };
    desk.send(hello());
    assert_eq!(hellos(&desk.heard()), 1);
    // The answers, late ones as well. Another greeting now would go back and forth forever.
    for _ in 0..3 {
        desk.pass(100);
        desk.send(hello());
    }
    assert_eq!(desk.heard(), []);
}

#[test]
fn nothing_counts_before_the_greeting() {
    let mut desk = Desk::alone();
    desk.show(Mode::Turning);
    desk.send_names(List::Speeds, 7, &SPEEDS, None);
    assert_eq!(desk.page(), P::Startup);
    assert!(!desk.look().speeds.is_known);
}

#[test]
fn another_version_is_said_and_only_its_greeting_counts() {
    let mut desk = Desk::ready();
    desk.send(ToScreen::Hello { protocol: PROTOCOL_VERSION + 1, version: Name::new() });
    assert_eq!(desk.page(), P::Mismatch);
    desk.show(Mode::Turning);
    desk.tap(A::Solve);
    assert_eq!(desk.page(), P::Mismatch);
    assert!(desk.heard().iter().all(is_hello));
    // It keeps asking, in case the Pi gets an update.
    desk.pass(2000);
    assert_eq!(hellos(&desk.heard()), 2);
    desk.greet();
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Home);
}

// Silence

#[test]
fn silence_hides_all_that_was_known() {
    let mut desk = Desk::ready();
    let known = View {
        cube: Some(core::iter::repeat_n(Face::U, 54).collect()),
        time_ms: Some(5000),
        ..view(Mode::Done)
    };
    desk.send(ToScreen::View(known));
    desk.pass(u64::from(SILENCE_MS) - 1);
    assert_eq!(desk.page(), P::Home);
    desk.pass(1);
    assert_eq!(desk.page(), P::Silent);
    let expected = Look { page: P::Silent, ..Look::EMPTY };
    assert_eq!(desk.look(), expected);

    // An old view that comes in late isn't enough. It takes a greeting.
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Silent);
    desk.greet();
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn silence_ends_a_page_and_a_request() {
    let mut desk = Desk::ready();
    desk.go(&[A::GoPlay, A::OpenPatterns]);
    desk.rows(List::Patterns);
    desk.pass(3000);
    desk.tap_entry(A::Pattern, 7, 0);
    desk.pass(500);
    assert_eq!(desk.page(), P::Silent);
    desk.pass(5000);
    desk.greet();
    desk.show(Mode::Ready);
    assert_eq!((desk.page(), desk.refusal()), (P::Home, None));
}

// Pages

/// Every page that a touch can lead to, with the least taps from Home.
fn ways() -> StdVec<(P, StdVec<A>)> {
    let mut found = vec![(P::Home, vec![])];
    let mut next = 0;
    while let Some((_, way)) = found.get(next).cloned() {
        next += 1;
        for act in ALL_ACTS {
            let mut desk = Desk::ready();
            desk.go(&way);
            desk.tap(act);
            let page = desk.page();
            if !found.iter().any(|(p, _)| *p == page) {
                let mut way = way.clone();
                way.push(act);
                found.push((page, way));
            }
        }
    }
    found
}

#[test]
fn no_page_is_more_than_two_taps_from_home() {
    let ways = ways();
    for (page, way) in &ways {
        assert!(way.len() <= 2, "{page:?} takes {way:?}");
    }
    let pages: StdVec<_> = ways.into_iter().map(|(page, _)| page).collect();
    for page in [
        P::Home,
        P::Settings,
        P::Part,
        P::Practice,
        P::Pick,
        P::Timer,
        P::Times,
        P::Play,
        P::Patterns,
        P::Famous,
        P::Race,
        P::Puppet,
        P::Yourself,
        P::Duel,
    ] {
        assert!(pages.contains(&page), "nothing leads to {page:?}");
    }
    assert_eq!(pages.len(), 14);
}

#[test]
fn every_page_leads_to_every_place_and_its_own_place_leads_back_up() {
    for (page, way) in ways() {
        for (act, top) in
            [(A::GoHome, P::Home), (A::GoPractice, P::Practice), (A::GoTimer, P::Timer), (A::GoPlay, P::Play)]
        {
            let mut desk = Desk::ready();
            desk.go(&way);
            let look = desk.look();
            assert_eq!((look.page, look.is_inside), (page, page != P::Home && !page.is_top()));
            assert_ne!(look.place, ScreenPlace::Nowhere);
            desk.go(&[act]);
            let look = desk.look();
            assert_eq!((look.page, look.place, look.is_inside), (top, top.place(), false));
        }
    }
}

/// However slow the Pi is, the page of a tap is there in the next picture, with whatever is known.
#[test]
fn a_page_shows_at_once_without_a_word_from_the_pi() {
    for (page, way) in ways() {
        let mut desk = Desk::ready();
        for act in way {
            desk.tap(act);
        }
        assert_eq!(desk.look().page, page);
        assert_eq!(desk.core.row(desk.now, List::Patterns, 0), None, "blank, and asked for");
        assert!(matches!(desk.heard()[..], [FromScreen::Want { list: List::Patterns, .. }]));
    }
}

#[test]
fn a_run_comes_up_over_every_page() {
    for (page, way) in ways() {
        for mode in [Mode::Reading, Mode::Planning, Mode::Turning, Mode::Checking] {
            let mut desk = Desk::ready();
            desk.go(&way);
            desk.show(mode);
            let look = desk.look();
            assert_eq!((look.page, look.place), (P::Running, ScreenPlace::Nowhere));
            // Nothing leads away from it.
            desk.go(&[A::GoHome, A::GoPlay, A::Rest]);
            desk.show(Mode::Done);
            // Whoever has a cube in hand finds the page that it's for.
            let after = match page {
                P::Timer | P::Times => P::Timer,
                P::Practice | P::Pick => P::Practice,
                P::Part => P::Part,
                _ => P::Home,
            };
            assert_eq!(desk.page(), after);
        }
    }
}

#[test]
fn a_new_problem_comes_up_once() {
    let mut desk = Desk::ready();
    desk.go(&[A::GoHome, A::OpenSettings]);
    desk.send(ToScreen::View(titled(Mode::Blocked, "Close the lid")));
    assert_eq!(desk.page(), P::Home);
    // The pages stay usable, since the lid may be open for a change of tips.
    desk.go(&[A::GoHome, A::OpenSettings]);
    desk.send(ToScreen::View(titled(Mode::Blocked, "Close the lid")));
    assert_eq!(desk.page(), P::Settings);
    desk.send(ToScreen::View(titled(Mode::Blocked, "A driver reports a fault")));
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn ready_leaves_the_page_alone() {
    let mut desk = Desk::ready();
    desk.go(&[A::GoPlay, A::OpenPatterns]);
    for mode in [Mode::Ready, Mode::Done, Mode::Failed] {
        desk.show(mode);
        assert_eq!(desk.page(), P::Patterns);
    }
}

// Requests

/// A tap on something of a page, with the way there and the list that it is from.
type Touch = (&'static [A], Option<List>, A);

const TOUCHES: [Touch; 13] = [
    (&[], None, A::Solve),
    (&[], None, A::Scramble),
    (&[A::GoTimer], None, A::Scramble),
    (&[A::GoPlay, A::OpenRace], None, A::Race),
    (&[A::GoPlay, A::OpenPatterns], Some(List::Patterns), A::Pattern),
    (&[A::OpenSettings], Some(List::Speeds), A::Speed),
    (&[A::GoTimer, A::OpenTimes], Some(List::Sessions), A::Session),
    (&[A::GoTimer, A::OpenTimes], None, A::NewSession),
    (&[A::OpenPart], None, A::Stage),
    (&[A::GoPractice], None, A::Set),
    (&[A::GoPractice], None, A::NextCase),
    (&[A::GoPractice, A::OpenPick], Some(List::Cases), A::Case),
    (&[A::GoPractice, A::OpenPick], None, A::ClearCases),
];

impl Desk {
    /// Goes there and taps the second entry, or the button.
    fn touch(&mut self, (way, list, act): Touch) {
        self.go(way);
        if let Some(list) = list {
            self.rows(list);
        }
        self.tap_entry(act, 7, 1);
    }
}

#[test]
fn each_touch_sends_its_message() {
    let pick = Pick { revision: 7, index: 1 };
    let expected = [
        FromScreen::Choose(Choice::Solve),
        FromScreen::Choose(Choice::Scramble),
        FromScreen::Choose(Choice::Next),
        FromScreen::Choose(Choice::Race),
        FromScreen::Choose(Choice::Pattern(pick)),
        FromScreen::SetSpeed(pick),
        FromScreen::SetSession(pick),
        FromScreen::NewSession,
        FromScreen::Choose(Choice::SolveUpTo(Stop::OnePair)),
        FromScreen::Choose(Choice::Practice(Set::Oll)),
        FromScreen::Choose(Choice::Practice(Set::Pll)),
        FromScreen::PickCase(pick),
        FromScreen::ClearCases,
    ];
    for (touch, expected) in TOUCHES.into_iter().zip(expected) {
        let mut desk = Desk::ready();
        desk.touch(touch);
        assert_eq!(desk.heard(), [expected]);
    }
}

#[test]
fn stop_works_only_during_a_run() {
    let mut desk = Desk::ready();
    desk.go(&[A::Stop]);
    desk.show(Mode::Turning);
    // As often as it is tapped, since nothing answers.
    desk.tap(A::Stop);
    desk.tap(A::Stop);
    assert_eq!(desk.heard(), [FromScreen::Stop, FromScreen::Stop]);
}

#[test]
fn only_one_request_at_a_time() {
    let mut desk = Desk::ready();
    desk.tap(A::Solve);
    desk.tap(A::Solve);
    desk.tap(A::Scramble);
    assert!(!desk.look().asking);
    desk.pass(ASKING_MS);
    assert!(desk.look().asking);
    let sent: StdVec<_> = desk.frames().into_iter().filter(|f| f.message != FromScreen::Heartbeat).collect();
    assert_eq!(sent.len(), 1);
    // An answer to something else changes nothing.
    desk.send(ToScreen::Answer { to: sent[0].seq.wrapping_add(1), refused: None });
    desk.tap(A::Scramble);
    assert_eq!(desk.heard(), []);
    desk.send(ToScreen::Answer { to: sent[0].seq, refused: None });
    assert!(!desk.look().asking);
    desk.tap(A::Scramble);
    assert_eq!(desk.heard(), [FromScreen::Choose(Choice::Scramble)]);
}

#[test]
fn a_refusal_shows_at_the_bottom_and_goes_by_itself_or_with_a_tap() {
    for touch in TOUCHES {
        let mut desk = Desk::ready();
        desk.touch(touch);
        let page = desk.page();
        desk.answer(Some(note("The lid is open.", "Close it.")));
        assert_eq!((desk.page(), desk.refusal().as_deref()), (page, Some("The lid is open. Close it.")));
        desk.pass_with(REFUSAL_MS - 500, &view(Mode::Ready));
        assert!(desk.refusal().is_some());
        desk.pass_with(500, &view(Mode::Ready));
        assert_eq!(desk.refusal(), None);
        // It covers nothing, so everything can still be tapped. A tap on it makes it go.
        desk.core.refuse(desk.now, note("The lid is open.", "Close it."));
        desk.tap(A::GoPlay);
        assert_eq!((desk.page(), desk.refusal().is_some()), (P::Play, true));
        desk.tap(A::Word);
        assert_eq!((desk.page(), desk.refusal()), (P::Play, None));
    }
}

#[test]
fn a_long_refusal_stays_for_longer() {
    let mut desk = Desk::ready();
    let long = "Nothing has looked into the machine since the lid was open, so it may hold any cube.";
    desk.core.refuse(desk.now, note(long, "Wait a moment."));
    desk.pass_with(REFUSAL_MS, &view(Mode::Ready));
    assert!(desk.refusal().is_some());
    desk.pass_with(LONG_REFUSAL_MS - REFUSAL_MS, &view(Mode::Ready));
    assert_eq!(desk.refusal(), None);
}

#[test]
fn without_an_answer_it_says_so_and_does_not_try_again() {
    let mut desk = Desk::ready();
    desk.tap(A::Solve);
    let seq = desk.frames().last().unwrap().seq;
    desk.pass_with(1500, &view(Mode::Ready));
    assert_eq!(desk.refusal(), None);
    desk.pass_with(500, &view(Mode::Ready));
    let words = Some("That didn't work. The machine didn't answer. Try again.");
    assert_eq!(desk.refusal().as_deref(), words);
    // Too late to matter.
    desk.send(ToScreen::Answer { to: seq, refused: Some(note("Late", "")) });
    assert_eq!(desk.refusal().as_deref(), words);
    desk.pass_with(5000, &view(Mode::Ready));
    assert_eq!(desk.heard(), []);
}

#[test]
fn a_lost_answer_does_not_matter_once_the_run_begins() {
    let mut desk = Desk::ready();
    desk.tap(A::Solve);
    desk.show(Mode::Reading);
    desk.pass_with(5000, &view(Mode::Reading));
    desk.show(Mode::Done);
    assert_eq!(desk.refusal(), None);
}

#[test]
fn nothing_starts_while_the_machine_is_blocked() {
    let mut desk = Desk::ready();
    desk.show(Mode::Blocked);
    assert!(!desk.look().can_start);
    desk.go(&[
        A::Solve,
        A::Scramble,
        A::GoTimer,
        A::Scramble,
        A::GoPlay,
        A::OpenRace,
        A::Race,
        A::GoPlay,
        A::OpenPatterns,
    ]);
    desk.rows(List::Patterns);
    desk.tap_entry(A::Pattern, 7, 0);
    assert_eq!(desk.heard(), []);
}

// Times

#[test]
fn time_counts_on_between_views_and_never_back() {
    let mut desk = Desk::ready();
    let at = |ms, counting| View { time_ms: Some(ms), counting, ..view(Mode::Turning) };
    let time = |desk: &Desk| text(&desk.look().time).replace('\u{a0}', " ");
    desk.send(ToScreen::View(at(1000, true)));
    desk.pass(250);
    assert_eq!(time(&desk), "1.25 s");
    // This one was held up on its way.
    desk.send(ToScreen::View(at(1200, true)));
    assert_eq!(time(&desk), "1.25 s");
    desk.pass(100);
    assert_eq!(time(&desk), "1.30 s");
    // At the end only the Pi's own time counts.
    desk.send(ToScreen::View(at(1280, false)));
    desk.pass(500);
    assert_eq!(time(&desk), "1.28 s");
    // A new run begins at its own time.
    desk.send(ToScreen::View(at(9000, true)));
    desk.send(ToScreen::View(at(10, true)));
    assert_eq!(time(&desk), "0.01 s");
}

#[test]
fn times_read_like_on_the_web_page() {
    for (ms, expected) in [
        (None, "–"),
        (Some(0), "0.00 s"),
        (Some(1234), "1.23 s"),
        (Some(1235), "1.24 s"),
        (Some(59_999), "60.00 s"),
        (Some(125_400), "2 min 5 s"),
        (Some(u32::MAX), "71582 min 47 s"),
    ] {
        assert_eq!(words::time(ms).replace('\u{a0}', " "), expected);
    }
}

// Touch

#[test]
fn a_touch_meant_for_the_page_before_does_nothing() {
    let mut desk = Desk::ready();
    desk.show(Mode::Turning);
    desk.pass(GUARD_MS - 50);
    assert!(!desk.core.press(desk.now));
    desk.pass(50);
    assert!(desk.core.press(desk.now));
    // Pages that a touch has opened can be used at once.
    desk.show(Mode::Ready);
    desk.pass(GUARD_MS);
    desk.tap(A::GoPlay);
    assert!(desk.core.press(desk.now));
}

// Updates

/// The other half of the board's flash, and what has been asked of it.
#[derive(Default)]
struct Half {
    room: u32,
    bytes: StdVec<u8>,
    broken: bool,
    bad_image: bool,
    calls: StdVec<&'static str>,
}

std::thread_local! {
    static HALF: std::cell::RefCell<Half> = Default::default();
}

fn half<R>(f: impl FnOnce(&mut Half) -> R) -> R {
    HALF.with_borrow_mut(f)
}

extern "C" fn begin(bytes: u32) -> bool {
    half(|h| {
        h.calls.push("begin");
        h.bytes.clear();
        bytes <= h.room
    })
}

#[allow(unsafe_code)]
extern "C" fn write(bytes: *const u8, len: usize) -> bool {
    // SAFETY: the core passes a slice of its own.
    let bytes = unsafe { std::slice::from_raw_parts(bytes, len) };
    half(|h| {
        h.bytes.extend(bytes);
        !h.broken
    })
}

extern "C" fn finish() -> bool {
    half(|h| {
        h.calls.push("finish");
        !h.bad_image
    })
}

extern "C" fn restart() {
    half(|h| h.calls.push("restart"));
}

extern "C" fn confirm() {
    half(|h| h.calls.push("confirm"));
}

extern "C" fn go_back() {
    half(|h| h.calls.push("go back"));
}

const FLASH: ScreenFlash = ScreenFlash {
    begin: Some(begin),
    write: Some(write),
    finish: Some(finish),
    restart: Some(restart),
    confirm: Some(confirm),
    go_back: Some(go_back),
};

fn program(len: usize) -> StdVec<u8> {
    (0..len).map(|i| (i * 7 + i / 256) as u8).collect()
}

impl Desk {
    /// On a board with room for 2000 bytes.
    fn board() -> Desk {
        let mut desk = Desk::ready();
        half(|h| *h = Half { room: 2000, ..Half::default() });
        desk.core.allow_updates(desk.now, FLASH, false);
        desk
    }

    fn update(&mut self, message: ToScreen) -> Result<u32, ()> {
        self.send(message);
        match self.heard().as_slice() {
            [FromScreen::Update { next }] => *next,
            other => panic!("{other:?}"),
        }
    }

    fn begin(&mut self, program: &[u8]) -> Result<u32, ()> {
        self.update(ToScreen::UpdateBegin { bytes: program.len() as u32, crc: frame::checksum(program) })
    }

    fn chunk(&mut self, program: &[u8], offset: usize) -> Result<u32, ()> {
        let end = program.len().min(offset + 256);
        let bytes = Vec::from_slice(&program[offset..end]).unwrap();
        self.update(ToScreen::UpdateChunk { offset: offset as u32, bytes })
    }

    /// Sends what is missing, as the Pi does.
    fn rest(&mut self, program: &[u8], mut next: u32) -> Result<u32, ()> {
        while (next as usize) < program.len() {
            next = self.chunk(program, next as usize)?;
        }
        self.update(ToScreen::UpdateEnd)
    }
}

fn calls() -> StdVec<&'static str> {
    half(|h| std::mem::take(&mut h.calls))
}

#[test]
fn an_update_is_written_checked_and_started() {
    let mut desk = Desk::board();
    let program = program(1000);
    assert_eq!(desk.begin(&program), Ok(0));
    assert_eq!(desk.chunk(&program, 0), Ok(256));
    assert_eq!((desk.look().updating, desk.look().updated_percent), (true, 25));
    assert_eq!(desk.rest(&program, 256), Ok(1000));
    assert!(half(|h| h.bytes == program));
    assert_eq!(calls(), ["begin", "finish"]);
    // The answer has time to leave, and can be repeated if it got lost.
    assert_eq!(desk.update(ToScreen::UpdateEnd), Ok(1000));
    assert_eq!(calls(), [""; 0]);
    desk.pass(300);
    assert_eq!(calls(), ["restart"]);
    desk.pass(1000);
    assert_eq!(calls(), [""; 0]);
}

#[test]
fn only_the_expected_piece_is_written() {
    let mut desk = Desk::board();
    let program = program(1000);
    desk.begin(&program).unwrap();
    // A gap, then the first, a repeat, a wrong order, and an overlap.
    assert_eq!(desk.chunk(&program, 256), Ok(0));
    assert_eq!(desk.chunk(&program, 0), Ok(256));
    assert_eq!(desk.chunk(&program, 0), Ok(256));
    assert_eq!(desk.chunk(&program, 512), Ok(256));
    assert_eq!(desk.chunk(&program, 200), Ok(256));
    assert_eq!(desk.update(ToScreen::UpdateChunk { offset: 256, bytes: Vec::new() }), Ok(256));
    // The end too early asks for the rest.
    assert_eq!(desk.update(ToScreen::UpdateEnd), Ok(256));
    assert_eq!(calls(), ["begin"]);
    assert_eq!(desk.rest(&program, 256), Ok(1000));
    assert!(half(|h| h.bytes == program));
}

#[test]
fn a_damaged_program_is_never_started() {
    let mut desk = Desk::board();
    let good = program(600);
    let mut bad = good.clone();
    bad[300] ^= 1;
    desk.begin(&good).unwrap();
    assert_eq!(desk.rest(&bad, 0), Err(()));
    assert_eq!(calls(), ["begin"], "it isn't even looked at");
    // The CRC is right, but the chip can't run it.
    half(|h| h.bad_image = true);
    desk.begin(&good).unwrap();
    assert_eq!(desk.rest(&good, 0), Err(()));
    assert_eq!(calls(), ["begin", "finish"]);
    desk.pass(1000);
    assert_eq!(calls(), [""; 0]);
    // The next try begins at the beginning.
    half(|h| h.bad_image = false);
    assert_eq!(desk.begin(&good), Ok(0));
    assert_eq!(desk.rest(&good, 0), Ok(600));
}

#[test]
fn a_program_without_room_is_turned_down() {
    let mut desk = Desk::board();
    assert_eq!(desk.begin(&program(2001)), Err(()));
    assert_eq!(desk.begin(&[]), Err(()));
    assert_eq!(desk.update(ToScreen::UpdateBegin { bytes: u32::MAX, crc: 0 }), Err(()));
    assert_eq!(desk.chunk(&program(100), 0), Err(()));
    assert_eq!(desk.update(ToScreen::UpdateEnd), Err(()));
    // More than was announced.
    desk.begin(&program(300)).unwrap();
    let long = program(512);
    assert_eq!((desk.chunk(&long, 0), desk.chunk(&long, 256)), (Ok(256), Err(())));
    assert_eq!(half(|h| h.bytes.len()), 256);
}

#[test]
fn a_failed_write_ends_the_update() {
    let mut desk = Desk::board();
    let program = program(1000);
    desk.begin(&program).unwrap();
    half(|h| h.broken = true);
    assert_eq!(desk.chunk(&program, 0), Err(()));
    half(|h| h.broken = false);
    assert_eq!(desk.chunk(&program, 0), Err(()));
    assert_eq!(desk.begin(&program), Ok(0));
    assert_eq!(desk.rest(&program, 0), Ok(1000));
}

#[test]
fn an_update_goes_on_after_a_silence() {
    let mut desk = Desk::board();
    let program = program(1000);
    desk.begin(&program).unwrap();
    desk.chunk(&program, 0).unwrap();
    desk.pass(60_000);
    desk.heard();
    assert_eq!(desk.page(), P::Silent);
    assert!(!desk.look().updating);
    desk.greet();
    desk.show(Mode::Ready);
    desk.heard();
    assert_eq!(desk.begin(&program), Ok(256));
    assert_eq!(desk.rest(&program, 256), Ok(1000));
    assert_eq!(calls(), ["begin", "finish"]);
}

#[test]
fn another_program_replaces_an_unfinished_one() {
    let mut desk = Desk::board();
    let (one, two) = (program(1000), program(999));
    desk.begin(&one).unwrap();
    desk.chunk(&one, 0).unwrap();
    assert_eq!(desk.begin(&two), Ok(0));
    assert_eq!(desk.rest(&two, 0), Ok(999));
    assert!(half(|h| h.bytes == two));
}

#[test]
fn the_restart_waits_for_the_end_of_a_run() {
    let mut desk = Desk::board();
    let program = program(100);
    desk.begin(&program).unwrap();
    desk.show(Mode::Turning);
    desk.rest(&program, 0).unwrap();
    calls();
    desk.pass_with(5000, &view(Mode::Turning));
    assert_eq!(calls(), [""; 0]);
    desk.show(Mode::Done);
    desk.pass(100);
    assert_eq!(calls(), ["restart"]);
}

#[test]
fn a_screen_with_another_version_can_be_updated() {
    let mut desk = Desk::board();
    desk.send(ToScreen::Hello { protocol: PROTOCOL_VERSION + 1, version: Name::new() });
    let program = program(1000);
    desk.begin(&program).unwrap();
    assert_eq!(desk.rest(&program, 0), Ok(1000));
    assert_eq!(desk.page(), P::Mismatch);
}

#[test]
fn without_flash_every_update_is_turned_down() {
    let mut desk = Desk::ready();
    for flash in [None, Some(ScreenFlash::default())] {
        if let Some(flash) = flash {
            desk.core.allow_updates(desk.now, flash, false);
        }
        assert_eq!(desk.begin(&program(9)), Err(()));
        assert_eq!(desk.chunk(&program(9), 0), Err(()));
        assert_eq!(desk.update(ToScreen::UpdateEnd), Err(()));
        assert_eq!(desk.page(), P::Home);
    }
}

#[test]
fn a_new_program_stays_once_it_has_met_the_pi() {
    let hello = |protocol| ToScreen::Hello { protocol, version: Name::new() };
    for meets in [
        &[hello(PROTOCOL_VERSION), ToScreen::View(view(Mode::Ready))][..],
        // The Pi has another version, and the means to change that.
        &[hello(9), ToScreen::UpdateBegin { bytes: 1, crc: 1 }],
    ] {
        half(|h| *h = Half::default());
        let mut desk = Desk::alone();
        desk.core.allow_updates(desk.now, FLASH, true);
        desk.pass(80_000);
        desk.send(meets[0].clone());
        // Perhaps the Pi can't hear this screen.
        assert_eq!(calls(), [""; 0]);
        desk.send(meets[1].clone());
        assert_eq!(calls()[0], "confirm");
        desk.pass(200_000);
        assert_eq!(calls(), [""; 0]);
    }
}

#[test]
fn a_new_program_that_never_meets_the_pi_goes_back() {
    half(|h| *h = Half::default());
    let mut desk = Desk::alone();
    desk.core.allow_updates(desk.now, FLASH, true);
    desk.show(Mode::Ready);
    desk.pass(TRIAL_MS - 100);
    assert_eq!(calls(), [""; 0]);
    desk.pass(100);
    assert_eq!(calls(), ["go back"]);
}

#[test]
fn an_older_program_never_goes_back() {
    let mut desk = Desk::board();
    desk.pass(TRIAL_MS * 2);
    assert_eq!(calls(), [""; 0]);
}

// Bad input

#[test]
fn half_a_cube_counts_as_unknown() {
    let mut desk = Desk::ready();
    for n in [0, 1, 53] {
        let cube = Some(core::iter::repeat_n(Face::B, n).collect());
        desk.send(ToScreen::View(View { cube, ..view(Mode::Ready) }));
        assert!(!desk.look().has_cube);
    }
    let cube = Some(core::iter::repeat_n(Face::B, 54).collect());
    desk.send(ToScreen::View(View { cube, ..view(Mode::Ready) }));
    assert_eq!((desk.look().has_cube, desk.look().cube), (true, [5; 54]));
}

#[test]
fn more_turns_done_than_there_are_is_held_to_all() {
    let mut desk = Desk::ready();
    desk.send(ToScreen::View(View { steps_done: 200, steps: 20, ..view(Mode::Turning) }));
    assert_eq!((desk.look().steps_done, desk.look().steps), (20, 20));
}

#[test]
fn it_reads_on_after_noise() {
    let mut desk = Desk::ready();
    let mut frame = frame::encode(1, &ToScreen::View(view(Mode::Turning))).unwrap();
    frame[9] ^= 0x10;
    desk.core.receive(desk.now, &frame);
    desk.core.receive(desk.now, &[0x55; 2000]);
    assert_eq!(desk.page(), P::Home);
    desk.show(Mode::Turning);
    assert_eq!(desk.page(), P::Running);
}

#[test]
fn noise_alone_does_not_pass_for_a_pi() {
    let mut desk = Desk::ready();
    let mut rng = StdRng::seed_from_u64(1);
    for _ in 0..80 {
        let noise: [u8; 40] = rng.random();
        desk.core.receive(desk.now, &noise);
        desk.pass(50);
    }
    assert_eq!(desk.page(), P::Silent);
}

fn anything<const N: usize>(rng: &mut StdRng) -> heapless::String<N> {
    let mut out = heapless::String::new();
    for _ in 0..rng.random_range(0..=N) {
        let c = *['a', ' ', 'é', '\0', '\n', '\u{202e}', '😀', '%'].choose(rng).unwrap();
        let _ = out.push(c);
    }
    out
}

fn any_message(rng: &mut StdRng) -> ToScreen {
    let modes = [
        Mode::Blocked,
        Mode::Ready,
        Mode::Reading,
        Mode::Planning,
        Mode::Turning,
        Mode::Checking,
        Mode::Done,
        Mode::Failed,
    ];
    let steps = [Step::Waiting, Step::UnderWay, Step::Done, Step::Trouble];
    match rng.random_range(0..52) {
        0 => ToScreen::Hello {
            protocol: if rng.random_bool(0.8) { PROTOCOL_VERSION } else { rng.random() },
            version: anything(rng),
        },
        1 => match rng.random_range(0..3) {
            0 => ToScreen::UpdateBegin { bytes: rng.random(), crc: rng.random() },
            1 => ToScreen::UpdateBegin { bytes: rng.random_range(0..600), crc: 0 },
            _ => ToScreen::UpdateEnd,
        },
        2 => ToScreen::UpdateChunk {
            offset: if rng.random() { rng.random() } else { rng.random_range(0..3) * 256 },
            bytes: core::iter::repeat_n(7, rng.random_range(0..=256)).collect(),
        },
        3 => ToScreen::Address { url: anything(rng) },
        4..8 => ToScreen::Answer {
            to: rng.random_range(0..50),
            refused: rng.random_bool(0.5).then(|| Refused { message: anything(rng), fix: anything(rng) }),
        },
        8..10 => ToScreen::Table(Table {
            list: *ALL_LISTS.choose(rng).unwrap(),
            revision: rng.random_range(0..2),
            count: if rng.random_bool(0.9) { rng.random_range(0..9) } else { rng.random() },
            chosen: rng.random_bool(0.5).then(|| rng.random_range(0..9)),
            about: rng.random_range(0..2),
        }),
        10..14 => ToScreen::Rows(Rows {
            list: *ALL_LISTS.choose(rng).unwrap(),
            revision: rng.random_range(0..2),
            from: if rng.random_bool(0.9) { rng.random_range(0..3) * 4 } else { rng.random() },
            rows: (0..rng.random_range(0..=4))
                .map(|_| Row {
                    near: *[Near::Exact, Near::Tenths, Near::Seconds].choose(rng).unwrap(),
                    id: rng.random_range(0..9),
                    name: anything(rng),
                    note: anything(rng),
                    ms: rng.random_bool(0.8).then(|| rng.random()),
                    mark: *[Mark::Plain, Mark::Picked, Mark::Partly, Mark::New].choose(rng).unwrap(),
                    plays: rng.random(),
                    tag: *[None, Some(Tag::FirstUnder(200)), Some(Tag::OneHanded)].choose(rng).unwrap(),
                    picture: rng
                        .random_bool(0.3)
                        .then(|| Picture::new([(); 9].map(|()| *Face::ALL.choose(rng).unwrap()))),
                })
                .collect(),
        }),
        14..16 => ToScreen::Progress(match rng.random_range(0..10) {
            0 => Progress::Restarting,
            1 => Progress::ShuttingDown,
            2 => Progress::SwitchOff,
            _ => Progress::Starting(Starting {
                card: *steps.choose(rng).unwrap(),
                program: *steps.choose(rng).unwrap(),
                motors: *steps.choose(rng).unwrap(),
                cameras: *steps.choose(rng).unwrap(),
                about: anything(rng),
                trouble: rng.random_bool(0.3).then(|| Trouble { message: anything(rng), fix: anything(rng) }),
            }),
        }),
        16..18 => ToScreen::Yours(Yours {
            solves: rng.random(),
            best_ms: rng.random_bool(0.8).then(|| rng.random()),
            average_of_5_ms: rng.random_bool(0.8).then(|| rng.random()),
            average_of_12_ms: rng.random_bool(0.8).then(|| rng.random()),
            session: rng.random_range(0..2),
            name: anything(rng),
            newest: rng.random_bool(0.8).then(|| ByHand {
                near: *[Near::Exact, Near::Tenths, Near::Seconds].choose(rng).unwrap(),
                id: rng.random_range(0..9),
                ms: rng.random(),
                machine_ms: rng.random_bool(0.3).then(|| rng.random()),
                case: rng.random_bool(0.3).then(|| anything(rng)),
            }),
        }),
        32..35 => ToScreen::Practice(Practice {
            set: *[Set::Pll, Set::F2l, Set::LastLayer].choose(rng).unwrap(),
            picked: rng.random(),
            left: rng.random_bool(0.8).then(|| Left {
                run: rng.random_range(0..3),
                by: if rng.random() { LeftBy::Set(Set::Oll) } else { LeftBy::Stop(Stop::Cross) },
                case: rng.random_bool(0.7).then(|| anything(rng)),
                up: Face::U,
                front: Face::F,
                cube: (0..if rng.random() { 54 } else { 7 }).map(|_| Face::B).collect(),
                solved: rng.random_bool(0.5).then(|| Solved {
                    near: *[Near::Exact, Near::Tenths, Near::Seconds].choose(rng).unwrap(),
                    ms: rng.random(),
                    solves: rng.random(),
                    best_ms: rng.random_bool(0.8).then(|| rng.random()),
                    average_of_5_ms: rng.random_bool(0.8).then(|| rng.random()),
                }),
            }),
        }),
        36..38 => ToScreen::Famous(Famous {
            way: *[Way::Records, Way::Years, Way::Yours].choose(rng).unwrap(),
            new: rng.random(),
            can_surprise: rng.random(),
            solve: rng.random_bool(0.8).then(|| famous::solve(rng.random())),
        }),
        42..44 => ToScreen::CubeClock(
            *[CubeClock::Off, CubeClock::Ready, CubeClock::Running { ms: 1500 }].choose(rng).unwrap(),
        ),
        44..46 => ToScreen::Puppet(puppet::anything(rng)),
        50..52 => ToScreen::Duel(duel::anything(rng)),
        48..50 => ToScreen::Yourself(yourself::anything(rng)),
        46..48 => ToScreen::Wifi(wifi::anything(rng)),
        38 => ToScreen::Notice(anything(rng)),
        39 => ToScreen::Shown(rng.random_bool(0.8).then(|| Shown {
            surprise: rng.random(),
            ms: rng.random(),
            turns: rng.random(),
            real_ms: rng.random_bool(0.5).then(|| rng.random()),
            ..famous::shown(*[How::Watch, How::Slow, How::Own].choose(rng).unwrap())
        })),
        40 => ToScreen::Contest(race::anything(rng)),
        41 => ToScreen::Contest(famous::contest(rng.random(), rng.random_bool(0.5).then(|| rng.random()))),
        35 => ToScreen::Again(rng.random_bool(0.8).then(|| {
            Again {
                name: anything(rng),
                note: anything(rng),
                page: *[
                    AgainPage::Home,
                    AgainPage::Practice,
                    AgainPage::Timer,
                    AgainPage::Shown,
                    AgainPage::Beat,
                ]
                .choose(rng)
                .unwrap(),
            }
        })),
        28..32 => ToScreen::Gadgets(Gadgets {
            mats: [(); 2].map(|()| *[Mat::Absent, Mat::There, Mat::Running].choose(rng).unwrap()),
            cubes: (0..rng.random_range(0..=3))
                .map(|_| SmartCube {
                    id: rng.random_range(0..12),
                    name: anything(rng),
                    battery: rng.random_bool(0.7).then(|| rng.random()),
                    at: *[W::Here, W::Solving, W::Asleep, W::LetGo, W::Lost].choose(rng).unwrap(),
                })
                .collect(),
        }),
        26..28 => ToScreen::Splits(Splits {
            id: rng.random_range(0..9),
            parts: (0..rng.random_range(0..=8))
                .map(|_| Split {
                    name: anything(rng),
                    ms: rng.random(),
                    look_ms: rng.random_bool(0.5).then(|| rng.random()),
                })
                .collect(),
        }),
        18..20 => ToScreen::Health(Health {
            temperature_c: rng.random_bool(0.8).then(|| rng.random()),
            low_power: rng.random(),
            controller: *[Controller::Answers, Controller::OtherProgram, Controller::Missing]
                .choose(rng)
                .unwrap(),
            motor_mv: rng.random(),
            loop_closed: rng.random(),
            top_camera: rng.random(),
            lower_camera: rng.random(),
            runs: rng.random(),
            turns: rng.random(),
            free_mb: rng.random(),
            version: anything(rng),
        }),
        _ => ToScreen::View(View {
            mode: *modes.choose(rng).unwrap(),
            word: anything(rng),
            aside: anything(rng),
            ring: Ring::BlueBlink,
            title: anything(rng),
            detail: anything(rng),
            cube: rng.random_bool(0.7).then(|| {
                let n = if rng.random() { 54 } else { rng.random_range(0..=54) };
                (0..n).map(|_| *Face::ALL.choose(rng).unwrap()).collect()
            }),
            steps_done: rng.random(),
            steps: rng.random(),
            time_ms: rng.random_bool(0.8).then(|| rng.random()),
            counting: rng.random(),
            tips: if rng.random() { Tips::Claw } else { Tips::Corner },
            best_ms: rng.random_bool(0.8).then(|| rng.random()),
            mock: rng.random(),
            starting: rng.random(),
            clock: rng.random_bool(0.8).then(|| Clock { minute: rng.random(), twelve: rng.random() }),
            can_skip: rng.random(),
        }),
    }
}

const ALL_ACTS: [A; 56] = [
    A::OpenFamous,
    A::OpenRace,
    A::Level,
    A::Cubes,
    A::OtherCube,
    A::Skip,
    A::OpenWifi,
    A::OpenYourself,
    A::OpenDuel,
    A::Duel,
    A::SecondCube,
    A::LeaveDuel,
    A::OpenTime,
    A::Fast,
    A::UseOwnNet,
    A::OpenPuppet,
    A::Puppet,
    A::Way,
    A::Group,
    A::FamousSolve,
    A::AddSolve,
    A::Notice,
    A::Surprise,
    A::Watch,
    A::Slow,
    A::Beat,
    A::Repeat,
    A::Other,
    A::GoHome,
    A::GoPractice,
    A::OpenPart,
    A::OpenPick,
    A::Again,
    A::Stage,
    A::Set,
    A::NextCase,
    A::Which,
    A::Case,
    A::ClearCases,
    A::GoTimer,
    A::GoPlay,
    A::OpenSettings,
    A::OpenTimes,
    A::OpenPatterns,
    A::Solve,
    A::Scramble,
    A::Pattern,
    A::Speed,
    A::Stop,
    A::Word,
    A::Rest,
    A::Race,
    A::Delete,
    A::Undo,
    A::Session,
    A::NewSession,
];

/// Whatever the Pi sends and whatever is tapped, it neither panics nor asks twice at once.
#[test]
fn anything_can_happen() {
    let seed = rand::random();
    std::println!("seed {seed}");
    let mut rng = StdRng::seed_from_u64(seed);
    let mut core = Core::new();
    let mut ears = Decoder::new();
    let mut now = rng.random_range(0..u64::from(u32::MAX) * 2);
    core.start(now, Name::new(), 0);
    half(|h| h.room = 3000);
    core.allow_updates(now, FLASH, true);
    let mut last_request = None;
    let mut look = Look::EMPTY;
    for _ in 0..60_000 {
        now += match rng.random_range(0..200) {
            0 => rng.random_range(0..DARK_MS * 2),
            1..5 => rng.random_range(0..5000),
            _ => rng.random_range(0..60),
        };
        match rng.random_range(0..10) {
            0 => {
                let noise: [u8; 30] = rng.random();
                core.receive(now, &noise);
            }
            1..6 => {
                let mut frame = frame::encode(rng.random(), &any_message(&mut rng)).unwrap();
                if rng.random_bool(0.1) {
                    let at = rng.random_range(0..frame.len());
                    frame[at] = rng.random();
                }
                core.receive(now, &frame);
            }
            6..9 => {
                core.press(now);
                core.act(
                    now,
                    *ALL_ACTS.choose(&mut rng).unwrap(),
                    rng.random_range(0..2),
                    rng.random_range(0..9),
                );
            }
            _ => match rng.random_range(0..5) {
                3 => drop(core.press_half(now, rng.random_range(0..3), rng.random_range(0..3), rng.random())),
                4 => core.lift_half(now, rng.random_range(0..3)),
                0 => core.lose_finger(),
                1 => core.lift(now),
                _ => {}
            },
        }
        core.tick(now);
        core.look(now, &mut look);
        assert!(look.steps_done <= look.steps && look.cube.iter().all(|c| *c < 6));
        let start = [&look.start_title[..], &look.start_text];
        let others = [&look.title[..], &look.detail, &look.address, &look.word, &look.time];
        let timer = [&look.timer_digits[..], &look.timer_words, &look.timer_machine];
        let rest = [
            &look.your_averages[..],
            &look.session_name,
            &look.your_best,
            &look.health_words,
            &look.idle_clock,
            &look.idle_trouble,
            &look.left_title,
            &look.left_text,
            &look.again_name,
            &look.again_note,
            &look.aside,
            &look.big_word,
            &look.under,
            &look.rival,
            &look.wifi_title,
            &look.yourself_words,
            &look.duel_words,
            &look.duelists[0].time,
            &look.duelists[1].hint,
            &look.yourself_took,
            &look.wifi_text,
            &look.own_code,
            &look.puppet_words,
            &look.puppet_state,
            &look.race_words,
            &look.bar_words,
            &look.levels[3],
            &look.solve_who,
            &look.solve_place,
            &look.solve_time,
            &look.solve_turns,
            &look.solve_by,
            &look.notice,
        ];
        assert!(look.parts <= 8 && look.splits.iter().all(|s| s.looking <= 100 && s.turning <= 100));
        let rows: StdVec<_> = ALL_LISTS
            .iter()
            .filter_map(|list| core.row(now, *list, rng.random_range(0..10)))
            .inspect(|r| assert!(r.picture.iter().all(|c| *c < 6)))
            .collect();
        let rows = rows.iter().flat_map(|r| [&r.time[..], &r.name, &r.note]);
        let health = look.health.iter().flat_map(|r| [&r.name[..], &r.value]);
        for bytes in start.into_iter().chain(others).chain(timer).chain(rest).chain(rows).chain(health) {
            let end = bytes.iter().position(|b| *b == 0).expect("a zero at the end");
            assert!(!std::str::from_utf8(&bytes[..end]).unwrap().contains(char::is_control));
        }
        let mut some = [0; 600];
        let n = core.take(&mut some);
        for frame in some[..n].iter().filter_map(|b| ears.push::<FromScreen>(*b)) {
            let Frame { seq, message } = frame.unwrap();
            if matches!(
                message,
                FromScreen::Choose(_)
                    | FromScreen::SetSpeed(_)
                    | FromScreen::SetSession(_)
                    | FromScreen::NewSession
                    | FromScreen::SetPractice(_)
                    | FromScreen::PickCase(_)
                    | FromScreen::ClearCases
                    | FromScreen::LookBy(_)
                    | FromScreen::PickGroup(_)
                    | FromScreen::PickSolve(_)
                    | FromScreen::PickAny
                    | FromScreen::LeaveDuel
                    | FromScreen::PickTime(_)
                    | FromScreen::UseOwnNet
                    | FromScreen::SetRace { .. }
                    | FromScreen::Keep { .. }
            ) {
                assert_ne!(last_request.replace(seq), Some(seq));
                assert!(core.request.as_ref().is_some_and(|r| r.seq == seq && r.at == now));
            }
        }
    }
}
