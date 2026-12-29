//! What the screen shows of the machine at one moment.

use heapless::Vec;
use twist_api::{Action, CalibrationStep, Outcome, Problem, RunProgress, Stage, Statistics};
use twist_machine::Snapshot;
use twist_machine::orientation::Orientation;
use twist_screen::{Mode, Starting, Step, View};
use twist_types::{Face, Tips};

use super::text::{name, sentences};

/// What the view needs besides the state of the machine.
pub struct Extras<'a> {
    pub statistics: &'a Statistics,
    pub tips: Tips,
    pub speed: Option<u8>,
    pub pattern: &'a dyn Fn(&str) -> Option<String>,
    pub mock: bool,
}

/// No run, no choice and no guided step.
pub fn is_idle(now: &Snapshot) -> bool {
    let busy = now.machine.blocked.as_ref().is_some_and(|p| p.code == "busy");
    now.run.is_none() && now.waiting.is_none() && now.calibration.active.is_none() && !busy
}

/// Whether the screen has to hear of `new` now. It counts time by itself.
pub fn is_news(old: &View, new: &View) -> bool {
    let same_time = View {
        waiting_ms: new.waiting_ms,
        time_ms: if old.counting && new.counting { new.time_ms } else { old.time_ms },
        ..old.clone()
    };
    same_time != *new || new.waiting_ms > old.waiting_ms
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
    View {
        mode,
        ring: now.machine.ring,
        title: sentences(&title),
        detail: sentences(&detail),
        cube: colors(now),
        steps_done: short(now.run.as_ref().map_or(0, |r| r.steps_done as usize)),
        steps: short(plan.map_or(0, |p| p.steps.len())),
        time_ms,
        counting,
        waiting_ms: now.waiting.as_ref().map_or(0, |w| w.ms_left),
        tips: extras.tips,
        speed: extras.speed,
        solves: extras.statistics.solves,
        best_ms: extras.statistics.best_ms,
        average_of_5_ms: extras.statistics.average_of_5_ms,
        mock: extras.mock,
        starting: false,
    }
}

/// The motor controller or a camera doesn't answer yet. A run needs all of them, so one that goes on has them,
/// and a motor controller with another program is there as well.
pub fn missing_parts(now: &Snapshot) -> Option<Starting> {
    let m = &now.machine;
    let mismatch = m.blocked.as_ref().is_some_and(|p| p.code == "firmware_mismatch");
    let motors = m.link_up || mismatch;
    let cameras = m.top_camera_up && m.lower_camera_up;
    if (motors && cameras) || now.run.is_some() || now.waiting.is_some() {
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
fn colors(now: &Snapshot) -> Option<Vec<Face, 54>> {
    let way = Orientation::from_api(now.orientation?)?;
    let mut colors = Vec::new();
    for side in now.cube.as_ref()?.chars() {
        colors.push(way.color_at(Face::from_letter(side)?)).ok()?;
    }
    colors.is_full().then_some(colors)
}

type Headline = (Mode, String, String);

fn headline(now: &Snapshot, extras: &Extras) -> Headline {
    if let Some(run) = &now.run {
        return running(now, run, extras);
    }
    if let Some(waiting) = &now.waiting {
        return (Mode::Waiting, "Press Start".into(), action_name(&waiting.action, extras));
    }
    if let Some(p) = &now.machine.blocked {
        return problem(Mode::Blocked, p);
    }
    if let Some(run) = now.last_run.as_ref().filter(|_| now.just_ended) {
        let what = action_name(&run.action, extras);
        return match (&run.outcome, &run.problem) {
            (Outcome::Done, notice) => {
                let title = if matches!(run.action, Action::Solve) { "Solved" } else { "Done" };
                let detail = notice.as_ref().map_or(what, |p| p.message.clone());
                (Mode::Done, title.into(), detail)
            }
            (_, Some(p)) => problem(Mode::Failed, p),
            (_, None) => (Mode::Failed, "That didn't work".into(), what),
        };
    }
    (Mode::Ready, "Ready".into(), ready(now))
}

fn running(now: &Snapshot, run: &RunProgress, extras: &Extras) -> Headline {
    let (mode, title) = match run.stage {
        Stage::Read => (Mode::Reading, "Reading"),
        Stage::Plan => (Mode::Planning, "Planning"),
        Stage::Turn => (Mode::Turning, "Turning"),
        Stage::Check => (Mode::Checking, "Checking"),
        Stage::Rest => (Mode::Checking, "Resting"),
    };
    let mut detail = action_name(&run.action, extras);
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
        "lid_open" => "Close the lever and the lid",
        "loop_opened" => "Stopped: the lid or lever opened",
        "no_power" => "The motors have no power",
        "power_lost" => "Stopped: the motors lost power",
        "switch_stuck" => "Danger: the motor switch is stuck",
        "driver_fault" => "A motor driver shut itself off",
        "needs_lid" => "Open and close the lid",
        "stopped" => "Stopped",
        "camera_missing" => "A camera doesn't answer",
        "camera_timeout" => "The cameras took too long",
        "loading_not_seen" => "The cube wasn't seen going in",
        "still_looking" => "Looking at the cube",
        "no_cube" => "No cube inside",
        "swap_tips" => "Swap the tips",
        "jam" => "A face jammed",
        "tip_not_square" => "A tip isn't square",
        "square_not_found" | "square_unknown" => "The tips aren't square",
        "not_armed" | "not_ready" => "Not ready to move",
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
        assert!(about(&p::odd_colors()).starts_with("The colors of this cube"));
    }

    #[test]
    fn every_problem_fits_on_the_screen() {
        let mut all = vec![
            p::busy(),
            p::calibrating(),
            p::link_down(),
            p::firmware_mismatch(),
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
            p::swap_tips(Tips::Claw),
            p::swap_tips(Tips::Corner),
            p::jam(Face::F),
            p::look_inside(),
            p::tip_in_the_way(Face::U, 3.2),
            p::wait_for_start(),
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
