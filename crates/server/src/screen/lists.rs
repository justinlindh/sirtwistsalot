//! What the screen can show as a list. It asks for the rows that it needs, so a list may have any length.

use twist_api::{SettingKind, Time, TimeSource};
use twist_cube::Cube;
use twist_machine::Machine;
use twist_machine::store::Result;
use twist_screen::{List, Picture, ROWS, Row, Rows, Table};
use twist_types::Face;

use super::text::name;
use crate::store::SqliteStore;

pub const PROFILE: &str = "motion.profile";

/// A list that is at hand, with what each row stands for.
#[derive(Default, PartialEq)]
pub struct Entries {
    pub rows: Vec<(String, Row)>,
    pub chosen: Option<u16>,
    /// Which list it is, if it can become quite another one.
    pub about: u32,
}

struct Known {
    revision: u16,
    /// Since this revision, every row has stood for the same thing.
    same_since: u16,
    entries: Entries,
}

impl Known {
    /// True if the screen has to hear of it.
    fn change(&mut self, new: Entries) -> bool {
        if new == self.entries {
            return false;
        }
        if new.rows != self.entries.rows {
            self.revision = self.revision.wrapping_add(1);
        }
        let keys = |entries: &Entries| entries.rows.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>();
        if keys(&new) != keys(&self.entries) {
            self.same_since = self.revision;
        }
        self.entries = new;
        true
    }
}

/// The times of a session stay in the store. Only how many there are is known here.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Times {
    pub session: i64,
    pub count: u32,
    /// Grows with every change to any time.
    pub version: u64,
}

/// A revision never means two things, not even after the program was started anew.
pub struct Lists {
    patterns: Known,
    speeds: Known,
    sessions: Known,
    cases: Known,
    groups: Known,
    solves: Known,
    times: Times,
    /// What the first revision was.
    first: u16,
}

fn short(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

fn patterns(machine: &Machine) -> Entries {
    let front = |cube: &str| {
        let letters = cube.parse::<Cube>().ok()?.to_string();
        let mut stickers = letters.chars().skip(18).map_while(Face::from_letter);
        Some(Picture::new([(); 9].map(|()| stickers.next().unwrap_or(Face::F))))
    };
    let row = |p: twist_api::Pattern| {
        let row = Row { name: name(&p.name), picture: front(&p.cube), ..Row::default() };
        (p.id, row)
    };
    Entries { rows: machine.patterns().into_iter().map(row).collect(), ..Entries::default() }
}

fn speeds(machine: &Machine) -> Entries {
    let kind = machine.schema().into_iter().find(|d| d.key == PROFILE).map(|d| d.kind);
    let Some(SettingKind::Choice { options }) = kind else { return Entries::default() };
    let now = machine.snapshot().settings.values.get(PROFILE).cloned();
    let now = now.as_ref().and_then(|v| v.as_str());
    Entries {
        chosen: options.iter().position(|o| Some(o.value.as_str()) == now).map(short),
        rows: options
            .into_iter()
            .map(|o| (o.value, Row { name: name(&o.label), ..Row::default() }))
            .collect(),
        about: 0,
    }
}

impl Lists {
    pub fn new(machine: &Machine) -> Self {
        // Another number at each start, in case the screen still shows the lists from before.
        let first = twist_machine::wall_clock()() as u16;
        let known = |entries| Known { revision: first, same_since: first, entries };
        Lists {
            patterns: known(patterns(machine)),
            speeds: known(speeds(machine)),
            // These follow from the store.
            sessions: known(Entries::default()),
            cases: known(Entries::default()),
            groups: known(Entries::default()),
            solves: known(Entries::default()),
            times: Times { session: 0, count: 0, version: 0 },
            first,
        }
    }

    fn known(&self, list: List) -> Option<&Known> {
        match list {
            List::Patterns => Some(&self.patterns),
            List::Speeds => Some(&self.speeds),
            List::Sessions => Some(&self.sessions),
            List::Cases => Some(&self.cases),
            List::Groups => Some(&self.groups),
            List::Solves => Some(&self.solves),
            List::Times => None,
        }
    }

    fn times_revision(&self) -> u16 {
        self.first.wrapping_add(self.times.version as u16)
    }

    /// All but these two have to be read first.
    pub fn is_read(&self, list: List) -> bool {
        matches!(list, List::Patterns | List::Speeds) || self.times.session != 0
    }

    pub fn table(&self, list: List) -> Table {
        match self.known(list) {
            Some(Known { revision, entries, .. }) => Table {
                list,
                revision: *revision,
                count: short(entries.rows.len()),
                chosen: entries.chosen,
                about: entries.about,
            },
            None => Table {
                list,
                revision: self.times_revision(),
                count: short(self.times.count as usize),
                chosen: None,
                about: self.times.session as u32,
            },
        }
    }

    /// The rows of a list that is at hand.
    pub fn rows(&self, list: List, from: u16) -> Option<Rows> {
        let Known { revision, entries, .. } = self.known(list)?;
        let rows = entries.rows.iter().skip(from.into()).take(ROWS).map(|(_, row)| row.clone()).collect();
        Some(Rows { list, revision: *revision, from, rows })
    }

    /// What this row stands for, unless that has changed since.
    pub fn picked(&self, list: List, revision: u16, index: u16) -> Option<&str> {
        let known = self.known(list)?;
        let age = |of: u16| known.revision.wrapping_sub(of);
        if age(revision) > age(known.same_since) {
            return None;
        }
        known.entries.rows.get(usize::from(index)).map(|(key, _)| key.as_str())
    }

    pub fn pattern(&self, id: &str) -> Option<String> {
        let mut rows = self.patterns.entries.rows.iter();
        rows.find(|(key, _)| key == id).map(|(_, row)| row.name.to_string())
    }

    // Each of these says whether the screen has to hear of it.

    pub fn check_speeds(&mut self, machine: &Machine) -> bool {
        self.speeds.change(speeds(machine))
    }

    pub fn change_sessions(&mut self, new: Entries) -> bool {
        self.sessions.change(new)
    }

    pub fn change_cases(&mut self, new: Entries) -> bool {
        self.cases.change(new)
    }

    pub fn change_groups(&mut self, new: Entries) -> bool {
        self.groups.change(new)
    }

    pub fn change_solves(&mut self, new: Entries) -> bool {
        self.solves.change(new)
    }

    pub fn change_times(&mut self, new: Times) -> bool {
        let changed = new != self.times;
        self.times = new;
        changed
    }

    pub fn session(&self) -> i64 {
        self.times.session
    }
}

fn source(time: &Time) -> &'static str {
    match time.source {
        TimeSource::Touchscreen => "Touchscreen",
        TimeSource::Mat => "Mat",
        TimeSource::SmartCube => "Smart cube",
        TimeSource::Typed => "Typed",
        TimeSource::Page => "Web page",
    }
}

fn row(time: &Time) -> Row {
    let machine = |ms: u32| {
        // As everywhere on the screen.
        let hundredths = (ms + 5) / 10;
        name(&format!("The machine: {}.{:02}", hundredths / 100, hundredths % 100))
    };
    Row {
        id: super::yours::id(time.id),
        name: name(time.case.as_deref().unwrap_or(source(time))),
        note: time.machine_ms.map(machine).unwrap_or_default(),
        ms: Some(time.ms),
        near: super::yours::near(time.unsure_ms),
        plays: super::yours::can_repeat(time),
        ..Row::default()
    }
}

/// Four times of this session, from the newest on.
pub fn times(store: &SqliteStore, session: i64, revision: u16, from: u16) -> Result<Rows> {
    let times = store.session_times(session, from.into(), ROWS as u32)?;
    Ok(Rows { list: List::Times, revision, from, rows: times.iter().map(row).collect() })
}
