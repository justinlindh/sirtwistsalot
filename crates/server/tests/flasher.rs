//! When the Pi writes the Pico's program, and when it doesn't. The clock is simulated, and so is the Pico.

#[path = "../../pico/tests/bench/limit.rs"]
mod limit;

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::time::sleep;
use twist_api::{Action, DuelStart, Press, RaceLevel, RaceStart};
use twist_cube::Cube;
use twist_machine::Machine;
use twist_machine::fakes::{MemoryStore, Rig};
use twist_machine::store::Store;
use twist_protocol::PROTOCOL_VERSION;
use twist_server::cubes::Cubes;
use twist_server::duel::Duels;
use twist_server::flasher::tools::{Tools, Written};
use twist_server::flasher::{Around, Flasher};
use twist_server::mats;
use twist_server::race::Races;
use twist_server::store::SqliteStore;

const NEW: &str = "g2";

#[derive(Clone, Copy, PartialEq)]
enum Flash {
    /// What the package brings.
    New,
    /// What the Pico had before. The protocol version comes with it.
    Old(u16),
    Empty,
}

struct Chip {
    flash: Flash,
    /// The program hangs until something restarts the Pico.
    hangs: bool,
    /// Both wires of the serial line are plugged in.
    line: bool,
    debug_wires: bool,
    /// Writes fail in the middle.
    broken: bool,
    installed: bool,
    writes: u32,
    looks: u32,
    resets: u32,
}

/// The Pico with all its wires.
#[derive(Clone)]
struct Pico {
    chip: Arc<Mutex<Chip>>,
    rig: Rig,
    version: &'static str,
}

impl Pico {
    fn new(flash: Flash) -> Self {
        limit::minutes(5);
        let chip = Chip {
            flash,
            hangs: false,
            line: true,
            debug_wires: true,
            broken: false,
            installed: true,
            writes: 0,
            looks: 0,
            resets: 0,
        };
        let pico = Pico { chip: Arc::new(Mutex::new(chip)), rig: Rig::default(), version: NEW };
        pico.boot();
        pico
    }

    fn chip(&self) -> MutexGuard<'_, Chip> {
        self.chip.lock().unwrap()
    }

    /// What it says from now on, if it says anything.
    fn boot(&self) {
        let chip = self.chip();
        let program = match chip.flash {
            Flash::New => Some((NEW.to_owned(), PROTOCOL_VERSION)),
            Flash::Old(protocol) => Some(("g1".to_owned(), protocol)),
            Flash::Empty => None,
        };
        let speaks = program.is_some() && chip.line && !chip.hangs;
        drop(chip);
        if let Some(program) = program {
            self.rig.truth().firmware = program;
        }
        self.rig.link(speaks);
    }

    fn change(&self, change: impl FnOnce(&mut Chip)) {
        change(&mut self.chip());
        self.boot();
    }

    fn counts(&self) -> (u32, u32) {
        let chip = self.chip();
        (chip.writes, chip.resets)
    }
}

impl Tools for Pico {
    fn version(&self) -> Option<String> {
        Some(self.version.into())
    }

    fn reset(&self) -> Result<(), String> {
        self.change(|c| (c.resets, c.hangs) = (c.resets + 1, false));
        Ok(())
    }

    fn write(&self, begins: &(dyn Fn() + Sync)) -> Written {
        {
            let mut chip = self.chip();
            chip.looks += 1;
            if !chip.installed {
                return Written::NoTool;
            } else if !chip.debug_wires {
                return Written::Unreachable;
            }
            chip.hangs = false;
        }
        // It's silent for long enough that everybody notices.
        self.rig.link(false);
        std::thread::sleep(Duration::from_millis(20));
        let result = if self.chip().flash == Flash::New {
            Written::Already
        } else {
            begins();
            let mut chip = self.chip();
            chip.writes += 1;
            chip.flash = if chip.broken { Flash::Empty } else { Flash::New };
            if chip.broken { Written::Failed } else { Written::Done }
        };
        self.boot();
        result
    }
}

struct Bench {
    pico: Pico,
    machine: Machine,
    races: Races,
    duels: Duels,
    flasher: Flasher,
}

impl Bench {
    /// The program on the Pi starts.
    async fn start(folder: &Path, pico: Pico) -> Bench {
        let store = Arc::new(SqliteStore::open(folder, "test").unwrap());
        let ready = MemoryStore::calibrated();
        store.save_calibration(ready.memory().calibration.as_ref().unwrap(), 1).unwrap();
        let machine = pico.rig.machine(store.clone());
        let races = Races::start(machine.clone(), store.clone());
        let mats = mats::start(Vec::new(), mats::keep_in(store.clone()), Arc::new(|| 0));
        let cubes = Cubes::start(Vec::new(), machine.clone(), store.clone());
        let duels = Duels::start(machine.clone(), store.clone(), cubes, mats);
        let around = Around { machine: machine.clone(), races: races.clone(), duels: duels.clone(), store };
        let flasher = Flasher::start(around, Arc::new(pico.clone())).unwrap();
        Bench { pico, machine, races, duels, flasher }
    }

    fn blocked(&self) -> String {
        self.machine.snapshot().machine.blocked.map(|p| p.code).unwrap_or_default()
    }

    /// A cube in the closed machine.
    async fn load(&self) {
        self.pico.rig.open();
        self.pico.rig.put_cube(Cube::solved());
        s(1.5).await;
        self.pico.rig.close();
        s(0.5).await;
    }

    fn has_new(&self) -> bool {
        self.pico.chip().flash == Flash::New && self.machine.snapshot().machine.link_up
    }
}

async fn s(seconds: f64) {
    sleep(Duration::from_secs_f64(seconds)).await;
}

/// The program on the Pi from its start to its end, after which nothing of it goes on.
fn session<T>(folder: &Path, pico: &Pico, act: impl AsyncFnOnce(&Bench) -> T) -> T {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    let runtime = runtime.enable_all().start_paused(true).build().unwrap();
    runtime.block_on(async {
        let bench = Bench::start(folder, pico.clone()).await;
        act(&bench).await
    })
}

fn folder() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// So that nothing looks as if it had just been updated.
fn settled() -> tempfile::TempDir {
    let folder = folder();
    let pico = Pico::new(Flash::New);
    std::thread::scope(|scope| {
        // A runtime can't start within another one.
        scope.spawn(|| session(folder.path(), &pico, async |_| s(2.0).await));
    });
    assert_eq!(pico.counts(), (0, 0));
    folder
}

#[tokio::test(start_paused = true)]
async fn an_empty_pico_gets_its_program_by_itself() {
    let folder = folder();
    let b = Bench::start(folder.path(), Pico::new(Flash::Empty)).await;
    s(4.0).await;
    assert_eq!((b.blocked().as_str(), b.pico.counts()), ("link_down", (0, 0)));
    s(6.0).await;
    assert_eq!(b.pico.counts(), (1, 1), "a restart comes first, since that would have been enough");
    assert!(b.has_new());
    assert_eq!(b.blocked(), "lid_open");
    s(600.0).await;
    assert_eq!(b.pico.counts(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn a_program_that_speaks_otherwise_is_replaced_at_once() {
    let folder = settled();
    let b = Bench::start(folder.path(), Pico::new(Flash::Old(PROTOCOL_VERSION + 1))).await;
    b.pico.rig.close();
    s(1.0).await;
    assert_eq!(b.pico.counts(), (1, 0));
    assert!(b.has_new());
}

#[tokio::test(start_paused = true)]
async fn after_an_update_the_new_program_comes_with_the_start() {
    let folder = folder();
    let b = Bench::start(folder.path(), Pico::new(Flash::Old(PROTOCOL_VERSION))).await;
    b.pico.rig.close();
    s(1.0).await;
    assert_eq!(b.pico.counts(), (1, 0));
    assert!(b.has_new());
}

#[tokio::test(start_paused = true)]
async fn otherwise_a_program_that_works_stays_until_the_lid_is_open_and_nobody_is_there() {
    let folder = settled();
    let b = Bench::start(folder.path(), Pico::new(Flash::Old(PROTOCOL_VERSION))).await;
    b.load().await;
    s(600.0).await;
    assert_eq!(b.pico.counts(), (0, 0));
    assert_eq!(b.blocked(), "");
    // Somebody may be putting a cube in, for as long as the lights are on.
    b.pico.rig.open();
    s(1.0).await;
    assert!(b.machine.snapshot().machine.lights_on);
    assert_eq!(b.pico.counts(), (0, 0));
    while b.machine.snapshot().machine.lights_on {
        s(1.0).await;
    }
    s(1.0).await;
    assert_eq!(b.pico.counts(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn somebodys_own_program_stays() {
    let folder = folder();
    let pico = Pico::new(Flash::Old(PROTOCOL_VERSION));
    pico.rig.truth().firmware.0 = "0.1.0 development".into();
    let b = Bench::start(folder.path(), pico).await;
    s(600.0).await;
    assert_eq!(b.pico.counts(), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn a_pico_that_hangs_needs_only_a_restart() {
    let folder = folder();
    let b = Bench::start(folder.path(), Pico::new(Flash::New)).await;
    s(2.0).await;
    for resets in 1..=3 {
        b.pico.change(|c| c.hangs = true);
        s(9.0).await;
        assert_eq!(b.pico.counts(), (0, resets));
        assert!(b.has_new());
        s(60.0).await;
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_else_runs_meanwhile_and_solve_says_why() {
    let folder = folder();
    let b = Bench::start(folder.path(), Pico::new(Flash::Old(PROTOCOL_VERSION + 1))).await;
    let mut events = b.machine.subscribe().1;
    while b.blocked() != "flashing" {
        events.recv().await.unwrap();
    }
    b.pico.rig.press(Press::Tap);
    let told = b.machine.act(Action::Solve).await.unwrap_err();
    assert_eq!(told.message, "The motor controller is getting its program.");
    s(5.0).await;
    assert_eq!(b.pico.counts().0, 1);
    assert!(b.machine.snapshot().run.is_none(), "the press is forgotten");
}

#[tokio::test(start_paused = true)]
async fn it_waits_for_the_end_of_a_run_a_race_and_a_duel() {
    let folder = settled();
    let b = Bench::start(folder.path(), Pico::new(Flash::Old(PROTOCOL_VERSION))).await;
    b.load().await;
    b.machine.act(Action::Turns { text: "R U R' U' ".repeat(6) }).await.unwrap();
    assert_eq!(b.flasher.flash().await.unwrap_err().code, "busy");
    while b.machine.snapshot().run.is_some() {
        s(0.1).await;
    }
    assert_eq!(b.pico.counts(), (0, 0));

    b.races.race(RaceStart { level: RaceLevel::Easy, two_cubes: false }).await.unwrap();
    while b.races.now().now.is_some_and(|r| r.phase != twist_api::RacePhase::Ready) {
        s(0.1).await;
    }
    // The lid is open and nothing runs, but the person is solving.
    b.pico.rig.open();
    s(900.0).await;
    let race = b.races.now().now.is_some();
    assert_eq!((race, b.pico.counts()), (true, (0, 0)));
    assert_eq!(b.flasher.flash().await.unwrap_err().code, "busy");
    b.races.begin_anew();
    b.pico.rig.close();
    s(2.0).await;

    b.load().await;
    let players = Some(["Ann".into(), "Bo".into()]);
    b.duels.begin(DuelStart { players }).await.unwrap();
    s(5.0).await;
    b.pico.rig.open();
    s(900.0).await;
    assert!(b.duels.now().is_some());
    assert_eq!(b.pico.counts(), (0, 0));
    b.duels.leave();
    s(5.0).await;
    assert_eq!(b.pico.counts(), (1, 0));
}

#[test]
fn after_three_tries_it_gives_up_also_through_restarts_until_somebody_asks() {
    let (folder, pico) = (folder(), Pico::new(Flash::Empty));
    pico.chip().broken = true;
    // Switched off and on after the first and the second try.
    for tries in 1..=2 {
        session(folder.path(), &pico, async |b| {
            while b.pico.counts().0 < tries {
                s(0.05).await;
            }
        });
        assert_eq!(pico.counts().0, tries);
    }
    for _ in 0..2 {
        let blocked = session(folder.path(), &pico, async |b| {
            s(600.0).await;
            b.blocked()
        });
        assert_eq!((pico.counts().0, blocked.as_str()), (3, "pico_refuses"));
    }
    session(folder.path(), &pico, async |b| {
        // The button tries again, and tells how it went.
        assert_eq!(b.flasher.flash().await.unwrap_err().code, "pico_refuses");
        assert!(pico.counts().0 >= 4);
        pico.chip().broken = false;
        assert_eq!(b.flasher.flash().await, Ok(()));
        assert!(b.has_new());
        s(1.0).await;
        assert_eq!(b.blocked(), "lid_open");
    });
}

/// The way back to the package before is an update as well, however short the time in between.
#[test]
fn a_program_that_is_taken_back_is_replaced_with_the_start_too() {
    let (folder, mut pico) = (settled(), Pico::new(Flash::New));
    pico.version = "g3";
    session(folder.path(), &pico, async |_| s(2.0).await);
    pico.version = NEW;
    pico.change(|c| c.flash = Flash::Old(PROTOCOL_VERSION));
    let writes = pico.counts().0;
    pico.rig.close();
    session(folder.path(), &pico, async |b| {
        s(1.0).await;
        assert_eq!(b.pico.counts().0, writes + 1);
    });
}

#[test]
fn a_new_version_gets_new_tries() {
    let (folder, mut pico) = (folder(), Pico::new(Flash::Empty));
    pico.chip().broken = true;
    session(folder.path(), &pico, async |_| s(60.0).await);
    assert_eq!(pico.counts().0, 3);
    pico.version = "g3";
    session(folder.path(), &pico, async |_| s(60.0).await);
    assert_eq!(pico.counts().0, 6);
}

#[tokio::test(start_paused = true)]
async fn unplugged_debug_wires_cost_no_tries_and_are_told_until_they_are_back() {
    let folder = folder();
    let pico = Pico::new(Flash::Empty);
    pico.chip().debug_wires = false;
    let b = Bench::start(folder.path(), pico.clone()).await;
    s(15.0).await;
    // It doesn't flicker while it keeps looking.
    for _ in 0..3000 {
        assert_eq!(b.blocked(), "pico_unreachable");
        s(0.1).await;
    }
    assert!((20..=100).contains(&pico.chip().looks), "{}", pico.chip().looks);
    pico.chip().debug_wires = true;
    s(12.0).await;
    assert_eq!(pico.counts().0, 1);
    assert!(b.has_new());
    assert_eq!(b.blocked(), "lid_open");
}

#[tokio::test(start_paused = true)]
async fn a_pico_that_speaks_but_has_no_debug_wires_is_told_apart() {
    let folder = folder();
    let pico = Pico::new(Flash::Old(PROTOCOL_VERSION + 1));
    pico.chip().debug_wires = false;
    let b = Bench::start(folder.path(), pico.clone()).await;
    s(5.0).await;
    assert_eq!(b.blocked(), "pico_wires");

    // One that works goes on working, and nobody is bothered.
    pico.change(|c| c.flash = Flash::Old(PROTOCOL_VERSION));
    pico.rig.link(false);
    s(1.0).await;
    pico.boot();
    b.load().await;
    s(30.0).await;
    assert_eq!(b.blocked(), "");
}

#[tokio::test(start_paused = true)]
async fn a_broken_serial_line_is_told_apart_from_a_missing_program() {
    let folder = folder();
    let pico = Pico::new(Flash::New);
    pico.change(|c| c.line = false);
    let b = Bench::start(folder.path(), pico.clone()).await;
    s(120.0).await;
    assert_eq!(b.blocked(), "pico_deaf");
    assert_eq!(pico.counts(), (0, 1), "the program was right, so it isn't written again");
    pico.change(|c| c.line = true);
    s(1.0).await;
    assert_eq!(b.blocked(), "lid_open");
}

#[tokio::test(start_paused = true)]
async fn without_openocd_the_page_says_so() {
    let folder = folder();
    let pico = Pico::new(Flash::Empty);
    pico.chip().installed = false;
    let b = Bench::start(folder.path(), pico.clone()).await;
    s(20.0).await;
    assert_eq!(b.blocked(), "no_openocd");
}

#[tokio::test(start_paused = true)]
async fn a_package_whose_version_is_wrong_does_not_flash_forever() {
    let folder = folder();
    let mut pico = Pico::new(Flash::New);
    pico.version = "g3";
    let b = Bench::start(folder.path(), pico.clone()).await;
    s(3600.0).await;
    assert_eq!(pico.counts().0, 0);
    assert!(pico.chip().looks <= 3, "{}", pico.chip().looks);
    b.pico.rig.close();
    s(1.0).await;
    b.load().await;
    assert_eq!(b.blocked(), "", "the machine works all the same");
}
