//! Races against the machine: the levels, what to say, and what the main button does.
use core::fmt::Write;

use heapless::String;
use twist_screen::{Against, Contest, Heat, Level, Phase};

use crate::look::{Look, ScreenRace};
use crate::words;

pub(crate) const LEVELS: [Level; 4] = [Level::Even, Level::Easy, Level::Hard, Level::Full];
const HOLD: &str = "Hold until it turns green. Let go to start.";

/// The race against the machine, if that is what is on.
pub(crate) fn heat(contest: Option<&Contest>) -> Option<&Heat> {
    contest?.now.as_ref().filter(|h| matches!(h.against, Against::Machine(_)))
}

/// A clock that starts now counts for it.
pub(crate) fn waits(heat: &Heat) -> bool {
    matches!(heat.phase, Phase::Swap | Phase::Other | Phase::Ready)
}

/// The machine's half is over, or doesn't cover the page: the person has the clock.
pub(crate) fn is_beside(heat: &Heat) -> bool {
    heat.two_cubes && matches!(heat.phase, Phase::Ready | Phase::Going | Phase::Done)
}

/// Why resting a finger does nothing now.
pub(crate) fn not_yet(contest: Option<&Contest>) -> Option<&'static str> {
    match heat(contest).map(|h| h.phase) {
        None => Some("Tap Race first."),
        Some(Phase::Done) => Some("Tap Race again for the next one."),
        Some(Phase::Scramble | Phase::Machine | Phase::Again) => Some("The machine isn't done yet."),
        Some(Phase::Swap | Phase::Other | Phase::Ready | Phase::Going) => None,
    }
}

/// `fastest` is what the machine can do, which may be slower than Even.
fn outcome(heat: &Heat, level: Level, fastest: u32) -> String<96> {
    let mut out = String::new();
    let Some(result) = heat.result else { return out };
    let Some(won) = result.won else {
        let text = if heat.note.is_empty() { "You were alone this time." } else { &heat.note };
        let _ = out.push_str(text);
        return out;
    };
    // Times count in hundredths, so the difference does too.
    let apart = (result.ms / 10).abs_diff(heat.rival_ms / 10);
    let apart = words::digits(u64::from(apart) * 10);
    // The longest is shorter than its room.
    let _ = match won {
        true => write!(out, "You won by {apart}\u{a0}s!"),
        false => write!(out, "{apart}\u{a0}s behind."),
    };
    if let Some(even) = result.even_ms {
        let even = words::tenths(even.max(fastest));
        let _ = match (level, won) {
            (Level::Even, true) => write!(out, " It'll go for {even} next time."),
            (Level::Even, false) => write!(out, " It'll take {even} next time."),
            _ => write!(out, " Even is {even} now."),
        };
    }
    out
}

pub(crate) fn look(contest: &Contest, look: &mut Look) {
    let heat = heat(Some(contest));
    for (into, ms) in look.levels.iter_mut().zip(contest.levels_ms) {
        words::copy(into, &words::tenths(ms));
    }
    look.level = LEVELS.iter().position(|l| *l == contest.level).unwrap_or(0) as u8;
    look.two_cubes = contest.two_cubes;
    look.races = contest.won.len() as u8;
    for (into, won) in look.won.iter_mut().zip(&contest.won) {
        *into = *won;
    }
    let mut text = String::<32>::new();
    let _ = match contest.won.len() {
        0 => Ok(()),
        1 => write!(text, "Your first race"),
        n => write!(text, "You won {} of the last {n}", contest.won.iter().filter(|w| **w).count()),
    };
    words::copy(&mut look.won_text, &text);
    let level_ms = contest.levels_ms[usize::from(look.level)];
    let rival = heat.map_or(level_ms, |h| h.rival_ms);
    words::copy(&mut look.timer_machine, &words::digits(rival.into()));

    look.race = ScreenRace::Race;
    let words: &str = match heat {
        None if !contest.knows_you => "It takes a minute this time. Then it knows how fast you are.",
        None if contest.two_cubes => "One cube each. Both start when you let go.",
        None => "The machine goes first. Then you get the same scramble.",
        Some(heat) => {
            look.race = match heat.phase {
                Phase::Swap => ScreenRace::OtherCube,
                Phase::Done => ScreenRace::Again,
                _ => ScreenRace::NewScramble,
            };
            match heat.phase {
                Phase::Done => {
                    words::copy(&mut look.race_words, &outcome(heat, contest.level, contest.levels_ms[3]));
                    let ms = heat.result.map_or(0, |r| r.ms);
                    return words::copy(&mut look.timer_digits, &words::digits(ms.into()));
                }
                _ if !heat.note.is_empty() => &heat.note,
                Phase::Swap => "This one is yours. Take it out, and put your other cube in.",
                Phase::Scramble | Phase::Machine | Phase::Again | Phase::Other => {
                    "The machine is still at it."
                }
                Phase::Ready | Phase::Going if heat.limited => {
                    words::copy(&mut look.race_hint, HOLD);
                    return words::copy(&mut look.race_words, "Your turn! The machine can't go faster now.");
                }
                Phase::Ready | Phase::Going if heat.two_cubes => "Same scramble. It starts when you let go.",
                Phase::Ready | Phase::Going => "Your turn! Take the cube out. It has the same scramble.",
            }
        }
    };
    if heat.is_some_and(|h| h.phase == Phase::Ready) {
        words::copy(&mut look.race_hint, HOLD);
    }
    words::copy(&mut look.race_words, words);
}

/// How far the machine is while the person's clock runs.
pub(crate) fn bar(contest: Option<&Contest>, time: u64, look: &mut Look) {
    let Some(heat) = heat(contest).filter(|h| h.phase != Phase::Done) else { return };
    if !heat.note.is_empty() {
        return words::copy(&mut look.bar_words, &heat.note);
    }
    let whole = u64::from(heat.rival_ms.max(1));
    look.has_bar = true;
    look.bar = (time.min(whole) * 1000 / whole) as u16;
    let words = if time < whole { "The machine" } else { "The machine is done. Keep going!" };
    words::copy(&mut look.bar_words, words);
}
