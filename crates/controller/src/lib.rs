//! The machine's safety rules, square tracking and ring colors. Runs on the Pico and in the mock.
//!
//! [`Controller`] is a plain state machine. It touches no pins, clocks or flash. Whatever wraps it, the
//! firmware or the mock, does this:
//!
//! 1. Calls [`Controller::update`] at once when an input changes, and at least every 0.5 ms. If the loop
//!    or FAULT was low for a moment since the last call, it passes that on, however short it was.
//! 2. Applies [`Controller::outputs`] after every call to any method, before anything else. When
//!    `motors_on` goes false it stops the STEP pulses too.
//! 3. Takes [`Controller::next_movement`] right after that, and starts it at once. The first one after the
//!    motors go on has to finish its pulses within 0.3 ms.
//! 4. Reports each movement's end, with [`Controller::movement_finished`] when all its time has passed, or
//!    with [`Controller::movement_cut`] when the motors went off before that. It calls `update` with fresh
//!    inputs just before, since the next movement may start right away.
//! 5. Writes [`Controller::next_save`] to flash and reports with [`Controller::saved`]. The motors are
//!    always off meanwhile, and stay off until the report. If the power goes in the middle of a write, what
//!    was there before has to be found at the next start. So it writes to two places in turn, and never
//!    erases the only good copy.
//! 6. Sends everything from [`Controller::next_event`] to the Pi.
//! 7. Feeds the hardware watchdog only after `update` has returned, never from an interrupt or a timer.
//!
//! All moments are microseconds on one clock that never goes back.
#![no_std]

use heapless::{Deque, String};
use twist_motion::{Drive, Limits, Movement, QUARTER_UNITS, Rate, UNITS_PER_STEP};
use twist_protocol::{
    Config, FromPico, LATEST_START_MS, LogLevel, MAX_STEPS, PROTOCOL_VERSION, Refusal, ResetReason, Speed,
    Status, ToPico,
};
use twist_types::{Activity, Face, Inputs, Press, Ring, SafetyState, Step, StopReason, Tips};

mod button;
mod nudge;
mod reset;
mod square;

use button::{Button, Times};
use nudge::{Allowance, NUDGE_ACCEL, NUDGE_HOLD_US, NUDGE_SETTLE_MS, NUDGE_SPEED, Nudge, Stage};
pub use reset::Traces;
pub use square::Saved;
use square::Square;

/// The motors may go on from this voltage up.
pub const START_MV: u32 = 22_000;
/// Below this the motor power counts as gone.
pub const STOP_MV: u32 = 19_500;
/// Below this the drivers have surely lost their phase. Above it they may still hold one.
const DRIVERS_RESET_MV: u32 = 5_000;
/// The loop must be open for this long until the drivers have surely lost it. 1 µF at 1 kΩ holds their RESET up for
/// up to 2 ms, and the loop input falls before that.
const LOOP_RESETS_US: u64 = 5_000;
/// The motor switch must have dropped the voltage by this long after the loop opens.
const STUCK_US: u64 = 5_000_000;
/// The drivers may report a fault for this long after the loop closes, while they wake.
const FAULT_WAKE_US: u64 = 1_000_000;
/// The FAULT line can fall slightly before the loop input does. The loop is the real reason then.
const REASON_US: u64 = 5_000;

const SILENT_US: u64 = 500_000;
/// After this long without the Pi, no program is running.
const PROGRAM_GONE_US: u64 = 2_000_000;

/// The motors hold still this long after a calibration move, and at most this long between two steps of a run.
const HOLD_US: u64 = 2_000_000;
/// Lets the current rise and the tips settle after the motors go on.
const SETTLE_AFTER_ALIGN_US: u32 = 2_000;
/// A movement this overdue will never end.
const OVERDUE_US: u64 = 2_000_000;

/// A press of Start or a `Go` allows jobs to begin until this long after it, or after the last of them. That is
/// longer than the longest rest between two rounds.
const ASKED_US: u64 = 15 * 60 * 1_000_000;

/// An open run ends by itself after this long without a step.
const FOLLOW_US: u64 = 30 * 1_000_000;

const STATUS_US: u64 = 50_000;
const BLINK_US: u64 = 250_000;
const MAX_LIGHTS_MS: u32 = 120_000;
const MAX_SETTLE_MS: u16 = 1_000;
/// For the overshoot and the return. Enough for all the slack that the tips can have.
const MAX_OVERSHOOT_DEG: f32 = 20.0;

/// The levels of the output pins. All false is safe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outputs {
    /// ENABLE is this, inverted.
    pub motors_on: bool,
    pub lights: bool,
    pub ring_red: bool,
    pub ring_green: bool,
    pub ring_blue: bool,
}

/// Rules S1 to S3: whether anything may move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gate {
    /// The loop is open.
    Open,
    /// The loop is closed, but power or a driver isn't ready.
    Waiting {
        since: u64,
    },
    Ready,
    Stopped {
        reason: StopReason,
        needs_lid: bool,
        at: u64,
        /// Something was moving.
        cut_short: bool,
    },
    SwitchStuck,
}

struct Run {
    id: u32,
    speed: Speed,
    steps: heapless::Vec<Step, MAX_STEPS>,
    /// Empty, or one for each step.
    starts_ms: heapless::Vec<u32, MAX_STEPS>,
    done: u16,
    /// Steps that are done and no longer in the list. Only an open run has any.
    dropped: u16,
    /// Since when an open run has nothing to do. `None` for any other run.
    open_since: Option<u64>,
    /// When the times of the steps begin to count: when the first one could begin, or that much earlier as it is
    /// late.
    began: Option<u64>,
    late_us: u64,
}

impl Run {
    fn new(id: u32, speed: Speed, steps: heapless::Vec<Step, MAX_STEPS>) -> Self {
        let starts_ms = heapless::Vec::new();
        Run { id, speed, steps, starts_ms, done: 0, dropped: 0, open_since: None, began: None, late_us: 0 }
    }

    /// The next step to begin, once nothing moves.
    fn next(&self) -> Option<Step> {
        self.steps.get(usize::from(self.done.checked_sub(self.dropped)?)).copied()
    }

    /// Nothing more will come.
    fn is_over(&self, now: u64) -> bool {
        let Some(since) = self.open_since else { return self.next().is_none() };
        let latest = self.began.is_some_and(|at| now - at >= u64::from(LATEST_START_MS) * 1000);
        latest || (self.next().is_none() && now - since >= FOLLOW_US)
    }

    /// Replaces what hasn't begun in an open run. `moving` tells if a step has begun that isn't done.
    fn replace(
        &mut self,
        from: u16,
        steps: heapless::Vec<Step, MAX_STEPS>,
        moving: bool,
    ) -> Result<(), Refusal> {
        let begun = self.done + u16::from(moving);
        if from < begun {
            return Err(Refusal::TooLate);
        }
        let waiting = self.steps.iter().skip(usize::from(begun.saturating_sub(self.dropped)));
        let keep = usize::from(from - begun);
        if waiting.clone().count() < keep {
            return Err(Refusal::BadStep);
        }
        let mut all: heapless::Vec<Step, MAX_STEPS> = waiting.take(keep).copied().collect();
        all.extend_from_slice(&steps).map_err(|_| Refusal::BadStep)?;
        (self.steps, self.dropped) = (all, begun);
        Ok(())
    }

    /// When the next step is due. `None` if nothing holds it up, or there is no other.
    fn waits_until(&self, now: u64) -> Option<u64> {
        let start = *self.starts_ms.get(usize::from(self.done))?;
        Some(self.began? + u64::from(start) * 1000).filter(|due| now < *due)
    }

    /// Leaves out the steps that haven't begun. `moving` tells if one has.
    fn cut(&mut self, moving: bool) {
        let keep = usize::from((self.done + u16::from(moving)).saturating_sub(self.dropped));
        self.steps.truncate(keep);
        self.starts_ms.truncate(keep);
        self.open_since = None;
    }
}

#[allow(clippy::large_enum_variant)] // There is no heap to box a run on.
enum Job {
    Run(Run),
    Jog {
        face: Face,
        microsteps: i32,
    },
    /// Nobody has asked for this one, so it gives way to everything.
    Nudge(Nudge),
}

struct Moving {
    movement: Movement,
    aligning: bool,
    /// Too short for the motor to lose its place, whatever happens.
    nudge: bool,
    /// The drivers lost their phase after this movement began.
    forgot: bool,
    /// They may have.
    in_doubt: bool,
    overdue_at: u64,
}

/// A run that was cut short, until the Pi is told.
struct Ended {
    run: u32,
    steps_done: u16,
    reason: StopReason,
    at: u64,
}

/// What the Pi hears of at once, instead of at the next regular status.
type Shown = (bool, bool, bool, SafetyState, Ring, bool, bool, bool, bool);

pub struct Controller {
    now: u64,
    inputs: Inputs,
    gate: Gate,
    /// When the loop opened. `None` while it's closed.
    open_since: Option<u64>,
    button: Button,
    /// When somebody last pressed Start or chose something, or when the last job after that ended. `None` since
    /// a stop.
    asked_at: Option<u64>,
    /// `None` for good once the loop has opened, something has stopped or somebody has asked for anything.
    nudges: Option<Allowance>,

    firmware: String<32>,
    reset: ResetReason,
    config: Option<Config>,
    /// The Pi speaks this version.
    greeted: bool,
    heard_at: u64,
    answered: Option<(u16, Result<(), Refusal>)>,
    /// The Pi went silent during this job.
    link_lost: bool,
    activity: Activity,

    square: Square,
    loaded: Option<Run>,
    job: Option<Job>,
    motors_on: bool,
    /// Also set while the motors are off again, until it's known how far they got.
    moving: Option<Moving>,
    /// Not yet handed over.
    next: Option<Movement>,
    hold_until: u64,
    ended: Option<Ended>,

    flash: Option<Saved>,
    saving: Option<Saved>,
    next_save: Option<Saved>,
    save_after: u64,

    lights_until: u64,
    ring: Ring,
    ring_since: u64,
    events: Deque<FromPico, 24>,
    shown: Option<Shown>,
    status_at: u64,
}

impl Controller {
    /// `saved` is what flash holds, or `None` if that is blank or damaged.
    pub fn new(now: u64, inputs: Inputs, saved: Option<Saved>, traces: Traces, firmware: &str) -> Self {
        let mut square = Square::new(saved);
        let reset = traces.reason();
        if reset == ResetReason::PowerUp {
            // The motor voltage can't tell this. It's back long before the Pico looks for the first time.
            square.drivers_forgot();
        }
        let mut controller = Controller {
            now,
            inputs,
            gate: Gate::Open,
            open_since: None,
            button: Button::new(now, inputs.start_pressed),
            asked_at: None,
            nudges: (reset == ResetReason::PowerUp).then(|| Allowance::new(now)),
            firmware: String::try_from(firmware).unwrap_or_default(),
            reset,
            config: None,
            greeted: false,
            heard_at: now,
            answered: None,
            link_lost: false,
            activity: Activity::Idle,
            square,
            loaded: None,
            job: None,
            motors_on: false,
            moving: None,
            next: None,
            hold_until: 0,
            ended: None,
            flash: saved,
            saving: None,
            next_save: None,
            save_after: 0,
            lights_until: 0,
            ring: Ring::Dark,
            ring_since: now,
            events: Deque::new(),
            shown: None,
            status_at: now,
        };
        // Tells the Pi that a restart has lost its settings.
        controller.tell(controller.hello());
        controller.step();
        controller
    }

    pub fn update(&mut self, now: u64, inputs: Inputs) {
        self.now = self.now.max(now);
        self.inputs = inputs;
        self.step();
    }

    /// Acts on a command from the Pi and queues the answer. A repeat gets the same answer again.
    ///
    /// A tip that the cameras see out of square is a slip as well (S6). The Pi says so by moving it with
    /// `Jog`, and then square is unknown until `ConfirmSquare`. The cameras can only judge tips that the
    /// motors have held since the slip, so `ConfirmSquare` and `SetSquare` are refused with `NotReady`
    /// until a `Jog` has switched the motors on. A `Jog` by zero does only that.
    pub fn command(&mut self, now: u64, seq: u16, command: ToPico) {
        self.now = self.now.max(now);
        self.heard_at = self.now;
        let hello = matches!(command, ToPico::Hello { .. });
        let answer = match self.answered {
            // Harmless to repeat, and may come between a command and its repeat.
            _ if command == ToPico::Heartbeat => Ok(()),
            // A new program starts numbering afresh, so its greeting is never a repeat.
            Some((last, answer)) if last == seq && !hello => answer,
            _ => {
                let answer = self.obey(command);
                self.answered = Some((seq, answer));
                answer
            }
        };
        self.tell(match answer {
            Ok(()) => FromPico::Ack { seq },
            Err(why) => FromPico::Refused { seq, why },
        });
        if hello {
            self.tell(self.hello());
        }
        self.step();
    }

    /// The movement ran to its end, waiting time included.
    pub fn movement_finished(&mut self, now: u64) {
        self.movement_ended(now, [u32::MAX; 6]);
    }

    /// The motors went off before the movement's end, after this many pulses of each motor.
    pub fn movement_cut(&mut self, now: u64, pulses: [u32; 6]) {
        // Without a stop from here, the pulses broke off by themselves.
        if self.motors_on && self.moving.is_some() {
            self.stop(StopReason::DriverFault);
        }
        self.movement_ended(now, pulses);
    }

    /// The write from [`next_save`](Self::next_save) is over.
    pub fn saved(&mut self, now: u64, worked: bool) {
        self.now = self.now.max(now);
        if let Some(saved) = self.saving.take() {
            self.flash = worked.then_some(saved);
            if !worked {
                self.log(LogLevel::Error, "Couldn't save where the motors stand. Trying again.");
                self.save_after = self.now + 1_000_000;
            }
        }
        self.step();
    }

    pub fn outputs(&self) -> Outputs {
        let lit = self.ring != Ring::BlueBlink || ((self.now - self.ring_since) / BLINK_US).is_multiple_of(2);
        let (red, green, blue) = match self.ring {
            Ring::Dark => (false, false, false),
            Ring::Blue | Ring::BlueBlink => (false, false, true),
            Ring::Purple => (true, false, true),
            Ring::White => (true, true, true),
            Ring::Green => (false, true, false),
            Ring::Red => (true, false, false),
        };
        Outputs {
            motors_on: self.motors_on,
            lights: self.lights_on(),
            ring_red: red && lit,
            ring_green: green && lit,
            ring_blue: blue && lit,
        }
    }

    /// Something to start now.
    pub fn next_movement(&mut self) -> Option<Movement> {
        self.next.take()
    }

    /// Something to write to flash now.
    pub fn next_save(&mut self) -> Option<Saved> {
        self.next_save.take()
    }

    /// Something to send to the Pi. A status comes last, so it is always up to date.
    pub fn next_event(&mut self) -> Option<FromPico> {
        if let Some(event) = self.events.pop_front() {
            return Some(event);
        }
        let status = self.status();
        let shown = (
            status.inputs.loop_closed,
            status.inputs.fault,
            status.inputs.start_pressed,
            status.safety,
            status.ring,
            status.motors_on,
            status.lights_on,
            status.square_known,
            status.may_nudge,
        );
        if self.shown == Some(shown) && self.now < self.status_at + STATUS_US {
            return None;
        }
        self.shown = Some(shown);
        self.status_at = self.now;
        Some(FromPico::Status(status))
    }

    /// What the Pi has set. `None` since the last restart.
    pub fn config(&self) -> Option<&Config> {
        self.config.as_ref()
    }

    pub fn status(&self) -> Status {
        Status {
            inputs: Inputs { start_pressed: self.button.is_down(), ..self.inputs },
            safety: self.safety(),
            ring: self.ring,
            motors_on: self.motors_on,
            lights_on: self.lights_on(),
            square_known: self.square.known(),
            may_nudge: self.may_nudge(),
        }
    }

    fn may_nudge(&self) -> bool {
        self.square.known() && self.nudges.as_ref().is_some_and(|n| n.is_open(self.now))
    }

    fn is_nudging(&self) -> bool {
        matches!(self.job, Some(Job::Nudge(_)))
    }

    /// Something that somebody has asked for goes on.
    fn is_at_work(&self) -> bool {
        self.job.is_some() && !self.is_nudging()
    }

    fn safety(&self) -> SafetyState {
        match self.gate {
            Gate::Open => SafetyState::Open,
            Gate::Waiting { .. } => SafetyState::NoPower,
            Gate::Ready if self.is_at_work() => SafetyState::Moving,
            Gate::Ready => SafetyState::Ready,
            Gate::Stopped { reason, needs_lid, .. } => SafetyState::Stopped { reason, needs_lid },
            Gate::SwitchStuck => SafetyState::SwitchStuck,
        }
    }

    fn lights_on(&self) -> bool {
        self.now < self.lights_until
    }

    // ---- Every call ends here ----

    fn step(&mut self) {
        self.watch_gate();
        self.watch_link();
        self.watch_button();
        self.watch_motors();
        self.save();
        self.begin();
        self.report_end();
        let ring = self.ring_color();
        if ring != self.ring {
            self.ring = ring;
            self.ring_since = self.now;
        }
    }

    /// Power and drivers as the motors need them before they go on.
    fn may_go_on(&self) -> bool {
        self.inputs.loop_closed && self.inputs.motor_mv >= START_MV && !self.inputs.fault
    }

    fn watch_gate(&mut self) {
        let Inputs { loop_closed, motor_mv, fault, .. } = self.inputs;
        let open_us = self.open_since.map_or(0, |since| self.now - since);
        if motor_mv < DRIVERS_RESET_MV || (!loop_closed && open_us >= LOOP_RESETS_US) {
            self.square.drivers_forgot();
            if let Some(m) = &mut self.moving {
                m.forgot = true;
            }
        } else if !loop_closed {
            self.square.drivers_may_have_forgotten();
            if let Some(m) = &mut self.moving {
                m.in_doubt = true;
            }
        }
        if !loop_closed {
            self.nudges = None;
            self.square.let_go();
            let since = *self.open_since.get_or_insert(self.now);
            match self.gate {
                Gate::Open | Gate::SwitchStuck => {}
                Gate::Waiting { .. } => self.gate = Gate::Open,
                Gate::Ready => self.stop(StopReason::LoopOpened),
                Gate::Stopped { reason: StopReason::LoopOpened, .. } => {}
                Gate::Stopped { at, cut_short: true, .. } if self.now - at <= REASON_US => {
                    let reason = StopReason::LoopOpened;
                    self.gate = Gate::Stopped { reason, needs_lid: false, at, cut_short: true };
                    if let Some(ended) = &mut self.ended {
                        ended.reason = reason;
                    }
                }
                Gate::Stopped { .. } => self.gate = Gate::Open,
            }
            if self.now - since >= STUCK_US && motor_mv > STOP_MV {
                self.gate = Gate::SwitchStuck;
            }
            return;
        }
        self.open_since = None;
        match self.gate {
            Gate::Open | Gate::Stopped { reason: StopReason::LoopOpened, .. } => {
                if matches!(self.activity, Activity::Solved | Activity::Failed) {
                    self.activity = Activity::Idle;
                }
                self.gate = Gate::Waiting { since: self.now };
                self.watch_waiting(self.now);
            }
            Gate::Waiting { since } => self.watch_waiting(since),
            Gate::Ready | Gate::Stopped { needs_lid: false, .. } => {
                if fault {
                    self.stop(StopReason::DriverFault);
                } else if motor_mv < STOP_MV {
                    self.stop(StopReason::PowerLost);
                }
            }
            Gate::Stopped { .. } | Gate::SwitchStuck => {}
        }
    }

    fn watch_waiting(&mut self, since: u64) {
        let stopped = |reason| Gate::Stopped { reason, needs_lid: true, at: self.now, cut_short: false };
        if !self.square.drivers_known() {
            // The Pico restarted, but the drivers may be holding a phase it knows nothing of. Only opening
            // the loop is sure to reset them.
            self.gate = stopped(StopReason::PowerLost);
        } else if self.may_go_on() {
            self.gate = Gate::Ready;
        } else if self.inputs.fault && self.inputs.motor_mv >= START_MV && self.now - since >= FAULT_WAKE_US {
            self.gate = stopped(StopReason::DriverFault);
        }
    }

    fn watch_link(&mut self) {
        let silent = self.now - self.heard_at;
        if silent >= SILENT_US && self.is_nudging() {
            self.end_nudges();
        }
        if self.is_at_work() {
            self.link_lost |= silent >= SILENT_US;
        } else if silent >= PROGRAM_GONE_US {
            self.asked_at = None;
            self.loaded = None;
        }
    }

    fn program_runs(&self) -> bool {
        self.greeted && self.now - self.heard_at < PROGRAM_GONE_US
    }

    /// While the ring is white.
    fn is_working(&self) -> bool {
        let reading = self.activity == Activity::Reading && self.program_runs();
        self.gate == Gate::Ready && (self.is_at_work() || reading)
    }

    /// Whether somebody may ask for something to be done.
    fn hears_requests(&self) -> bool {
        let clear = match self.gate {
            Gate::Ready => true,
            Gate::Stopped { reason: StopReason::LoopOpened, .. } => false,
            Gate::Stopped { needs_lid, .. } => !needs_lid && self.may_go_on(),
            _ => false,
        };
        clear && !self.is_at_work() && self.program_runs()
    }

    /// Somebody asked, which also ends a stop.
    fn asked(&mut self) {
        self.end_nudges();
        self.gate = Gate::Ready;
        self.asked_at = Some(self.now);
    }

    fn watch_button(&mut self) {
        let counts = self.hears_requests();
        let was_up = self.button.is_up();
        let ms = |ms: u16| u64::from(ms) * 1000;
        let times = self.config.as_ref().map_or(Times { hold_us: 1_000_000, stuck_us: 5_000_000 }, |c| {
            Times { hold_us: ms(c.hold_ms), stuck_us: ms(c.stuck_ms) }
        });
        let mut presses = heapless::Vec::<Press, 4>::new();
        self.button.update(self.now, self.inputs.start_pressed, counts, &times, |p| {
            // At most two at once.
            let _ = presses.push(p);
        });
        if self.button.is_down() {
            // The motor is back at square by the time the button is up again.
            self.end_nudges();
        }
        if was_up && self.button.is_down() && self.is_working() {
            return self.stop(StopReason::StartPressed);
        }
        for press in presses {
            if matches!(press, Press::Tap | Press::Hold) {
                self.asked();
            }
            self.tell(FromPico::StartButton(press));
        }
    }

    fn watch_motors(&mut self) {
        if !self.motors_on {
            return;
        }
        match &self.moving {
            Some(m) if self.now >= m.overdue_at => {
                self.log(LogLevel::Error, "A movement never ended.");
                self.stop(StopReason::DriverFault);
            }
            None if self.job.is_none() && self.now >= self.hold_until => self.motors_on = false,
            _ => {}
        }
    }

    // ---- Moving ----

    /// Motors off now, and everything that was going to happen is forgotten.
    fn stop(&mut self, reason: StopReason) {
        self.motors_on = false;
        if self.next.take().is_some() {
            // Never handed over, so nothing has moved.
            self.moving = None;
        } else if self.moving.as_ref().is_some_and(|m| !m.nudge) {
            self.square.slip();
        }
        if self.is_nudging() {
            // Its tip may stand off square until the motors go on again.
            self.square.let_go();
        }
        let cut_short = self.is_at_work();
        self.nudges = None;
        match self.job.take() {
            Some(Job::Run(run)) => {
                self.ended = Some(Ended { run: run.id, steps_done: run.done, reason, at: self.now });
            }
            Some(Job::Jog { .. }) => self.log(LogLevel::Warn, "A calibration move was cut short."),
            Some(Job::Nudge(_)) | None => {}
        }
        self.loaded = None;
        self.asked_at = None;
        self.activity = Activity::Idle;
        self.button.ignore();
        self.gate = match reason {
            StopReason::LoopOpened if !cut_short => Gate::Open,
            StopReason::Requested if !cut_short => self.gate,
            _ => {
                // A tripped driver stays off until the loop opens, and low voltage may have reset them all.
                let needs_lid = matches!(reason, StopReason::PowerLost | StopReason::DriverFault);
                Gate::Stopped { reason, needs_lid, at: self.now, cut_short }
            }
        };
    }

    /// Starts a waiting job once flash holds the mark that something is moving.
    fn begin(&mut self) {
        if self.job.is_none() || self.moving.is_some() {
            return;
        }
        if self.motors_on || self.rests() {
            return self.move_on();
        }
        if self.saving.is_some() {
            return;
        }
        if self.is_nudging() {
            if self.nudges.is_none() || !self.may_go_on() {
                (self.job, self.nudges) = (None, None);
                return;
            }
        } else if self.flash.is_none_or(|f| f.square) {
            return;
        }
        if self.link_lost {
            return self.stop(StopReason::LinkLost);
        }
        if !self.may_go_on() {
            return self.stop(StopReason::PowerLost);
        }
        self.motors_on = true;
        let units = self.square.misalignment(self.microsteps());
        self.start(Movement::align(units, SETTLE_AFTER_ALIGN_US), true);
    }

    /// A run has begun, and there is nothing to do for the motors now.
    fn rests(&self) -> bool {
        let Some(Job::Run(run)) = &self.job else { return false };
        run.began.is_some()
            && (run.next().is_none() || run.is_over(self.now) || run.waits_until(self.now).is_some())
    }

    fn start(&mut self, movement: Movement, aligning: bool) {
        let overdue_at = self.now + movement.lasts_ns() / 1000 + OVERDUE_US;
        self.next = Some(movement.clone());
        let nudge = self.is_nudging();
        self.moving = Some(Moving { movement, aligning, nudge, forgot: false, in_doubt: false, overdue_at });
    }

    fn movement_ended(&mut self, now: u64, pulses: [u32; 6]) {
        self.now = self.now.max(now);
        if let Some(m) = self.moving.take() {
            self.next = None;
            let units = m.movement.units_after(pulses);
            if m.aligning || m.nudge {
                // Off square on purpose, so square is where it was.
                self.square.aligned(units);
            } else {
                self.square.turned(units);
            }
            if m.forgot {
                self.square.drivers_forgot();
            } else if m.in_doubt {
                self.square.drivers_may_have_forgotten();
            }
            if self.motors_on {
                if m.aligning {
                    self.square.all_held();
                } else {
                    self.step_done();
                }
                self.move_on();
            }
        }
        self.step();
    }

    fn step_done(&mut self) {
        match &mut self.job {
            Some(Job::Run(run)) => {
                let (run, step) = (run.id, {
                    run.done += 1;
                    run.open_since = run.open_since.map(|_| self.now);
                    run.done - 1
                });
                self.tell(FromPico::StepDone { run, step, at_us: self.now });
            }
            Some(Job::Jog { face, .. }) => {
                let face = *face;
                self.job = None;
                self.asked_at = Some(self.now);
                self.hold_until = self.now + HOLD_US;
                self.tell(FromPico::JogDone { face });
                if self.link_lost {
                    self.stop(StopReason::LinkLost);
                }
            }
            Some(Job::Nudge(nudge)) => match (nudge.stage, nudge.next) {
                (Stage::Out, _) if self.nudges.is_some() => {
                    nudge.stage = Stage::Away { until: self.now + NUDGE_HOLD_US };
                    let face = nudge.face;
                    self.tell(FromPico::Nudged { face });
                }
                (Stage::Out | Stage::Away { .. }, _) => nudge.stage = Stage::Back,
                (Stage::Back, Some((face, clockwise))) => *nudge = Nudge::new(face, clockwise),
                (Stage::Back, None) => {
                    self.job = None;
                    self.motors_on = false;
                }
            },
            None => {}
        }
    }

    /// No motor may be nudged from here on. One that is off square goes back at once.
    fn end_nudges(&mut self) {
        self.nudges = None;
        if let Some(Job::Nudge(nudge)) = &mut self.job {
            nudge.next = None;
            if matches!(nudge.stage, Stage::Away { .. }) {
                nudge.stage = Stage::Back;
            }
        }
    }

    /// The next movement of the job, now that the motors are on and stand still.
    fn move_on(&mut self) {
        let microsteps = self.microsteps();
        let config = self.config.as_ref();
        let limits = Limits::for_tips(config.map_or(Tips::Corner, |c| c.tips));
        let forward = |face: Face| if config.is_some_and(|c| c.reversed[face.motor()]) { -1 } else { 1 };
        let mut begins = None;
        let (movement, starts) = match &mut self.job {
            None => return,
            Some(Job::Nudge(nudge)) => {
                match nudge.stage {
                    Stage::Away { until } if self.now < until => return,
                    Stage::Away { .. } => return self.end_nudges(),
                    // Ended while the motors were going on.
                    Stage::Out if self.nudges.is_none() => {
                        (self.job, self.motors_on) = (None, false);
                        return;
                    }
                    Stage::Out | Stage::Back => {}
                }
                let far = nudge.units() * forward(nudge.face);
                let drive = Drive { motor: nudge.face.motor(), microsteps: far, overshoot: 0, back: 0 };
                let rate = limits.hold(NUDGE_SPEED, NUDGE_ACCEL);
                (Movement::turn(UNITS_PER_STEP as u8, &[drive], rate, NUDGE_SETTLE_MS), None)
            }
            Some(Job::Run(run)) => {
                if run.is_over(self.now) {
                    let run = run.id;
                    self.job = None;
                    self.motors_on = false;
                    self.asked_at = (!self.link_lost).then_some(self.now);
                    return self.tell(FromPico::RunFinished { run, at_us: self.now });
                }
                if self.link_lost {
                    return self.stop(StopReason::LinkLost);
                }
                let starts = run.began.is_none().then_some(run.id);
                run.began.get_or_insert(self.now.saturating_sub(run.late_us));
                let holds = match run.waits_until(self.now) {
                    // In a long pause the motors needn't get warm.
                    Some(due) => Some(due - self.now <= HOLD_US),
                    None if run.next().is_none() => {
                        let since = *run.open_since.get_or_insert(self.now);
                        Some(self.now - since < HOLD_US)
                    }
                    None => None,
                };
                let (Some(step), None) = (run.next(), holds) else {
                    self.motors_on &= holds == Some(true);
                    if let Some(run) = starts {
                        self.tell(FromPico::RunStarted { run, at_us: self.now });
                    }
                    return;
                };
                let Speed { speed, accel, settle_ms, overshoot_deg, return_deg } = run.speed;
                // Written so that NaN becomes zero.
                let hold = |degrees: f32| if degrees > 0.0 { degrees.min(MAX_OVERSHOOT_DEG) } else { 0.0 };
                let (overshoot, back) = (hold(overshoot_deg), hold(return_deg));
                let drives = step.turns().map(|t| {
                    let quarters = i32::from(t.amount.quarters()) * forward(t.face);
                    Drive::quarters(t.face.motor(), quarters, microsteps).past(microsteps, overshoot, back)
                });
                let drives: heapless::Vec<Drive, 2> = drives.collect();
                let settle_ms = settle_ms.min(MAX_SETTLE_MS);
                let movement = Movement::turn(microsteps, &drives, limits.hold(speed, accel), settle_ms);
                if run.open_since.is_some() {
                    begins = Some(FromPico::StepBegun {
                        run: run.id,
                        step: run.done,
                        what: step,
                        at_us: self.now,
                    });
                }
                (movement, starts)
            }
            Some(Job::Jog { face, microsteps: far }) => {
                let far = *far * forward(*face);
                let drive = Drive { motor: face.motor(), microsteps: far, overshoot: 0, back: 0 };
                (Movement::turn(microsteps, &[drive], Rate::SLOWEST, 0), None)
            }
        };
        if let Some(run) = starts {
            self.tell(FromPico::RunStarted { run, at_us: self.now });
        }
        if let Some(begins) = begins {
            self.tell(begins);
        }
        self.start(movement, false);
    }

    fn microsteps(&self) -> u8 {
        self.config.as_ref().map_or(1, |c| c.microsteps)
    }

    /// Tells the Pi about a run that was cut short, once its last movement has been counted and the reason
    /// is certain.
    fn report_end(&mut self) {
        if self.moving.is_none()
            && let Some(ended) = self.ended.take_if(|e| self.now - e.at >= REASON_US)
        {
            let Ended { run, steps_done, reason, .. } = ended;
            self.tell(FromPico::RunStopped { run, steps_done, reason });
        }
    }

    /// Keeps flash up to date, but only while the motors are off, since a write can hold up everything else.
    fn save(&mut self) {
        if self.motors_on || self.moving.is_some() || self.saving.is_some() || self.now < self.save_after {
            return;
        }
        if self.is_at_work() && self.flash.is_some_and(|f| !f.square) {
            // The mark is there already. A step that comes now needn't wait for another write.
            return;
        }
        let wanted = self.square.to_save(self.is_at_work());
        if !self.flash.is_some_and(|f| wanted.same(&f)) {
            self.saving = Some(wanted);
            self.next_save = Some(wanted);
        }
    }

    // ---- Commands ----

    fn obey(&mut self, command: ToPico) -> Result<(), Refusal> {
        match command {
            ToPico::Hello { protocol } => {
                // The program restarted, so nobody follows this job any more.
                self.link_lost = self.is_at_work();
                if self.nudges.as_ref().is_some_and(Allowance::is_touched) {
                    self.end_nudges();
                }
                self.asked_at = None;
                self.loaded = None;
                self.activity = Activity::Idle;
                self.greeted = protocol == PROTOCOL_VERSION;
                return if self.greeted { Ok(()) } else { Err(Refusal::ProtocolMismatch) };
            }
            ToPico::Stop => {
                self.stop(StopReason::Requested);
                return Ok(());
            }
            _ if !self.greeted => return Err(Refusal::ProtocolMismatch),
            _ => {}
        }
        match command {
            ToPico::Hello { .. } | ToPico::Stop | ToPico::Heartbeat => {}
            ToPico::Configure(config) => self.configure(config)?,
            ToPico::LoadRun { run, speed, steps, starts_ms } => {
                let config = self.config.as_ref().ok_or(Refusal::BadConfig)?;
                let pairs = Limits::for_tips(config.tips).pairs;
                if steps.is_empty() || !steps.iter().all(|s| s.is_valid() && (pairs || !s.is_pair())) {
                    return Err(Refusal::BadStep);
                }
                let complete = starts_ms.is_empty() || starts_ms.len() == steps.len();
                if !complete
                    || !starts_ms.is_sorted()
                    || starts_ms.last().is_some_and(|t| *t > LATEST_START_MS)
                {
                    return Err(Refusal::BadStarts);
                }
                self.loaded = Some(Run { starts_ms, ..Run::new(run, speed, steps) });
            }
            ToPico::Go => {
                if self.is_busy() && !self.is_nudging() {
                    return Err(Refusal::Busy);
                }
                if !self.hears_requests() {
                    return Err(Refusal::NotReady);
                }
                self.asked();
            }
            ToPico::StartRun { run, late_ms } => {
                self.may_move()?;
                if !self.square.known() {
                    return Err(Refusal::SquareUnknown);
                }
                let mut run = self.loaded.take_if(|r| r.id == run).ok_or(Refusal::NoSuchRun)?;
                run.late_us = u64::from(late_ms) * 1000;
                self.begin_job(Job::Run(run));
            }
            ToPico::Follow { run, speed } => {
                self.may_move()?;
                if !self.square.known() {
                    return Err(Refusal::SquareUnknown);
                }
                if self.config.is_none() {
                    return Err(Refusal::BadConfig);
                }
                let run = Run::new(run, speed, heapless::Vec::new());
                self.begin_job(Job::Run(Run { open_since: Some(self.now), ..run }));
            }
            ToPico::Steps { run, from, steps } => {
                let moving = self.moving.as_ref().is_some_and(|m| !m.aligning);
                let now = self.now;
                let pairs = self.config.as_ref().is_some_and(|c| Limits::for_tips(c.tips).pairs);
                match &mut self.job {
                    Some(Job::Run(r))
                        if r.id == run && r.open_since.is_some() && (moving || !r.is_over(now)) =>
                    {
                        if !steps.iter().all(|s| s.is_valid() && (pairs || !s.is_pair())) {
                            return Err(Refusal::BadStep);
                        }
                        r.replace(from, steps, moving)?;
                    }
                    _ => return Err(Refusal::NoSuchRun),
                }
            }
            ToPico::EndRun { run } => {
                let moving = self.moving.as_ref().is_some_and(|m| !m.aligning);
                match &mut self.job {
                    Some(Job::Run(r)) if r.id == run => r.cut(moving),
                    _ => return Err(Refusal::NoSuchRun),
                }
            }
            ToPico::Jog { face, microsteps } => {
                self.may_move()?;
                let config = self.config.as_ref().ok_or(Refusal::BadConfig)?;
                let half_turn = 2 * QUARTER_UNITS as u32 / 32 * u32::from(config.microsteps);
                if microsteps.unsigned_abs() > half_turn {
                    return Err(Refusal::BadStep);
                }
                self.begin_job(Job::Jog { face, microsteps });
            }
            ToPico::SetSquare { face } => {
                self.may_judge_square()?;
                self.square.store(face.motor());
            }
            ToPico::ConfirmSquare => {
                if !self.square.known() {
                    self.may_judge_square()?;
                    self.motors_on = false;
                    self.square.confirm();
                }
            }
            ToPico::Lights { ms } => {
                self.lights_until = self.now + u64::from(ms.min(MAX_LIGHTS_MS)) * 1000;
            }
            ToPico::Activity(activity) => self.activity = activity,
            ToPico::Nudge { face, clockwise } => self.nudge(face, clockwise)?,
            ToPico::EndNudges => self.end_nudges(),
        }
        Ok(())
    }

    fn configure(&mut self, config: Config) -> Result<(), Refusal> {
        if self.is_busy() {
            return Err(Refusal::Busy);
        }
        let ok = matches!(config.microsteps, 1 | 2 | 4 | 8 | 16 | 32)
            && (500..=2000).contains(&config.hold_ms)
            && (3000..=10_000).contains(&config.stuck_ms);
        if !ok {
            return Err(Refusal::BadConfig);
        }
        self.motors_on = false;
        self.loaded = None;
        self.square.fit(config.tips);
        self.config = Some(config);
        Ok(())
    }

    /// Something moves, is about to, or was cut and hasn't been counted yet.
    fn is_busy(&self) -> bool {
        self.job.is_some() || self.moving.is_some()
    }

    fn may_move(&self) -> Result<(), Refusal> {
        if self.is_busy() {
            return Err(Refusal::Busy);
        }
        if self.gate != Gate::Ready || !self.may_go_on() {
            return Err(Refusal::NotReady);
        }
        if self.asked_at.is_some_and(|at| self.now - at < ASKED_US) { Ok(()) } else { Err(Refusal::NotAsked) }
    }

    fn nudge(&mut self, face: Face, clockwise: bool) -> Result<(), Refusal> {
        if self.is_at_work() {
            return Err(Refusal::Busy);
        }
        if self.gate != Gate::Ready || !self.may_go_on() {
            return Err(Refusal::NotReady);
        }
        if self.config.is_none() {
            return Err(Refusal::BadConfig);
        }
        if !self.square.known() {
            return Err(Refusal::SquareUnknown);
        }
        let now = self.now;
        let allowance = self.nudges.as_mut().filter(|n| n.is_open(now)).ok_or(Refusal::NotAsked)?;
        match &mut self.job {
            Some(Job::Nudge(nudge)) if matches!(nudge.stage, Stage::Away { .. }) => {
                if !allowance.take(face) {
                    return Err(Refusal::NotAsked);
                }
                (nudge.stage, nudge.next) = (Stage::Back, Some((face, clockwise)));
            }
            None if self.moving.is_none() => {
                if !allowance.take(face) {
                    return Err(Refusal::NotAsked);
                }
                self.job = Some(Job::Nudge(Nudge::new(face, clockwise)));
            }
            _ => return Err(Refusal::Busy),
        }
        Ok(())
    }

    /// The cameras can only judge a phase that the motors have held.
    fn may_judge_square(&self) -> Result<(), Refusal> {
        if self.is_busy() {
            Err(Refusal::Busy)
        } else if !self.square.is_held() {
            Err(Refusal::NotReady)
        } else {
            Ok(())
        }
    }

    fn begin_job(&mut self, job: Job) {
        self.nudges = None;
        self.job = Some(job);
        self.link_lost = false;
        self.button.ignore();
        // The ring is white from here on. Afterwards it shows what the Pi does next.
        if self.activity != Activity::Reading {
            self.activity = Activity::Idle;
        }
    }

    // ---- Ring ----

    fn ring_color(&self) -> Ring {
        let asked = self.activity == Activity::WaitingForStart;
        match self.gate {
            Gate::SwitchStuck => Ring::Red,
            // Whoever answers clears the stop as well.
            Gate::Stopped { needs_lid: false, reason, .. }
                if asked && reason != StopReason::LoopOpened && self.program_runs() =>
            {
                Ring::BlueBlink
            }
            Gate::Stopped { .. } => Ring::Red,
            Gate::Open | Gate::Waiting { .. } => Ring::Dark,
            Gate::Ready if self.is_at_work() => Ring::White,
            // Red stays if the Pi hangs.
            Gate::Ready if !self.program_runs() && self.activity != Activity::Failed => Ring::Dark,
            Gate::Ready if self.button.is_held() => Ring::Purple,
            Gate::Ready => match self.activity {
                Activity::Idle => Ring::Blue,
                Activity::WaitingForStart => Ring::BlueBlink,
                Activity::Reading => Ring::White,
                Activity::Solved => Ring::Green,
                Activity::Failed => Ring::Red,
            },
        }
    }

    // ---- Events ----

    fn tell(&mut self, event: FromPico) {
        if self.events.is_full() {
            // Only when the wrapper stopped sending. The latest news matters most.
            self.events.pop_front();
        }
        let _ = self.events.push_back(event);
    }

    fn hello(&self) -> FromPico {
        FromPico::HelloAck {
            protocol: PROTOCOL_VERSION,
            firmware: self.firmware.clone(),
            reset: self.reset,
            square_known: self.square.known(),
        }
    }

    fn log(&mut self, level: LogLevel, text: &str) {
        let text = String::try_from(text).unwrap_or_default();
        self.tell(FromPico::Log { level, text });
    }
}
