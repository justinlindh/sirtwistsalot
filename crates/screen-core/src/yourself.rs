//! The machine repeats what a person did with a smart cube.
use core::fmt::Write;

use heapless::String;
use twist_screen::Yourself;

use crate::look::{Look, ScreenPage};
use crate::{timer, words};

pub(crate) fn look(solve: &Yourself, look: &mut Look) {
    look.has_yourself = true;
    words::copy(&mut look.yourself_time, &words::nearly(solve.ms, solve.near));
    if look.page != ScreenPage::Yourself {
        return;
    }
    let mut text = String::<48>::new();
    // The longest of these is shorter than its room.
    let _ = write!(text, "{} turns.{}", solve.turns, if solve.is_best { " Your best so far!" } else { "" });
    words::copy(&mut look.yourself_words, &text);
    if let Some(took) = solve.took_ms {
        let took = words::digits(took.into());
        words::join(
            &mut look.yourself_took,
            &["The machine needed ", &took, "\u{a0}s for it, at its present speed."],
        );
    }
    timer::bars(&solve.parts, look);
}
