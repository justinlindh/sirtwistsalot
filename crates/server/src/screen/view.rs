//! What the screen shows of the machine at one moment.

use twist_api::{
    Action, CalibrationStep, Outcome, Problem, Race, RacePhase, RepeatPace, RepeatedTurn, Rival, RunProgress,
    Stage, Statistics,
};
use twist_machine::Snapshot;
use twist_machine::orientation::Orientation;
use twist_screen::{Clock, Controller, Health, Mode, Starting, Step, View};
use twist_types::{Face, Tips};

use super::again::up_to;
use super::contest::level_name;
use super::text::{name, sentences};

/// What the view needs besides the state of the machine.
pub struct Extras<'a> {
    pub statistics: &'a Statistics,
    pub tips: Tips,
    pub pattern: &'a dyn Fn(&str) -> Option<String>,
    pub mock: bool,
    pub clock: Option<Clock>,
    pub race: Race,
    /// Since the first turn of a solve that is repeated.
    pub turning_ms: Option<u32>,
    /// Where that solve was.
    pub place: Option<String>,
}

/// What is known of the computer and of the past, for the page about the machine's health.
#[derive(Clone, Copy, Debug)]
pub struct Facts {
    pub temperature_c: Option<f32>,
    pub low_power: bool,
    pub free_bytes: u64,
    pub runs: u32,
    pub turns: u32,
}

pub fn health(now: &Snapshot, facts: &Facts, version: &str) -> Health {
    let m = &now.machine;
    let mismatch = m.blocked.as_ref().is_some_and(|p| p.code == "firmware_mismatch");
    let tenths = m.inputs.motor_mv.saturating_add(50) / 100;
    Health {
        temperature_c: facts.temperature_c.map(|t| t.round() as i16),
        low_power: facts.low_power,
        controller: match m.link_up {
            _ if mismatch => Controller::OtherProgram,
            true => Controller::Answers,
            false => Controller::Missing,
        },
        // The last digits of these two always change a little, and nobody sees them.
        motor_mv: u16::try_from(tenths * 100).unwrap_or(u16::MAX),
        loop_closed: m.inputs.loop_closed,
        top_camera: m.top_camera_up,
        lower_camera: m.lower_camera_up,
        runs: facts.runs,
        turns: facts.turns,
        free_mb: u32::try_from(facts.free_bytes / 100_000_000 * 100).unwrap_or(u32::MAX),
        version: name(version),
    }
}

/// No run, no choice and no guided step.
pub fn is_idle(now: &Snapshot) -> bool {
    let busy = now.machine.blocked.as_ref().is_some_and(|p| p.code == "busy");
    now.run.is_none() && now.calibration.active.is_none() && !busy
}

/// Whether the screen has to hear of `new` now. It counts time by itself.
pub fn is_news(old: &View, new: &View) -> bool {
    let same_time =
        View { time_ms: if old.counting && new.counting { new.time_ms } else { old.time_ms }, ..old.clone() };
    same_time != *new
}

pub fn view(now: &Snapshot, extras: &Extras) -> View {
    let (mode, title, detail) = headline(now, extras);
    let plan = now.run.as_ref().and_then(|r| r.plan.as_ref());
    let last = now.last_run.as_ref().and_then(|r| r.times.total_ms);
    let (time_ms, counting) = match &now.run {
        Some(run) if run.stage == Stage::Check => (run.times.total_ms.or(now.run_ms), false),
        Some(_) => (now.run_ms, true),
        None => (last, false),
    };
    let short = |n: usize| u8::try_from(n).unwrap_or(u8::MAX);
    let new = View {
        mode,
        ring: now.machine.ring,
        title: sentences(&title),
        detail: sentences(&detail),
        cube: cube(now),
        steps_done: short(now.run.as_ref().map_or(0, |r| r.steps_done as usize)),
        steps: short(plan.map_or(0, |p| p.steps.len())),
        time_ms,
        counting,
        tips: extras.tips,
        best_ms: extras.statistics.best_ms,
        mock: extras.mock,
        starting: false,
        clock: extras.clock,
        can_skip: race_phase(extras) == Some(RacePhase::Machine),
        word: heapless::String::new(),
        aside: heapless::String::new(),
    };
    match &now.run {
        Some(run) => racing(run, extras, repeating(run, extras, new)),
        None => new,
    }
}

/// The turns as the person wrote them: how many there are, how many are done, and the present one.
fn written(run: &RunProgress) -> Option<(usize, usize, String, &[String])> {
    let plan = run.plan.as_ref().filter(|p| !p.written.is_empty())?;
    let turns = |all: &[RepeatedTurn]| all.iter().filter(|t| t.steps > 0).count();
    let mut end = 0;
    let now = plan.written.iter().position(|t| {
        end += t.steps;
        t.steps > 0 && end > run.steps_done
    });
    let Some(now) = now else {
        return Some((turns(&plan.written), turns(&plan.written), String::new(), &[]));
    };
    // Turning the whole cube moves nothing here, so it's said along with the turn that follows.
    let first = plan.written[..now].iter().rposition(|t| t.steps > 0).map_or(0, |before| before + 1);
    let words: Vec<_> = plan.written[first..=now].iter().map(|t| &*t.text).collect();
    let step = (end - plan.written[now].steps) as usize;
    let motors = plan.steps.get(step).map(Vec::as_slice).unwrap_or_default();
    Some((turns(&plan.written), turns(&plan.written[..now]), words.join(" "), motors))
}

/// A solve that is repeated has a clock of its own, and other turns than the motors.
fn repeating(run: &RunProgress, extras: &Extras, view: View) -> View {
    let Action::Repeat { turns, turns_by, pace, .. } = &run.action else { return view };
    let slow = *pace == RepeatPace::Quarter;
    let mut new = View { time_ms: None, counting: false, ..view };
    if run.preparing {
        return new;
    }
    let short = |n: usize| u8::try_from(n).unwrap_or(u8::MAX);
    let mut aside = turns_by.as_ref().map(|by| format!("Turns by {by}")).unwrap_or_default();
    let mut present = String::new();
    if let Some((all, done, word, motors)) = written(run) {
        (new.steps, new.steps_done) = (short(all), short(done));
        if slow && run.stage == Stage::Turn {
            present = word;
            if !motors.is_empty() {
                let many = if motors.len() > 1 { "Motors" } else { "Motor" };
                let what = format!("{many}: {}", motors.join(" and "));
                aside = if aside.is_empty() { what } else { format!("{what}. {aside}") };
            }
        }
    }
    match run.stage {
        Stage::Countdown => {
            new.title = sentences("The same scramble is on the cube");
            new.word = run.countdown.map(|n| name(&n.to_string())).unwrap_or_default();
        }
        Stage::Turn => {
            let about = match (turns, &extras.place) {
                (None, _) => "Its own turns",
                _ if slow => "A quarter of the speed",
                (_, Some(place)) => place,
                _ => "Turning",
            };
            new.title = sentences(about);
            new.word = name(&present);
            (new.time_ms, new.counting) = (extras.turning_ms, extras.turning_ms.is_some());
        }
        Stage::Check => new.time_ms = run.times.clock.map(|c| c.ms).or(extras.turning_ms),
        Stage::Read | Stage::Plan | Stage::Rest => {}
    }
    new.aside = sentences(&aside);
    new
}

/// The motor controller or a camera doesn't answer yet. A run needs all of them, so one that goes on has them,
/// and a motor controller with another program is there as well.
pub fn missing_parts(now: &Snapshot) -> Option<Starting> {
    let m = &now.machine;
    let mismatch = m.blocked.as_ref().is_some_and(|p| p.code == "firmware_mismatch");
    let motors = m.link_up || mismatch;
    let cameras = m.top_camera_up && m.lower_camera_up;
    if (motors && cameras) || now.run.is_some() {
        return None;
    }
    let step = |there| if there { Step::Done } else { Step::UnderWay };
    Some(Starting {
        program: Step::Done,
        motors: step(motors),
        cameras: step(cameras),
        ..Starting::program("")
    })
}

/// The known cube has a letter per side of the machine. The screen draws colors.
fn cube(now: &Snapshot) -> Option<heapless::Vec<Face, 54>> {
    colors(now.cube.as_ref()?, &Orientation::from_api(now.orientation?)?)
}

pub fn colors(cube: &str, way: &Orientation) -> Option<heapless::Vec<Face, 54>> {
    let mut colors = heapless::Vec::new();
    for side in cube.chars() {
        colors.push(way.color_at(Face::from_letter(side)?)).ok()?;
    }
    colors.is_full().then_some(colors)
}

type Headline = (Mode, String, String);

fn headline(now: &Snapshot, extras: &Extras) -> Headline {
    if let Some(run) = &now.run {
        return running(now, run, extras);
    }
    if let Some(p) = &now.machine.blocked {
        return problem(Mode::Blocked, p);
    }
    // The next run of a race follows at once.
    if let Some(race) = race_name(extras) {
        return (Mode::Checking, "Checking".into(), race.into());
    }
    if let Some(run) = now.last_run.as_ref().filter(|_| now.just_ended) {
        let what = action_name(&run.action, extras);
        return match (&run.outcome, &run.problem) {
            (Outcome::Done, notice) => {
                let (title, about) = match &run.action {
                    Action::Solve => ("Solved".into(), what),
                    Action::Practice { set, .. } => {
                        let set = twist_practice::title(*set, None);
                        ("Ready to practice".into(), format!("{set} is on the cube."))
                    }
                    Action::SolveUpTo { stage, .. } => {
                        let title = up_to(*stage).replacen("Solve", "Solved", 1);
                        (title, "The rest is yours.".into())
                    }
                    _ => ("Done".into(), what),
                };
                (Mode::Done, title, notice.as_ref().map_or(about, |p| p.message.clone()))
            }
            (_, Some(p)) => problem(Mode::Failed, p),
            (_, None) => (Mode::Failed, "That didn't work".into(), what),
        };
    }
    (Mode::Ready, "Ready".into(), ready(now))
}

fn race_phase(extras: &Extras) -> Option<RacePhase> {
    extras.race.now.as_ref().filter(|n| matches!(n.against, Rival::Machine { .. })).map(|n| n.phase)
}

/// What the machine does in its part of a race.
fn race_name(extras: &Extras) -> Option<&'static str> {
    let two_cubes = extras.race.now.as_ref()?.two_cubes;
    match race_phase(extras)? {
        RacePhase::Scramble if two_cubes => Some("A cube for you"),
        RacePhase::Scramble => Some("Race"),
        RacePhase::Machine => Some("The machine goes first"),
        RacePhase::Again => Some("The same scramble, for you"),
        RacePhase::Other => Some("The same for the machine"),
        RacePhase::Swap | RacePhase::Ready | RacePhase::Going | RacePhase::Done => None,
    }
}

/// Such as `Even, 23.2 s`, and its own clock, while the machine solves its cube in a race.
fn racing(run: &RunProgress, extras: &Extras, view: View) -> View {
    let Some(now) = extras.race.now.as_ref().filter(|_| race_phase(extras) == Some(RacePhase::Machine))
    else {
        return view;
    };
    let Rival::Machine { level } = &now.against else { return view };
    let tenths = (now.rival_ms + 50) / 100;
    let about = format!("{}, {}.{}\u{a0}s", level_name(*level), tenths / 10, tenths % 10);
    let turns = run.stage == Stage::Turn;
    View {
        title: if turns { sentences(&about) } else { view.title },
        time_ms: extras.turning_ms.filter(|_| turns),
        counting: turns && extras.turning_ms.is_some(),
        ..view
    }
}

fn running(now: &Snapshot, run: &RunProgress, extras: &Extras) -> Headline {
    let (mode, title) = match run.stage {
        Stage::Read => (Mode::Reading, "Reading"),
        Stage::Plan => (Mode::Planning, "Planning"),
        Stage::Countdown => (Mode::Planning, "Get ready"),
        Stage::Turn => (Mode::Turning, "Turning"),
        Stage::Check => (Mode::Checking, "Checking"),
        Stage::Rest => (Mode::Checking, "Resting"),
    };
    let mut detail = race_name(extras).map_or_else(|| action_name(&run.action, extras), String::from);
    if let Some(round) = run.round {
        detail += &format!(", round {round}");
    }
    if run.attempt > 1 {
        detail += &format!(", try {}", run.attempt);
    }
    if now.machine.notice.as_ref().is_some_and(|p| p.code == "finding_square") {
        detail += ". Finding square first";
    }
    (mode, title.into(), detail)
}

fn ready(now: &Snapshot) -> String {
    if let Some(notice) = &now.machine.notice {
        return about(notice);
    }
    let undone = |s: &twist_api::CalibrationStatus| s.step != CalibrationStep::Speed && s.done_at.is_none();
    if now.calibration.steps.iter().any(undone) {
        return "It isn't set up yet. Do that on the web page.".into();
    }
    "Press Start to solve. Hold it to scramble.".into()
}

/// There is only room for one half of a notice.
fn about(notice: &Problem) -> String {
    match &notice.fix {
        // Which way round the cube has to be is what counts here.
        Some(fix) if notice.code == "same_caps" => fix.clone(),
        _ => notice.message.clone(),
    }
}

pub fn action_name(action: &Action, extras: &Extras) -> String {
    match action {
        Action::Solve => "Solve".into(),
        Action::Scramble { .. } => "Scramble".into(),
        Action::SetScramble { .. } => "Typed scramble".into(),
        Action::SetState { .. } => "Painted cube".into(),
        Action::Pattern { id } => (extras.pattern)(id).unwrap_or_else(|| "Pattern".into()),
        Action::Turns { .. } => "Single turns".into(),
        Action::Endurance { .. } => "Endurance".into(),
        Action::SolveIn { .. } => "Race".into(),
        Action::Repeat { name, .. } => name.clone(),
        Action::Puppet => "Puppet".into(),
        Action::Practice { set, .. } => format!("{} practice", twist_practice::title(*set, None)),
        Action::SolveUpTo { stage, .. } => up_to(*stage),
    }
}

fn problem(mode: Mode, p: &Problem) -> Headline {
    let title = short_title(p).map_or_else(|| p.message.clone(), String::from);
    (mode, title, p.fix.clone().unwrap_or_default())
}

/// The messages are too long for a headline.
fn short_title(p: &Problem) -> Option<&'static str> {
    Some(match &*p.code {
        "busy" => "Busy",
        "link_down" => "The motor controller doesn't answer",
        "link_lost" => "Stopped: the two computers lost contact",
        "firmware_mismatch" => "The motor controller needs an update",
        "flashing" => "Getting the motor controller ready",
        "pico_unreachable" | "pico_deaf" => "The motor controller doesn't answer",
        "pico_wires" | "pico_refuses" | "no_openocd" => "The motor controller needs an update",
        "lid_open" => "Close the lever and the lid",
        "loop_opened" => "Stopped: the lid or lever opened",
        "no_power" => "The motors have no power",
        "power_lost" => "Stopped: the motors lost power",
        "switch_stuck" => "Danger: the motor switch is stuck",
        "driver_fault" => "A motor driver shut itself off",
        "needs_lid" | "off_briefly" => "Open and close the lid",
        "stopped" => "Stopped",
        "camera_missing" => "A camera doesn't answer",
        "camera_timeout" => "The cameras took too long",
        "loading_not_seen" => "The cube wasn't seen going in",
        "layers_crooked" => "Straighten the cube's layers",
        "stands_anywhere" => "One side can't be seen",
        "still_looking" => "Looking at the cube",
        "no_cube" => "No cube inside",
        "odd_tip" => "One tip is different",
        "tips_unclear" => "The tips can't be seen",
        "tips_unreadable" => "These tips can't be measured",
        "jam" => "A face jammed",
        "loose_tip" => "A tip is loose",
        "motor_slips" => "A motor keeps slipping",
        "square_not_found" | "square_unknown" => "The tips aren't square",
        "not_asked" | "not_ready" => "Not ready to move",
        "refused" => "The motor controller refused",
        "run_lost" => "Lost track of the run",
        "too_dark" => "Too dark to read the cube",
        "unsure" => "Some colors aren't clear",
        "impossible_reading" => "The colors don't fit together",
        "wrong_result" => "The cube didn't end up as planned",
        "not_calibrated" | "cameras_not_calibrated" => "Not set up yet",
        "storage" => "The memory card failed",
        "internal" => "Something went wrong",
        _ => return None,
    })
}

pub fn refusal(p: &Problem) -> twist_screen::Refused {
    twist_screen::Refused {
        message: sentences(&p.message),
        fix: p.fix.as_deref().map(sentences).unwrap_or_default(),
    }
}

/// A list's entry as the screen gets it.
pub fn entry(text: &str) -> twist_screen::Name {
    name(text)
}

#[cfg(test)]
mod tests {
    use twist_api::CameraId;
    use twist_machine::problem as p;
    use twist_types::StopReason;
    use twist_vision::Unreadable;

    use super::*;

    #[test]
    fn a_ready_machine_shows_any_notice() {
        assert_eq!(
            about(&p::same_caps("white", "green")),
            "Make sure that white is on top and green in front."
        );
        let other = p::problem("some_notice", "Something is odd. It still works.", "Look at it.");
        assert_eq!(about(&other), "Something is odd. It still works.");
    }

    #[test]
    fn every_problem_fits_on_the_screen() {
        let mut all = vec![
            p::busy(),
            p::calibrating(),
            p::link_down(),
            p::firmware_mismatch(),
            p::flashing(),
            p::pico_unreachable(),
            p::pico_wires(),
            p::pico_refuses(),
            p::pico_deaf(),
            p::no_openocd(),
            p::lid_open(),
            p::no_power(),
            p::switch_stuck(),
            p::driver_fault(),
            p::needs_lid(),
            p::camera_missing(CameraId::Lower),
            p::camera_error(&twist_machine::hardware::CameraError::Timeout),
            p::not_seen(),
            p::looking(),
            p::empty(Tips::Claw),
            p::empty(Tips::Corner),
            p::odd_tip(Face::L, Tips::Claw, Tips::Corner),
            p::odd_tip(Face::L, Tips::Corner, Tips::Claw),
            p::tips_unclear(),
            p::tips_unreadable(),
            p::jam(Face::F),
            p::look_inside(),
            p::loose_tip(Face::U),
            p::motor_slips(Face::U),
            p::not_asked(),
            p::stopped_by_user(),
            p::unreadable(Unreadable::TooDark, 0),
            p::unreadable(Unreadable::Unsure, 3),
            p::not_calibrated(),
            p::cannot_see(),
            p::wrong_result(3),
            p::square_not_found(),
            p::went_quiet(),
            p::storage(),
            p::internal(),
        ];
        let reasons = [
            StopReason::LoopOpened,
            StopReason::PowerLost,
            StopReason::DriverFault,
            StopReason::Requested,
            StopReason::LinkLost,
        ];
        all.extend(reasons.map(p::stopped));
        for p in all {
            let title = short_title(&p).unwrap_or_else(|| panic!("{} has no title", p.code));
            assert_eq!(sentences::<48>(title), title);
            let refused = refusal(&p);
            let fix = p.fix.unwrap_or_default();
            for (whole, shown) in [(&p.message, refused.message), (&fix, refused.fix)] {
                assert!(!shown.is_empty() && !shown.ends_with(".."), "{whole} became {shown}");
            }
        }
    }
}
