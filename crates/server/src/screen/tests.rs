//! The Pi's end of the wire against a stand-in for the screen, on the pretend machine.

use std::collections::BTreeSet;
use std::ops::{Deref, RangeInclusive};
use std::sync::Arc;
use std::time::Duration;

use rand::{Rng, SeedableRng, rngs::StdRng};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::{oneshot, watch};
use tokio::time::{Instant, sleep, timeout, timeout_at};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::prelude::*;
use twist_api::{Action, Event, MockAction, Outcome, Ring, RunSummary, ScreenInfo, Tips};
use twist_cube::{Cube, Face};
use twist_machine::brains::{Planner, RealPlanner, RealReader, Seen};
use twist_machine::fakes::{FakePlanner, MemoryStore, Rig, Trouble};
use twist_machine::orientation::Orientation;
use twist_machine::store::Store;
use twist_machine::{Machine, Parts, Snapshot, wall_clock};
use twist_protocol::frame::{Decoder, checksum, encode};
use twist_screen::{
    Again, Choice, Clock, Contest, Controller, FromScreen, Gadgets, Health, List, Mode, PROTOCOL_VERSION,
    Pick, Refused, Row, Table, ToScreen, View, Yours,
};
use twist_smartcube::radio::Radio;

use super::About;
use super::socket::SocketPort;
use super::update::tests::file;
use crate::cubes::Cubes;
use crate::duel::Duels;
use crate::famous::{Famous, mock as made_up};
use crate::logs::Logs;
use crate::mock;
use crate::race::Races;
use crate::serve::{Half, set_up_mock};
use crate::solves;
use crate::store::SqliteStore;
use crate::system::Vitals;

type Radios = Vec<Arc<dyn Radio>>;

mod duel;
mod extras;
mod famous;
mod practice;
mod puppet;
mod race;
mod startup;
mod yourself;

async fn wait(ms: u64) {
    sleep(Duration::from_millis(ms)).await;
}

fn about(version: &str, mock: bool, machine: &Machine, store: &Arc<SqliteStore>) -> About {
    about_with(Vec::new(), version, mock, machine, store)
}

fn about_with(
    radios: Radios,
    version: &str,
    mock: bool,
    machine: &Machine,
    store: &Arc<SqliteStore>,
) -> About {
    let clock = machine.clone();
    let races = Races::start(machine.clone(), store.clone());
    let cubes = Cubes::start(radios, machine.clone(), store.clone());
    About {
        clocks: solves::follow(&cubes, store.clone(), races.cubes_clock()).0,
        cubes: cubes.clone(),
        duels: Duels::start(machine.clone(), store.clone(), cubes, watch::channel(Vec::new()).1),
        wifi: None,
        famous: Famous::open(store.clone(), Arc::new(move || clock.now()), made_up::lists()).unwrap(),
        races,
        version: version.into(),
        url: "http://sirtwist.local".into(),
        mock,
        time_of_day: Arc::new(|| Some(Clock { minute: 1309, twelve: true })),
        gadgets: watch::channel(Gadgets::default()).1,
        vitals: Vitals::start(),
        data: "/".into(),
        programs: None,
    }
}

/// The software with a port for the screen, on some machine.
struct Common {
    famous: Arc<Famous>,
    machine: Machine,
    port: Arc<SocketPort>,
    info: watch::Receiver<Option<ScreenInfo>>,
    folder: TempDir,
    store: Arc<SqliteStore>,
    gadgets: watch::Sender<Gadgets>,
}

impl Common {
    fn new(folder: TempDir, store: Arc<SqliteStore>, machine: Machine, radios: Radios) -> Self {
        let port = Arc::new(SocketPort::default());
        let (gadgets, heard) = watch::channel(Gadgets::default());
        let about = About {
            gadgets: heard,
            data: folder.path().into(),
            programs: Some(folder.path().join("programs")),
            ..about_with(radios, "1.2.3", true, &machine, &store)
        };
        let famous = about.famous.clone();
        let info = super::start(machine.clone(), store.clone(), port.clone(), about);
        Common { famous, machine, port, info, folder, store, gadgets }
    }

    fn plug_in(&self) -> Screen {
        Screen::on(self.port.plug_in())
    }

    /// A screen that has had its greeting, and all that comes with it.
    async fn screen(&self) -> Screen {
        let mut s = self.plug_in();
        s.hello().await;
        s.view(|_| true).await;
        s
    }

    fn put_program(&self, version: &str, chips: RangeInclusive<u16>, length: usize) -> Vec<u8> {
        let folder = self.folder.path().join("programs");
        std::fs::create_dir_all(&folder).unwrap();
        let bytes = file(version, chips, length);
        std::fs::write(folder.join("screen.bin"), &bytes).unwrap();
        bytes
    }

    async fn solve(&self, during: impl Future<Output = ()>) -> RunSummary {
        self.run(Action::Solve, during).await
    }

    /// Starts a run from the web page, goes on with `during`, and returns how the run went.
    async fn run(&self, action: Action, during: impl Future<Output = ()>) -> RunSummary {
        let mut events = self.machine.subscribe().1;
        self.machine.act(action).await.unwrap();
        let ended = async {
            loop {
                if let Event::RunEnded(run) = events.recv().await.unwrap() {
                    return run;
                }
            }
        };
        let both = async { tokio::join!(ended, during).0 };
        timeout(Duration::from_secs(600), both).await.expect("the run ends")
    }
}

fn open_store() -> (TempDir, Arc<SqliteStore>) {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open(folder.path(), "test").unwrap());
    (folder, store)
}

/// On the pretend machine, whose turns take no time.
struct Bench {
    rig: Rig,
    common: Common,
}

impl Deref for Bench {
    type Target = Common;
    fn deref(&self) -> &Common {
        &self.common
    }
}

impl Bench {
    /// Calibrated, with this cube loaded.
    async fn ready(text: &str) -> Bench {
        let (folder, store) = open_store();
        {
            let ready = MemoryStore::calibrated();
            let ready = ready.memory();
            store.save_calibration(ready.calibration.as_ref().unwrap(), 1).unwrap();
            store.save_settings(&ready.settings[0], 1, &[]).unwrap();
        }
        let rig = Rig::default();
        let machine = rig.machine(store.clone());
        let b = Bench { rig, common: Common::new(folder, store, machine, Vec::new()) };
        b.load(Cube::solved().turned(FakePlanner.parse(text).unwrap().turns), Orientation::default()).await;
        b
    }

    async fn load(&self, cube: Cube, way: Orientation) {
        self.rig.open();
        self.rig.put_cube_as(cube, way);
        wait(1200).await;
        self.rig.close();
        wait(100).await;
    }
}

/// On the mock machine, which takes as long as the real one.
struct Mocked {
    panel: Arc<dyn crate::Panel>,
    common: Common,
}

impl Deref for Mocked {
    type Target = Common;
    fn deref(&self) -> &Common {
        &self.common
    }
}

impl Mocked {
    /// With a cube inside, a few turns from solved, that it has seen going in.
    async fn ready(text: &str) -> Mocked {
        Mocked::with(Arc::new(FakePlanner), text).await
    }

    async fn with(planner: Arc<dyn Planner>, text: &str) -> Mocked {
        // Goes with the time of the test, which is quicker than the one on the wall.
        let (noon, began) = (wall_clock()(), Instant::now());
        let (folder, store) = open_store();
        let mock = mock::start(1.0).unwrap();
        set_up_mock(&*store, &mock, Half::Mock, Half::Mock).unwrap();
        let machine = Machine::start(Parts {
            link: mock.link,
            cameras: mock.cameras,
            planner,
            reader: Arc::new(RealReader),
            store: store.clone(),
            clock: Arc::new(move || noon + began.elapsed().as_millis() as i64),
        });
        let m = Mocked {
            panel: mock.panel,
            common: Common::new(folder, store, machine.unwrap(), vec![mock.radio]),
        };
        m.lid(false).await;
        m.hand(MockAction::PutCube { scrambled: false, up: Some(Face::U), front: Some(Face::F) }).await;
        m.hand(MockAction::TurnByHand { text: text.into() }).await;
        wait(3000).await;
        m.lid(true).await;
        m.until(|now| now.machine.blocked.is_none()).await;
        m
    }

    /// Ready, after a run.
    async fn used(text: &str) -> Mocked {
        let m = Mocked::ready("").await;
        m.tap().await;
        m.until(|now| now.last_run.is_some() && now.machine.blocked.is_none()).await;
        m.machine.act(Action::Turns { text: text.into() }).await.unwrap();
        m.until(|now| now.last_run.as_ref().is_some_and(|r| r.id == 2) && now.machine.blocked.is_none())
            .await;
        assert!(!m.is_solved().await);
        m
    }

    async fn hand(&self, action: MockAction) {
        self.panel.act(action).await.unwrap();
    }

    async fn lid(&self, closed: bool) {
        self.hand(MockAction::Lid { closed }).await;
        self.hand(MockAction::Lever { closed }).await;
        wait(100).await;
    }

    async fn tap(&self) {
        self.hand(MockAction::Start { pressed: true }).await;
        wait(200).await;
        self.hand(MockAction::Start { pressed: false }).await;
    }

    async fn until(&self, fits: impl Fn(&Snapshot) -> bool) {
        let look = async {
            while !fits(&self.machine.snapshot()) {
                wait(20).await;
            }
        };
        if timeout(Duration::from_secs(60), look).await.is_err() {
            panic!("it never gets there: {:?}", self.machine.snapshot());
        }
    }

    async fn is_solved(&self) -> bool {
        // The panel shows the cube with a short delay.
        wait(100).await;
        self.panel.state().borrow().cube == Some(Cube::solved().to_string())
    }
}

/// The screen's end. Reads only when it's asked to.
struct Screen {
    wire: DuplexStream,
    _present: oneshot::Receiver<()>,
    decoder: Decoder,
    seq: u16,
    version: String,
    chip: u16,
}

impl Screen {
    fn on((wire, present): (DuplexStream, oneshot::Receiver<()>)) -> Screen {
        let version = "0.9".into();
        Screen { wire, _present: present, decoder: Decoder::new(), seq: 0, version, chip: 301 }
    }

    async fn send(&mut self, message: FromScreen) -> u16 {
        self.seq += 1;
        self.wire.write_all(&encode(self.seq, &message).unwrap()).await.unwrap();
        self.seq
    }

    async fn hello(&mut self) {
        let version = self.version.as_str().try_into().unwrap();
        self.send(FromScreen::Hello { protocol: PROTOCOL_VERSION, version, chip: self.chip }).await;
    }

    /// `None` once the wire is gone.
    async fn read(&mut self) -> Option<ToScreen> {
        loop {
            let byte = self.wire.read_u8().await.ok()?;
            if let Some(frame) = self.decoder.push(byte) {
                let message = frame.expect("the Pi sends whole frames").message;
                if let ToScreen::View(view) = &message {
                    // Such as a cube that is too far from solved for the pretend planner. It crashes in a task
                    // of its own, and whoever waits for its result would wait forever.
                    assert_ne!(
                        view.title, "Something went wrong",
                        "the machine crashed. The reason is above"
                    );
                }
                return Some(message);
            }
        }
    }

    async fn next(&mut self) -> ToScreen {
        timeout(Duration::from_secs(5), self.read())
            .await
            .expect("something comes")
            .expect("still plugged in")
    }

    /// Keeps the connection up meanwhile.
    async fn view(&mut self, fits: impl Fn(&View) -> bool) -> View {
        let mut last = None;
        for _ in 0..2000 {
            if let ToScreen::View(view) = self.next().await {
                if fits(&view) {
                    return view;
                }
                last = Some(view);
                self.send(FromScreen::Heartbeat).await;
            }
        }
        panic!("no such view. The last was {last:?}")
    }

    async fn mode(&mut self, mode: Mode) -> View {
        self.view(|v| v.mode == mode).await
    }

    /// Everything that comes within this time.
    async fn collect(&mut self, ms: u64) -> Vec<(Instant, ToScreen)> {
        let end = Instant::now() + Duration::from_millis(ms);
        let mut beat = Instant::now();
        let mut all = Vec::new();
        while Instant::now() < end {
            if Instant::now() >= beat {
                self.send(FromScreen::Heartbeat).await;
                beat += Duration::from_secs(1);
            }
            if let Ok(message) = timeout_at(end.min(beat), self.read()).await {
                all.push((Instant::now(), message.expect("still plugged in")));
            }
        }
        all
    }

    async fn ask(&mut self, message: FromScreen) -> Option<Refused> {
        let seq = self.send(message).await;
        loop {
            // One to an earlier message may still come first.
            if let ToScreen::Answer { to, refused } = self.next().await
                && to == seq
            {
                return refused;
            }
        }
    }

    async fn find<T>(&mut self, pick: impl Fn(ToScreen) -> Option<T>) -> T {
        for _ in 0..2000 {
            if let Some(found) = pick(self.next().await) {
                return found;
            }
            self.send(FromScreen::Heartbeat).await;
        }
        panic!("nothing like that comes")
    }

    async fn again(&mut self, name: &str) -> Again {
        self.find(|m| match m {
            ToScreen::Again(Some(again)) if again.name == name => Some(again),
            _ => None,
        })
        .await
    }

    async fn choose(&mut self, choice: Choice) -> Option<Refused> {
        self.ask(FromScreen::Choose(choice)).await
    }

    async fn contest(&mut self, fits: impl Fn(&Contest) -> bool) -> Contest {
        self.find(|m| match m {
            ToScreen::Contest(contest) if fits(&contest) => Some(contest),
            _ => None,
        })
        .await
    }

    /// The next table of this list that fits, with all of its rows.
    async fn list_like(&mut self, wanted: List, fits: impl Fn(&Table) -> bool) -> (Table, Vec<Row>) {
        loop {
            let ToScreen::Table(table) = self.next().await else {
                self.send(FromScreen::Heartbeat).await;
                continue;
            };
            if table.list == wanted && fits(&table) {
                let mut rows = Vec::new();
                while rows.len() < usize::from(table.count) {
                    rows.extend(self.rows(table, rows.len() as u16).await.expect("no newer list"));
                }
                return (table, rows);
            }
        }
    }

    async fn list(&mut self, wanted: List) -> (Table, Vec<Row>) {
        self.list_like(wanted, |_| true).await
    }

    /// `None` if the list has changed.
    async fn rows(&mut self, table: Table, from: u16) -> Option<Vec<Row>> {
        self.send(FromScreen::Want { list: table.list, revision: table.revision, from }).await;
        loop {
            match self.next().await {
                ToScreen::Rows(r) if (r.list, r.revision, r.from) == (table.list, table.revision, from) => {
                    return Some(r.rows.into_iter().collect());
                }
                ToScreen::Table(new) if new.list == table.list && new.revision != table.revision => {
                    return None;
                }
                _ => {}
            }
        }
    }
}

fn names(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|r| r.name.as_str()).collect()
}

fn views(all: &[(Instant, ToScreen)]) -> Vec<(Instant, View)> {
    let view = |(at, m): &(Instant, ToScreen)| match m {
        ToScreen::View(v) => Some((*at, v.clone())),
        _ => None,
    };
    all.iter().filter_map(view).collect()
}

#[tokio::test(start_paused = true)]
async fn a_greeting_brings_everything_that_the_screen_needs() {
    let b = Bench::ready("R").await;
    let mut s = b.plug_in();
    let hello = |m: &ToScreen| matches!(m, ToScreen::Hello { protocol: PROTOCOL_VERSION, version } if version == "1.2.3");
    assert!(hello(&s.next().await));
    assert!(timeout(Duration::from_secs(5), s.read()).await.is_err(), "nobody has answered yet");
    assert!(b.info.borrow().is_none());

    s.hello().await;
    assert!(hello(&s.next().await));
    assert_eq!(s.next().await, ToScreen::Address { url: "http://sirtwist.local".try_into().unwrap() });
    let patterns = s.list(List::Patterns).await.1;
    assert_eq!(names(&patterns), FakePlanner.patterns().iter().map(|p| p.name).collect::<Vec<_>>());
    // A half turn of U and D brings two rows from the back, and one of R brings a column of that cube.
    let front = patterns[0].picture.and_then(|p| p.stickers()).unwrap();
    assert_eq!(front.map(|f| f.letter()).iter().collect::<String>(), "BBFFFBBBF");
    let (speeds, rows) = s.list(List::Speeds).await;
    let chosen = speeds.chosen.unwrap();
    assert_eq!(rows[usize::from(chosen)].name, "Careful");
    let view = s.view(|_| true).await;
    assert_eq!((view.mode, view.title.as_str(), view.mock), (Mode::Ready, "Ready", true));
    let info = b.info.borrow().clone().unwrap();
    assert_eq!((info.version.as_str(), info.matches, info.updating), ("0.9", true, None));
}

#[tokio::test(start_paused = true)]
async fn a_screen_that_the_pi_does_not_know_is_asked_who_it_is() {
    let b = Bench::ready("R").await;
    let mut s = b.plug_in();
    s.next().await;
    wait(1000).await;
    s.send(FromScreen::Choose(Choice::Solve)).await;
    assert!(matches!(s.next().await, ToScreen::Hello { .. }));
    wait(500).await;
    let now = b.machine.snapshot();
    assert!(now.run.is_none() && now.last_run.is_none(), "it hasn't introduced itself");
}

#[tokio::test(start_paused = true)]
async fn another_protocol_gets_a_greeting_and_nothing_else() {
    let b = Bench::ready("R").await;
    let mut s = b.plug_in();
    s.next().await;
    let version = "7".try_into().unwrap();
    s.send(FromScreen::Hello { protocol: PROTOCOL_VERSION + 1, version, chip: 301 }).await;
    s.send(FromScreen::Choose(Choice::Solve)).await;
    let got = s.collect(3000).await;
    assert!(matches!(&got[..], [(_, ToScreen::Hello { .. })]), "{got:?}");
    let now = b.machine.snapshot();
    assert!(now.run.is_none() && now.last_run.is_none());
    assert!(!b.info.borrow().clone().unwrap().matches);
}

/// The whole way of a choice, without any press of Start.
#[tokio::test(start_paused = true)]
async fn a_choice_runs_at_once() {
    let m = Mocked::used("R U2 F'").await;
    let mut s = m.screen().await;
    assert!(!m.is_solved().await);
    let asked = Instant::now();
    s.send(FromScreen::Choose(Choice::Solve)).await;
    let next = s.view(|v| v.mode != Mode::Done).await;
    assert!(matches!(next.mode, Mode::Reading | Mode::Planning | Mode::Turning), "{next:?}");
    assert!(asked.elapsed().as_millis() < 200, "{:?}", asked.elapsed());
    let turning = s.view(|v| v.mode == Mode::Turning && v.steps_done == 1).await;
    assert_eq!((turning.steps, turning.counting, turning.detail.as_str()), (3, true, "Solve"));
    let checking = s.mode(Mode::Checking).await;
    assert_eq!((checking.steps_done, checking.counting), (3, false));
    assert!(checking.time_ms.unwrap() > turning.time_ms.unwrap());
    let done = s.view(|v| v.mode == Mode::Done && v.best_ms == v.time_ms && v.ring == Ring::Green).await;
    assert_eq!((done.title.as_str(), done.counting, done.time_ms), ("Solved", false, done.best_ms));
    assert_eq!(done.time_ms, m.machine.snapshot().last_run.unwrap().times.total_ms);
    assert!(m.is_solved().await);

    m.lid(false).await;
    assert_eq!(s.mode(Mode::Blocked).await.title, "Close the lever and the lid");
}

#[tokio::test(start_paused = true)]
async fn a_pattern_is_picked_by_its_place_in_the_list() {
    let b = Bench::ready("R").await;
    let mut s = b.plug_in();
    s.hello().await;
    let (Table { revision, .. }, rows) = s.list(List::Patterns).await;
    for pick in [Pick { revision: revision.wrapping_sub(1), index: 0 }, Pick { revision, index: 200 }] {
        assert!(s.ask(FromScreen::Choose(Choice::Pattern(pick))).await.is_some());
    }
    assert!(b.machine.snapshot().last_run.is_none());
    assert_eq!(s.ask(FromScreen::Choose(Choice::Pattern(Pick { revision, index: 0 }))).await, None);
    assert_eq!(s.mode(Mode::Done).await.detail, *rows[0].name);
}

#[tokio::test(start_paused = true)]
async fn a_choice_that_cannot_run_is_refused_with_the_reason() {
    let b = Bench::ready("R").await;
    b.rig.open();
    let mut s = b.screen().await;
    let refused = s.ask(FromScreen::Choose(Choice::Solve)).await.unwrap();
    assert!(refused.message.starts_with("The lid or the lever is open") && !refused.fix.is_empty());
}

#[tokio::test(start_paused = true)]
async fn stop_ends_a_run() {
    let m = Mocked::used("R U2 F' L D").await;
    let mut s = m.screen().await;
    let run = m.solve(async {
        s.view(|v| v.steps_done == 1).await;
        s.send(FromScreen::Stop).await;
        assert_eq!(s.mode(Mode::Failed).await.title, "Stopped");
    });
    assert_eq!(run.await.outcome, Outcome::Stopped);
    assert!(!m.is_solved().await);
}

#[tokio::test(start_paused = true)]
async fn tips_and_speed_go_through_the_same_checks_as_on_the_web_page() {
    let b = Bench::ready("R U F").await;
    let mut s = b.plug_in();
    s.hello().await;
    let (Table { revision, .. }, rows) = s.list(List::Speeds).await;
    let index = |name: &str| rows.iter().position(|r| r.name == name).unwrap() as u16;
    let fast = Pick { revision, index: index("Fast") };
    let profile = |b: &Bench| b.machine.snapshot().settings.values["motion.profile"].clone();
    assert_eq!(s.ask(FromScreen::SetSpeed(fast)).await, None);
    assert_eq!(profile(&b), "Fast");
    let (table, _) = s.list_like(List::Speeds, |t| t.chosen == Some(fast.index)).await;
    assert_eq!(table.revision, revision, "the same list, with another one chosen");

    let version = b.machine.snapshot().settings.version;
    assert_eq!(s.ask(FromScreen::SetSpeed(fast)).await, None);
    assert_eq!(b.machine.snapshot().settings.version, version, "nothing changed, so nothing is saved");

    b.rig.truth().troubles.push_back(Trouble::Pause(1));
    let run = b.solve(async {
        s.mode(Mode::Turning).await;
        let careful = Pick { revision, index: index("Careful") };
        let change = FromScreen::SetSpeed(careful);
        assert_eq!(s.ask(change).await.unwrap().message, "The machine is already busy.");
        b.machine.stop().await;
    });
    assert_eq!((run.await.outcome, profile(&b)), (Outcome::Stopped, "Fast".into()));

    s.mode(Mode::Failed).await;
    b.rig.open();
    b.rig.truth().tips = [Some(Tips::Corner); 6];
    // Other tips have other speeds, and the old list no longer counts.
    let (_, corner) = s.list_like(List::Speeds, |t| t.revision != revision).await;
    assert!(!names(&corner).contains(&"Fast"), "{corner:?}");
    assert!(s.ask(FromScreen::SetSpeed(fast)).await.is_some());
    assert_eq!(s.view(|_| true).await.tips, Tips::Corner);
}

/// Tips are often swapped while nobody has plugged in a screen.
#[tokio::test(start_paused = true)]
async fn a_screen_that_comes_later_offers_only_what_the_tips_can_do() {
    let b = Bench::ready("R U F").await;
    let mut s = b.plug_in();
    s.hello().await;
    assert!(names(&s.list(List::Speeds).await.1).contains(&"Fast"));
    drop(s);
    wait(3000).await;
    b.rig.open();
    b.rig.truth().tips = [Some(Tips::Corner); 6];
    wait(1000).await;
    let mut s = b.plug_in();
    s.hello().await;
    assert_eq!(names(&s.list(List::Speeds).await.1), ["First run", "Standard tips"]);
}

#[tokio::test(start_paused = true)]
async fn the_view_comes_on_every_change_but_never_too_often() {
    let m = Mocked::used("R U F L D B").await;
    let mut s = m.screen().await;
    let quiet = views(&s.collect(10_000).await);
    assert!((9..=14).contains(&quiet.len()), "{} views in ten quiet seconds", quiet.len());

    let mut all = Vec::new();
    let run = m.solve(async { all = views(&s.collect(6000).await) }).await;
    assert_eq!(run.outcome, Outcome::Done);
    let gaps: Vec<_> = all.windows(2).map(|w| w[1].0 - w[0].0).collect();
    let fine = Duration::from_millis(95)..=Duration::from_millis(1010);
    assert!(gaps.iter().all(|g| fine.contains(g)), "{gaps:?}");
    let steps: BTreeSet<u8> = all.iter().map(|(_, v)| v.steps_done).collect();
    assert_eq!(steps, (0..=6).collect());
}

#[tokio::test(start_paused = true)]
async fn the_cube_is_shown_in_its_real_colors() {
    let b = Bench::ready("R").await;
    let way = Orientation::new(Face::D, Face::F).unwrap();
    b.load(Cube::solved().turned(FakePlanner.parse("R U").unwrap().turns), way).await;
    let mut s = b.screen().await;
    b.solve(async {
        let cube = s.view(|v| v.cube.is_some()).await.cube.unwrap();
        assert_eq!([4, 13, 22].map(|center| cube[center]), [Face::D, Face::L, Face::F]);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_notice_shows_while_the_machine_is_ready() {
    let b = Bench::ready("R").await;
    b.rig.truth().loading = Seen::SameCaps;
    let mut s = b.screen().await;
    b.rig.open();
    s.mode(Mode::Blocked).await;
    b.rig.close();
    let view = s.mode(Mode::Ready).await;
    assert!(view.detail.starts_with("Make sure that white is on top"), "{view:?}");
}

#[tokio::test(start_paused = true)]
async fn a_silent_screen_counts_as_gone_until_it_speaks_again() {
    let b = Bench::ready("R").await;
    let mut s = b.screen().await;
    s.collect(10_000).await;
    assert!(b.info.borrow().is_some());
    let until = Instant::now() + Duration::from_millis(5000);
    while let Ok(message) = timeout_at(until, s.read()).await {
        assert!(message.is_some(), "still plugged in");
    }
    assert!(b.info.borrow().is_none());
    s.hello().await;
    s.view(|_| true).await;
    assert!(b.info.borrow().is_some());
}

#[tokio::test(start_paused = true)]
async fn a_second_screen_takes_over() {
    let b = Bench::ready("R").await;
    let mut first = b.screen().await;
    let mut second = b.plug_in();
    assert!(first._present.try_recv().is_err_and(|e| e == oneshot::error::TryRecvError::Closed));
    drop(first);
    second.hello().await;
    second.view(|_| true).await;
}

const SCRAMBLE: &str = "R U2 F' L D";

/// As long as with nothing on the wire, and solved.
async fn assert_undisturbed(m: &Mocked, run: &RunSummary, alone: &RunSummary) {
    assert_eq!((run.outcome, run.turns), (Outcome::Done, 5), "{run:?}");
    let differ = |a: Option<u32>, b: Option<u32>| a.unwrap().abs_diff(b.unwrap());
    assert!(differ(run.times.turn_ms, alone.times.turn_ms) < 20, "{run:?} {alone:?}");
    assert!(differ(run.times.total_ms, alone.times.total_ms) < 300, "{run:?} {alone:?}");
    assert!(m.is_solved().await, "{run:?}");
}

async fn undisturbed() -> RunSummary {
    Mocked::used(SCRAMBLE).await.solve(async {}).await
}

#[tokio::test(start_paused = true)]
async fn unplugging_the_screen_changes_nothing_about_a_run() {
    let alone = undisturbed().await;
    let m = Mocked::used(SCRAMBLE).await;
    let mut s = m.screen().await;
    let run = m.solve(async {
        s.view(|v| v.steps_done == 2).await;
        drop(s);
    });
    assert_undisturbed(&m, &run.await, &alone).await;
    assert!(m.info.borrow().is_none());
    // Plugged in again, it knows all about it.
    let view = m.screen().await.view(|v| v.best_ms.is_some()).await;
    assert_eq!((view.mode, view.time_ms), (Mode::Done, view.best_ms));
}

#[tokio::test(start_paused = true)]
async fn a_screen_that_takes_nothing_does_not_hold_up_a_run() {
    let alone = undisturbed().await;
    let m = Mocked::used(SCRAMBLE).await;
    let mut s = m.screen().await;
    let run = m.solve(async {
        // It still sends, but no longer reads.
        for _ in 0..60 {
            wait(1000).await;
            let _ = s.wire.write_all(&encode(1, &FromScreen::Heartbeat).unwrap()).await;
        }
    });
    assert_undisturbed(&m, &run.await, &alone).await;
    assert!(m.info.borrow().is_none(), "its wire counts as gone");
}

#[tokio::test(start_paused = true)]
async fn a_flood_neither_slows_a_run_nor_fills_the_log() {
    let alone = undisturbed().await;
    let logs = Logs::default();
    let _guard =
        tracing_subscriber::registry().with(logs.clone().with_filter(LevelFilter::INFO)).set_default();
    let m = Mocked::used(SCRAMBLE).await;
    let Screen { wire, _present, .. } = m.screen().await;
    let (mut from, mut to) = tokio::io::split(wire);
    let reading = tokio::spawn(async move { while matches!(from.read(&mut [0; 512]).await, Ok(1..)) {} });
    let flood = tokio::spawn(async move {
        let seed = 5;
        println!("seed {seed}");
        let mut rng = StdRng::seed_from_u64(seed);
        let some = [
            // From a list that is long gone.
            FromScreen::Choose(Choice::Pattern(Pick { revision: 9, index: 1 })),
            FromScreen::SetSpeed(Pick { revision: 0, index: 1 }),
            FromScreen::Heartbeat,
            FromScreen::Update { next: Ok(5) },
        ];
        // As much as the real wire can carry.
        loop {
            let mut bytes: Vec<u8> = (0..rng.random_range(0..200)).map(|_| rng.random()).collect();
            while bytes.len() < 920 {
                bytes.extend_from_slice(
                    &encode(rng.random(), &some[rng.random_range(0..some.len())]).unwrap(),
                );
            }
            if to.write_all(&bytes).await.is_err() {
                return;
            }
            wait(10).await;
        }
    });
    let run = m.solve(async { wait(300).await }).await;
    assert_undisturbed(&m, &run, &alone).await;
    assert!(!flood.is_finished() && !reading.is_finished());
    let before = logs.recent().len();
    wait(60_000).await;
    let lines = logs.recent();
    assert!(
        lines.len() - before < 80,
        "{} lines in a minute, such as {:?}",
        lines.len() - before,
        lines.last()
    );
    assert_eq!(m.machine.snapshot().last_run.unwrap().id, run.id, "nothing else ran");
}

// ---- Updates ----

/// What a screen has of a new program. It stays while the wire is unplugged.
#[derive(Default)]
struct Flash {
    crc: u32,
    size: u32,
    bytes: Vec<u8>,
    chunks: u32,
}

impl Screen {
    /// Behaves as the board does, until it has everything or `stop_at` bytes. True if it's complete.
    async fn take_update(&mut self, flash: &mut Flash, stop_at: usize) -> bool {
        loop {
            let next = match self.next().await {
                ToScreen::UpdateBegin { bytes, crc } => {
                    if (flash.crc, flash.size) != (crc, bytes) {
                        *flash = Flash { crc, size: bytes, ..Flash::default() };
                    }
                    flash.bytes.len()
                }
                ToScreen::UpdateChunk { offset, bytes } => {
                    flash.chunks += 1;
                    if offset as usize == flash.bytes.len() {
                        flash.bytes.extend_from_slice(&bytes);
                    }
                    flash.bytes.len()
                }
                ToScreen::UpdateEnd => {
                    assert_eq!((flash.bytes.len() as u32, checksum(&flash.bytes)), (flash.size, flash.crc));
                    self.send(FromScreen::Update { next: Ok(flash.size) }).await;
                    return true;
                }
                _ => {
                    self.send(FromScreen::Heartbeat).await;
                    continue;
                }
            };
            if next >= stop_at {
                return false;
            }
            self.send(FromScreen::Update { next: Ok(next as u32) }).await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_update_goes_on_after_a_lost_connection() {
    let b = Bench::ready("R").await;
    let program = b.put_program("1.0", 300..=399, 100_000);
    let mut flash = Flash::default();
    let mut s = b.screen().await;
    assert!(!s.take_update(&mut flash, 40_000).await);
    assert!(b.info.borrow().clone().unwrap().updating.is_some_and(|p| (0.3..0.5).contains(&p)));
    drop(s);
    wait(3000).await;
    assert!(b.info.borrow().is_none());

    let mut s = b.screen().await;
    assert!(s.take_update(&mut flash, usize::MAX).await);
    assert!(flash.bytes == program, "it has the whole program");
    assert_eq!(flash.chunks, 391, "nothing was sent twice");

    // It restarts with the new program, and then there is nothing left to do.
    s.version = "1.0".into();
    s.hello().await;
    let after = s.collect(60_000).await;
    assert!(!after.iter().any(|(_, m)| matches!(m, ToScreen::UpdateBegin { .. })));
    assert_eq!(b.info.borrow().clone().unwrap().version, "1.0");
}

#[tokio::test(start_paused = true)]
async fn an_update_waits_while_the_machine_is_in_use() {
    let m = Mocked::used(SCRAMBLE).await;
    m.put_program("1.0", 300..=399, 60_000);
    let begins =
        |all: &[(Instant, ToScreen)]| all.iter().any(|(_, m)| matches!(m, ToScreen::UpdateBegin { .. }));
    let mut s = m.plug_in();
    let run = m.solve(async {
        s.hello().await;
        // Well within the run.
        assert!(!begins(&s.collect(1200).await));
    });
    assert_eq!(run.await.outcome, Outcome::Done);
    let mut flash = Flash::default();
    assert!(!s.take_update(&mut flash, 20_000).await);

    // A run starts in the middle.
    let next = flash.bytes.len() as u32;
    let run = m.run(Action::Turns { text: SCRAMBLE.into() }, async {
        wait(200).await;
        s.send(FromScreen::Update { next: Ok(next) }).await;
        let all = s.collect(1000).await;
        let goes_on = |m: &ToScreen| matches!(m, ToScreen::UpdateChunk { offset, .. } if *offset >= next);
        assert!(!all.iter().any(|(_, m)| goes_on(m)));
        assert!(views(&all).iter().any(|(_, v)| v.counting), "the run is shown");
    });
    assert_eq!(run.await.outcome, Outcome::Done);
    assert!(s.take_update(&mut flash, usize::MAX).await);
}

#[tokio::test(start_paused = true)]
async fn a_screen_with_another_protocol_can_still_be_updated() {
    let b = Bench::ready("R").await;
    b.put_program("1.0", 300..=399, 30_000);
    let mut s = b.plug_in();
    let version = "0.1".try_into().unwrap();
    s.send(FromScreen::Hello { protocol: PROTOCOL_VERSION + 1, version, chip: 301 }).await;
    assert!(s.take_update(&mut Flash::default(), usize::MAX).await);
}

#[tokio::test(start_paused = true)]
async fn a_screen_that_never_takes_its_program_is_left_alone() {
    let b = Bench::ready("R").await;
    b.put_program("1.0", 300..=399, 30_000);
    let mut s = b.screen().await;
    let mut begun = 0;
    let end = Instant::now() + Duration::from_secs(600);
    while let Ok(message) = timeout_at(end, s.next()).await {
        if let ToScreen::UpdateBegin { .. } = message {
            begun += 1;
            s.send(FromScreen::Update { next: Err(()) }).await;
        } else {
            s.send(FromScreen::Heartbeat).await;
        }
    }
    assert_eq!(begun, 5);
}

#[tokio::test(start_paused = true)]
async fn no_update_without_a_program_for_this_screen() {
    let b = Bench::ready("R").await;
    let begins =
        |all: &[(Instant, ToScreen)]| all.iter().any(|(_, m)| matches!(m, ToScreen::UpdateBegin { .. }));
    assert!(!begins(&b.screen().await.collect(5000).await), "there is no folder");
    b.put_program("0.9", 300..=399, 30_000);
    assert!(!begins(&b.screen().await.collect(5000).await), "it has this version");
    b.put_program("1.0", 0..=299, 30_000);
    assert!(!begins(&b.screen().await.collect(5000).await), "it is for older chips");
    b.put_program("1.0", 0..=399, 30_000);
    let mut browser = b.plug_in();
    browser.chip = 0;
    browser.hello().await;
    assert!(!begins(&browser.collect(5000).await), "a browser has no chip");
}
