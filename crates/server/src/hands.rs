//! Which cube from the machine is in somebody's hands, so that its scramble is kept with their time.
//!
//! No scramble is better than a wrong one. So there is one only from the moment the machine is opened after a
//! run until the next time, the next run, or another cube inside.

use std::sync::Arc;

use tokio::sync::broadcast::error::RecvError;
use twist_api::{Action, Event, Outcome};
use twist_machine::Machine;

use crate::store::SqliteStore;

/// What the machine made of a cube.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Given {
    /// In ordinary notation.
    pub scramble: Option<String>,
    /// Such as `PLL T` or `After F2L`, for practice.
    pub case: Option<String>,
    /// What the machine took for the same scramble, in a race.
    pub machine_ms: Option<u32>,
}

#[derive(Debug, Default)]
pub struct Hands {
    given: Option<Given>,
    /// Of a race whose scramble is about to be known.
    machine_ms: Option<u32>,
    /// How the cube lay in the machine after the run.
    cube: Option<String>,
    /// When the machine was opened, in Unix milliseconds.
    opened_at: Option<i64>,
    /// The number of the time that was kept with it.
    used_by: Option<i64>,
}

impl Hands {
    /// A run ended well, and `cube` is inside now.
    pub fn made(&mut self, given: Given, cube: Option<String>) {
        let given = Given { machine_ms: given.machine_ms.or(self.machine_ms), ..given };
        *self = Hands { given: Some(given), cube, opened_at: self.opened_at, ..Hands::default() };
    }

    /// The machine is done with its part of a race. Its last run, which gave the scramble, may not be known
    /// here yet.
    pub fn raced(&mut self, machine_ms: u32) {
        self.machine_ms = Some(machine_ms);
        if let Some(given) = &mut self.given {
            given.machine_ms = self.machine_ms;
        }
    }

    /// The number of the time that the present race ended with.
    pub fn race_ended_by(&self) -> Option<i64> {
        self.given.as_ref()?.machine_ms?;
        self.used_by
    }

    pub fn clear(&mut self) {
        *self = Hands::default();
    }

    pub fn opened(&mut self, at: i64) {
        self.opened_at.get_or_insert(at);
    }

    /// The machine was closed again, and `cube` is inside.
    pub fn seen(&mut self, cube: &str) {
        if self.opened_at.is_none() {
            return;
        }
        match self.cube.as_deref() == Some(cube) && self.used_by.is_none() {
            true => self.opened_at = None,
            false => self.clear(),
        }
    }

    /// What a solve that began then was about. If its time is the last one and gets deleted, the same cube can
    /// be timed again.
    pub fn given(&self, began_at: i64, is_deleted: impl FnOnce(i64) -> bool) -> Option<&Given> {
        let in_hand = self.opened_at.is_some_and(|at| began_at >= at);
        self.given.as_ref().filter(|_| in_hand && self.used_by.is_none_or(is_deleted))
    }

    /// A new time was kept, with what was `given` or without it.
    pub fn timed(&mut self, id: i64, with_given: bool) {
        if with_given {
            self.used_by = Some(id);
        } else if self.used_by.is_some() {
            self.clear();
        }
    }
}

/// What a finished action leaves in the machine for a person to solve.
async fn made(machine: &Machine, action: Action) -> Option<Given> {
    let mut case = None;
    let cube = match action {
        Action::SetScramble { text } => return Some(Given { scramble: Some(text), ..Given::default() }),
        Action::Scramble { cube } => cube?,
        Action::SetState { cube } => cube,
        Action::Pattern { id } => machine.patterns().into_iter().find(|p| p.id == id)?.cube,
        Action::Practice { handover, .. } | Action::SolveUpTo { handover, .. } => {
            let left = handover?;
            case = Some(left.case);
            left.cube
        }
        Action::Solve | Action::Turns { .. } | Action::Endurance { .. } => return None,
    };
    let plan = machine.preview(Action::Scramble { cube: Some(cube) }).await.ok()?;
    Some(Given { scramble: plan.scramble.filter(|s| !s.is_empty()), case, ..Given::default() })
}

/// Keeps track of the cube for as long as the program runs.
pub fn follow(machine: Machine, store: Arc<SqliteStore>) {
    let mut events = machine.subscribe().1;
    tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(Event::Run(_)) => store.hands().clear(),
                Ok(Event::RunEnded(run)) if run.outcome == Outcome::Done => {
                    let cube = machine.snapshot().cube;
                    if let Some(given) = made(&machine, run.action).await {
                        store.hands().made(given, cube);
                    }
                }
                Ok(Event::Machine(now)) if !now.inputs.loop_closed => store.hands().opened(machine.now()),
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => store.hands().clear(),
                Err(RecvError::Closed) => return,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scrambled() -> Hands {
        let mut hands = Hands::default();
        hands.made(Given { scramble: Some("R U".into()), ..Given::default() }, Some("cube".into()));
        hands
    }

    fn scramble(hands: &Hands, began_at: i64) -> Option<String> {
        hands.given(began_at, |_| false)?.scramble.clone()
    }

    #[test]
    fn a_scramble_counts_once_the_cube_can_be_taken_out() {
        let mut hands = scrambled();
        assert_eq!(scramble(&hands, 50), None);
        hands.opened(100);
        hands.opened(200);
        assert_eq!(scramble(&hands, 99), None);
        assert_eq!(scramble(&hands, 100), Some("R U".into()));
    }

    #[test]
    fn a_lid_that_opens_before_the_scramble_is_known_counts() {
        let mut hands = Hands::default();
        hands.opened(100);
        hands.raced(1420);
        hands.made(Given { scramble: Some("R U".into()), ..Given::default() }, None);
        assert_eq!(hands.given(100, |_| false).unwrap().machine_ms, Some(1420));
    }

    #[test]
    fn a_scramble_belongs_to_one_time_unless_that_is_deleted_at_once() {
        let mut hands = scrambled();
        hands.opened(100);
        hands.timed(7, true);
        assert_eq!(scramble(&hands, 300), None);
        assert!(hands.given(300, |id| id == 7).is_some());
        hands.timed(8, false);
        assert!(hands.given(300, |_| true).is_none());
    }

    #[test]
    fn another_cube_inside_ends_it_and_the_same_one_does_not() {
        let mut hands = scrambled();
        hands.opened(100);
        hands.seen("cube");
        assert_eq!(scramble(&hands, 300), None);
        hands.opened(400);
        assert_eq!(scramble(&hands, 500), Some("R U".into()));
        hands.seen("solved");
        hands.opened(600);
        assert_eq!(scramble(&hands, 700), None);
    }
}
