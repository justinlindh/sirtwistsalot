//! The library of famous solves on the screen: where somebody looks at it, and what the machine has shown.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use rand::seq::IndexedRandom;
use twist_api::{
    Action, FamousSolve, Library, Outcome, PlayHow, RecordKind, RepeatPace, SolveSource, SolveSummary,
};
use twist_machine::Snapshot;
use twist_screen::{Famous, How, Mark, Row, Shown, Solve, Tag, Way};
use twist_types::Face;

use super::lists::Entries;
use super::text::{name, sentences};

/// Tells one solve from every other.
pub fn number(id: &str) -> u32 {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish() as u32
}

pub fn api_of(how: How) -> PlayHow {
    match how {
        How::Watch => PlayHow::Watch,
        How::Slow => PlayHow::Slow,
        How::Own => PlayHow::Own,
    }
}

/// Where somebody looks at the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub way: Way,
    /// The chosen solve. The open group is the one that it's in.
    pub id: Option<String>,
    /// The last famous one, for the way back from one's own.
    public: Option<String>,
}

impl Default for Page {
    fn default() -> Self {
        Page { way: Way::Records, id: None, public: None }
    }
}

pub enum Change {
    By(Way),
    Group(String),
    Solve(String),
    Any,
}

/// What a way to look shows around one solve.
struct Shelf<'a> {
    /// The name, how many solves, and whether any is new.
    groups: Vec<(String, usize, bool)>,
    group: Option<usize>,
    solves: Vec<&'a SolveSummary>,
}

fn is_famous(solve: &SolveSummary) -> bool {
    solve.source == SolveSource::Famous
}

fn group_of(solve: &SolveSummary, way: Way) -> Option<String> {
    let group = match way {
        Way::Players => Some(solve.player.clone()),
        Way::Competitions => solve.competition.clone(),
        Way::Years => solve.date.as_ref().map(|date| date.chars().take(4).collect()),
        Way::Records | Way::Yours => return None,
    };
    is_famous(solve).then(|| group.unwrap_or_default())
}

fn has_groups(way: Way) -> bool {
    matches!(way, Way::Players | Way::Competitions | Way::Years)
}

fn shelf<'a>(library: &'a Library, way: Way, id: Option<&str>) -> Shelf<'a> {
    let all = library.solves.iter();
    if !has_groups(way) {
        let mut solves: Vec<_> = match way {
            Way::Yours => all.filter(|s| !is_famous(s)).collect(),
            _ => all.filter(|s| is_famous(s) && s.record.is_some()).collect(),
        };
        match way {
            // The best one with a smart cube comes first.
            Way::Yours => solves.sort_by_key(|s| (s.source != SolveSource::SmartCube, -s.at.unwrap_or(0))),
            _ => solves.sort_by(|a, b| b.date.cmp(&a.date).then(a.ms.cmp(&b.ms))),
        }
        return Shelf { groups: Vec::new(), group: None, solves };
    }
    let mut groups = BTreeMap::<(String, String), Vec<&SolveSummary>>::new();
    for solve in all {
        if let Some(group) = group_of(solve, way) {
            groups.entry((group.to_lowercase(), group)).or_default().push(solve);
        }
    }
    let mut groups: Vec<(String, Vec<&SolveSummary>)> =
        groups.into_iter().map(|((_, group), solves)| (group, solves)).collect();
    if way == Way::Years {
        groups.reverse();
    }
    let holds = |(_, solves): &(String, Vec<&SolveSummary>)| solves.iter().any(|s| Some(&*s.id) == id);
    let group = groups.iter().position(holds).or((!groups.is_empty()).then_some(0));
    let mut solves = group.map(|g| groups[g].1.clone()).unwrap_or_default();
    match way {
        Way::Competitions => solves.sort_by(|a, b| b.date.cmp(&a.date).then(a.ms.cmp(&b.ms))),
        _ => solves.sort_by_key(|s| s.ms),
    }
    let groups =
        groups.into_iter().map(|(name, all)| (name, all.len(), all.iter().any(|s| s.is_new))).collect();
    Shelf { groups, group, solves }
}

impl Page {
    fn choose(&mut self, solve: &SolveSummary) {
        self.id = Some(solve.id.clone());
        if is_famous(solve) {
            self.public = self.id.clone();
        }
    }

    /// Keeps to what is there, since the library changes. At first that is the newest record.
    pub fn settle(&mut self, library: &Library) {
        let there = |id: &Option<String>| library.solves.iter().find(|s| Some(&s.id) == id.as_ref());
        let fits = |s: &&SolveSummary| match self.way {
            Way::Yours => !is_famous(s),
            Way::Records => is_famous(s) && s.record.is_some(),
            _ => is_famous(s),
        };
        let now = there(&self.id).filter(fits).or(there(&self.public).filter(fits));
        match now.or_else(|| shelf(library, self.way, None).solves.first().copied()) {
            Some(solve) => self.choose(solve),
            None => self.id = None,
        }
    }

    pub fn change(&mut self, library: &Library, change: Change) {
        match change {
            Change::By(way) => self.way = way,
            Change::Group(group) => {
                let inside = library.solves.iter().find(|s| group_of(s, self.way).as_ref() == Some(&group));
                let first =
                    inside.and_then(|s| shelf(library, self.way, Some(&s.id)).solves.first().copied());
                if let Some(solve) = first {
                    self.choose(solve);
                }
            }
            Change::Solve(id) => {
                if let Some(solve) = library.solves.iter().find(|s| s.id == id) {
                    self.choose(solve);
                }
            }
            Change::Any => {
                self.surprise(library, false);
            }
        }
        self.settle(library);
    }

    /// Another one than now. Those with turns come first. If there are none, `playable` finds nothing.
    pub fn surprise(&mut self, library: &Library, playable: bool) -> Option<String> {
        let famous: Vec<_> = library.solves.iter().filter(|s| is_famous(s)).collect();
        let with_turns: Vec<_> = famous.iter().copied().filter(|s| s.turns.is_some()).collect();
        let from = if with_turns.is_empty() && !playable { famous } else { with_turns };
        let others: Vec<_> = from.iter().copied().filter(|s| Some(&s.id) != self.id.as_ref()).collect();
        let from = if others.is_empty() { from } else { others };
        let solve = *from.choose(&mut rand::rng())?;
        self.choose(solve);
        if !shelf(library, self.way, self.id.as_deref()).solves.iter().any(|s| s.id == solve.id) {
            self.way = Way::Players;
        }
        self.id.clone()
    }
}

fn year(solve: &SolveSummary) -> &str {
    solve.date.as_deref().and_then(|date| date.get(..4)).unwrap_or_default()
}

/// Said below the name.
fn place(solve: &SolveSummary) -> String {
    match (&solve.competition, solve.source) {
        (Some(competition), _) if competition.contains(year(solve)) => competition.clone(),
        (Some(competition), _) => format!("{competition}, {}", year(solve)),
        (None, SolveSource::SmartCube) => "With your smart cube".into(),
        (None, _) => "Added here".into(),
    }
}

/// The famous person, or whose own solve it is.
pub fn who(solve: &SolveSummary) -> String {
    match solve.source {
        SolveSource::SmartCube => "Your best".into(),
        SolveSource::Famous | SolveSource::Own => solve.player.clone(),
    }
}

fn sign(solve: &SolveSummary) -> String {
    let record = match solve.record {
        Some(RecordKind::World) => "World record",
        Some(RecordKind::African) => "African record",
        Some(RecordKind::Asian) => "Asian record",
        Some(RecordKind::European) => "European record",
        Some(RecordKind::NorthAmerican) => "North American record",
        Some(RecordKind::Oceanian) => "Oceanian record",
        Some(RecordKind::SouthAmerican) => "South American record",
        Some(RecordKind::National) => "National record",
        None => "",
    };
    match solve.first_under {
        Some(under) => format!("First under {under}"),
        None if !record.is_empty() => record.into(),
        None if solve.average => "Average of 5".into(),
        None if solve.one_handed => "One-handed".into(),
        None => String::new(),
    }
}

fn tag(solve: &SolveSummary) -> Option<Tag> {
    match solve.first_under {
        Some(under) => Some(Tag::FirstUnder(u8::try_from(under).unwrap_or(u8::MAX))),
        None if solve.average => Some(Tag::Average),
        None if solve.one_handed => Some(Tag::OneHanded),
        None => None,
    }
}

fn row(solve: &SolveSummary, way: Way) -> Row {
    let about = match way {
        Way::Players => solve.competition.clone().unwrap_or_default(),
        _ => who(solve),
    };
    Row {
        id: number(&solve.id),
        name: sentences(&about),
        note: name(year(solve)),
        ms: Some(solve.ms),
        mark: if solve.is_new { Mark::New } else { Mark::Plain },
        tag: tag(solve),
        plays: solve.turns.is_some(),
        ..Row::default()
    }
}

pub fn stickers(cube: &str) -> Option<heapless::Vec<Face, 54>> {
    cube.chars().map(Face::from_letter).collect::<Option<heapless::Vec<Face, 54>>>().filter(|c| c.is_full())
}

fn solve(all: &FamousSolve) -> Solve {
    let summary = &all.summary;
    Solve {
        number: number(&summary.id),
        who: sentences(&who(summary)),
        place: sentences(&place(summary)),
        ms: summary.ms,
        turns: summary.turns.map(|n| u16::try_from(n).unwrap_or(u16::MAX)),
        by: all.turns_by.as_deref().map(sentences).unwrap_or_default(),
        sign: name(&sign(summary)),
        has_scramble: all.scramble.is_some(),
        cube: all.start.as_deref().and_then(stickers),
        takes_ms: None,
    }
}

/// All that the page needs of the library.
pub struct Now {
    pub groups: Entries,
    pub solves: Entries,
    pub famous: Famous,
    pub notice: String,
    /// The chosen solve.
    pub all: Option<FamousSolve>,
}

pub fn read(library: Library, page: &Page, all: Option<FamousSolve>) -> Now {
    let shelf = shelf(&library, page.way, page.id.as_deref());
    let about = |group: Option<&String>| {
        let mut hasher = DefaultHasher::new();
        (page.way as u8, group).hash(&mut hasher);
        hasher.finish() as u32
    };
    let group = shelf.group.map(|g| &shelf.groups[g].0);
    let place = |n: usize| u16::try_from(n).ok();
    let groups = shelf.groups.iter().map(|(title, count, new)| {
        let note = if *count == 1 { "1 solve".into() } else { format!("{count} solves") };
        let mark = if *new { Mark::New } else { Mark::Plain };
        (title.clone(), Row { name: sentences(title), note: name(&note), mark, ..Row::default() })
    });
    Now {
        solves: Entries {
            chosen: shelf.solves.iter().position(|s| Some(&s.id) == page.id.as_ref()).and_then(place),
            rows: shelf.solves.iter().map(|s| (s.id.clone(), row(s, page.way))).collect(),
            about: about(group),
        },
        famous: Famous {
            way: page.way,
            new: u16::try_from(library.new).unwrap_or(u16::MAX),
            can_surprise: library.solves.iter().any(|s| is_famous(s) && s.turns.is_some()),
            solve: all.as_ref().map(solve),
        },
        groups: Entries { chosen: shelf.group.and_then(place), rows: groups.collect(), about: about(None) },
        notice: library.notice,
        all,
    }
}

/// What the screen has asked to be shown, for the page after it.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub solve: SolveSummary,
    pub how: How,
    pub surprise: bool,
}

/// What to say below the name while it's played.
pub fn place_of(played: Option<&Played>, action: &Action) -> Option<String> {
    let Action::Repeat { name, done_ms, pace, .. } = action else { return None };
    if done_ms.is_some() {
        // One's own, from a smart cube.
        let fast = *pace == RepeatPace::Double;
        return Some(if fast { "Twice as fast" } else { "With your own pauses" }.into());
    }
    played.filter(|p| who(&p.solve) == *name).map(|p| place(&p.solve))
}

/// `None` unless the last run has shown what the screen asked for.
pub fn shown(now: &Snapshot, played: Option<&Played>) -> Option<Shown> {
    let last = now.last_run.as_ref().filter(|r| now.run.is_none() && r.outcome == Outcome::Done)?;
    let Action::Repeat { name, turns, turns_by, pace, .. } = &last.action else { return None };
    let played = played.filter(|p| {
        let how = match (turns, pace) {
            (None, _) => How::Own,
            (_, RepeatPace::Quarter) => How::Slow,
            _ => How::Watch,
        };
        who(&p.solve) == *name && p.how == how
    })?;
    let short = |n: u32| u16::try_from(n).unwrap_or(u16::MAX);
    let clock = last.times.clock;
    Some(Shown {
        number: number(&played.solve.id),
        how: played.how,
        surprise: played.surprise,
        who: sentences(name),
        ms: played.solve.ms,
        real_ms: clock.filter(|c| c.limited && played.how == How::Watch).map(|c| c.ms),
        turns: short(played.solve.turns.unwrap_or(0)),
        by: turns_by.as_deref().map(sentences).unwrap_or_default(),
        own: (played.how == How::Own)
            .then(|| (short(last.turns), clock.map(|c| c.ms).or(last.times.total_ms).unwrap_or(0))),
        has_turns: played.solve.turns.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(id: &str, player: &str, ms: u32, competition: &str, date: &str) -> SolveSummary {
        SolveSummary {
            id: id.into(),
            source: SolveSource::Famous,
            player: player.into(),
            ms,
            competition: Some(competition.into()),
            date: Some(date.into()),
            until: None,
            at: None,
            one_handed: false,
            average: false,
            record: None,
            first_under: None,
            turns: None,
            has_scramble: true,
            is_new: false,
        }
    }

    fn library() -> Library {
        let record = |s: SolveSummary| SolveSummary { record: Some(RecordKind::World), ..s };
        let own = |id: &str, source, at| SolveSummary {
            source,
            at: Some(at),
            competition: None,
            date: None,
            ..one(id, "Mia", 20_000, "", "")
        };
        Library {
            solves: vec![
                record(one("a", "zoe", 9000, "Open", "2019-02-01")),
                record(SolveSummary {
                    turns: Some(40),
                    is_new: true,
                    ..one("b", "Ada", 7000, "Open", "2021-02-01")
                }),
                one("c", "Ada", 6000, "Finals 2020", "2020-05-01"),
                own("d", SolveSource::Own, 5),
                own("best", SolveSource::SmartCube, 1),
            ],
            new: 1,
            notice: "Thanks.".into(),
        }
    }

    fn ids(library: &Library, page: &Page) -> String {
        shelf(library, page.way, page.id.as_deref())
            .solves
            .iter()
            .map(|s| &*s.id)
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn it_opens_at_the_newest_record_and_keeps_the_solve_on_the_way() {
        let (all, mut page) = (library(), Page::default());
        page.settle(&all);
        assert_eq!((ids(&all, &page).as_str(), page.id.as_deref()), ("b a", Some("b")));
        for (way, list, group) in
            [(Way::Players, "c b", 0), (Way::Competitions, "b a", 1), (Way::Years, "b", 0)]
        {
            page.change(&all, Change::By(way));
            assert_eq!((ids(&all, &page).as_str(), page.id.as_deref()), (list, Some("b")), "{way:?}");
            assert_eq!(shelf(&all, way, page.id.as_deref()).group, Some(group));
        }
        // One's own come from nowhere else, and afterwards it goes on where it was.
        page.change(&all, Change::By(Way::Yours));
        assert_eq!((ids(&all, &page).as_str(), page.id.as_deref()), ("best d", Some("best")));
        page.change(&all, Change::By(Way::Players));
        assert_eq!(page.id.as_deref(), Some("b"));
        page.change(&all, Change::Group("zoe".into()));
        assert_eq!((ids(&all, &page).as_str(), page.id.as_deref()), ("a", Some("a")));
        page.change(&all, Change::By(Way::Records));
        page.change(&all, Change::Solve("b".into()));
        assert_eq!(page.id.as_deref(), Some("b"));
    }

    #[test]
    fn an_empty_library_and_a_solve_that_is_gone_do_no_harm() {
        let empty = Library { solves: vec![], new: 0, notice: String::new() };
        let mut page = Page::default();
        for way in [Way::Records, Way::Players, Way::Competitions, Way::Years, Way::Yours] {
            page.change(&empty, Change::By(way));
            page.change(&empty, Change::Any);
            assert_eq!((page.id.clone(), page.surprise(&empty, true)), (None, None));
            assert_eq!(read(library(), &page, None).famous.solve, None);
        }
        let mut page = Page { id: Some("gone".into()), ..Page::default() };
        page.settle(&library());
        assert_eq!(page.id.as_deref(), Some("b"));
    }

    #[test]
    fn a_surprise_has_turns_and_shows_where_it_is_kept() {
        let mut all = library();
        let mut page = Page { way: Way::Yours, ..Page::default() };
        assert_eq!(page.surprise(&all, true).as_deref(), Some("b"), "the only one with turns");
        assert_eq!(page.way, Way::Players);
        all.solves[1].turns = None;
        assert_eq!(page.surprise(&all, true), None);
        for _ in 0..20 {
            let before = page.id.clone();
            page.change(&all, Change::Any);
            assert_ne!(page.id, before, "always another one");
        }
    }

    #[test]
    fn rows_say_what_sets_a_solve_apart() {
        let all = library();
        let page = Page { way: Way::Players, id: Some("b".into()), public: None };
        let now = read(library(), &page, None);
        let row = |n: usize| &now.solves.rows[n].1;
        assert_eq!(
            (row(0).name.as_str(), row(0).note.as_str(), row(0).plays),
            ("Finals 2020", "2020", false)
        );
        assert_eq!(
            (row(1).mark, row(1).tag, row(1).plays, now.solves.chosen),
            (Mark::New, None, true, Some(1))
        );
        let group = &now.groups.rows[0].1;
        assert_eq!((group.name.as_str(), group.note.as_str(), group.mark), ("Ada", "2 solves", Mark::New));
        assert_eq!(now.groups.rows[1].1.note, "1 solve");
        // The year isn't said twice.
        assert_eq!(
            (place(&all.solves[1]), place(&all.solves[2])),
            ("Open, 2021".into(), "Finals 2020".into())
        );
    }
}
