//! What the pages for practice say about the cube that the machine has left to a person.
use core::fmt::Write;

use heapless::String;
use twist_screen::{Again, AgainPage, Left, LeftBy, Practice, Set, Solved, Stop};
use twist_types::Face;

use crate::look::{Look, ScreenPage};
use crate::words;

pub(crate) const SETS: [Set; 5] = [Set::Pll, Set::Oll, Set::F2l, Set::Cross, Set::LastLayer];
pub(crate) const STOPS: [Stop; 6] =
    [Stop::Cross, Stop::OnePair, Stop::TwoPairs, Stop::ThreePairs, Stop::F2l, Stop::Oll];

fn name(set: Set) -> &'static str {
    match set {
        Set::Pll => "PLL",
        Set::Oll => "OLL",
        Set::F2l => "F2L",
        Set::Cross => "Cross",
        Set::LastLayer => "Last layer",
    }
}

/// Where the machine has stopped, and what is left.
fn stopped(at: Stop) -> (&'static str, &'static str) {
    match at {
        Stop::Cross => ("the cross", "The pairs and the last layer are yours."),
        Stop::OnePair => ("one pair", "Three pairs and the last layer are yours."),
        Stop::TwoPairs => ("two pairs", "Two pairs and the last layer are yours."),
        Stop::ThreePairs => ("three pairs", "One pair and the last layer are yours."),
        Stop::F2l => ("F2L", "The last layer is yours."),
        Stop::Oll => ("OLL", "Only the last places are yours."),
    }
}

fn color(face: Face) -> &'static str {
    match face {
        Face::U => "white",
        Face::R => "red",
        Face::F => "green",
        Face::D => "yellow",
        Face::L => "orange",
        Face::B => "blue",
    }
}

pub(crate) fn open(page: AgainPage) -> ScreenPage {
    match page {
        AgainPage::Home => ScreenPage::Home,
        AgainPage::Practice => ScreenPage::Practice,
        AgainPage::Part => ScreenPage::Part,
        AgainPage::Timer => ScreenPage::Timer,
        AgainPage::Shown => ScreenPage::Shown,
        AgainPage::Beat => ScreenPage::Beat,
        AgainPage::Race => ScreenPage::Race,
        AgainPage::Puppet => ScreenPage::Puppet,
        AgainPage::Yourself => ScreenPage::Yourself,
        AgainPage::Duel => ScreenPage::Duel,
    }
}

/// What the person has done with the cube, instead of how to hold it.
fn result(solved: &Solved, case: &str, look: &mut Look) {
    words::copy(&mut look.left_title, &words::nearly(solved.ms, solved.near));
    look.left_is_time = true;
    let digits = |ms: u32| words::digits(ms.into());
    let is_best = solved.best_ms.is_some_and(|best| digits(best) == digits(solved.ms));
    let mut more = String::<48>::new();
    // The longest of these is far shorter than its room.
    let _ = match (solved.average_of_5_ms, solved.best_ms) {
        (Some(average), _) => write!(more, "Average of 5: {}", digits(average)),
        (None, Some(best)) if !is_best => write!(more, "Best: {}", digits(best)),
        _ => Ok(()),
    };
    let best = if is_best && solved.solves > 1 { "Your best yet! " } else { "" };
    let dot = if case.is_empty() { "" } else { ". " };
    words::join(&mut look.left_text, &[case, dot, best, &more]);
}

fn hold(left: &Left, more: &str, look: &mut Look) {
    let (up, front) = (color(left.up), color(left.front));
    words::join(
        &mut look.left_text,
        &["Take it out like this: ", up, " on top, ", front, " in front.", more],
    );
}

/// `told` is the run whose case somebody has asked for.
pub(crate) fn look(practice: &Practice, told: Option<u32>, look: &mut Look) {
    look.set = SETS.iter().position(|s| *s == practice.set).unwrap_or(0) as u8;
    look.picked = practice.picked;
    let wants_part = look.page == ScreenPage::Part;
    let left = practice.left.as_ref().filter(|l| matches!(l.by, LeftBy::Stop(_)) == wants_part);
    if wants_part {
        words::copy(&mut look.left_title, "Solve part of it");
        words::copy(&mut look.left_text, "Tap where it should stop. The rest is yours.");
    } else {
        words::copy(&mut look.left_title, "Pick what to practice");
        words::copy(&mut look.left_text, "Tap a kind. The machine turns your cube into a case.");
    }
    let Some(left) = left else { return };
    if let Some(cube) = crate::look::whole(&left.cube) {
        (look.has_cube, look.cube) = (true, cube);
    }
    match left.by {
        LeftBy::Stop(at) => {
            let (place, rest) = stopped(at);
            words::join(&mut look.left_title, &["Solved up to ", place]);
            match &left.solved {
                Some(solved) => result(solved, "", look),
                None => {
                    let mut more = String::<48>::new();
                    let _ = write!(more, " {rest}");
                    hold(left, &more, look);
                }
            }
        }
        LeftBy::Set(set) => {
            words::join(&mut look.left_title, &[name(set), ", your turn"]);
            let mut case = String::<24>::new();
            if let Some(id) = &left.case {
                let _ = write!(case, "{} {id}", name(set));
            }
            match &left.solved {
                // It's no secret any more.
                Some(solved) => result(solved, &case, look),
                None => {
                    look.can_tell = left.case.is_some();
                    match &left.case {
                        Some(id) if told == Some(left.run) && set == Set::Pll => {
                            words::join(&mut look.left_text, &["It's the ", id, " perm."]);
                        }
                        Some(_) if told == Some(left.run) => {
                            words::join(&mut look.left_text, &["It's ", &case, "."]);
                        }
                        _ => hold(left, "", look),
                    }
                }
            }
        }
    }
}

pub(crate) fn again(again: &Again, look: &mut Look) {
    look.has_again = true;
    look.can_beat_again = again.page == AgainPage::Beat;
    words::copy(&mut look.again_name, &again.name);
    words::copy(&mut look.again_note, &again.note);
}
