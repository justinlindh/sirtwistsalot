//! Puppet: the machine follows a cube in somebody's hand, turn by turn.
//!
//! The Pico has one open run meanwhile, and does each step the moment that nothing else moves. What it hasn't
//! begun can still change, so turns that wait are joined with those that come after them. The Pico says which step
//! it begins, and only that counts here.

use std::time::Duration;

use tokio::sync::mpsc;
use tokio::time::Instant;
use twist_api::{Event, Problem, Puppet, RunSummary, Stage};
use twist_cube::{Cube, Step, Turn};
use twist_protocol::{LogLevel, ToPico};
use twist_types::{Activity, Amount, Face, Tips};

use crate::actions::{self, Prepared, step_text};
use crate::calibration::PROVEN;
use crate::owner::{Halt, Motion, Owner};
use crate::problem;
use crate::run::{Record, add, first_progress, ms};
use crate::settings::{Pace, Tuning, estimate};
use crate::square::{Verdict, judge};
use crate::tips::MOST_CHANGES;

/// How many steps the Pico has at most that it hasn't begun.
const WAITING: usize = 8;
/// With more steps than this to do, the solver may know a shorter way.
const FAR: usize = 12;
/// A shorter way must take less than this share of the time.
const WORTH_IT: f32 = 0.85;
/// Longer than the solver takes. The steps for that long stay as they are.
const THINKING: Duration = Duration::from_millis(250);

/// What becomes of the cube in the hand. All of it is given by colors, for a cube held the usual way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandNews {
    Turned(Turn),
    /// It's like this now, and nobody knows by which turns.
    Is(Cube),
    /// It won't come back.
    Gone,
}

/// A cube in somebody's hand, for [`Machine::follow`](crate::Machine::follow).
pub struct Hand {
    pub cube: Cube,
    pub news: mpsc::UnboundedReceiver<HandNews>,
}

/// Turns of two opposite faces between turns of others, in quarters.
#[derive(Clone, Copy)]
struct Pair {
    faces: [Face; 2],
    quarters: [i8; 2],
}

/// The same turns in as few as possible: those of one face become one, opposite faces turn together if the tips
/// can do that, and what undoes itself is left out.
pub(crate) fn join(turns: impl IntoIterator<Item = Turn>, together: bool) -> Vec<Step> {
    let mut pairs: Vec<Pair> = Vec::new();
    for turn in turns {
        let faces = [turn.face, turn.face.opposite()];
        if !pairs.last().is_some_and(|p| p.faces.contains(&turn.face)) {
            pairs.push(Pair { faces, quarters: [0; 2] });
        }
        if let Some(pair) = pairs.last_mut() {
            let side = usize::from(pair.faces[0] != turn.face);
            pair.quarters[side] = (pair.quarters[side] + turn.amount.quarters()).rem_euclid(4);
            if pair.quarters == [0; 2] {
                pairs.pop();
            }
        }
    }
    let mut steps = Vec::new();
    for Pair { faces, quarters } in pairs {
        let turn = |i: usize| {
            let amount = [None, Some(Amount::Cw), Some(Amount::Half), Some(Amount::Ccw)];
            amount[quarters[i] as usize].map(|amount| Turn::new(faces[i], amount))
        };
        match (turn(0), turn(1)) {
            (Some(a), Some(b)) if together => steps.extend(Step::pair(a, b)),
            (a, b) => steps.extend(a.into_iter().chain(b).map(Step::single)),
        }
    }
    steps
}

fn turns(steps: &[Step]) -> impl Iterator<Item = Turn> {
    steps.iter().flat_map(|step| step.turns())
}

/// The solver was asked for a way.
#[derive(Clone, Debug)]
struct Asked {
    id: u64,
    from: Cube,
    to: Cube,
    /// What the hand has done since.
    since: Vec<Turn>,
    /// Without it, there is no way at all, and `todo` is empty.
    needed: bool,
    /// The question is on its way.
    sent: bool,
}

/// What to do after some news.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Next {
    pub steps: Option<(u16, Vec<Step>)>,
    /// Find a way from the first cube to the second one.
    pub find: Option<(u64, Cube, Cube)>,
}

/// What the machine does to follow the hand. Relative to the machine, unlike [`HandNews`].
pub(crate) struct Chase {
    together: bool,
    pace: Pace,
    hand: Cube,
    /// The cube in the machine once every step that has begun is done. `None` until somebody has looked.
    inside: Option<Cube>,
    /// Steps of this open run that have begun.
    begun: u16,
    /// What is left from there to the cube in the hand, joined already.
    todo: Vec<Turn>,
    /// What the Pico was told last, and from which step on. `None` if it refused that.
    said: Option<(u16, Vec<Step>)>,
    asked: Option<Asked>,
    asks: u64,
    /// The solver was last asked how to get there.
    tried: Option<Cube>,
    /// The Pico takes steps.
    live: bool,
    missed: bool,
    pub gone: bool,
}

impl Chase {
    pub fn new(hand: Cube, pace: Pace) -> Self {
        Chase {
            together: false,
            pace,
            hand,
            inside: None,
            begun: 0,
            todo: Vec::new(),
            said: None,
            asked: None,
            asks: 0,
            tried: None,
            live: false,
            missed: false,
            gone: false,
        }
    }

    /// The machine has looked at its cube, and an open run begins.
    pub fn begin(&mut self, inside: Cube, tips: Tips, pace: Pace) {
        (self.together, self.pace) = (tips == Tips::Claw, pace);
        (self.inside, self.begun, self.live) = (Some(inside), 0, true);
        (self.said, self.asked, self.tried, self.missed) = (Some((0, Vec::new())), None, None, false);
        self.todo.clear();
        if inside != self.hand {
            self.ask(inside, true);
        }
    }

    /// The open run is over.
    pub fn end(&mut self) {
        (self.live, self.inside, self.asked) = (false, None, None);
    }

    pub fn inside(&self) -> Option<Cube> {
        self.inside
    }

    /// How many turns are left, without those that move already. `None` while the solver looks for the way.
    pub fn left(&self) -> Option<u32> {
        (!self.is_lost()).then_some(self.todo.len() as u32)
    }

    pub fn hand(&self) -> Cube {
        self.hand
    }

    /// Nothing is left to do, apart from the step that moves.
    pub fn has_arrived(&self) -> bool {
        self.todo.is_empty() && !self.is_lost()
    }

    fn ask(&mut self, from: Cube, needed: bool) {
        self.asks += 1;
        let (id, to) = (self.asks, self.hand);
        self.asked = Some(Asked { id, from, to, since: Vec::new(), needed, sent: false });
    }

    fn is_lost(&self) -> bool {
        self.asked.as_ref().is_some_and(|a| a.needed)
    }

    pub fn turned(&mut self, turn: Turn) {
        self.hand.turn(turn);
        if !self.is_lost() {
            let all = join(self.todo.drain(..).chain([turn]), self.together);
            self.todo = turns(&all).collect();
        }
        if let Some(asked) = &mut self.asked {
            asked.since.push(turn);
        }
    }

    pub fn is(&mut self, hand: Cube) {
        self.hand = hand;
        if let Some(inside) = self.inside
            && (self.is_lost() || inside.turned(self.todo.iter().copied()) != hand)
        {
            self.todo.clear();
            self.ask(inside, true);
        }
    }

    /// Nobody has heard of some step, so nobody knows how the cube is.
    pub fn missed(&self) -> bool {
        self.missed
    }

    /// The Pico has begun a step.
    pub fn begun(&mut self, number: u16, step: Step) {
        if number < self.begun {
            return;
        }
        self.missed |= number > self.begun;
        self.begun = number + 1;
        if let Some(inside) = &mut self.inside {
            inside.step(step);
        }
        if let Some(inside) = self.inside.filter(|_| self.is_lost()) {
            // It began before the Pico heard that it shouldn't.
            self.ask(inside, true);
        } else {
            let back: Vec<Turn> = step.turns().map(|t| t.inverse()).collect();
            let left = join(back.into_iter().chain(self.todo.drain(..)), self.together);
            self.todo = turns(&left).collect();
        }
    }

    /// The Pico didn't take what it was told from this step on.
    pub fn refused(&mut self, from: u16) {
        if self.said.as_ref().is_some_and(|(said, _)| *said == from) {
            self.said = None;
        }
    }

    /// The solver has found a way, or none.
    pub fn found(&mut self, id: u64, way: Option<Vec<Step>>) {
        let Some(asked) = self.asked.take_if(|a| a.id == id) else { return };
        let (Some(way), Some(inside)) = (way, self.inside) else { return };
        let steps = join(self.todo.iter().copied(), self.together);
        // The steps up to where the way begins stay as they are.
        let reaches = |n: &usize| inside.turned(turns(&steps[..*n])) == asked.from;
        let keep = if asked.needed { Some(0) } else { (0..=steps.len()).find(reaches) };
        let Some(keep) = keep else { return };
        let new = turns(&steps[..keep]).chain(turns(&way)).chain(asked.since);
        let new = join(new, self.together);
        let time = |steps: &[Step]| estimate(steps, &self.pace).as_secs_f32();
        if asked.needed || time(&new) < WORTH_IT * time(&steps) {
            self.todo = turns(&new).collect();
        }
        debug_assert!(inside.turned(self.todo.iter().copied()) == self.hand);
    }

    /// Call it after any news.
    pub fn next(&mut self) -> Next {
        let Some(inside) = self.inside.filter(|_| self.live) else { return Next::default() };
        let mut out = Next::default();
        let all = join(self.todo.iter().copied(), self.together);
        if self.asked.is_none() && all.len() > FAR && self.tried != Some(self.hand) {
            let mut keep = 1;
            while keep < all.len() && estimate(&all[..keep], &self.pace) < THINKING {
                keep += 1;
            }
            self.tried = Some(self.hand);
            self.ask(inside.turned(turns(&all[..keep + 1])), false);
        }
        if let Some(asked) = self.asked.as_mut().filter(|a| !a.sent) {
            asked.sent = true;
            out.find = Some((asked.id, asked.from, asked.to));
        }
        let wanted: Vec<Step> = all.into_iter().take(WAITING).collect();
        let known = self.said.as_ref().and_then(|(from, steps)| {
            let begun = usize::from(self.begun.checked_sub(*from)?);
            Some(steps.get(begun..).unwrap_or_default())
        });
        if known != Some(&wanted[..]) {
            self.said = Some((self.begun, wanted.clone()));
            out.steps = Some((self.begun, wanted));
        }
        out
    }
}

/// How often the machine may find its cube other than it should be, before something is broken.
const MOST_TROUBLE: u32 = 5;
/// The machine looks at its cube once the hand has rested for this long.
const REST: Duration = Duration::from_millis(1500);

impl Owner {
    pub async fn puppet(&mut self, prepared: Prepared, ask: bool) -> RunSummary {
        let mut rec = self.begin(&prepared, None);
        // Its pace is the hand's, so it says nothing about the speed.
        rec.gentle = true;
        self.progress = Some(first_progress(&rec, None));
        self.post(ToPico::Activity(Activity::Reading));
        self.light_run(true);
        let result = match if ask { self.go().await } else { Ok(()) } {
            Ok(()) => self.follow_hand(&mut rec).await,
            Err(halt) => Err(halt),
        };
        self.light_run(false);
        self.listen_to(None);
        self.chase = None;
        self.conclude(rec, result).await
    }

    async fn follow_hand(&mut self, rec: &mut Record) -> Result<Option<Problem>, Halt> {
        if !self.calibration.can_see() {
            return Err(Halt::Failed(problem::cannot_see()));
        }
        let Some(hand) = self.to_follow.take() else { return Err(Halt::Failed(problem::no_hand())) };
        let way = self.way();
        rec.detail.orientation = Some(way.to_api());
        self.chase = Some(Chase::new(way.load(&hand.cube), rec.tuning.pace()));
        self.listen_to(Some(hand.news));
        let (mut changes, mut trouble, mut closing) = (0, 0, false);
        loop {
            match self.follow_for_a_while(rec, &mut closing).await {
                Err(Halt::OtherTips(tips)) if changes < MOST_CHANGES => {
                    changes += 1;
                    self.start_over(rec, tips);
                    rec.gentle = true;
                }
                Err(halt) => return Err(halt),
                Ok(true) => return Ok(None),
                Ok(false) if trouble == MOST_TROUBLE => {
                    return Err(Halt::Failed(problem::wrong_result(trouble)));
                }
                Ok(false) => trouble += 1,
            }
        }
    }

    /// As fast as the profile, unless these tips have yet to prove that they can take it.
    fn following_pace(&self, tuning: &Tuning) -> Pace {
        let (set, pace) = (self.calibration.set(tuning.tips), tuning.pace());
        if set.good_runs < PROVEN {
            pace.halved()
        } else if pace.speed > set.good_speed && set.good_speed > 0.0 {
            pace.slower(pace.speed / set.good_speed)
        } else {
            pace
        }
    }

    /// One open run. True if both cubes are alike at its end, and nothing is left to do. `closing` says that the
    /// hand has stopped, so this only catches up.
    async fn follow_for_a_while(&mut self, rec: &mut Record, closing: &mut bool) -> Result<bool, Halt> {
        self.stage(rec, Stage::Read);
        let began = Instant::now();
        let inside = self.starting_cube(rec, true).await;
        add(&mut rec.detail.summary.times.read_ms, began.elapsed());
        let inside = inside?;
        if rec.detail.start.is_none() {
            rec.detail.start = Some(self.way().unload(&inside).to_string());
            rec.detail.reading = self.reading.clone();
        }
        // The slack may have been measured again in the meantime.
        rec.tuning = Tuning::new(&rec.settings, &self.calibration);
        let (pace, tips) = (self.following_pace(&rec.tuning), rec.tuning.tips);
        if let Some(chase) = &mut self.chase {
            chase.begin(inside, tips, pace);
        }

        self.stage(rec, Stage::Turn);
        self.next_pico_run = self.next_pico_run.wrapping_add(1);
        let run = self.next_pico_run;
        self.motion = Some(Motion { offset: rec.detail.summary.turns, ..Motion::new(run, Vec::new()) });
        self.send(ToPico::Follow { run, speed: pace.for_pico() }).await?;
        self.started_moving();
        self.chase_on();
        let result = self.until_it_ends(run, *closing).await;
        let (motion, chase) = (self.motion.take(), self.chase.as_mut());
        let expected = chase.and_then(|chase| {
            let inside = chase.inside();
            chase.end();
            inside
        });
        if let Some(m) = motion {
            let before = ms(rec.turning);
            let done = &m.steps[..m.done_us.len()];
            rec.detail.steps.extend(step_text(done));
            rec.detail.step_ms.extend(m.done_us.iter().map(|us| before + (us / 1000) as u32));
            rec.detail.summary.turns += done.iter().map(|s| s.turns().count() as u32).sum::<u32>();
            rec.turning += Duration::from_micros(m.ended_us.saturating_sub(m.started_us));
            if result.is_err() {
                self.post(ToPico::Stop);
                let cut = m.steps.get(m.done_us.len()).copied();
                self.suspect(cut.iter().flat_map(|step| step.turns()).map(|turn| turn.face));
            }
        }
        rec.detail.summary.times.turn_ms = Some(ms(rec.turning));
        rec.detail.summary.times.total_ms = Some(ms(rec.began.elapsed()));
        let well = result?;
        *closing |= well;

        self.stage(rec, Stage::Check);
        let began = Instant::now();
        let (cube, angles) = self.look_until_clear(Some(rec.detail.summary.id)).await?;
        add(&mut rec.detail.summary.times.check_ms, began.elapsed());
        let verdict = judge(&angles, None);
        if let Verdict::Jam(face) = verdict {
            rec.missed.push(pace.speed);
            return Err(self.jam(face));
        }
        if cube != expected {
            rec.missed.push(pace.speed);
            self.note(LogLevel::Warn, "The cube isn't as it should be by now. Catching up.");
        }
        let hand = self.chase.as_ref().map(Chase::hand);
        rec.detail.goal = hand.map(|hand| self.way().unload(&hand).to_string());
        let square = matches!(verdict, Verdict::Fine | Verdict::Nudge(..));
        Ok(well && square && cube.is_some() && cube == hand)
    }

    /// False if the machine's cube isn't as it should be.
    async fn until_it_ends(&mut self, run: u32, closing: bool) -> Result<bool, Halt> {
        let (mut well, mut ending) = (true, false);
        let (mut steps, mut looked, mut since) = (0, 0, Instant::now());
        while let Some(m) = self.motion.as_ref().filter(|m| !m.finished) {
            if m.steps.len() != steps {
                (steps, since) = (m.steps.len(), Instant::now());
            }
            let stands = m.done_us.len() == steps;
            let (arrived, gone, missed) =
                self.chase.as_ref().map_or((true, true, true), |c| (c.has_arrived(), c.gone, c.missed()));
            well &= !missed;
            if !ending && (!well || (stands && arrived && (closing || gone))) {
                ending = true;
                self.post(ToPico::EndRun { run });
            } else if !ending && stands && arrived && steps > looked && since.elapsed() >= REST {
                looked = steps;
                well = self.glance().await?;
                continue;
            }
            self.pump().await?;
        }
        Ok(well)
    }

    /// Looks at the cube without holding up the hand. False if it isn't as it should be. If a turn comes
    /// meanwhile, the pictures say nothing.
    async fn glance(&mut self) -> Result<bool, Halt> {
        let begun = |o: &Self| o.motion.as_ref().map(|m| m.steps.len());
        let before = begun(self);
        let frames = self.photograph().await?;
        let still = |o: &Self| begun(o) == before && o.chase.as_ref().is_some_and(Chase::has_arrived);
        if !still(self) {
            return Ok(true);
        }
        let (reader, calibration, way) = (self.reader.clone(), self.vision(), self.way());
        let confidence = self.tuning().min_confidence;
        let (angles, seen) = self
            .think(move || {
                (reader.angles(&frames, &calibration), reader.read(&frames, &calibration, &way, confidence))
            })
            .await?;
        if !still(self) {
            return Ok(true);
        }
        let square = matches!(judge(&angles, None), Verdict::Fine | Verdict::Nudge(..));
        let inside = self.chase.as_ref().and_then(Chase::inside);
        // What can't be read clearly isn't wrong, and gets a proper look at the end.
        Ok(square && seen.cube.map_or(true, |cube| Some(cube) == inside))
    }

    /// The hand has done something. `None` if nothing more can come from it.
    pub fn on_hand(&mut self, news: Option<HandNews>) {
        let way = self.way();
        let Some(chase) = &mut self.chase else { return };
        match news {
            Some(HandNews::Turned(turn)) => chase.turned(Turn::new(way.side_of(turn.face), turn.amount)),
            Some(HandNews::Is(cube)) => chase.is(way.load(&cube)),
            Some(HandNews::Gone) | None => chase.gone = true,
        }
        self.chase_on();
    }

    pub fn on_begun(&mut self, run: u32, number: u16, step: Step) {
        let Some(m) = self.motion.as_mut().filter(|m| m.pico_run == run) else { return };
        m.steps.push(step);
        if let Some(chase) = &mut self.chase {
            chase.begun(number, step);
        }
        self.chase_on();
    }

    pub fn on_refused(&mut self, from: u16) {
        if let Some(chase) = &mut self.chase {
            chase.refused(from);
        }
        self.chase_on();
    }

    pub fn on_found(&mut self, id: u64, way: Option<Vec<Step>>) {
        if let Some(chase) = &mut self.chase {
            chase.found(id, way);
        }
        self.chase_on();
    }

    /// Tells the Pico what's new.
    fn chase_on(&mut self) {
        let Some(chase) = &mut self.chase else { return };
        let (Next { steps, find }, pace) = (chase.next(), chase.pace);
        if let (Some((from, steps)), Some(m)) = (steps, &self.motion) {
            self.post_steps(m.pico_run, from, &steps);
        }
        if let Some((id, from, to)) = find {
            self.find_way(id, from, to, actions::options(&self.tuning(), &pace));
        }
        self.show_puppet();
    }

    /// Lets everybody see how far the machine has got.
    pub fn show_puppet(&mut self) {
        let way = self.way();
        let Some((left, inside)) = self.chase.as_ref().and_then(|c| Some((c.left(), c.inside()?))) else {
            return;
        };
        let moving: u32 = self.motion.as_ref().map_or(0, |m| {
            m.steps.iter().skip(m.done_us.len()).map(|step| step.turns().count() as u32).sum()
        });
        let now = Puppet { cube: way.unload(&inside).to_string(), behind: left.map(|left| left + moving) };
        let Some(progress) = self.progress.as_mut().filter(|p| p.puppet.as_ref() != Some(&now)) else {
            return;
        };
        progress.puppet = Some(now);
        self.shared.publish(Event::Run(progress.clone()));
    }
}

#[cfg(test)]
mod tests {
    use rand::rngs::StdRng;
    use rand::seq::IndexedRandom;
    use rand::{Rng, SeedableRng};
    use twist_cube::notation;

    use super::*;
    use crate::settings;

    fn pace() -> Pace {
        let settings = settings::defaults();
        settings::Tuning::new(&settings, &Default::default()).pace()
    }

    fn read(text: &str) -> Vec<Turn> {
        notation::parse(text).unwrap().turns
    }

    fn text(steps: &[Step]) -> String {
        let step = |s: &Step| s.turns().map(|t| t.to_string()).collect::<Vec<_>>().join("+");
        steps.iter().map(step).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn turns_are_joined_where_that_changes_nothing() {
        for (turns, joined, one_by_one) in [
            ("R R", "R2", "R2"),
            ("R R'", "", ""),
            ("R L R", "R2+L", "R2 L"),
            ("L' R U", "L'+R U", "L' R U"),
            ("R U U' L R'", "L", "L"),
            ("U R R R", "U R'", "U R'"),
            ("F2 F2 B2 D", "B2 D", "B2 D"),
        ] {
            assert_eq!(text(&join(read(turns), true)), joined);
            assert_eq!(text(&join(read(turns), false)), one_by_one);
        }
    }

    /// The Pico as this side sees it: messages take a moment both ways, and a step a little longer. The solver
    /// takes a while, and its way isn't the shortest.
    struct Bench {
        chase: Chase,
        /// The turns from a solved cube to the one in the machine at the beginning, and to the one in the hand.
        real_by: Vec<Turn>,
        hand_by: Vec<Turn>,
        real: Cube,
        waiting: Vec<Step>,
        done: Vec<Step>,
        free_at: u32,
        now: u32,
        to_pico: Vec<(u32, u16, Vec<Step>)>,
        to_pi: Vec<(u32, u16, Option<Step>)>,
        found: Vec<(u32, u64, Vec<Step>)>,
        step: u32,
    }

    fn back(turns: impl DoubleEndedIterator<Item = Turn>) -> impl Iterator<Item = Turn> {
        turns.rev().map(|t| t.inverse())
    }

    impl Bench {
        fn new(hand_by: Vec<Turn>, real_by: Vec<Turn>, step: u32) -> Self {
            let made = |by: &[Turn]| Cube::solved().turned(by.iter().copied());
            let real = made(&real_by);
            let mut chase = Chase::new(made(&hand_by), pace());
            chase.begin(real, Tips::Claw, pace());
            let mut b = Bench {
                chase,
                real_by,
                hand_by,
                real,
                waiting: vec![],
                done: vec![],
                free_at: 0,
                now: 0,
                to_pico: vec![],
                to_pi: vec![],
                found: vec![],
                step,
            };
            b.after_news();
            b
        }

        fn after_news(&mut self) {
            let Next { steps, find } = self.chase.next();
            self.to_pico.extend(steps.map(|(from, steps)| (self.now + 1, from, steps)));
            let Some((id, from, _)) = find else { return };
            let begun = turns(&self.done[..usize::from(self.chase.begun)]);
            let mut by: Vec<Turn> = self.real_by.iter().copied().chain(begun).collect();
            let mut next = join(self.chase.todo.iter().copied(), true).into_iter();
            while Cube::solved().turned(by.iter().copied()) != from {
                by.extend(next.next().expect("the way begins somewhere else").turns());
            }
            let way = join(back(by.into_iter()).chain(self.hand_by.iter().copied()), true);
            self.found.push((self.now + 80, id, way));
        }

        fn turn(&mut self, turn: Turn) {
            self.hand_by.push(turn);
            self.chase.turned(turn);
            self.after_news();
        }

        fn is(&mut self, by: Vec<Turn>) {
            self.chase.is(Cube::solved().turned(by.iter().copied()));
            self.hand_by = by;
            self.after_news();
        }

        fn pass(&mut self, ticks: u32) {
            for _ in 0..ticks {
                self.now += 1;
                let now = self.now;
                for (_, from, steps) in self.to_pico.extract_if(.., |(at, ..)| *at <= now).collect::<Vec<_>>()
                {
                    if usize::from(from) < self.done.len() {
                        self.to_pi.push((now + 1, from, None));
                    } else {
                        assert_eq!(usize::from(from), self.done.len(), "it leaves a gap");
                        self.waiting = steps;
                    }
                }
                if self.free_at <= now && !self.waiting.is_empty() {
                    let step = self.waiting.remove(0);
                    self.real.step(step);
                    self.to_pi.push((now + 1, self.done.len() as u16, Some(step)));
                    self.done.push(step);
                    self.free_at = now + self.step;
                }
                for (_, n, step) in self.to_pi.extract_if(.., |(at, ..)| *at <= now).collect::<Vec<_>>() {
                    match step {
                        Some(step) => self.chase.begun(n, step),
                        None => self.chase.refused(n),
                    }
                    self.after_news();
                }
                for (_, id, way) in self.found.extract_if(.., |(at, ..)| *at <= now).collect::<Vec<_>>() {
                    self.chase.found(id, Some(way));
                    self.after_news();
                }
            }
        }

        fn is_alike(&self) -> bool {
            self.real == self.chase.hand() && self.chase.has_arrived()
        }
    }

    fn some_turns(rng: &mut StdRng, most: usize) -> Vec<Turn> {
        let count = rng.random_range(1..=most);
        (0..count)
            .map(|_| {
                Turn::new(*Face::ALL.choose(rng).unwrap(), *[Amount::Cw, Amount::Ccw].choose(rng).unwrap())
            })
            .collect()
    }

    #[test]
    fn a_turn_goes_out_at_once_and_only_those_that_wait_are_joined() {
        let mut b = Bench::new(vec![], vec![], 100);
        for (at, turn) in [(0, "R"), (50, "R"), (150, "U"), (160, "U"), (170, "D'"), (180, "F"), (190, "F'")]
        {
            b.pass(at - b.now.min(at));
            b.turn(read(turn)[0]);
        }
        b.pass(1000);
        // The second R had to wait, but nothing came to join it. The two U had to wait together.
        assert_eq!(text(&b.done), "R R U2+D'");
        assert!(b.is_alike());
    }

    #[test]
    fn far_behind_it_takes_a_shorter_way() {
        let mut b = Bench::new(vec![], vec![], 300);
        let there = read("R U F L D B R U F L D B R U F L D B");
        for turn in there.iter().copied().chain(back(there.clone().into_iter())) {
            b.turn(turn);
            b.pass(20);
        }
        b.pass(20_000);
        assert!(b.is_alike());
        assert!(b.done.len() < 20, "{}", text(&b.done));
    }

    #[test]
    fn however_the_messages_cross_both_cubes_end_alike() {
        let seed = rand::rng().random();
        println!("seed {seed}");
        let mut rng = StdRng::seed_from_u64(seed);
        for _ in 0..400 {
            let step = rng.random_range(1..60);
            let mut b = Bench::new(some_turns(&mut rng, 12), some_turns(&mut rng, 12), step);
            for _ in 0..rng.random_range(1..80) {
                if rng.random_bool(0.03) {
                    b.is(some_turns(&mut rng, 12));
                } else {
                    b.turn(some_turns(&mut rng, 1)[0]);
                }
                b.pass(rng.random_range(0..40));
            }
            b.pass(20_000);
            assert!(b.is_alike() && !b.chase.missed(), "with {step} for a step");
        }
    }
}
