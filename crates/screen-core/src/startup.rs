//! Follows the machine's start, step by step, and its end.
use twist_screen::{Progress, SILENCE_MS, Starting, Step, Trouble};

use crate::look::{Look, ScreenStep};
use crate::words;

/// The first word from the Pi is due within this time after the power comes on. A healthy Pi needs far less,
/// even though its serial port sits behind another chip and appears late. The rest is for a slow card, for an
/// update of the Pi's own firmware, and for a Pi on which only the program speaks. A false alarm would be
/// worse than a late one, because it asks people to cut the power.
const FIRST_WORD_MS: u64 = 60_000;
/// Once it has begun, the Pi speaks every second. The longest gap is a program that crashed, which starts
/// again after a few seconds.
const STALLED_MS: u64 = 15_000;
/// A program that failed is started again by itself. Often that is all it takes, so the page speaks of the
/// second failure at the earliest. From then on it leaves the words up until a try has lasted this long.
const FAILURES: u8 = 2;
const TRYING_MS: u64 = 10_000;
/// The Pi forces everything to end before this, whatever hangs.
const SHUT_DOWN_MS: u64 = 120_000;
/// A step that takes longer than this shows its seconds.
const SLOW_MS: u64 = 4_000;

pub(crate) const STEPS: usize = 6;
/// The first two steps are over with the power and with the Pi's first word. The others are the Pi's own.
const PI: usize = 1;
const CARD: usize = 2;

const RETRY: &str = "Switch off, wait ten seconds and switch on.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Starting,
    Restarting,
    /// The program has shown what the machine does.
    Running,
    ShuttingDown,
    Off,
}

pub struct Startup {
    phase: Phase,
    /// The Pi's last word about its start.
    said: Option<Starting>,
    /// When the last word came, or when the wait for one began.
    at: u64,
    /// When each step got under way.
    since: [u64; STEPS],
    /// How often the program has failed, whether that was the last word, and when it was.
    failures: u8,
    failed: bool,
    failed_at: u64,
}

fn steps_of(s: &Starting) -> [Step; STEPS] {
    [Step::Done, Step::Done, s.card, s.program, s.motors, s.cameras]
}

impl Startup {
    pub const fn new() -> Self {
        Startup {
            phase: Phase::Starting,
            said: None,
            at: 0,
            since: [0; STEPS],
            failures: 0,
            failed: false,
            failed_at: 0,
        }
    }

    /// Waits for a Pi that has just got its power, or is about to go down and come back.
    pub fn begin(&mut self, now: u64) {
        *self = Startup { at: now, since: [now; STEPS], ..Startup::new() };
    }

    pub fn is_over(&self) -> bool {
        self.phase == Phase::Running
    }

    /// The program has shown what the machine does.
    pub fn end(&mut self) {
        self.phase = Phase::Running;
        self.said = None;
    }

    /// The program has said hello. Without a word before, that is the first one.
    pub fn on_hello(&mut self, now: u64) {
        let leaving = self.phase == Phase::Restarting && now.saturating_sub(self.at) < u64::from(SILENCE_MS);
        if matches!(self.phase, Phase::Starting | Phase::Restarting) && self.said.is_none() && !leaving {
            self.on_starting(now, Starting::program(""));
        }
    }

    /// The program speaks another version, so it can't say more about its start. What it says about its end
    /// still counts.
    pub fn on_mismatch(&mut self) {
        if self.phase == Phase::Starting {
            self.end();
        }
    }

    /// True if this is news.
    pub fn on_progress(&mut self, now: u64, progress: Progress) -> bool {
        let phase = match progress {
            Progress::Starting(starting) => return self.on_starting(now, starting),
            Progress::Restarting => Phase::Restarting,
            Progress::ShuttingDown => Phase::ShuttingDown,
            Progress::SwitchOff => Phase::Off,
        };
        let is_new = phase != self.phase;
        if is_new {
            self.begin(now);
            self.phase = phase;
        }
        self.at = now;
        is_new
    }

    fn on_starting(&mut self, now: u64, new: Starting) -> bool {
        if self.phase != Phase::Starting {
            self.begin(now);
        }
        self.at = now;
        let failed = new.program == Step::Trouble;
        if failed {
            self.failures = self.failures.saturating_add(u8::from(!self.failed));
            self.failed_at = now;
        }
        self.failed = failed;
        let tries_again = new.program == Step::UnderWay
            && self.failures >= FAILURES
            && now.saturating_sub(self.failed_at) < TRYING_MS;
        if self.said.as_ref() == Some(&new) || tries_again || (failed && self.failures < FAILURES) {
            return false;
        }
        let old = self.said.as_ref().map_or([Step::Waiting; STEPS], steps_of);
        for ((since, old), new) in self.since.iter_mut().zip(old).zip(steps_of(&new)) {
            if new == Step::UnderWay && old != Step::UnderWay {
                *since = now;
            }
        }
        self.said = Some(new);
        true
    }

    /// The step at which the Pi went silent.
    fn stalled(&self, now: u64) -> Option<usize> {
        let silence = now.saturating_sub(self.at);
        match &self.said {
            None if silence >= FIRST_WORD_MS => Some(PI),
            Some(s) if silence >= STALLED_MS && s.trouble.is_none() => {
                steps_of(s).iter().position(|s| *s != Step::Done)
            }
            _ => None,
        }
    }

    pub fn look(&self, now: u64, look: &mut Look) {
        let (title, text) = match self.phase {
            Phase::Running => return,
            Phase::Starting | Phase::Restarting => return self.look_at_steps(now, look),
            Phase::ShuttingDown if now.saturating_sub(self.at) < SHUT_DOWN_MS => {
                ("Shutting down", "Leave the power on until this page says otherwise.")
            }
            Phase::ShuttingDown => {
                ("The Raspberry Pi hasn't said that it's done.", "It has had enough time. Switch off now.")
            }
            Phase::Off => ("You can switch off now", "To start the machine again, switch it off and on."),
        };
        words::copy(&mut look.start_title, title);
        words::copy(&mut look.start_text, text);
    }

    fn look_at_steps(&self, now: u64, look: &mut Look) {
        look.start_has_steps = true;
        let pi = if self.said.is_some() { Step::Done } else { Step::UnderWay };
        let mut steps = [Step::Done, pi, Step::Waiting, Step::Waiting, Step::Waiting, Step::Waiting];
        if let Some(said) = &self.said {
            steps = steps_of(said);
        }
        let stalled = self.stalled(now);
        if let Some(step) = stalled {
            steps[step] = Step::Trouble;
        }
        look.start_steps = steps.map(ScreenStep::from);
        for ((shown, since), step) in look.start_seconds.iter_mut().zip(self.since).zip(steps) {
            let ms = now.saturating_sub(since);
            if step == Step::UnderWay && ms >= SLOW_MS {
                *shown = u16::try_from(ms / 1000).unwrap_or(u16::MAX);
            }
        }

        let trouble = self.said.as_ref().and_then(|s| s.trouble.as_ref());
        if let Some(Trouble { message, fix }) = trouble {
            look.start_trouble = true;
            words::copy(&mut look.start_title, message);
            words::copy(&mut look.start_text, fix);
        } else if let Some(step) = stalled {
            look.start_trouble = true;
            let (title, then) = match step {
                PI => ("The Raspberry Pi isn't starting.", "check the memory card."),
                CARD => ("The start stopped at the memory card.", "check that card."),
                _ => ("The start stopped at the program.", "install it again."),
            };
            words::copy(&mut look.start_title, title);
            words::join(&mut look.start_text, &[RETRY, " If that doesn't help, ", then]);
        } else {
            let restarting = self.phase == Phase::Restarting;
            words::copy(&mut look.start_title, if restarting { "Restarting" } else { "Starting" });
            let about = self.said.as_ref().map_or("", |s| s.about.as_str());
            words::copy(&mut look.start_text, about);
        }
    }
}
