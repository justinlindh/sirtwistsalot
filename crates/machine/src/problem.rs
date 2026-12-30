//! What the user is told when something is wrong. Every sentence for the user about a run,
//! a stop or a refusal is written here.

use twist_api::{CameraId, Problem};
use twist_protocol::Refusal;
use twist_types::{Face, StopReason, Tips};
use twist_vision::Unreadable;

use crate::hardware::{CameraError, LinkError};

pub fn problem(code: &str, message: impl Into<String>, fix: impl Into<String>) -> Problem {
    let fix = fix.into();
    Problem { code: code.into(), message: message.into(), fix: (!fix.is_empty()).then_some(fix) }
}

/// The motor on this side, in words.
pub fn side(face: Face) -> &'static str {
    match face {
        Face::U => "upper",
        Face::R => "right",
        Face::F => "front",
        Face::D => "lower",
        Face::L => "left",
        Face::B => "back",
    }
}

fn camera_name(camera: CameraId) -> &'static str {
    match camera {
        CameraId::Top => "top",
        CameraId::Lower => "lower",
    }
}

pub fn busy() -> Problem {
    problem("busy", "The machine is already busy.", "Wait until it's done, or press Stop.")
}

pub fn calibrating() -> Problem {
    problem("busy", "Calibration is in progress.", "Finish the step, or cancel it on the Calibrate page.")
}

pub fn link_down() -> Problem {
    problem(
        "link_down",
        "The motor controller isn't answering.",
        "Switch the machine off, wait ten seconds and switch it on again.",
    )
}

/// The history says this of a run whose end nobody saw.
pub fn interrupted() -> Problem {
    Problem {
        code: "interrupted".into(),
        message: "The program stopped in the middle of this run, for example because the power went.".into(),
        fix: None,
    }
}

pub fn switched_off() -> Problem {
    problem("switched_off", "The machine is switched off.", "Switch the power on.")
}

pub fn shut_down() -> Problem {
    problem("shut_down", "The Raspberry Pi is off.", "Switch the power off and on again.")
}

pub fn starting() -> Problem {
    problem("starting", "The machine is starting.", "Wait a few seconds.")
}

/// While the Pi writes the Pico's program. Nothing else can go on.
pub fn flashing() -> Problem {
    problem("flashing", "The motor controller is getting its program.", "That takes a few seconds.")
}

/// Neither of the two connections works, so it may just as well have no power.
pub fn pico_unreachable() -> Problem {
    problem(
        "pico_unreachable",
        "The motor controller doesn't answer, not even over its debug wires.",
        "Check that its board has 5 V, and the plug with the three debug wires on the Pico. They come from the Pi's pins 22 (SWCLK), 18 (SWDIO) and 20 (ground). It goes on by itself.",
    )
}

/// The Pico answers, but only over the serial line.
pub fn pico_wires() -> Problem {
    problem(
        "pico_wires",
        "The motor controller needs an update, but its debug wires don't answer.",
        "Check the plug with these three wires on the Pico. They come from the Pi's pins 22 (SWCLK), 18 (SWDIO) and 20 (ground). It goes on by itself.",
    )
}

pub fn pico_refuses() -> Problem {
    problem(
        "pico_refuses",
        "The motor controller doesn't take its program.",
        "On the System page, choose Flash the Pico to try again. If that fails too, the Pico is probably broken.",
    )
}

pub fn pico_deaf() -> Problem {
    problem(
        "pico_deaf",
        "The motor controller has its program, but the two computers don't hear each other.",
        "Check the two wires between them: the Pi's pin 8 to GP1, and pin 10 to GP0.",
    )
}

pub fn no_openocd() -> Problem {
    problem(
        "no_openocd",
        "The Raspberry Pi has no tool to write the motor controller's program.",
        "Connect the machine to the internet and install the update again. That brings OpenOCD.",
    )
}

pub fn firmware_mismatch() -> Problem {
    problem(
        "firmware_mismatch",
        "The motor controller runs a different version of the program.",
        "On the System page, choose Flash the Pico.",
    )
}

pub fn lid_open() -> Problem {
    problem(
        "lid_open",
        "The lid or the lever is open, or the heat switch has tripped.",
        "Push the lever in and close the lid. If both are closed, let the machine cool down.",
    )
}

pub fn no_power() -> Problem {
    problem(
        "no_power",
        "The motors have no power.",
        "Unplug the machine, then check the MOTORS fuse inside the base.",
    )
}

pub fn switch_stuck() -> Problem {
    problem(
        "switch_stuck",
        "The motor switch is stuck, so opening the lid no longer cuts the power.",
        "Unplug the machine now. Replace the switch before using it again.",
    )
}

pub fn driver_fault() -> Problem {
    problem(
        "driver_fault",
        "A motor driver shut itself off.",
        "Open the lid and the lever, wait a minute and close them again. If it comes back, feel for a hot motor.",
    )
}

/// Too short for the motor drivers to forget where they were, so only the lid resets them for sure.
pub fn off_briefly(knows_the_cube: bool) -> Problem {
    let fix = match knows_the_cube {
        true => "Open the lid once and close it again.",
        false => "Open the lid and the lever, take your hands out for two seconds, then close them.",
    };
    problem("off_briefly", "The power was off only briefly.", fix)
}

pub fn needs_lid() -> Problem {
    problem("needs_lid", "The machine was stopped.", "Open the lid and the lever, then close them again.")
}

pub fn camera_missing(camera: CameraId) -> Problem {
    let name = camera_name(camera);
    problem(
        "camera_missing",
        format!("The {name} camera isn't answering."),
        "Unplug the machine, check that camera's cable at both ends, and plug it in again.",
    )
}

pub fn camera_error(error: &CameraError) -> Problem {
    match error {
        CameraError::Missing(camera) => camera_missing(*camera),
        CameraError::Timeout => problem(
            "camera_timeout",
            "The cameras took too long to take a picture.",
            "Try again. If it keeps happening, restart the Pi on the System page.",
        ),
    }
}

pub fn not_seen() -> Problem {
    problem(
        "loading_not_seen",
        "The machine hasn't seen how the cube was put in.",
        "Open the lid and the lever, take your hands out for two seconds, then close them.",
    )
}

/// Layers between two positions hide the caps.
pub fn layers_crooked() -> Problem {
    problem(
        "layers_crooked",
        "The layers of the cube stand crooked, so the machine can't see how it lies.",
        "Open the lid and the lever, straighten the layers of the cube, then close them.",
    )
}

pub fn looking() -> Problem {
    problem("still_looking", "The cameras are still looking at the cube.", "Wait a second.")
}

/// The cube that goes with these tips.
pub fn matching_cube(tips: Tips) -> &'static str {
    match tips {
        Tips::Claw => "a cube with robot caps",
        Tips::Corner => "an ordinary cube, without robot caps",
    }
}

/// As people read it. The API has names of its own.
pub fn tips_name(tips: Tips) -> &'static str {
    match tips {
        Tips::Claw => "robot",
        Tips::Corner => "standard",
    }
}

pub fn empty(tips: Tips) -> Problem {
    let cube = matching_cube(tips);
    problem(
        "no_cube",
        "The machine sees no cube inside.",
        format!("Open the lid and the lever and put in {cube}, any way round. Close them after two seconds."),
    )
}

pub fn same_caps(up: &str, front: &str) -> Problem {
    problem(
        "same_caps",
        "All caps of this cube look the same, so the machine can't see which way round it is.",
        format!("Make sure that {up} is on top and {front} in front."),
    )
}

/// One motor has a tip of another kind than the others.
pub fn odd_tip(face: Face, odd: Tips, others: Tips) -> Problem {
    let (odd, others) = (tips_name(odd), tips_name(others));
    problem(
        "odd_tip",
        format!("The {} side has a {odd} tip, and the others have {others} tips.", side(face)),
        format!("Open the machine and put a {others} tip there."),
    )
}

/// Black tips, or ones that light shines through.
pub fn tips_unreadable() -> Problem {
    problem(
        "tips_unreadable",
        "The cameras can't measure these tips. They are too dark, or light shines through them.",
        "Use tips in a matte color that isn't black, such as green, violet or white.",
    )
}

/// The pictures of one run showed both kinds in turn.
pub fn tips_unclear() -> Problem {
    problem(
        "tips_unclear",
        "The cameras can't make out which tips are on the motors.",
        "Check that nothing is in the way of the cameras, then press Start again.",
    )
}

/// A motor that lost its place because its face didn't turn.
pub fn jam(face: Face) -> Problem {
    problem(
        "jam",
        format!("The {} face jammed, so the machine stopped at once.", side(face)),
        "Open the lid and the lever. Take the cube out, and look for loose pieces of a tip or the cube.",
    )
}

pub fn look_inside() -> Problem {
    problem(
        "jam",
        "A face jammed in the last run.",
        "Open the lid and the lever. Take the cube out, and look for loose pieces of a tip or the cube.",
    )
}

/// A tip that was brought back to square several times in one run, and still doesn't stay there.
pub fn loose_tip(face: Face) -> Problem {
    problem(
        "loose_tip",
        format!(
            "The {} tip doesn't stay square, although the machine put it right several times.",
            side(face)
        ),
        "It's probably loose on its motor, or one of its fingers is cracked. Open the lid and check it.",
    )
}

/// A motor that lost its place several times in one run, although it turned slower each time.
pub fn motor_slips(face: Face) -> Problem {
    problem(
        "motor_slips",
        format!("The {} motor keeps losing its place, even when it turns slowly.", side(face)),
        "The cube is probably too stiff. Turn that side by hand. If it's easy, check that the tip sits tight, and the motor's cable.",
    )
}

pub fn not_asked() -> Problem {
    problem("not_asked", "Nobody has asked for anything since the last stop.", "Try again.")
}

pub fn nothing_waits() -> Problem {
    problem("not_ready", "The machine isn't ready for this any more.", "Start again.")
}

pub fn stopped_by_user() -> Problem {
    problem("stopped", "You stopped the machine.", "Press Start or choose something to go on.")
}

pub fn stopped(reason: StopReason) -> Problem {
    match reason {
        StopReason::LoopOpened => problem(
            "loop_opened",
            "The machine stopped because the lid or the lever was opened, or the heat switch tripped.",
            "Open both for two seconds so the machine sees the cube, close them, then press Start.",
        ),
        StopReason::PowerLost => problem(
            "power_lost",
            "The machine stopped because the motors lost their power.",
            "Open and close the lid and the lever, then press Start. If that doesn't help, unplug the machine and check the MOTORS fuse.",
        ),
        StopReason::DriverFault => driver_fault(),
        StopReason::Requested | StopReason::StartPressed => stopped_by_user(),
        StopReason::LinkLost => problem(
            "link_lost",
            "The machine stopped because its two computers lost contact.",
            "Open the lid and the lever, close them, then press Start. If it keeps happening, switch the machine off and on.",
        ),
    }
}

pub fn link_error(error: &LinkError) -> Problem {
    match error {
        LinkError::Silent => link_down(),
        LinkError::Mismatch => firmware_mismatch(),
        LinkError::Refused(why) => refused(*why),
    }
}

pub fn no_hand() -> Problem {
    problem(
        "no_smart_cube",
        "There is no cube to follow.",
        "Turn a side of your smart cube, and it connects.",
    )
}

fn refused(why: Refusal) -> Problem {
    match why {
        Refusal::NotAsked => not_asked(),
        Refusal::NotReady => problem(
            "not_ready",
            "The machine isn't ready to move.",
            "Check that the lid and the lever are closed. Then press Start.",
        ),
        Refusal::Busy => busy(),
        Refusal::SquareUnknown => problem(
            "square_unknown",
            "The machine doesn't know if every tip is square.",
            "Press Start to let it look again.",
        ),
        Refusal::ProtocolMismatch => firmware_mismatch(),
        Refusal::NoSuchRun
        | Refusal::BadStep
        | Refusal::BadStarts
        | Refusal::BadConfig
        | Refusal::TooLate => problem(
            "refused",
            "The motor controller refused the turns.",
            "Try again. If it keeps happening, download a bug report on the System page.",
        ),
    }
}

pub fn unreadable(why: Unreadable, doubtful: usize) -> Problem {
    match why {
        Unreadable::TooDark => problem(
            "too_dark",
            "The pictures are too dark to read the cube.",
            "Check that the lights come on with the button on the Cameras page.",
        ),
        Unreadable::Unsure => problem(
            "unsure",
            match doubtful {
                1 => "One sticker isn't clear enough to be sure of its color.".to_string(),
                n => format!("{n} stickers aren't clear enough to be sure of their colors."),
            },
            "Correct them on the Cameras page and start again.",
        ),
        Unreadable::Impossible(why) => problem(
            "impossible_reading",
            format!("The colors that were read don't make a possible cube: {why}."),
            "Correct the wrong stickers on the Cameras page. If they are all right, the cube was put together wrong.",
        ),
    }
}

pub fn impossible(what: &str, why: impl std::fmt::Display) -> Problem {
    problem("impossible_cube", format!("{what} isn't possible: {why}."), "Check the stickers and try again.")
}

pub fn not_calibrated() -> Problem {
    problem(
        "not_calibrated",
        "The machine isn't set up yet, so it turns nothing.",
        "Do the first three steps on the Calibrate page.",
    )
}

pub fn cannot_see() -> Problem {
    problem(
        "cameras_not_calibrated",
        "The machine can't read a cube yet.",
        "Do the Cameras and Colors steps on the Calibrate page.",
    )
}

pub fn wrong_result(attempts: u32) -> Problem {
    let tries = match attempts {
        1 => "one try".to_string(),
        n => format!("{n} tries, each slower than the one before"),
    };
    problem(
        "wrong_result",
        format!("The cube didn't end up as planned after {tries}."),
        "Check that every tip sits tight, and that the cube turns easily by hand. Then press Start again.",
    )
}

pub fn data_lost(restored: bool) -> Problem {
    if restored {
        problem(
            "data_lost",
            "The memory card was damaged, so the history is gone. Settings and calibration are back.",
            "If this happens again, replace the memory card.",
        )
    } else {
        problem(
            "data_lost",
            "The memory card was damaged, so the history, settings and calibration are gone. The machine turns \
             nothing until it's set up again.",
            "Restore a backup on the System page, or do the steps on the Calibrate page.",
        )
    }
}

pub const SETTINGS_LOST: &str = "settings_lost";

pub fn settings_lost() -> Problem {
    problem(
        SETTINGS_LOST,
        "The settings can't be read, so the machine turns slowly.",
        "Pick a speed on the Machine page.",
    )
}

pub fn calibration_lost() -> Problem {
    problem(
        "calibration_lost",
        "The calibration can't be read, so the machine turns nothing.",
        "Restore a backup on the System page, or do the steps on the Calibrate page.",
    )
}

pub fn data_in_memory() -> Problem {
    problem(
        "data_in_memory",
        "The memory card can't be written. The machine works, but forgets everything when it's switched off.",
        "Switch it off and on again. If that doesn't help, replace the memory card.",
    )
}

pub fn finding_square(all: bool) -> Problem {
    if all {
        let message = "The machine is finding square for all six motors, as after a power cut.";
        problem("finding_square", message, "This takes up to half a minute. Nothing is wrong.")
    } else {
        let message = "The machine is finding square again.";
        problem("finding_square", message, "This takes a few seconds.")
    }
}

pub fn square_not_found() -> Problem {
    problem(
        "square_not_found",
        "The machine couldn't bring every tip back to square.",
        "A tip is probably loose or cracked, or the cube is stuck. Open the lid and check them.",
    )
}

/// Neither a tip nor its face can be measured, so nobody knows which way is square.
pub fn stands_anywhere(face: Face) -> Problem {
    problem(
        "stands_anywhere",
        format!("The cameras can't see how the {} side stands, so the machine left it alone.", side(face)),
        "Open the lid, turn that side straight by hand, close the lid and start again.",
    )
}

/// Tips that didn't move when their motors should have.
pub fn motors_still(faces: &[Face]) -> Problem {
    let sides: Vec<&str> = faces.iter().map(|f| side(*f)).collect();
    let (message, fix) = match &sides[..] {
        [one] => (
            format!("The {one} motor doesn't turn its tip."),
            "Open the lid. Check that the tip sits tight, and that the motor's cable is plugged in.",
        ),
        all if all.len() == Face::MOTORS.len() => (
            "None of the motors turns its tip.".into(),
            "Unplug the machine. Then check the cables between the Pico and the motor drivers.",
        ),
        [most @ .., last] => (
            format!("The {} and {last} motors don't turn their tips.", most.join(", ")),
            "Open the lid. Check that the tips sit tight, and that the motors' cables are plugged in.",
        ),
        [] => return internal(),
    };
    problem("motor_still", message, fix)
}

pub fn motor_backwards(face: Face) -> Problem {
    problem(
        "motor_backwards",
        format!("The {} motor turns the wrong way.", side(face)),
        "Do the Directions step on the Calibrate page.",
    )
}

pub fn lights_dead() -> Problem {
    problem(
        "lights_dead",
        "The lights inside don't come on.",
        "Unplug the machine, and check the cable of the lights.",
    )
}

pub fn camera_blank(camera: CameraId) -> Problem {
    let name = camera_name(camera);
    problem(
        "camera_blank",
        format!("The {name} camera's picture is blank."),
        "Check that nothing covers it. If nothing does, unplug the machine and check that camera's cable.",
    )
}

pub fn start_stuck() -> Problem {
    problem(
        "start_stuck",
        "The Start button is stuck down.",
        "Press it a few times to free it. Until then, use the screen or the web page.",
    )
}

pub fn went_quiet() -> Problem {
    problem(
        "run_lost",
        "The motor controller stopped reporting in the middle of a run.",
        "Press Start to try again.",
    )
}

pub fn storage() -> Problem {
    problem(
        "storage",
        "The memory card couldn't be written or read.",
        "Check the free space on the System page. Then restart the Pi.",
    )
}

pub fn internal() -> Problem {
    problem(
        "internal",
        "Something went wrong inside the program.",
        "Try again. If it keeps happening, download a bug report on the System page.",
    )
}
