//! The start and the end of the machine, as its touchscreen hears of them.

use twist_api::{CameraId, MockStartTrouble as Trouble, Problem};
use twist_screen::{Progress, Starting, Step};
use twist_screen_core::{Core, Look, ScreenPage, ScreenStep};

use super::*;
use crate::screen::herald::Herald;
use crate::system::{Control, NoControl, Order};

fn program(about: &str) -> ToScreen {
    ToScreen::Progress(Progress::Starting(Starting::program(about)))
}

fn parts(motors: Step, cameras: Step) -> ToScreen {
    let program = Step::Done;
    ToScreen::Progress(Progress::Starting(Starting { program, motors, cameras, ..Starting::program("") }))
}

/// A calibrated machine with nothing connected yet, and what the program knows of the screen.
fn parts_of_a_program() -> (Rig, Machine, TempDir, Arc<SqliteStore>, About) {
    let (folder, store) = open_store();
    let rig = Rig::default();
    let machine = rig.machine(Arc::new(MemoryStore::calibrated()));
    let about =
        About { version: "1.2.3".into(), url: "http://sirtwist.local".into(), mock: false, programs: None };
    (rig, machine, folder, store, about)
}

#[tokio::test(start_paused = true)]
async fn the_program_speaks_before_there_is_a_machine() {
    let port = Arc::new(SocketPort::default());
    let mut s = Screen::on(port.plug_in());
    let herald = Herald::start(port);
    assert_eq!(s.next().await, program(""));
    s.hello().await;
    let begun = Instant::now();
    assert_eq!(s.next().await, program(""));
    assert_eq!(begun.elapsed().as_millis() / 100, 10, "it repeats itself every second");
    herald.say("Loading the solver.");
    assert_eq!(s.next().await, program("Loading the solver."));
    assert!(begun.elapsed() < Duration::from_millis(1100), "news doesn't wait");

    let (_rig, machine, _folder, store, about) = parts_of_a_program();
    let info = herald.hand_over(machine, store, about);
    // On the same wire.
    assert!(matches!(s.next().await, ToScreen::Hello { .. }));
    s.hello().await;
    s.view(|v| !v.starting).await;
    assert!(info.borrow().is_some());
}

#[tokio::test(start_paused = true)]
async fn nothing_waits_for_the_screen() {
    // With none, and with one that never reads.
    for plugged in [false, true] {
        let port = Arc::new(SocketPort::default());
        let deaf = plugged.then(|| port.plug_in());
        let begun = Instant::now();
        let herald = Herald::start(port.clone());
        for i in 0..200 {
            herald.say(&format!("Step {i}, with a good number of words."));
            tokio::task::yield_now().await;
        }
        let (_rig, machine, _folder, store, about) = parts_of_a_program();
        herald.hand_over(machine, store, about);
        assert_eq!(begun.elapsed(), Duration::ZERO);
        drop(deaf);
        // It may come later.
        let mut s = Screen::on(port.plug_in());
        assert!(matches!(s.next().await, ToScreen::Hello { .. }));

        let herald = Herald::start(port);
        let begun = Instant::now();
        herald.fail().await;
        assert!(begun.elapsed() <= Duration::from_millis(100));
    }
}

#[tokio::test(start_paused = true)]
async fn a_program_that_gives_up_says_so() {
    let port = Arc::new(SocketPort::default());
    let mut s = Screen::on(port.plug_in());
    let herald = Herald::start(port);
    assert_eq!(s.next().await, program(""));
    herald.fail().await;
    let failed = Starting::program_failed();
    assert!(failed.trouble.as_ref().is_some_and(|t| t.fix.ends_with('.')), "it fits");
    assert_eq!(s.next().await, ToScreen::Progress(Progress::Starting(failed)));
}

/// Neither right after the start nor later does Home wait longer than this for motors and cameras.
#[tokio::test(start_paused = true)]
async fn the_start_goes_on_until_motors_and_cameras_are_there() {
    let (rig, machine, _folder, store, about) = parts_of_a_program();
    rig.link(false);
    rig.camera(CameraId::Lower, false);
    wait(200).await;
    let port = Arc::new(SocketPort::default());
    let mut s = Screen::on(port.plug_in());
    crate::screen::start(machine, store, port.clone(), about);
    s.hello().await;
    let next = async |s: &mut Screen| loop {
        let message = s.next().await;
        if matches!(message, ToScreen::Progress(_) | ToScreen::View(_)) {
            return message;
        }
    };
    let begun = Instant::now();
    assert_eq!(next(&mut s).await, parts(Step::UnderWay, Step::UnderWay));
    assert!(s.view(|_| true).await.starting);
    rig.link(true);
    while next(&mut s).await != parts(Step::Done, Step::UnderWay) {}
    assert!(s.view(|_| true).await.starting);
    rig.camera(CameraId::Lower, true);
    s.view(|v| !v.starting).await;
    assert!(begun.elapsed() < Duration::from_millis(1500));

    // What goes missing later is a problem, not a start.
    rig.link(false);
    s.view(|v| v.mode == Mode::Blocked && v.title.contains("motor controller")).await;
    for (_, view) in views(&s.collect(5000).await) {
        assert!(!view.starting);
    }

    // With another wire, it's missing from the beginning.
    drop(s);
    let mut s = Screen::on(port.plug_in());
    s.hello().await;
    let begun = Instant::now();
    assert!(s.view(|_| true).await.starting);
    let view = s.view(|v| !v.starting).await;
    assert!((2900..3500).contains(&begun.elapsed().as_millis()), "{:?}", begun.elapsed());
    assert_eq!(view.title, "The motor controller doesn't answer");
}

struct Obeys;
impl Control for Obeys {
    fn order(&self, _: Order) -> Result<(), Problem> {
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn the_screen_hears_how_it_ends() {
    let cases = [
        (Order::Reboot, ToScreen::Progress(Progress::Restarting)),
        (Order::Shutdown, ToScreen::Progress(Progress::ShuttingDown)),
        (Order::Restart, program("Starting the program again.")),
    ];
    for (order, words) in cases {
        let port = Arc::new(SocketPort::default());
        let mut s = Screen::on(port.plug_in());
        let herald = Herald::start(port);
        let refuses = herald.announcing(Arc::new(NoControl));
        let control = herald.announcing(Arc::new(Obeys));
        let (_rig, machine, _folder, store, about) = parts_of_a_program();
        herald.hand_over(machine, store, about);
        s.hello().await;
        s.view(|v| !v.starting).await;

        assert!(refuses.order(order).is_err());
        control.order(Order::Flash).unwrap();
        let before = s.collect(2000).await;
        assert!(before.iter().all(|(_, m)| !matches!(m, ToScreen::Progress(_))), "nothing ends yet");
        let begun = Instant::now();
        control.order(order).unwrap();
        let said = s.collect(4500).await;
        assert!(said.iter().all(|(_, m)| *m == words), "{said:?}");
        assert_eq!(said.len(), 5);
        assert!(said[0].0 - begun < Duration::from_millis(20), "at once, since the program ends soon");

        // It didn't happen, so the machine goes on.
        wait(60_000).await;
        s.hello().await;
        s.view(|_| true).await;
    }
}

/// The real screen's logic, on the wire of the mock machine with its Raspberry Pi.
struct Panel {
    mock: Arc<dyn crate::Panel>,
    port: Arc<SocketPort>,
    wire: (DuplexStream, oneshot::Receiver<()>),
    core: Box<Core>,
    begun: Instant,
    /// Every page that came up, with its title and the steps, without repeats.
    seen: Vec<String>,
    _machine: Machine,
    _folder: TempDir,
}

const DONE: &str = "Ready to use";

impl Panel {
    async fn new(trouble: Option<Trouble>) -> Panel {
        let (folder, store) = open_store();
        let mock = mock::start(1.0).unwrap();
        set_up_mock(&*store, &mock, Half::Mock, Half::Mock).unwrap();
        let port = Arc::new(SocketPort::of(mock.pi));
        let herald = Herald::start(port.clone());
        let machine = Machine::start(Parts {
            link: mock.link,
            cameras: mock.cameras,
            planner: Arc::new(FakePlanner),
            reader: Arc::new(RealReader),
            store: store.clone(),
            clock: wall_clock(),
        })
        .unwrap();
        let about =
            About { version: "1".into(), url: "http://sirtwist.local".into(), mock: true, programs: None };
        herald.hand_over(machine.clone(), store, about);
        let wire = port.plug_in();
        let mut p = Panel {
            mock: mock.panel,
            port,
            wire,
            core: Box::new(Core::new()),
            begun: Instant::now(),
            seen: Vec::new(),
            _machine: machine,
            _folder: folder,
        };
        // Closed, the cameras have nothing to look for, which saves a lot of drawing.
        p.act(MockAction::Lid { closed: true }).await;
        p.act(MockAction::Lever { closed: true }).await;
        p.switch_on();
        p.watch(1500).await;
        assert_eq!(p.look().page, ScreenPage::Home, "a screen that comes later has nothing to wait for");
        p.act(MockAction::StartTrouble { trouble }).await;
        p
    }

    async fn act(&self, action: MockAction) {
        self.mock.act(action).await.unwrap();
    }

    fn now(&self) -> u64 {
        self.begun.elapsed().as_millis() as u64
    }

    /// The screen has power from now on.
    fn switch_on(&mut self) {
        self.seen.clear();
        self.wire = self.port.plug_in();
        let now = self.now();
        self.core.start(now, twist_screen::Name::new(), 0);
    }

    /// Off and on again.
    async fn cut_power(&mut self) {
        self.act(MockAction::Power { on: false }).await;
        wait(1000).await;
        self.act(MockAction::Power { on: true }).await;
        self.switch_on();
    }

    fn look(&self) -> Look {
        let mut look = Look::EMPTY;
        self.core.look(self.now(), &mut look);
        look
    }

    fn note(&mut self) {
        let look = self.look();
        let title = std::str::from_utf8(&look.start_title).unwrap().trim_end_matches('\0');
        let letter = |s: &ScreenStep| match s {
            ScreenStep::Waiting => '-',
            ScreenStep::UnderWay => '~',
            ScreenStep::Done => '+',
            ScreenStep::Trouble => '!',
        };
        let steps: String = look.start_steps.iter().map(letter).collect();
        let page = match look.page {
            ScreenPage::Home => DONE.into(),
            ScreenPage::Startup if look.start_has_steps => format!("{steps} {title}"),
            ScreenPage::Startup => title.into(),
            other => format!("{other:?}"),
        };
        if self.seen.last() != Some(&page) {
            self.seen.push(page);
        }
    }

    async fn watch(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        let mut bytes = [0; 1024];
        while Instant::now() < end {
            let read = timeout(Duration::from_millis(20), self.wire.0.read(&mut bytes)).await;
            let now = self.now();
            if let Ok(Ok(n)) = read {
                self.core.receive(now, &bytes[..n]);
            }
            self.core.tick(now);
            let n = self.core.take(&mut bytes);
            let _ = self.wire.0.write_all(&bytes[..n]).await;
            self.note();
        }
    }
}

impl Panel {
    /// Goes on until this page is up, and for a moment longer.
    async fn watch_until(&mut self, page: &str) {
        let end = Instant::now() + Duration::from_secs(100);
        while self.seen.last().is_none_or(|p| p != page) && Instant::now() < end {
            self.watch(200).await;
        }
        self.watch(1000).await;
    }
}

const BEGIN: [&str; 3] = ["+~---- Starting", "++~--- Starting", "+++~-- Starting"];

#[tokio::test(start_paused = true)]
async fn the_mock_starts_when_its_power_comes_on() {
    let mut p = Panel::new(None).await;
    p.cut_power().await;
    p.watch(10_000).await;
    assert_eq!(p.seen, [&BEGIN[..], &[DONE]].concat());
}

#[tokio::test(start_paused = true)]
async fn every_trouble_of_a_mock_start_shows() {
    let [pi, card, program] = BEGIN;
    let not_starting = "+!---- The Raspberry Pi isn't starting.";
    let cases: [(Trouble, &[&str]); 12] = [
        (Trouble::PiSlow, &[pi, card, program, DONE]),
        (Trouble::PiSilent, &[pi, not_starting]),
        (Trouble::CardSlow, &[pi, card, program, DONE]),
        (Trouble::CardFails, &[pi, card, "++!--- The memory card can't be written."]),
        (Trouble::CardSilent, &[pi, card, "++!--- The start stopped at the memory card."]),
        (Trouble::ProgramSlow, &[pi, card, program, DONE]),
        (
            Trouble::ProgramFails,
            &[pi, card, program, "+++!-- The program on the Raspberry Pi doesn't start."],
        ),
        (Trouble::ProgramSilent, &[pi, card, program, "+++!-- The start stopped at the program."]),
        (Trouble::MotorsSlow, &[pi, card, program, "++++~+ Starting", DONE]),
        (Trouble::MotorsMissing, &[pi, card, program, "++++~+ Starting", DONE]),
        (Trouble::CamerasSlow, &[pi, card, program, "+++++~ Starting", DONE]),
        (Trouble::CamerasMissing, &[pi, card, program, "+++++~ Starting", DONE]),
    ];
    for (trouble, expected) in cases {
        let mut p = Panel::new(Some(trouble)).await;
        p.cut_power().await;
        p.watch_until(expected.last().unwrap()).await;
        assert_eq!(p.seen, expected, "{trouble:?}");
        let blocked = p.look().title;
        let blocked = std::str::from_utf8(&blocked).unwrap();
        assert_eq!(blocked.contains("motor controller"), trouble == Trouble::MotorsMissing, "{trouble:?}");

        // The next start is as good as any.
        p.act(MockAction::StartTrouble { trouble: None }).await;
        p.cut_power().await;
        p.watch_until(DONE).await;
        assert_eq!(p.seen, [&BEGIN[..], &[DONE]].concat(), "after {trouble:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_mock_restarts_and_shuts_down() {
    let mut p = Panel::new(None).await;
    p.seen.clear();
    p.note();
    p.act(MockAction::RestartPi).await;
    p.watch(15_000).await;
    let [_, card, program] = BEGIN;
    assert_eq!(p.seen, [DONE, "+~---- Restarting", card, program, DONE]);

    p.seen.clear();
    p.note();
    p.act(MockAction::ShutDownPi).await;
    p.watch(10_000).await;
    assert_eq!(p.seen, [DONE, "Shutting down", "You can switch off now"]);
    assert!(p.mock.act(MockAction::RestartPi).await.is_err());
    p.cut_power().await;
    p.watch(10_000).await;
    assert_eq!(p.seen.last().unwrap(), DONE);
}
