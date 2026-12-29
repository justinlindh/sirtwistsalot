//! The library of famous solves: how its file looks, what may be in it, and the one that ships with the
//! program. `famous/README.md` says how to add to it.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

pub mod check;

pub use check::{Solve, Wrong, solve};

/// The file as it was when this program was built.
pub const BUILT_IN: &str = include_str!("../../../famous/solves.json");

/// Goes up when an older program could no longer make sense of the file.
pub const FORMAT: u32 = 1;

const MOST_SOLVES: usize = 2000;
pub const LONGEST_NAME: usize = 80;
const LONGEST_COMPETITION: usize = 120;
const LONGEST_WHY: usize = 200;
const LONGEST_LINK: usize = 300;
/// An hour, in hundredths of a second.
const LONGEST_TIME: u32 = 360_000;

/// In hundredths of a second, as competitions count. Written like `9.86` or `1:02.45`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Time(pub u32);

impl Time {
    pub fn ms(self) -> u32 {
        self.0 * 10
    }

    fn read(text: &str) -> Option<Time> {
        let (minutes, seconds) = text.split_once(':').unwrap_or(("0", text));
        let (seconds, hundredths) = seconds.split_once('.')?;
        let digits = |t: &str| !t.is_empty() && t.len() <= 3 && t.bytes().all(|b| b.is_ascii_digit());
        if ![minutes, seconds, hundredths].into_iter().all(digits) {
            return None;
        }
        let number = |t: &str| t.parse::<u32>().ok();
        let time = Time((number(minutes)? * 60 + number(seconds)?) * 100 + number(hundredths)?);
        // There is one way to write each time.
        (time.to_string() == text && (1..=LONGEST_TIME).contains(&time.0)).then_some(time)
    }
}

impl std::fmt::Display for Time {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (seconds, hundredths) = (self.0 / 100, self.0 % 100);
        match seconds {
            0..60 => write!(f, "{seconds}.{hundredths:02}"),
            _ => write!(f, "{}:{:02}.{hundredths:02}", seconds / 60, seconds % 60),
        }
    }
}

impl Serialize for Time {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Time {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        Time::read(&text).ok_or_else(|| serde::de::Error::custom("a time that isn't written like 9.86"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    #[serde(rename = "3x3")]
    Normal,
    #[serde(rename = "one-handed")]
    OneHanded,
}

/// In the short forms of the World Cube Association.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Record {
    #[serde(rename = "WR")]
    World,
    #[serde(rename = "AfR")]
    African,
    #[serde(rename = "AsR")]
    Asian,
    #[serde(rename = "ER")]
    European,
    #[serde(rename = "NAR")]
    NorthAmerican,
    #[serde(rename = "OcR")]
    Oceanian,
    #[serde(rename = "SAR")]
    SouthAmerican,
    #[serde(rename = "NR")]
    National,
}

/// One solve, or an average of five.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Small letters, digits and dashes. It stays the same for good.
    pub id: String,
    pub player: String,
    pub time: Time,
    pub event: Event,
    pub competition: String,
    /// Such as `2018-11-24`. The first day of the competition if nobody knows the day of the solve.
    pub date: String,
    /// The last day of the competition, if nobody knows the day of the solve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<String>,
    /// Which of the five in that round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u8>,
    /// Only for an average: its five times, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<[Time; 5]>,
    /// The average that this solve is a part of, if that is what it's known for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of_average: Option<Time>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<Record>,
    /// It was the first one under so many seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_under: Option<u32>,
    /// Why it's known, in a line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// The page with the results of the competition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub results: Option<String>,
    /// A page about this solve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scramble: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns: Option<String>,
    /// Who worked out the turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns_by: Option<String>,
}

/// Characters that aren't seen, or that change how the text around them is shown.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// Text for one line, that can't change how anything around it is shown.
fn is_plain(text: &str, longest: usize) -> bool {
    !text.is_empty() && text.trim() == text && text.chars().count() <= longest && !text.contains(hidden)
}

/// Makes such text out of what somebody typed.
pub fn tidy(text: &str) -> String {
    let words = text.split_whitespace().map(|w| w.replace(hidden, "")).filter(|w| !w.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

fn is_day(text: &str) -> bool {
    text.len() == 10 && chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok()
}

fn is_link(text: &str) -> bool {
    text.starts_with("https://") && is_plain(text, LONGEST_LINK) && !text.contains(char::is_whitespace)
}

fn is_id(text: &str) -> bool {
    let fits = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    (1..=80).contains(&text.len()) && text.bytes().all(fits) && !text.starts_with(OWN)
}

/// Solves that aren't from the library begin with this, so no entry of it may.
pub const OWN: &str = "yours-";

impl Entry {
    /// The scramble and turns, if both are there.
    pub fn solve(&self) -> Option<Result<Solve, Wrong>> {
        Some(solve(self.scramble.as_deref()?, self.turns.as_deref()?))
    }

    /// Why it can't be used, without anything from its turns.
    fn trouble(&self) -> Option<&'static str> {
        let plain = |text: &Option<String>, longest| text.as_ref().is_none_or(|t| is_plain(t, longest));
        let average = self.times.map(|mut times| {
            times.sort();
            // Without the best and the worst, rounded to the nearest hundredth.
            Time((times[1..4].iter().map(|t| t.0).sum::<u32>() * 2 + 3) / 6)
        });
        let rules = [
            (is_id(&self.id), "its id"),
            (is_plain(&self.player, LONGEST_NAME), "the player"),
            (is_plain(&self.competition, LONGEST_COMPETITION), "the competition"),
            (is_day(&self.date), "the date"),
            (self.until.as_ref().is_none_or(|u| is_day(u) && *u > self.date), "the last day"),
            (plain(&self.round, LONGEST_NAME), "the round"),
            (self.attempt.is_none_or(|a| (1..=5).contains(&a)), "the attempt"),
            (average.is_none_or(|a| a == self.time), "the average"),
            (average.is_none() || (self.of_average, self.attempt) == (None, None), "the average"),
            (self.first_under.is_none_or(|s| self.time.0 < s.saturating_mul(100)), "what it was first under"),
            (plain(&self.why, LONGEST_WHY), "why it's known"),
            (self.results.as_ref().is_none_or(|l| is_link(l)), "the page with the results"),
            (self.link.as_ref().is_none_or(|l| is_link(l)), "the link"),
            (average.is_none() || self.scramble.is_none(), "the scramble of an average"),
            (self.scramble.as_deref().is_none_or(|s| check::scrambled(s).is_ok()), "the scramble"),
            (self.turns.is_none() || self.scramble.is_some(), "turns without a scramble"),
            (self.solve().is_none_or(|s| s.is_ok()), "the turns, which don't solve the cube"),
            (plain(&self.turns_by, LONGEST_NAME), "who worked out the turns"),
            (self.turns.is_some() == self.turns_by.is_some(), "who worked out the turns"),
        ];
        rules.into_iter().find(|(good, _)| !good).map(|(_, what)| what)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    /// The day of the last change to the file. Of two lists, the later one counts.
    pub updated: String,
    /// The day of the World Cube Association's export that the results come from.
    pub export: String,
    /// What the World Cube Association asks to be shown with its results.
    pub notice: String,
    pub solves: Vec<Entry>,
    /// What was wrong with entries that can't be used.
    pub left_out: Vec<String>,
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum Unusable {
    #[error("it needs a newer version of this program")]
    Newer,
    #[error("{0}")]
    Broken(String),
}

#[derive(Deserialize)]
struct File {
    updated: String,
    export: String,
    notice: String,
    solves: Vec<Value>,
}

impl List {
    /// Reads a file. An entry that can't be used is left out, and the others stay.
    pub fn read(text: &str) -> Result<List, Unusable> {
        let broken = |e: serde_json::Error| Unusable::Broken(e.to_string());
        let file: Value = serde_json::from_str(text).map_err(broken)?;
        match file["format"].as_u64() {
            Some(n) if n > FORMAT.into() => return Err(Unusable::Newer),
            Some(n) if n == u64::from(FORMAT) => {}
            _ => return Err(Unusable::Broken("it isn't a list of famous solves".into())),
        }
        let File { updated, export, notice, solves } = serde_json::from_value(file).map_err(broken)?;
        if !is_day(&updated) || !is_day(&export) || !is_plain(&notice, 500) {
            return Err(Unusable::Broken("its dates or its notice can't be right".into()));
        }
        let mut list = List { updated, export, notice, solves: Vec::new(), left_out: Vec::new() };
        for (i, entry) in solves.into_iter().enumerate() {
            if i >= MOST_SOLVES {
                list.left_out.push(format!("everything after {MOST_SOLVES} solves"));
                break;
            }
            let trouble = match serde_json::from_value::<Entry>(entry) {
                // What a parser says may repeat a part of the entry.
                Err(_) => Some("a field that is missing or can't be read"),
                Ok(e) => match e.trouble() {
                    None if list.solves.iter().any(|s| s.id == e.id) => Some("an id that is taken"),
                    None => {
                        list.solves.push(e);
                        None
                    }
                    wrong => wrong,
                },
            };
            if let Some(what) = trouble {
                list.left_out.push(format!("number {}, because of {what}", i + 1));
            }
        }
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Made up, like every solve in these tests.
    fn entry() -> Value {
        json!({
            "id": "made-up-9-86", "player": "Made-up Molly", "time": "9.86", "event": "3x3",
            "competition": "Kitchen Table Open", "date": "2012-05-05", "results": "https://example.com/results",
            "scramble": "R U2 F'", "turns": "F U2 R' y", "turns_by": "Made-up Max",
        })
    }

    fn with(changes: Value) -> Value {
        let mut entry = entry();
        for (name, value) in changes.as_object().unwrap() {
            entry[name] = value.clone();
        }
        entry
    }

    fn file(solves: Vec<Value>) -> Value {
        json!({ "format": 1, "updated": "2020-01-02", "export": "2020-01-01", "notice": "Made up.", "solves": solves })
    }

    fn read(solves: Vec<Value>) -> List {
        List::read(&file(solves).to_string()).unwrap()
    }

    #[test]
    fn a_whole_entry_is_read() {
        let list = read(vec![entry(), with(json!({"id": "b", "colour": "a field from the future"}))]);
        assert_eq!((list.solves.len(), list.left_out.len()), (2, 0));
        assert_eq!(list.solves[0].time.ms(), 9860);
        assert_eq!(list.solves[0].solve().unwrap().unwrap().count(), 3);
        let average = json!({
            "scramble": null, "turns": null, "turns_by": null, "time": "3.51",
            "times": ["3.68", "4.61", "3.39", "3.41", "3.45"],
        });
        assert_eq!(read(vec![with(average)]).left_out, Vec::<String>::new());
    }

    #[test]
    fn a_bad_entry_is_left_out_alone() {
        for (changes, what) in [
            (json!({"id": "Upper"}), "its id"),
            (json!({"id": "yours-1"}), "its id"),
            (json!({"player": ""}), "the player"),
            (json!({"player": "a\u{202e}b"}), "the player"),
            (json!({"player": "a".repeat(81)}), "the player"),
            (json!({"player": 7}), "a field"),
            (json!({"time": "9.8"}), "a field"),
            (json!({"time": 9.86}), "a field"),
            (json!({"time": "0:09.86"}), "a field"),
            (json!({"event": "4x4"}), "a field"),
            (json!({"record": "XR"}), "a field"),
            (json!({"competition": "a\nb"}), "the competition"),
            (json!({"date": "2012-02-30"}), "the date"),
            (json!({"date": "2012-5-5"}), "the date"),
            (json!({"until": "2012-05-05"}), "the last day"),
            (json!({"attempt": 6}), "the attempt"),
            (json!({"first_under": 9}), "what it was first under"),
            (json!({"why": "a".repeat(201)}), "why it's known"),
            (json!({"results": "javascript:alert(1)"}), "the page with the results"),
            (json!({"link": "http://example.com"}), "the link"),
            (json!({"scramble": "R U2 Q"}), "the scramble"),
            (json!({"scramble": null}), "turns without a scramble"),
            (json!({"turns": "F U2 R"}), "the turns"),
            (json!({"turns_by": null}), "who worked out"),
            (json!({"turns": null}), "who worked out"),
            (json!({"times": ["1.00", "1.00", "1.00", "1.00", "1.00"]}), "the average"),
        ] {
            let list = read(vec![with(changes.clone()), with(json!({"id": "good"}))]);
            assert_eq!(list.solves.len(), 1, "{changes}");
            assert!(list.left_out[0].contains(what), "{changes}: {:?}", list.left_out);
            assert!(!list.left_out[0].contains("U2"), "{:?}", list.left_out);
        }
        let twice = read(vec![entry(), entry()]);
        assert_eq!((twice.solves.len(), twice.left_out.len()), (1, 1));
    }

    #[test]
    fn a_file_that_makes_no_sense_is_refused() {
        let mut newer = file(vec![entry()]);
        newer["format"] = json!(2);
        newer["solves"] = json!("something else entirely");
        assert_eq!(List::read(&newer.to_string()), Err(Unusable::Newer));
        let mut undated = file(vec![]);
        undated["updated"] = json!("soon");
        for text in
            ["", "[]", "{}", "404: Not Found", r#"{"format": 0}"#, r#"{"format": 1}"#, &undated.to_string()]
        {
            assert!(matches!(List::read(text), Err(Unusable::Broken(_))), "{text}");
        }
        assert!(List::read(&file(vec![]).to_string()).unwrap().solves.is_empty());
    }

    #[test]
    fn typed_text_is_tidied() {
        for (typed, tidied) in
            [("  Made-up\n Molly ", "Made-up Molly"), ("a\u{202e}b\u{200b}", "ab"), ("a \u{feff} b\t", "a b")]
        {
            assert_eq!(tidy(typed), tidied);
        }
    }

    #[test]
    fn times_are_written_in_one_way() {
        for (text, hundredths) in
            [("0.01", 1), ("2.51", 251), ("59.99", 5999), ("1:02.45", 6245), ("60:00.00", 360_000)]
        {
            assert_eq!(Time::read(text), Some(Time(hundredths)));
            assert_eq!(Time(hundredths).to_string(), text);
        }
        for text in [
            "", ".", "0.00", "2.5", "2.510", "02.51", "+2.51", "2,51", "62.45", "1:2.45", "60:00.01",
            "9999.00", "2.51 ",
        ] {
            assert_eq!(Time::read(text), None, "{text}");
        }
    }
}
