//! Puts everything together and runs it until somebody asks it to end.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::{Args, ValueEnum};
use tokio::net::TcpListener;
use tokio::sync::watch;
use twist_api::{CalibrationStep, Mode, Tips};
use twist_machine::brains::{RealPlanner, RealReader};
use twist_machine::calibration::{CalibrationData, PROVEN, STEPS};
use twist_machine::store::Store;
use twist_machine::{Machine, Parts, settings, wall_clock};
use twist_wifi::{Keeper, Times};

use crate::cubes::Cubes;
use crate::duel::Duels;
use crate::famous::Famous;
use crate::famous::updates::{self, Updates};
use crate::flasher::tools::OpenOcd;
use crate::flasher::{Around, Flasher};
use crate::hands::ClockId;
use crate::logs::Logs;
use crate::mats;
use crate::mock::{self, Mock};
use crate::race::Races;
use crate::receivers::{Receivers, Use};
use crate::screen::herald::Herald;
use crate::screen::socket::SocketPort;
use crate::screen::{About, gadgets};
use crate::storage::Storage;
use crate::store::SqliteStore;
use crate::system::{Control, NoControl, PiControl, SCREEN_PROGRAMS, Vitals, is_raspberry_pi, url};
use crate::time_of_day::TimeOfDay;
use crate::{App, clock, hands, real, router, solves, systemd};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Half {
    Real,
    Mock,
}

#[derive(Args, Debug)]
pub struct Options {
    /// Run without any hardware. The same as --motion mock --cameras mock --screen mock
    #[arg(long, conflicts_with_all = ["motion", "cameras", "screen"])]
    mock: bool,
    /// Where the Pico, motors, switches and buttons come from
    #[arg(long, value_enum, default_value = "real")]
    motion: Half,
    /// The serial port of the real Pico. By default the one on the Pi's pins 8 and 10
    #[arg(long, value_name = "PORT")]
    pico: Option<PathBuf>,
    /// Where the pictures come from
    #[arg(long, value_enum, default_value = "real")]
    cameras: Half,
    /// Which touchscreen to look for. The mock one is in the page's mock panel, so without any other mock
    /// it's always the real one. Either may be missing
    #[arg(long, value_enum, default_value = "real")]
    screen: Half,
    /// Whether to listen to the two jacks for speed mats: on, off, or auto, which is on in the machine only.
    /// A mock has its own mat besides
    #[arg(long, value_name = "auto|on|off", default_value = "auto", value_parser = Use::parse)]
    mats: Use,
    /// Another serial port with a speed mat, such as a USB adapter. Give it again for a second one
    #[arg(long, value_name = "PORT")]
    mat: Vec<PathBuf>,
    /// Whether to look for real smart cubes over Bluetooth: on, off, or auto, which is on in the machine
    /// only. A mock has its own besides
    #[arg(long, value_name = "auto|on|off", default_value = "auto", value_parser = Use::parse)]
    smart_cubes: Use,
    /// How many times faster than real time the mock machine runs
    #[arg(long, default_value_t = 1.0, value_parser = speed)]
    mock_speed: f32,
    /// Address and port of the web page. By default 0.0.0.0:80, or 127.0.0.1:8080 with a mock
    #[arg(long)]
    listen: Option<SocketAddr>,
    /// Folder for the database and pictures. By default /var/lib/sirtwist, or ./data with a mock
    #[arg(long)]
    data: Option<PathBuf>,
    /// Folder for the solver's tables. By default the folder "tables" with the other data
    #[arg(long)]
    tables: Option<PathBuf>,
    /// Fetch new famous solves about once a day: on, off, or auto, which is on unless something is a mock
    #[arg(long, default_value = "auto")]
    famous_updates: String,
    /// Let the System page restart and shut down this Raspberry Pi, even with a mock
    #[arg(long)]
    control_pi: bool,
}

fn speed(text: &str) -> Result<f32, String> {
    let n: f32 = text.parse().map_err(|_| "not a number".to_string())?;
    if (0.1..=50.0).contains(&n) { Ok(n) } else { Err("use 0.1 to 50".into()) }
}

impl Options {
    fn halves(&self) -> (Half, Half) {
        if self.mock { (Half::Mock, Half::Mock) } else { (self.motion, self.cameras) }
    }
}

/// On the first start with a mock, the guided steps for its half count as done, so that it can be
/// used at once. A real half always starts uncalibrated.
pub(crate) fn set_up_mock(store: &dyn Store, mock: &Mock, motion: Half, cameras: Half) -> anyhow::Result<()> {
    let saved = store.load()?;
    if saved.calibration.is_some() {
        return Ok(());
    }
    let at = wall_clock()();
    let mut data = CalibrationData::default();
    if cameras == Half::Mock {
        data.vision = mock.vision.clone();
        (data.focus, data.white_balance) = (mock.focus, mock.white_balance);
    }
    if motion == Half::Mock {
        // As the mock machine comes.
        data.tips = Some(Tips::Claw);
    }
    for step in STEPS {
        let of_cameras = matches!(step, CalibrationStep::Cameras | CalibrationStep::Colors);
        if (if of_cameras { cameras } else { motion }) == Half::Mock {
            for tips in Tips::ALL {
                data.finish(step, tips, at, "Set up for the mock machine.".into());
                data.set_mut(tips).good_runs = PROVEN;
            }
        }
    }
    if saved.settings.is_none() && data.may_run(Tips::Claw) {
        let mut first = settings::defaults();
        first.values.insert("motion.profile".into(), "Careful".into());
        store.save_settings(&first, at, &[])?;
    }
    Ok(store.save_calibration(&data, at)?)
}

pub async fn serve(options: Options, logs: Logs) -> anyhow::Result<()> {
    let (motion, cameras) = options.halves();
    let any_mock = motion == Half::Mock || cameras == Half::Mock;
    let mock_screen = options.mock || (any_mock && options.screen == Half::Mock);
    let mock = any_mock.then(|| mock::start(options.mock_speed)).transpose()?;
    let mock_screen = mock.as_ref().filter(|_| mock_screen).map(|m| Arc::new(SocketPort::of(m.pi.clone())));
    // First of all, so that the screen shows how the rest goes on.
    let port = mock_screen.clone().map_or_else(real::screen, |port| port);
    let mut herald = Some(Herald::start(port));
    let result = run(options, logs, mock, mock_screen, &mut herald).await;
    if let (Err(_), Some(herald)) = (&result, herald) {
        herald.fail().await;
    }
    result
}

/// Takes the herald once everything is there.
async fn run(
    options: Options,
    logs: Logs,
    mock: Option<Mock>,
    mock_screen: Option<Arc<SocketPort>>,
    herald: &mut Option<Herald>,
) -> anyhow::Result<()> {
    let (motion, cameras) = options.halves();
    let any_mock = mock.is_some();
    let data = options.data.unwrap_or_else(|| if any_mock { "data" } else { "/var/lib/sirtwist" }.into());
    let listen = options.listen.unwrap_or_else(|| {
        if any_mock { SocketAddr::from(([127, 0, 0, 1], 8080)) } else { SocketAddr::from(([0, 0, 0, 0], 80)) }
    });

    let link = match &mock {
        Some(m) if motion == Half::Mock => m.link.clone(),
        _ => real::link(options.pico),
    };
    let source = match &mock {
        Some(m) if cameras == Half::Mock => m.cameras.clone(),
        _ => real::cameras(&data),
    };

    let in_machine = is_raspberry_pi();
    let mut ports = if options.mats.is_on(in_machine) { real::mats() } else { Vec::new() };
    ports.extend(options.mat);
    let receivers = Receivers::new(ports, options.smart_cubes.is_on(in_machine).then(real::radio));

    let word = |half| if half == Half::Mock { "mock" } else { "real" };
    let store = SqliteStore::open(&data, &format!("{} motors and {} cameras", word(motion), word(cameras)))?;
    let storage = Storage::here();
    let notice = storage.notice(store.load()?.notice);
    let store = Arc::new(store.with_notice(notice));
    logs.keep_in(&data);
    let clock = clock::going_on_from(store.latest_time()?);
    if let Some(m) = &mock {
        set_up_mock(&*store, m, motion, cameras)?;
    }
    tracing::info!("Loading the solver. The first time takes longer.");
    if let Some(herald) = &herald {
        herald.say("Loading the solver.");
    }
    let tables = options.tables.unwrap_or_else(|| data.join("tables"));
    let spare = data.join("tables");
    let planner = tokio::task::spawn_blocking(move || {
        RealPlanner::load(&tables).or_else(|e| {
            // The tables that came with the program can't be written there if they are damaged.
            tracing::warn!("the solver's tables in {} can't be used: {e}", tables.display());
            RealPlanner::load(&spare)
        })
    });
    let planner = planner.await??;
    let machine = Machine::start(Parts {
        link,
        cameras: source,
        planner: Arc::new(planner),
        reader: Arc::new(RealReader),
        store: store.clone(),
        clock: clock.clone(),
    })?;
    hands::follow(machine.clone(), store.clone());
    let updates = Updates::read(&options.famous_updates, any_mock);
    let own = machine.clone();
    let famous = Famous::open(store.clone(), Arc::new(move || own.now()), updates.lists())?;
    if updates == Updates::On {
        tokio::spawn(updates::follow(famous.clone()));
    }

    let radios = receivers.radios(mock.as_ref().map(|m| m.radio.clone()));
    let cubes = Cubes::start(radios, machine.clone(), store.clone());

    let jacks = receivers.jacks(mock.as_ref().map(|m| m.mat.clone()));
    let races = Races::start(machine.clone(), store.clone());
    let heard = cubes.events();
    let mats = mats::start(jacks, mats::keep_in(store.clone()), clock);
    races.listen_to_mats(mats.clone());
    let duels = Duels::start(machine.clone(), store.clone(), cubes.clone(), mats.clone());
    let (to_race, to_duel) = (races.cubes_clock(), duels.clone());
    let (clocks, solving) = solves::follow(&cubes, store.clone(), move |address, clock| {
        to_race(address, clock);
        to_duel.clock(ClockId::Cube(address), clock);
    });
    let gadgets = gadgets::follow(mats.clone(), heard, solving);

    // Any mock half means that this may be somebody's own computer, unless told otherwise.
    let pi = PiControl::here().filter(|_| !any_mock || options.control_pi);
    let wifi = match (&pi, &mock) {
        (Some(pi), _) => Some(Keeper::start(real::wifi(pi), Times::default())),
        (None, Some(mock)) => Some(Keeper::start(mock.wifi.clone(), Times::quick())),
        (None, None) => None,
    };
    let own_pi = pi.is_some();
    let mut control: Arc<dyn Control> = match pi {
        Some(pi) => Arc::new(pi),
        None => Arc::new(NoControl),
    };
    if own_pi && motion == Half::Real {
        let around = Around {
            machine: machine.clone(),
            races: races.clone(),
            duels: duels.clone(),
            store: store.clone(),
        };
        match Flasher::start(around, Arc::new(OpenOcd::here())) {
            Some(flasher) => control = flasher.along_with(control),
            None => tracing::warn!("This version comes without a program for the Pico."),
        }
    }
    let listener = TcpListener::bind(listen).await.map_err(|e| {
        anyhow::anyhow!("can't listen on {listen}: {e}. Choose another address with --listen")
    })?;
    let vitals = Vitals::start();
    // The clock of somebody's own computer is right.
    let time_of_day = TimeOfDay::start(any_mock && !options.control_pi);
    let url = url(listener.local_addr()?);
    let about = About {
        time_of_day: Arc::new(move || time_of_day.now()),
        gadgets,
        famous: famous.clone(),
        races: races.clone(),
        clocks: clocks.clone(),
        cubes: cubes.clone(),
        duels: duels.clone(),
        wifi: wifi.clone(),
        vitals,
        data: data.clone(),
        version: env!("CARGO_PKG_VERSION").into(),
        url: url.clone(),
        mock: any_mock,
        programs: mock_screen.is_none().then(|| SCREEN_PROGRAMS.into()),
    };
    let (control, screen) = match herald.take() {
        Some(h) => (h.announcing(control), h.hand_over(machine.clone(), store.clone(), about)),
        None => (control, watch::channel(None).1),
    };
    // A real half goes on, whatever the mock's switch does.
    let pi_of_mock = mock.as_ref().filter(|_| motion == Half::Mock).map(|m| m.pi.clone());
    let app = App {
        screen,
        races,
        duels,
        mats,
        clocks,
        machine: machine.clone(),
        store,
        famous,
        logs,
        mode: Mode {
            mock_motion: motion == Half::Mock,
            mock_cameras: cameras == Half::Mock,
            mock_screen: mock_screen.is_some(),
            mock_smart_cubes: any_mock,
            version: env!("CARGO_PKG_VERSION").into(),
        },
        control,
        vitals,
        storage,
        data,
        panel: mock.map(|m| m.panel),
        wifi,
        url,
        mock_screen,
        cubes: cubes.clone(),
        receivers,
    };
    tracing::info!("Open http://{} in a browser.", listener.local_addr()?);
    if let Some(pi) = pi_of_mock {
        let store = app.store.clone();
        tokio::spawn(mock::live_by(pi, machine.clone(), store, app.races.clone(), app.duels.clone()));
    }
    let watched = machine.clone();
    systemd::ready(move || {
        let machine = watched.clone();
        // Only the machine's own task answers this, so a stuck one counts as dead.
        async move { machine.backup().await.is_ok() }
    });
    tokio::select! {
        ended = axum::serve(listener, router(Arc::new(app))) => ended?,
        () = asked_to_end() => tracing::info!("Ending."),
    }
    // Open pages would keep a patient shutdown waiting forever, so only the machine gets time.
    let tidy = async {
        tokio::join!(end_tidily(&machine), cubes.close());
        // If the page asked for this, the answer to it may still be on its way.
        tokio::time::sleep(Duration::from_millis(300)).await;
    };
    let _ = tokio::time::timeout(Duration::from_secs(5), tidy).await;
    Ok(())
}

/// Stops the machine, and waits until everything about it is on disk.
pub(crate) async fn end_tidily(machine: &Machine) {
    if machine.snapshot().run.is_some() {
        machine.stop().await;
        while machine.snapshot().run.is_some() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    machine.flush().await;
}

async fn asked_to_end() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
        }
        Err(_) => drop(tokio::signal::ctrl_c().await),
    }
}
