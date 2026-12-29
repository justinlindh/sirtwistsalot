extern crate std;

use std::{format, string::ToString, vec, vec::Vec as StdVec};

use rand::{Rng, SeedableRng, rngs::StdRng, seq::IndexedRandom};
use twist_protocol::frame::Frame;
use twist_screen::{
    ByHand, Clock, Controller, Gadgets, Mat, SmartCube, Split, Starting, Trouble, Whereabouts as W,
};
use twist_types::{Face, Ring, Tips};

use super::*;
use crate::ScreenAct as A;
use crate::ScreenPage as P;
use crate::update::TRIAL_MS;

mod extras;
mod gadgets;
mod startup;

const SPEEDS: [&str; 3] = ["Careful", "Normal", "Fast"];
const SESSIONS: [&str; 3] = ["New cube", "One-handed", "New session"];
const PATTERNS: [&str; 4] = ["Checkerboard", "Six spots", "Superflip", "Tetris"];

/// The screen with a stand-in for the Pi on the other end of the wire.
struct Desk {
    core: Core,
    now: u64,
    seq: u16,
    ears: Decoder,
    /// Of the last list that was sent.
    revision: u16,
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
        speed: Some(1),
        solves: 0,
        best_ms: None,
        average_of_5_ms: None,
        mock: false,
        starting: false,
        clock: None,
        race: None,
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
        Desk { core, now: 1000, seq: 0, ears: Decoder::new(), revision: 7 }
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
        self.send_list(List::Patterns, &PATTERNS);
        self.send_list(List::Speeds, &SPEEDS);
        self.send_list(List::Sessions, &SESSIONS);
    }

    fn send_list(&mut self, list: List, names: &[&str]) {
        for (i, name) in names.iter().enumerate() {
            self.send(ToScreen::Entry {
                list,
                revision: self.revision,
                index: i as u8,
                count: names.len() as u8,
                name: (*name).try_into().unwrap(),
            });
        }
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

    fn tap_entry(&mut self, act: A, revision: u16, index: u8) {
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

    fn notice(&self) -> Option<std::string::String> {
        let look = self.look();
        look.notice.then(|| text(&look.notice_message).to_string())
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
    desk.send_list(List::Speeds, &SPEEDS);
    assert_eq!(desk.page(), P::Startup);
    assert_eq!(desk.look().speeds.count, 0);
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
        solves: 3,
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
    desk.go(&[A::OpenMore, A::OpenPatterns]);
    desk.pass(3000);
    desk.tap_entry(A::Pattern, 7, 0);
    desk.pass(500);
    assert_eq!(desk.page(), P::Silent);
    desk.pass(5000);
    assert_eq!(desk.notice(), None);
    desk.greet();
    desk.show(Mode::Ready);
    assert_eq!(desk.page(), P::Home);
}

// Pages

#[test]
fn touches_lead_to_every_page_and_back() {
    let mut desk = Desk::ready();
    for (act, page) in [
        (A::OpenPatterns, P::Patterns),
        (A::OpenSpeed, P::Speed),
        (A::OpenTimes, P::Times),
        (A::OpenConnect, P::Connect),
        (A::OpenTimer, P::Timer),
        (A::OpenHealth, P::Health),
    ] {
        desk.tap(A::OpenMore);
        assert_eq!(desk.page(), P::More);
        desk.tap(act);
        assert_eq!(desk.page(), page);
        desk.tap(A::Back);
        assert_eq!(desk.page(), P::More);
        desk.tap(A::Back);
        assert_eq!(desk.page(), P::Home);
    }
    assert_eq!(desk.heard(), []);
}

#[test]
fn a_run_comes_up_over_every_page() {
    let ways: [&[A]; 6] = [
        &[],
        &[A::OpenMore],
        &[A::OpenMore, A::OpenPatterns],
        &[A::OpenMore, A::OpenSpeed],
        &[A::OpenMore, A::OpenTimes],
        &[A::OpenMore, A::OpenConnect],
    ];
    let modes = [
        (Mode::Reading, P::Running),
        (Mode::Planning, P::Running),
        (Mode::Turning, P::Running),
        (Mode::Checking, P::Running),
    ];
    for way in ways {
        for (mode, page) in modes {
            let mut desk = Desk::ready();
            desk.go(way);
            desk.show(mode);
            assert_eq!(desk.page(), page);
            desk.show(Mode::Done);
            assert_eq!(desk.page(), P::Home);
        }
    }
}

#[test]
fn a_new_problem_comes_up_once() {
    let mut desk = Desk::ready();
    desk.go(&[A::OpenMore, A::OpenSpeed]);
    desk.send(ToScreen::View(titled(Mode::Blocked, "Close the lid")));
    assert_eq!(desk.page(), P::Home);
    // The pages stay usable, since the lid may be open for a change of tips.
    desk.go(&[A::OpenMore, A::OpenSpeed]);
    desk.send(ToScreen::View(titled(Mode::Blocked, "Close the lid")));
    assert_eq!(desk.page(), P::Speed);
    desk.send(ToScreen::View(titled(Mode::Blocked, "A driver reports a fault")));
    assert_eq!(desk.page(), P::Home);
}

#[test]
fn ready_leaves_the_page_alone() {
    let mut desk = Desk::ready();
    desk.go(&[A::OpenMore, A::OpenTimes]);
    for mode in [Mode::Ready, Mode::Done, Mode::Failed] {
        desk.show(mode);
        assert_eq!(desk.page(), P::Times);
    }
}

// Requests

#[test]
fn each_touch_sends_its_message() {
    let pick = Pick { revision: 7, index: 2 };
    let cases: [(&[A], A, FromScreen); 4] = [
        (&[], A::Solve, FromScreen::Choose(Choice::Solve)),
        (&[], A::Scramble, FromScreen::Choose(Choice::Scramble)),
        (&[A::OpenMore, A::OpenPatterns], A::Pattern, FromScreen::Choose(Choice::Pattern(pick))),
        (&[A::OpenMore, A::OpenSpeed], A::Speed, FromScreen::SetSpeed(pick)),
    ];
    for (way, act, expected) in cases {
        let mut desk = Desk::ready();
        desk.go(way);
        desk.tap_entry(act, 7, 2);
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
fn every_refusal_is_shown_until_it_is_dismissed() {
    let cases: [(&[A], A); 4] = [
        (&[], A::Solve),
        (&[], A::Scramble),
        (&[A::OpenMore, A::OpenPatterns], A::Pattern),
        (&[A::OpenMore, A::OpenSpeed], A::Speed),
    ];
    for (way, act) in cases {
        let mut desk = Desk::ready();
        desk.go(way);
        desk.tap_entry(act, 7, 0);
        desk.answer(Some(note("The lid is open.", "Close it.")));
        let look = desk.look();
        assert!(look.notice);
        assert_eq!((text(&look.notice_message), text(&look.notice_fix)), ("The lid is open.", "Close it."));
        // It covers the page, so nothing under it can be tapped.
        let page = desk.page();
        desk.go(&[A::Solve, A::Back, A::OpenMore]);
        assert_eq!(desk.page(), page);
        desk.tap(A::Dismiss);
        assert_eq!(desk.notice(), None);
        assert_eq!(desk.page(), page);
    }
}

#[test]
fn without_an_answer_it_says_so_and_does_not_try_again() {
    let mut desk = Desk::ready();
    desk.tap(A::Solve);
    let seq = desk.frames().last().unwrap().seq;
    desk.pass_with(1500, &view(Mode::Ready));
    assert_eq!(desk.notice(), None);
    desk.pass_with(500, &view(Mode::Ready));
    assert_eq!(desk.notice().as_deref(), Some("That didn't work."));
    // Too late to matter.
    desk.send(ToScreen::Answer { to: seq, refused: Some(note("Late", "")) });
    assert_eq!(desk.notice().as_deref(), Some("That didn't work."));
    desk.pass_with(5000, &view(Mode::Ready));
    assert_eq!(desk.heard(), []);
}

#[test]
fn a_lost_answer_does_not_matter_once_the_run_begins() {
    let mut desk = Desk::ready();
    desk.tap(A::Solve);
    desk.show(Mode::Reading);
    desk.pass_with(5000, &view(Mode::Reading));
    assert_eq!(desk.notice(), None);
}

#[test]
fn nothing_starts_while_the_machine_is_blocked() {
    let mut desk = Desk::ready();
    desk.show(Mode::Blocked);
    assert!(!desk.look().can_start);
    desk.go(&[A::Solve, A::Scramble, A::OpenMore, A::OpenPatterns]);
    desk.tap_entry(A::Pattern, 7, 0);
    assert_eq!(desk.heard(), []);
}

// Lists

#[test]
fn an_entry_of_an_older_list_is_not_sent() {
    for (list, page, act) in
        [(List::Patterns, A::OpenPatterns, A::Pattern), (List::Speeds, A::OpenSpeed, A::Speed)]
    {
        let mut desk = Desk::ready();
        desk.go(&[A::OpenMore, page]);
        // The finger is on an entry when the list changes under it.
        desk.revision = 8;
        desk.send_list(list, &["Something else", "And another", "And a third"]);
        desk.tap_entry(act, 7, 0);
        assert_eq!(desk.heard(), []);
        assert_eq!(desk.notice().as_deref(), Some("The list has just changed."));
        desk.tap(A::Dismiss);
        desk.tap_entry(act, 8, 0);
        assert_eq!(desk.heard().len(), 1);
    }
}

#[test]
fn a_list_shows_only_when_it_is_whole() {
    let mut desk = Desk::ready();
    assert_eq!(desk.look().patterns, look::ListState { revision: 7, count: 4 });
    assert_eq!(desk.core.entry(List::Patterns, 3), Some("Tetris"));
    assert_eq!(desk.core.entry(List::Patterns, 4), None);
    let entry = |index, name: &str| ToScreen::Entry {
        list: List::Patterns,
        revision: 9,
        index,
        count: 2,
        name: name.try_into().unwrap(),
    };
    desk.send(entry(0, "One"));
    assert_eq!(desk.look().patterns.count, 0);
    assert_eq!(desk.core.entry(List::Patterns, 0), None);
    desk.send(entry(1, "Two"));
    assert_eq!(desk.look().patterns, look::ListState { revision: 9, count: 2 });
    assert_eq!(desk.core.entry(List::Patterns, 1), Some("Two"));
}

#[test]
fn a_lost_entry_is_asked_for_but_not_forever() {
    let mut desk = Desk::ready();
    let entry = |index| ToScreen::Entry {
        list: List::Speeds,
        revision: 8,
        index,
        count: 3,
        name: "Some".try_into().unwrap(),
    };
    desk.send(entry(0));
    desk.send(entry(2));
    desk.pass_with(2000, &view(Mode::Ready));
    assert_eq!(hellos(&desk.heard()), 1);
    desk.pass_with(60_000, &view(Mode::Ready));
    assert_eq!(hellos(&desk.heard()), usize::from(LIST_TRIES) - 1);
    for i in 0..3 {
        desk.send(entry(i));
    }
    assert_eq!(desk.look().speeds.count, 3);
}

#[test]
fn a_speed_that_is_not_in_the_list_is_none() {
    let mut desk = Desk::ready();
    assert_eq!((desk.look().speed, text(&desk.look().speed_name)), (1, "Normal"));
    for speed in [None, Some(3), Some(255)] {
        desk.send(ToScreen::View(View { speed, ..view(Mode::Ready) }));
        assert_eq!((desk.look().speed, text(&desk.look().speed_name)), (-1, ""));
    }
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
    desk.tap(A::OpenMore);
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
    match rng.random_range(0..32) {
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
        8..14 => ToScreen::Entry {
            list: *[List::Patterns, List::Speeds, List::Sessions].choose(rng).unwrap(),
            revision: rng.random_range(0..2),
            index: if rng.random_bool(0.9) { rng.random_range(0..3) } else { rng.random() },
            count: if rng.random_bool(0.9) { 2 } else { rng.random() },
            name: anything(rng),
        },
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
            entry: rng.random_range(0..4),
            recent: (0..rng.random_range(0..=8))
                .map(|_| ByHand {
                    id: rng.random_range(0..9),
                    ms: rng.random(),
                    machine_ms: rng.random_bool(0.3).then(|| rng.random()),
                    case: rng.random_bool(0.3).then(|| anything(rng)),
                })
                .collect(),
        }),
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
            speed: rng.random_bool(0.8).then(|| rng.random()),
            solves: rng.random(),
            best_ms: rng.random_bool(0.8).then(|| rng.random()),
            average_of_5_ms: rng.random_bool(0.8).then(|| rng.random()),
            mock: rng.random(),
            starting: rng.random(),
            clock: rng.random_bool(0.8).then(|| Clock { minute: rng.random(), twelve: rng.random() }),
            race: match rng.random_range(0..4) {
                0 => Some(Race::Machine),
                1 => Some(Race::Yours { machine_ms: rng.random() }),
                _ => None,
            },
        }),
    }
}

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
    let acts = [
        A::OpenMore,
        A::OpenPatterns,
        A::OpenSpeed,
        A::OpenTimes,
        A::OpenConnect,
        A::Back,
        A::Solve,
        A::Scramble,
        A::Pattern,
        A::Speed,
        A::Stop,
        A::Dismiss,
        A::OpenTimer,
        A::OpenYours,
        A::OpenHealth,
        A::Rest,
        A::Race,
        A::DeleteLast,
        A::Delete,
        A::Undo,
        A::OpenSessions,
        A::Session,
        A::News,
    ];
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
                    *acts.choose(&mut rng).unwrap(),
                    rng.random_range(0..2),
                    rng.random_range(0..4),
                );
            }
            _ => match rng.random_range(0..3) {
                0 => core.lose_finger(),
                1 => core.lift(now),
                _ => {}
            },
        }
        core.tick(now);
        core.look(now, &mut look);
        for list in [List::Patterns, List::Speeds, List::Sessions] {
            let count = core.names(list).state().count;
            assert!((0..count).all(|i| core.entry(list, i).is_some()));
        }
        assert!(look.steps_done <= look.steps && look.cube.iter().all(|c| *c < 6));
        let start = [&look.start_title[..], &look.start_text];
        let others = [&look.title[..], &look.detail, &look.address, &look.notice_message, &look.time];
        let timer = [&look.timer_digits[..], &look.timer_words, &look.timer_machine, &look.timer_why];
        let rest = [
            &look.your_averages[..],
            &look.session_name,
            &look.your_best,
            &look.health_words,
            &look.idle_clock,
            &look.idle_trouble,
        ];
        assert!(look.parts <= 8 && look.splits.iter().all(|s| s.looking <= 100 && s.turning <= 100));
        let rows: StdVec<_> = (0..look.yours.count).map(|i| core.solve(i).unwrap()).collect();
        let rows = rows.iter().flat_map(|r| [&r.time[..], &r.about]);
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
                    | FromScreen::Keep { .. }
            ) {
                assert_ne!(last_request.replace(seq), Some(seq));
                assert!(core.request.as_ref().is_some_and(|r| r.seq == seq && r.at == now));
            }
        }
    }
}
