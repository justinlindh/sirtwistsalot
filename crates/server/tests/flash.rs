//! The Pi writes the Pico's program, with everything real but the chip: the processes, the files, the serial port,
//! the clock, and a power cut at any moment.

#[path = "../../pico/tests/bench/limit.rs"]
mod limit;
mod bench {
    pub mod wire;
}

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, LazyLock};
use std::thread;
use std::time::{Duration, Instant};

use bench::wire::{Cable, Pico, ms};
use rand::{Rng, SeedableRng, rngs::StdRng};
use twist_machine::brains::{RealPlanner, RealReader};
use twist_machine::fakes::MemoryStore;
use twist_machine::store::Store;
use twist_machine::{Machine, Parts};
use twist_server::cubes::Cubes;
use twist_server::duel::Duels;
use twist_server::flasher::tools::{OpenOcd, Tools, Written};
use twist_server::flasher::{Around, Flasher};
use twist_server::mats;
use twist_server::pico::SerialPico;
use twist_server::race::Races;
use twist_server::store::SqliteStore;
use twist_sim::cameras::MockCameras;

/// Does to a folder what `flash_pico` in `pico.cfg` does to the chip, in the same order. `deploy/test/flash.tcl`
/// checks that order in the real one.
const OPENOCD: &str = r#"
chip=$(dirname "$0")/chip
new=$(echo "$4" | cut -d ' ' -f 2)
echo $$ > "$chip/openocd"
[ -e "$chip/wires" ] || { echo "Error connecting DP: cannot read IDR" >&2; exit 1; }
echo "pico: reached" >&2
touch "$chip/held"
if cmp -s "$chip/start" "$new/pico-start.bin" && cmp -s "$chip/rest" "$new/pico-rest.bin"; then
    echo "pico: right already" >&2
else
    echo "pico: writing" >&2
    rm -f "$chip/start"
    sleep 0.05
    : > "$chip/rest"
    for part in 0 1 2 3 4 5 6 7 8 9; do
        dd if="$new/pico-rest.bin" bs=1000 skip=$part count=1 2> /dev/null >> "$chip/rest"
        sleep 0.03
    done
    cp "$new/pico-start.bin" "$chip/start.half" && mv "$chip/start.half" "$chip/start"
    sleep 0.03
    echo "pico: written" >&2
fi
rm -f "$chip/held"
"#;

/// The chip's flash, the package's folder and the data of the Pi. All of it outlasts a power cut.
struct Disk(tempfile::TempDir);

impl Disk {
    fn new() -> Self {
        let disk = Disk(tempfile::tempdir().unwrap());
        for folder in ["chip", "package", "data"] {
            fs::create_dir(disk.path(folder)).unwrap();
        }
        fs::write(disk.path("chip/wires"), "").unwrap();
        fs::write(disk.path("openocd"), OPENOCD).unwrap();
        disk.install("g2");
        disk
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    /// The program is its version, over and over.
    fn install(&self, version: &str) {
        let rest: String = version.chars().cycle().take(10_000).collect();
        fs::write(self.path("package/pico.version"), version).unwrap();
        fs::write(self.path("package/pico-start.bin"), "s".repeat(512)).unwrap();
        fs::write(self.path("package/pico-rest.bin"), rest).unwrap();
    }

    /// What the chip's boot program finds.
    fn program(&self) -> Option<String> {
        if self.path("chip/held").exists() || !self.path("chip/start").exists() {
            return None;
        }
        let rest = fs::read_to_string(self.path("chip/rest")).unwrap();
        assert_eq!(rest.len(), 10_000, "the Pico runs half a program");
        Some(rest[..2].to_owned())
    }

    fn kill_openocd(&self) {
        let id = fs::read_to_string(self.path("chip/openocd")).unwrap_or_default();
        // By now another program may have that number.
        let runs = fs::read_to_string(format!("/proc/{}/cmdline", id.trim())).unwrap_or_default();
        if runs.contains(&*self.path("openocd").to_string_lossy()) {
            let _ = Command::new("kill").arg("-9").arg(id.trim()).status();
        }
        let _ = fs::remove_file(self.path("chip/held"));
    }
}

/// OpenOCD over the pretend wires, and the RUN pin.
struct Wires {
    openocd: OpenOcd,
    cable: Arc<Cable>,
    disk: Arc<Disk>,
}

impl Tools for Wires {
    fn version(&self) -> Option<String> {
        self.openocd.version()
    }

    fn reset(&self) -> Result<(), String> {
        *self.cable.restart.lock().unwrap() = Some(self.disk.program());
        Ok(())
    }

    fn write(&self, begins: &(dyn Fn() + Sync)) -> Written {
        *self.cable.restart.lock().unwrap() = Some(None);
        let written = self.openocd.write(begins);
        *self.cable.restart.lock().unwrap() = Some(self.disk.program());
        written
    }
}

static PLANNER: LazyLock<Arc<RealPlanner>> =
    LazyLock::new(|| Arc::new(RealPlanner::load(Path::new(env!("CARGO_TARGET_TMPDIR"))).unwrap()));

/// Both computers get power, and lose it again after `act`.
fn powered<T>(disk: &Arc<Disk>, act: impl AsyncFnOnce(&Machine, &Pico, &Flasher) -> T) -> T {
    let planner = PLANNER.clone();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let result = runtime.block_on(async {
        let pico = Pico::new();
        *pico.cable.restart.lock().unwrap() = Some(disk.program());
        let store = Arc::new(SqliteStore::open(&disk.path("data"), "test").unwrap());
        store.save_calibration(MemoryStore::calibrated().memory().calibration.as_ref().unwrap(), 1).unwrap();
        let machine = Machine::start(Parts {
            link: SerialPico::start(pico.path()),
            cameras: Arc::new(MockCameras::with_seed(pico.world.clone(), 5)),
            planner,
            reader: Arc::new(RealReader),
            store: store.clone(),
            clock: Arc::new(|| 0),
        })
        .unwrap();
        let mats = mats::start(Vec::new(), mats::keep_in(store.clone()), Arc::new(|| 0));
        let cubes = Cubes::start(Vec::new(), machine.clone(), store.clone());
        let tools = Wires {
            openocd: OpenOcd {
                command: vec!["sh".into(), disk.path("openocd").display().to_string()],
                folder: disk.path("package"),
            },
            cable: pico.cable.clone(),
            disk: disk.clone(),
        };
        let around = Around {
            machine: machine.clone(),
            races: Races::start(machine.clone(), store.clone()),
            duels: Duels::start(machine.clone(), store.clone(), cubes, mats),
            store,
        };
        let flasher = Flasher::start(around, Arc::new(tools)).unwrap();
        act(&machine, &pico, &flasher).await
    });
    runtime.shutdown_background();
    disk.kill_openocd();
    result
}

/// How long it takes until the Pico runs this program and the machine can use it.
async fn runs(machine: &Machine, version: &str) -> Duration {
    let began = Instant::now();
    loop {
        let blocked = machine.snapshot().machine.blocked;
        let ready = blocked
            .is_none_or(|p| ["lid_open", "needs_lid", "off_briefly", "still_looking"].contains(&&*p.code));
        if ready && machine.health().firmware.as_deref() == Some(version) {
            return began.elapsed();
        }
        assert!(began.elapsed() < Duration::from_secs(40), "{:?}", machine.snapshot().machine.blocked);
        ms(10).await;
    }
}

#[test]
fn an_empty_pico_works_after_seconds_and_gets_every_update() {
    let disk = Arc::new(Disk::new());
    for (version, most) in [("g2", 15), ("g2", 3), ("g3", 5)] {
        disk.install(version);
        let took = powered(&disk, async |machine, _, _| runs(machine, version).await);
        println!("{version}: {took:?}");
        assert!(took < Duration::from_secs(most));
    }
}

#[test]
fn a_power_cut_in_the_middle_of_writing_never_leaves_half_a_program() {
    let seed = 7;
    println!("seed {seed}");
    let mut rng = StdRng::seed_from_u64(seed);
    let disk = Arc::new(Disk::new());
    let mut cut = 0;
    for round in 0..8 {
        disk.install(if round % 2 == 0 { "g2" } else { "g3" });
        // Longer than the whole write takes.
        let after = Duration::from_millis(rng.random_range(0..700));
        let begun = disk.path("chip/openocd");
        let _ = fs::remove_file(&begun);
        powered(&disk, async |_, _, _| {
            let waited = Instant::now();
            while !begun.exists() {
                ms(5).await;
            }
            assert!(waited.elapsed() < Duration::from_secs(15), "{:?}", waited.elapsed());
            ms(after.as_millis() as u64).await;
        });
        let left = disk.program();
        println!("cut off after {after:?}, left {left:?}");
        cut += u32::from(left.is_none());
        let version = if round % 2 == 0 { "g2" } else { "g3" };
        let took = powered(&disk, async |machine, _, _| runs(machine, version).await);
        assert!(took < Duration::from_secs(5), "{took:?}");
        assert_eq!(disk.program().as_deref(), Some(version));
    }
    assert!(cut >= 2, "only {cut} cuts hit a write");
}

#[test]
fn the_debug_plug_is_out_and_goes_in_later() {
    let disk = Arc::new(Disk::new());
    fs::remove_file(disk.path("chip/wires")).unwrap();
    powered(&disk, async |machine, _, flasher| {
        while machine.snapshot().machine.blocked.is_none_or(|p| p.code != "pico_unreachable") {
            ms(20).await;
        }
        assert_eq!(flasher.flash().await.unwrap_err().code, "pico_unreachable");
        fs::write(disk.path("chip/wires"), "").unwrap();
        assert_eq!(flasher.flash().await, Ok(()));
        runs(machine, "g2").await;
    });
}

/// Every order waits, and none is lost.
#[test]
fn a_restart_asked_for_while_it_writes_comes_afterwards() {
    use twist_api::Problem;
    use twist_server::system::{Control, Order};

    struct Count(AtomicBool);
    impl Control for Count {
        fn order(&self, _: Order) -> Result<(), Problem> {
            self.0.store(true, Relaxed);
            Ok(())
        }
    }

    let disk = Arc::new(Disk::new());
    powered(&disk, async |machine, _, flasher| {
        while machine.snapshot().machine.blocked.is_none_or(|p| p.code != "flashing") {
            ms(5).await;
        }
        ms(100).await;
        let given = Arc::new(Count(AtomicBool::new(false)));
        let control = flasher.clone().along_with(given.clone());
        let order = thread::spawn(move || control.order(Order::Restart));
        ms(50).await;
        assert!(!given.0.load(Relaxed));
        runs(machine, "g2").await;
        ms(200).await;
        assert!(given.0.load(Relaxed));
        order.join().unwrap().unwrap();
    });
}
