//! What the start of the Pi found out about its memory card.

use std::fs;

use twist_api::Problem;
use twist_machine::problem;

/// Written by `deploy/files/data-partition`, one word for each part of the card.
const REPORT: &str = "/run/sirtwist-storage";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Storage {
    /// Whether the power may be cut at any moment. `None` where nobody knows, such as on a
    /// developer's computer.
    pub power_safe: Option<bool>,
    data: Data,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Data {
    #[default]
    Kept,
    /// The partition was beyond repair and was made anew.
    Remade,
    /// Nothing can be stored, so the data is in memory.
    Memory,
}

impl Storage {
    pub fn here() -> Self {
        fs::read_to_string(REPORT).map_or_else(|_| Self::default(), |text| Self::parse(&text))
    }

    fn parse(text: &str) -> Self {
        let value = |name| text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('='));
        Storage {
            power_safe: value("root").map(|v| v == "protected"),
            data: match value("data") {
                Some("remade") => Data::Remade,
                Some("memory") => Data::Memory,
                _ => Data::Kept,
            },
        }
    }

    /// `known` is what the database has to say itself.
    pub fn notice(&self, known: Option<Problem>) -> Option<Problem> {
        match self.data {
            Data::Kept => known,
            Data::Remade => known.or_else(|| Some(problem::data_lost(false))),
            Data::Memory => Some(problem::data_in_memory()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worst_news_wins() {
        let notice = |text: &str, known| Storage::parse(text).notice(known).map(|p| p.message);
        let restored = problem::data_lost(true);
        assert_eq!(notice("root=protected\ndata=kept\n", None), None);
        assert_eq!(notice("data=remade\n", Some(restored.clone())), Some(restored.message.clone()));
        assert_eq!(notice("data=remade\n", None), Some(problem::data_lost(false).message));
        assert_eq!(notice("data=memory\n", Some(restored)), Some(problem::data_in_memory().message));
    }

    #[test]
    fn only_a_protected_root_is_safe() {
        assert_eq!(Storage::parse("root=protected\n").power_safe, Some(true));
        assert_eq!(Storage::parse("root=open\n").power_safe, Some(false));
        assert_eq!(Storage::parse("").power_safe, None);
    }
}
