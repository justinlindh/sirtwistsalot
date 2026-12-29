//! The note about the present step, as a shell script can write it:
//!
//! ```sh
//! printf 'card\nRepairing the data partition.\n' > /run/sirtwist-startup
//! ```
//!
//! | First line | Then |
//! |---|---|
//! | `card` | What is being done with the memory card. May be left out |
//! | `program` | The same for what comes after it, until the program runs |
//! | `card trouble`, `program trouble` | A line on what happened, and one on what to do |
//! | `restart` | Nothing. The Pi is about to restart |
//! | `end` | Nothing. The program speaks for itself now |

use twist_screen::{Progress, Starting};

#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // There is one at a time.
pub enum Note {
    Say(Progress),
    End,
}

/// `None` for one that is still being written, or that makes no sense.
pub fn read(text: &str) -> Option<Note> {
    let mut lines = text.strip_suffix('\n')?.lines();
    let step = lines.next()?.trim();
    let mut line = || lines.next().unwrap_or_default().trim();
    let starting = match step {
        "card" => Starting::card(line()),
        "program" => Starting::program(line()),
        "card trouble" => Starting::card("").failed(line(), line()),
        "program trouble" => Starting::program("").failed(line(), line()),
        "restart" => return Some(Note::Say(Progress::Restarting)),
        "end" => return Some(Note::End),
        _ => return None,
    };
    Some(Note::Say(Progress::Starting(starting)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starting(text: &str) -> Starting {
        match read(text) {
            Some(Note::Say(Progress::Starting(starting))) => starting,
            other => panic!("{text:?} became {other:?}"),
        }
    }

    #[test]
    fn every_kind_of_note_is_understood() {
        assert_eq!(starting("card\n"), Starting::card(""));
        assert_eq!(starting("card\nChecking it.\n"), Starting::card("Checking it."));
        assert_eq!(starting("program\n"), Starting::program(""));
        assert_eq!(
            starting("card trouble\nIt's full.\nTake another.\n"),
            Starting::card("").failed("It's full.", "Take another.")
        );
        assert_eq!(starting("program trouble\nIt's gone.\n"), Starting::program("").failed("It's gone.", ""));
        assert_eq!(read("restart\n"), Some(Note::Say(Progress::Restarting)));
        assert_eq!(read("end\n"), Some(Note::End));
    }

    #[test]
    fn half_a_note_and_nonsense_say_nothing() {
        for text in ["", "\n", "ca", "card", "card\nRepai", "cards\n", "trouble\n"] {
            assert_eq!(read(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_long_text_is_cut_and_never_fails() {
        let about = starting(&format!("card\n{}\n", "é".repeat(500))).about;
        assert_eq!(about.as_str(), "é".repeat(24));
    }
}
