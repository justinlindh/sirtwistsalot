//! The library of famous solves, and what the machine has shown of it.
use core::fmt::Write;

use heapless::String;
use twist_screen::{Famous, How, Shown, Way};

use crate::look::{Look, ScreenPage};
use crate::{Aside, words};

pub(crate) const WAYS: [Way; 5] = [Way::Records, Way::Players, Way::Competitions, Way::Years, Way::Yours];

/// Such as `38 turns, 9.2 a second`.
fn turns(turns: u16, ms: u32) -> String<48> {
    let mut out = String::new();
    let tenths = (u64::from(turns) * 10_000 + u64::from(ms) / 2) / u64::from(ms.max(1));
    // The longest is shorter than its room.
    let _ = write!(out, "{turns} turns, {}.{} a second", tenths / 10, tenths % 10);
    out
}

/// Such as `42 s`.
fn roughly(ms: u32) -> String<24> {
    let mut out = String::new();
    let s = ms.saturating_add(500) / 1000;
    let _ = match s {
        ..60 => write!(out, "{s}\u{a0}s"),
        _ => write!(out, "{}\u{a0}min {}\u{a0}s", s / 60, s % 60),
    };
    out
}

pub(crate) fn look(famous: &Famous, aside: Aside, look: &mut Look) {
    look.way = WAYS.iter().position(|w| *w == famous.way).unwrap_or(0) as u8;
    look.can_surprise = famous.can_surprise;
    look.adding = aside == Aside::Adding && famous.way == Way::Yours;
    look.telling = aside == Aside::Notice && famous.way != Way::Yours;
    if !matches!(look.page, ScreenPage::Famous | ScreenPage::Play) {
        return;
    }
    if famous.new > 0 && look.page == ScreenPage::Famous {
        let mut text = String::<64>::new();
        let _ = write!(text, "{} new since last week. The list keeps itself up to date.", famous.new);
        words::copy(&mut look.aside, &text);
        look.aside_is_new = true;
    }
    let Some(solve) = &famous.solve else { return };
    look.has_solve = true;
    words::copy(&mut look.solve_who, &solve.who);
    words::copy(&mut look.solve_place, &solve.place);
    words::copy(&mut look.solve_time, &words::digits(solve.ms.into()));
    words::copy(&mut look.solve_sign, &solve.sign);
    if let Some(n) = solve.turns {
        look.solve_has_turns = true;
        match solve.takes_ms {
            Some(ms) => words::join(&mut look.solve_turns, &["Takes ", &roughly(ms), " here"]),
            None => words::copy(&mut look.solve_turns, &turns(n, solve.ms)),
        }
        if !solve.by.is_empty() {
            words::join(&mut look.solve_by, &["Turns by ", &solve.by]);
        }
    }
    look.solve_has_scramble = solve.has_scramble;
    if let Some(cube) = solve.cube.as_ref().and_then(crate::look::whole) {
        (look.has_cube, look.cube) = (true, cube);
    } else {
        look.has_cube = false;
    }
}

/// The page after the machine has shown a solve.
pub(crate) fn shown(shown: &Shown, look: &mut Look) {
    let own = shown.own.filter(|_| shown.how == How::Own);
    let title = if own.is_some() { "The machine's way" } else { shown.who.as_str() };
    words::copy(&mut look.solve_who, title);
    let ms = own.map_or(shown.ms, |(_, ms)| ms);
    words::copy(&mut look.solve_time, &words::digits(ms.into()));
    if let Some((mine, _)) = own {
        let mut text = String::<144>::new();
        let _ = write!(text, "{mine} turns. ");
        if shown.turns > 0 {
            let who = if shown.who == "Your best" { "You" } else { shown.who.as_str() };
            let _ =
                write!(text, "{who} needed {}, in {}\u{a0}s.", shown.turns, words::digits(shown.ms.into()));
        }
        words::copy(&mut look.left_text, &text);
    } else if let Some(real) = shown.real_ms {
        let real = words::digits(real.into());
        words::join(&mut look.left_text, &["The machine took ", &real, "\u{a0}s. It can't go faster now."]);
    } else {
        words::copy(&mut look.left_text, &turns(shown.turns, shown.ms));
    }
    if own.is_none() && !shown.by.is_empty() {
        words::join(&mut look.solve_by, &["Turns by ", &shown.by]);
    }
    words::copy(
        &mut look.other,
        match (shown.how, shown.surprise) {
            (How::Own, _) => "Their way",
            (_, true) => "Another surprise",
            _ => "Machine's way",
        },
    );
    look.has_other = shown.how != How::Own || shown.has_turns;
    look.has_solve = true;
}
