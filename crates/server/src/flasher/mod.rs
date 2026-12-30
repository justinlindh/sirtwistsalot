//! Sees to it that the Pico has the program that came with this version, so that nobody needs to know it has one.

pub mod tools;

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{Instant, sleep, timeout};
use twist_api::{DuelPhase, Problem, RacePhase};
use twist_machine::problem::{self, problem};
use twist_machine::{Machine, Snapshot};

use crate::duel::Duels;
use crate::race::Races;
use crate::store::SqliteStore;
use crate::system::{Control, Order};
use tools::{Tools, Written};

const EVERY: Duration = Duration::from_millis(250);
/// A Pico that says nothing for this long is in trouble. It starts in much less.
const SILENT: Duration = Duration::from_secs(5);
/// How long a Pico that was just restarted may take until it's heard.
const STARTS: Duration = Duration::from_secs(3);
/// A write was cut off, so there is nothing to wait for but a Pico that was quicker than thought.
const BROKEN: Duration = Duration::from_millis(1500);
/// Tries for one version, until somebody asks for another one.
const TRIES: u32 = 3;
/// A new version may still be written this long after the program's start, while people wait for that anyway.
const STARTING: Duration = Duration::from_secs(30);
/// The motors go off by themselves, after a self-test for example.
const MOTORS_OFF: Duration = Duration::from_millis(1500);

/// Until the next try after one that failed, after one that didn't reach the Pico, and after one that didn't
/// reach a Pico whose program still works.
const AFTER_FAILURE: Duration = Duration::from_secs(2);
const AFTER_NOTHING: Duration = Duration::from_secs(10);
const NO_HURRY: Duration = Duration::from_secs(600);

/// Where the store keeps the record.
const KEY: &str = "pico_program";

/// Outlasts a restart.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Record {
    /// The program that the tries were for.
    version: String,
    /// Writes that began, and after which the Pico didn't say that it runs this program.
    tries: u32,
    /// The last of them didn't come to a good end, so the Pico may have no whole program.
    broken: bool,
    /// The program that came with this version when the Pico last ran the right one.
    ran: String,
}

/// What the serial line says about the Pico's program.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pico {
    /// It's too early to tell.
    Unclear,
    Right,
    /// Another program, with which the machine works.
    Other,
    /// Another program, with which nothing works.
    Foreign,
    Silent,
}

/// Everything that must be at rest while the program is written.
pub struct Around {
    pub machine: Machine,
    pub races: Races,
    pub duels: Duels,
    pub store: Arc<SqliteStore>,
}

type Reply = oneshot::Sender<Result<(), Problem>>;

/// Ways to the one that looks after the Pico's program.
#[derive(Clone)]
pub struct Flasher {
    inbox: mpsc::UnboundedSender<Reply>,
    writing: watch::Receiver<bool>,
}

impl Flasher {
    /// Goes on for as long as the program runs. `None` if no program came with this version.
    pub fn start(around: Around, tools: Arc<dyn Tools>) -> Option<Self> {
        let version = tools.version()?;
        let (inbox, asks) = mpsc::unbounded_channel();
        let (tell, writing) = watch::channel(false);
        let mut record: Record = around.store.remembered(KEY).unwrap_or_default();
        if record.version != version {
            // An update, or the way back from one. The tries for another program say nothing about this one, but a
            // broken Pico stays broken.
            record = Record { version: version.clone(), broken: record.broken, ..Record::default() };
        }
        let keeper = Keeper {
            around,
            tools,
            version,
            record,
            writing: tell,
            began: Instant::now(),
            greetings: 0,
            heard: false,
            missed: None,
            was_reset: false,
            not_before: Instant::now(),
            told: None,
        };
        tokio::spawn(keeper.look_after(asks));
        Some(Flasher { inbox, writing })
    }

    /// Writes the program now, however often that has failed. Answers once the Pico runs it.
    pub async fn flash(&self) -> Result<(), Problem> {
        let (reply, answer) = oneshot::channel();
        let _ = self.inbox.send(reply);
        answer.await.unwrap_or_else(|_| Err(problem::internal()))
    }

    /// Orders for the whole computer that know of this.
    pub fn along_with(self, control: Arc<dyn Control>) -> Arc<dyn Control> {
        Arc::new(Orders { flasher: self, control })
    }
}

struct Orders {
    flasher: Flasher,
    control: Arc<dyn Control>,
}

impl Control for Orders {
    fn order(&self, order: Order) -> Result<(), Problem> {
        if order == Order::Flash {
            let (reply, answer) = oneshot::channel();
            let _ = self.flasher.inbox.send(reply);
            return answer.blocking_recv().unwrap_or_else(|_| Err(problem::internal()));
        }
        // A restart in the middle would only mean that all of it has to be done again.
        while *self.flasher.writing.borrow() {
            thread::sleep(Duration::from_millis(50));
        }
        self.control.order(order)
    }
}

/// What to tell somebody who waits for the program to be written.
pub fn judge(written: &Written) -> Result<(), Problem> {
    match written {
        Written::Done | Written::Already => Ok(()),
        Written::Unreachable => Err(problem::pico_unreachable()),
        Written::Failed => Err(problem::pico_refuses()),
        Written::NoTool => Err(problem::no_openocd()),
    }
}

pub fn no_program() -> Problem {
    problem(
        "no_firmware",
        "This version comes without a program for the Pico.",
        "Install the complete package, then try again.",
    )
}

struct Keeper {
    around: Around,
    tools: Arc<dyn Tools>,
    version: String,
    record: Record,
    writing: watch::Sender<bool>,
    began: Instant,
    /// How many greetings have been noticed.
    greetings: u32,
    /// The Pico has said which program it runs since the link came up.
    heard: bool,
    /// Since when it should have.
    missed: Option<Instant>,
    /// It was restarted since it was last heard.
    was_reset: bool,
    not_before: Instant,
    /// The trouble that the page tells of.
    told: Option<Problem>,
}

impl Keeper {
    async fn look_after(mut self, mut asks: mpsc::UnboundedReceiver<Reply>) {
        tracing::info!("The program for the Pico that came with this version is {}.", self.version);
        loop {
            tokio::select! {
                ask = asks.recv() => {
                    let Some(reply) = ask else { return };
                    self.record.tries = 0;
                    let _ = reply.send(self.write(Pico::Unclear).await);
                }
                () = sleep(EVERY) => self.look().await,
            }
        }
    }

    async fn look(&mut self) {
        let pico = self.recognize();
        match pico {
            Pico::Unclear => return,
            Pico::Right => return self.all_is_well().await,
            Pico::Silent if !self.was_reset && !self.record.broken => return self.reset().await,
            Pico::Other if !self.may_replace() => return,
            Pico::Other | Pico::Foreign | Pico::Silent => {}
        }
        if self.record.tries >= TRIES {
            self.explain(Some(problem::pico_refuses())).await;
        } else if Instant::now() >= self.not_before {
            // Something goes on, or a write went wrong. Either way the next look decides.
            let _ = self.write(pico).await;
        }
    }

    fn recognize(&mut self) -> Pico {
        let up = self.around.machine.snapshot().machine.link_up;
        let health = self.around.machine.health();
        self.heard &= up;
        if health.greetings != self.greetings {
            (self.greetings, self.heard) = (health.greetings, true);
        }
        if !(up && self.heard) {
            let patience = if self.record.broken { BROKEN } else { SILENT };
            let missed = *self.missed.get_or_insert_with(Instant::now);
            return if missed.elapsed() >= patience { Pico::Silent } else { Pico::Unclear };
        }
        (self.missed, self.was_reset) = (None, false);
        if !health.firmware_matches {
            Pico::Foreign
        } else if health.firmware.as_ref() == Some(&self.version) {
            Pico::Right
        } else {
            Pico::Other
        }
    }

    /// Whether this is a good moment to replace a program that works.
    fn may_replace(&self) -> bool {
        let now = self.around.machine.snapshot();
        // Somebody is trying it out.
        let own = self.around.machine.health().firmware.is_some_and(|v| v.ends_with(" development"));
        let just_updated = self.record.ran != self.version && self.began.elapsed() < STARTING;
        // The lights go off a while after the last hand was inside.
        let left_open = !now.machine.inputs.loop_closed && !now.machine.lights_on;
        !own && (just_updated || left_open)
    }

    async fn all_is_well(&mut self) {
        let well =
            Record { version: self.version.clone(), tries: 0, broken: false, ran: self.version.clone() };
        if self.record != well {
            self.record = well;
            keep(&self.around.store, &self.record);
        }
        self.explain(None).await;
    }

    /// The cheapest cure comes first.
    async fn reset(&mut self) {
        self.was_reset = true;
        tracing::warn!("The Pico says nothing. Restarting it over its RUN pin.");
        let tools = self.tools.clone();
        match tokio::task::spawn_blocking(move || tools.reset()).await {
            Ok(Ok(())) => self.missed = Instant::now().checked_sub(SILENT - STARTS),
            Ok(Err(e)) => tracing::warn!("The Pico's RUN pin can't be used: {e}"),
            Err(e) => tracing::error!("{e}"),
        }
    }

    async fn write(&mut self, pico: Pico) -> Result<(), Problem> {
        if !at_rest(&self.around) {
            return Err(problem::busy());
        }
        // While it keeps looking for a Pico that can't be reached, the page goes on saying so.
        let by_hand = pico == Pico::Unclear;
        let why = self.told.clone().filter(|_| !by_hand).unwrap_or_else(problem::flashing);
        self.around.machine.hold(why).await?;
        let motors = async {
            while self.around.machine.snapshot().machine.motors_on {
                sleep(Duration::from_millis(20)).await;
            }
        };
        let _ = timeout(MOTORS_OFF, motors).await;
        self.writing.send_replace(true);
        let result = self.write_and_wait(pico).await;
        self.writing.send_replace(false);
        self.explain(result.clone().err()).await;
        self.around.machine.release().await;
        result
    }

    async fn write_and_wait(&mut self, pico: Pico) -> Result<(), Problem> {
        let mut written = self.run_openocd().await;
        if written == Written::Unreachable {
            // The first pulses on the wires can be too fast.
            written = self.run_openocd().await;
        }
        // OpenOCD restarts it.
        (self.was_reset, self.missed) = (true, None);
        let wait = match &written {
            Written::Unreachable | Written::NoTool if pico == Pico::Other => NO_HURRY,
            Written::Unreachable | Written::NoTool => AFTER_NOTHING,
            _ => AFTER_FAILURE,
        };
        self.not_before = Instant::now() + wait;
        if written == Written::Unreachable && matches!(pico, Pico::Other | Pico::Foreign) {
            return Err(problem::pico_wires());
        }
        judge(&written)?;
        let heard = self.greeting().await;
        if heard.as_ref() == Some(&self.version) {
            tracing::info!("The Pico runs program {} now.", self.version);
            self.all_is_well().await;
            return Ok(());
        }
        if written == Written::Already && heard.is_some() {
            // It runs another program than the one that was just compared, so writing it doesn't help.
            self.record.tries += 1;
        }
        self.record.broken = false;
        if heard.is_some() {
            keep(&self.around.store, &self.record);
            return Err(problem::pico_refuses());
        }
        // The program is there, so another write would change nothing.
        self.record.tries = 0;
        keep(&self.around.store, &self.record);
        self.not_before = Instant::now() + AFTER_NOTHING;
        Err(problem::pico_deaf())
    }

    async fn run_openocd(&mut self) -> Written {
        let mut begun = self.record.clone();
        (begun.tries, begun.broken) = (begun.tries + 1, true);
        let (tools, store, record) = (self.tools.clone(), self.around.store.clone(), begun.clone());
        let (tell, begins) = watch::channel(false);
        let writing = tokio::task::spawn_blocking(move || {
            tools.write(&|| {
                // First of all, so that not even a power cut makes it try forever.
                keep(&store, &record);
                tell.send_replace(true);
            })
        });
        let written = writing.await.unwrap_or(Written::Failed);
        if *begins.borrow() {
            self.record = begun;
        }
        match &written {
            Written::Failed => {
                tracing::error!("The Pico didn't take its program, try {}.", self.record.tries)
            }
            other => tracing::debug!("OpenOCD: {other:?}"),
        }
        written
    }

    /// The version of the program that says hello after the restart.
    async fn greeting(&mut self) -> Option<String> {
        let machine = &self.around.machine;
        let before = self.greetings;
        let hello = async {
            loop {
                let health = machine.health();
                if health.greetings != before && machine.snapshot().machine.link_up {
                    return health.firmware;
                }
                sleep(Duration::from_millis(50)).await;
            }
        };
        timeout(STARTS, hello).await.ok().flatten()
    }

    /// The page says why nothing works, and the log says each trouble once.
    async fn explain(&mut self, why: Option<Problem>) {
        if self.told == why {
            return;
        }
        if let Some(p) = &why {
            tracing::warn!("{} {}", p.message, p.fix.as_deref().unwrap_or_default());
        }
        self.told = why.clone();
        self.around.machine.explain_pico(why).await;
    }
}

/// Losing the record costs a few tries at most.
fn keep(store: &SqliteStore, record: &Record) {
    if let Err(e) = store.remember(KEY, record) {
        tracing::error!("what is known of the Pico's program can't be stored: {e:?}");
    }
}

/// Puppet is a run as well.
fn at_rest(around: &Around) -> bool {
    let Snapshot { run, calibration, .. } = around.machine.snapshot();
    let race = around.races.now().now.is_some_and(|race| race.phase != RacePhase::Done);
    let duel = around.duels.now().is_some_and(|duel| duel.phase.is_some_and(|p| p != DuelPhase::Done));
    run.is_none() && calibration.active.is_none() && !race && !duel
}
