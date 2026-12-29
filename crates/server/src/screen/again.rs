//! What was used last, to use it again with one tap. It outlasts a restart.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use twist_api::{Action, Event, PracticeSet, Race, RepeatPace, SolveStage};
use twist_machine::Machine;
use twist_screen::{Again, AgainPage};

use super::contest::{RaceChoice, api_level, level_name};
use super::text::sentences;
use crate::store::SqliteStore;

const KEY: &str = "used_last";

/// Solving and scrambling don't count, since Home has buttons for both.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Used {
    Practice {
        set: PracticeSet,
    },
    Part {
        stage: SolveStage,
    },
    Pattern {
        id: String,
    },
    Timer,
    Race,
    /// A solve of the library, by its id.
    Play {
        id: String,
        who: String,
        slow: bool,
    },
    Beat {
        id: String,
        who: String,
        ms: u32,
    },
    Surprise,
    Puppet,
    Duel,
    /// One's own solve, by its number.
    Yourself {
        id: i64,
        ms: u32,
        pace: RepeatPace,
    },
}

impl Used {
    /// `None` if the action alone doesn't tell what it was for.
    fn by(action: &Action) -> Option<Used> {
        match action {
            Action::Practice { set, .. } => Some(Used::Practice { set: *set }),
            Action::SolveUpTo { stage, .. } => Some(Used::Part { stage: *stage }),
            Action::Puppet => Some(Used::Puppet),
            Action::Pattern { id } => Some(Used::Pattern { id: id.clone() }),
            _ => None,
        }
    }

    pub fn to_screen(
        &self,
        pattern: impl Fn(&str) -> Option<String>,
        races: &Race,
        choice: RaceChoice,
    ) -> Option<Again> {
        let (name, note, page) = match self {
            Used::Practice { set } => {
                let title = format!("{} practice", twist_practice::title(*set, None));
                (title, "The next case", AgainPage::Practice)
            }
            Used::Part { stage } => (up_to(*stage), "The rest is yours", AgainPage::Part),
            Used::Pattern { id } => (pattern(id)?, "Pattern", AgainPage::Home),
            Used::Timer => ("Timer".into(), "The next scramble", AgainPage::Timer),
            Used::Race => {
                let level = api_level(choice.level);
                let ms = races.levels.iter().find(|l| l.level == level)?.ms;
                let (s, tenth) = (ms / 1000, ms % 1000 / 100);
                let time = match s {
                    ..60 => format!("{s}.{tenth}\u{a0}s"),
                    _ => format!("{}:{:02}", s / 60, s % 60),
                };
                return Some(Again {
                    name: sentences("Race the machine"),
                    note: sentences(&format!("{}, {time}", level_name(level))),
                    page: AgainPage::Race,
                });
            }
            Used::Play { who, slow, .. } => {
                (who.clone(), if *slow { "Slow motion" } else { "Watch it" }, AgainPage::Shown)
            }
            Used::Beat { who, ms, .. } => {
                let who = if who == "Your best" { "your best" } else { who };
                let note = format!("{}.{:02}\u{a0}s", ms / 1000, ms % 1000 / 10);
                return Some(Again {
                    name: sentences(&format!("Beat {who}")),
                    note: sentences(&note),
                    page: AgainPage::Beat,
                });
            }
            Used::Yourself { ms, pace, .. } => {
                let how = match pace {
                    RepeatPace::Real => "",
                    RepeatPace::Quarter => ", slow motion",
                    RepeatPace::Double => ", twice as fast",
                };
                let note = format!("{}.{:02}\u{a0}s{how}", ms / 1000, ms % 1000 / 10);
                return Some(Again {
                    name: sentences("Watch yourself"),
                    note: sentences(&note),
                    page: AgainPage::Yourself,
                });
            }
            Used::Duel => ("Duel".into(), "The next round", AgainPage::Duel),
            Used::Puppet => ("Puppet".into(), "Copies your hands", AgainPage::Puppet),
            Used::Surprise => ("Surprise me".into(), "A famous solve", AgainPage::Shown),
        };
        Some(Again { name: sentences(&name), note: sentences(note), page })
    }
}

/// Such as `Solve up to F2L`.
pub fn up_to(stage: SolveStage) -> String {
    twist_practice::title_after(stage).replacen("After", "Solve up to", 1)
}

#[derive(Clone)]
pub struct Last {
    now: Arc<watch::Sender<Option<Used>>>,
    store: Arc<SqliteStore>,
}

impl Last {
    pub fn new(store: Arc<SqliteStore>) -> Self {
        Last { now: Arc::new(watch::Sender::new(store.remembered(KEY))), store }
    }

    pub fn get(&self) -> Option<Used> {
        self.now.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Option<Used>> {
        self.now.subscribe()
    }

    pub fn note(&self, used: Used) {
        let new = Some(used);
        let changed = self.now.send_if_modified(|now| {
            let changed = *now != new;
            if changed {
                now.clone_from(&new);
            }
            changed
        });
        if changed {
            let store = self.store.clone();
            tokio::task::spawn_blocking(move || {
                if let Err(e) = store.remember(KEY, &new) {
                    tracing::warn!("what was used last couldn't be stored: {e}");
                }
            });
        }
    }

    /// Notes what is used from anywhere, such as the web page.
    pub async fn follow(self, machine: Machine) {
        let mut events = machine.subscribe().1;
        loop {
            match events.recv().await {
                Ok(Event::Run(run)) => {
                    if let Some(used) = Used::by(&run.action) {
                        self.note(used);
                    }
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    }
}
