//! How the machine is, in words.
use core::fmt::Write;

use heapless::String;
use twist_screen::{Controller, Health, Mode, View};
use twist_types::{Ring, Tips};

use crate::look::{HealthRow, Look, ScreenHealth};
use crate::words;

/// The Raspberry Pi slows itself down from here on.
const HOT_C: i16 = 80;
/// Below this the motors don't start.
const LOW_MV: u16 = 22_000;
/// A few hundred runs with their pictures.
const LITTLE_MB: u32 = 500;

type Text = String<48>;

fn row(name: &str, state: ScreenHealth, value: &str) -> HealthRow {
    let mut row = HealthRow { state, ..HealthRow::EMPTY };
    words::copy(&mut row.name, name);
    words::copy(&mut row.value, value);
    row
}

fn good(yes: bool) -> ScreenHealth {
    if yes { ScreenHealth::Good } else { ScreenHealth::Bad }
}

fn write(args: core::fmt::Arguments) -> Text {
    let mut out = Text::new();
    // Every text here is far shorter than its room.
    let _ = out.write_fmt(args);
    out
}

pub(crate) fn look(health: &Health, view: &View, look: &mut Look) {
    let h = health;
    let hot = h.temperature_c.is_some_and(|t| t >= HOT_C);
    let has_link = h.controller != Controller::Missing;
    let no_power = has_link && h.loop_closed && h.motor_mv < LOW_MV;
    let full = h.free_mb < LITTLE_MB;

    let pi = match h.temperature_c {
        Some(t) if h.low_power => write(format_args!("{t}\u{a0}°C, but too little power")),
        Some(t) => write(format_args!("{t}\u{a0}°C")),
        None if h.low_power => write(format_args!("Gets too little power")),
        None => write(format_args!("Works")),
    };
    let tenths = (u32::from(h.motor_mv) + 50) / 100;
    let (motors, state) = if !has_link {
        (write(format_args!("Not known")), ScreenHealth::Plain)
    } else if !h.loop_closed {
        (write(format_args!("Off while the lid is open")), ScreenHealth::Plain)
    } else {
        (write(format_args!("{}.{}\u{a0}V", tenths / 10, tenths % 10)), good(!no_power))
    };
    let controller = match h.controller {
        Controller::Answers => "Answers",
        Controller::OtherProgram => "Needs an update",
        Controller::Missing => "Doesn't answer",
    };
    let cameras = match (h.top_camera, h.lower_camera) {
        (true, true) => "Both answer",
        (false, true) => "The top one doesn't answer",
        (true, false) => "The lower one doesn't answer",
        (false, false) => "Neither answers",
    };
    let space = if h.free_mb < 10_000 {
        write(format_args!("{}.{}\u{a0}GB free", h.free_mb / 1000, h.free_mb % 1000 / 100))
    } else {
        write(format_args!("{}\u{a0}GB free", h.free_mb / 1000))
    };
    let plural = |n| if n == 1 { "" } else { "s" };
    let work = write(format_args!("{} run{}, {} turn{}", h.runs, plural(h.runs), h.turns, plural(h.turns)));
    let tips = if view.tips == Tips::Corner { "Standard tips" } else { "Robot tips" };
    look.health = [
        row("Raspberry Pi", good(!hot && !h.low_power), &pi),
        row("Motor power", state, &motors),
        row("Motor controller", good(h.controller == Controller::Answers), controller),
        row("Cameras", good(h.top_camera && h.lower_camera), cameras),
        row("Memory card", good(!full), &space),
        row("On the motors", ScreenHealth::Plain, tips),
        row("Done so far", ScreenHealth::Plain, &work),
        row("Version", ScreenHealth::Plain, &h.version),
    ];

    let both = !h.top_camera && !h.lower_camera;
    let trouble = match h.controller {
        Controller::Missing => Some("The motor controller doesn't answer."),
        Controller::OtherProgram => Some("The motor controller needs an update."),
        Controller::Answers if both => Some("The cameras don't answer."),
        Controller::Answers if !h.top_camera => Some("The top camera doesn't answer."),
        Controller::Answers if !h.lower_camera => Some("The lower camera doesn't answer."),
        Controller::Answers if no_power => Some("The motors have no power."),
        Controller::Answers if h.low_power => Some("The Raspberry Pi gets too little power."),
        Controller::Answers if hot => Some("The Raspberry Pi is hot."),
        Controller::Answers if full => Some("The memory card is nearly full."),
        Controller::Answers => None,
    };
    let fault = view.mode == Mode::Blocked && view.ring == Ring::Red;
    look.health_known = true;
    look.is_healthy = trouble.is_none() && !fault;
    match trouble {
        Some(trouble) => words::copy(&mut look.health_words, trouble),
        None if fault => words::copy(&mut look.health_words, &view.title),
        None => words::copy(&mut look.health_words, "All is well."),
    }
}
