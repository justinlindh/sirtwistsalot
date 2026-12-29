//! Measuring the slack between a motor and its face, with a cube inside.

use twist_api::ChoiceOption;
use twist_types::{Face, Tips};

use crate::calibration::Slack;
use crate::owner::{Halt, Owner};
use crate::problem;
use crate::square::{FACE_FINE, TIP_LIMIT, Verdict, judge};

/// A face has started to move once it's this far from where it stood.
const MOVED: f32 = 1.0;
/// How far a motor goes between two looks.
const LOOK_EVERY: f32 = 1.0;
/// How much longer the second return is than the first.
const TRY: f32 = 2.0;
/// Each degree of return moves the tip by a degree, or not at all.
const LEAST_SLOPE: f32 = 0.3;
/// Other returns to try, compared with the one in use. A tip may stay where it is until the return is long or
/// short enough.
const OTHERS: [f32; 4] = [2.0, -2.0, 4.0, -4.0];
/// A tip that moved by this much did so because of the return.
const FOLLOWED: f32 = 0.6;
/// A return never needs to be this much longer than the overshoot.
const MOST_MORE: f32 = 12.0;

fn median(mut values: Vec<f32>) -> f32 {
    values.sort_by(f32::total_cmp);
    let half = values.len() / 2;
    if values.len() % 2 == 1 { values[half] } else { (values[half - 1] + values[half]) / 2.0 }
}

fn tenth(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

impl Owner {
    /// Turns a face slowly by a quarter, the way a run does it. Says how far the face and its tip then
    /// stand past square. `None` if the cameras can't measure the face.
    async fn slow_quarter(&mut self, face: Face, way: i32, slack: Slack) -> Result<Option<(f32, f32)>, Halt> {
        let past = self.microsteps(slack.overshoot_deg);
        let back = self.microsteps(slack.return_deg).max(past);
        for part in [self.microsteps(90.0) + past, -back, back - past] {
            self.jog(face, way * part).await?;
        }
        let angles = self.angles_now().await?;
        let i = face.motor();
        let past_square = |e: Option<f32>| e.map(|e| e * way as f32);
        Ok(past_square(angles.faces[i]).zip(past_square(angles.tips[i])))
    }

    /// Leaves a face and its tip as a turn would, both ways, but without turning it on, so nothing can be in
    /// its way. Says how far they stand past square on average. `None` if the cameras can't measure the face.
    async fn as_after_turns(&mut self, face: Face, slack: Slack) -> Result<Option<(f32, f32)>, Halt> {
        let past = self.microsteps(slack.overshoot_deg);
        let back = self.microsteps(slack.return_deg).max(past);
        let from = self.run_up().max(past);
        let (mut late, mut tip) = (0.0, 0.0);
        for way in [1, -1] {
            for part in [-from, from + past, -back, back - past] {
                self.jog(face, way * part).await?;
            }
            let angles = self.angles_now().await?;
            let i = face.motor();
            let Some((f, t)) = angles.faces[i].zip(angles.tips[i]) else { return Ok(None) };
            late += f * way as f32 / 2.0;
            tip += t * way as f32 / 2.0;
        }
        Ok(Some((late, tip)))
    }

    /// Finds the overshoot and the return that fit a face whose motor stands square, near the ones in use. Also
    /// says whether a ring carries the tip, if that shows. `None` if nothing fits, or the cameras can't
    /// measure the face.
    pub async fn slack_here(&mut self, face: Face) -> Result<Option<(Slack, Option<bool>)>, Halt> {
        let tips = self.tips();
        let mut now = self.tuning().pace().slack.within_reason(tips);
        now.return_deg = now.return_deg.max(now.overshoot_deg);
        let Some((late, tip)) = self.as_after_turns(face, now).await? else { return Ok(None) };
        let mut found = Slack { overshoot_deg: now.overshoot_deg - late, ..now };
        let mut carried = None;
        if tip.abs() > TIP_LIMIT / 2.0 {
            for more in OTHERS {
                let other = Slack { return_deg: now.return_deg + more, ..now }.within_reason(tips);
                if other.return_deg < now.overshoot_deg || other.return_deg == now.return_deg {
                    continue;
                }
                let Some((_, moved)) = self.as_after_turns(face, other).await? else { return Ok(None) };
                if (moved - tip).abs() > FOLLOWED {
                    // Each degree of return now moves the tip by one, one way or the other.
                    let way = ((moved - tip) * more).signum();
                    carried = Some(way > 0.0);
                    found.return_deg = other.return_deg - moved * way;
                    break;
                }
            }
        }
        if carried == Some(false) {
            // Without a ring, only what the return has more than the overshoot counts.
            found.return_deg -= late;
        }
        let found = found.within_reason(tips);
        let Some((late, tip)) = self.as_after_turns(face, found).await? else { return Ok(None) };
        Ok((late.abs() <= FACE_FINE && tip.abs() <= TIP_LIMIT).then_some((found, carried)))
    }

    /// Finds the overshoot and the return of one face, and whether a ring carries its tip, if that shows.
    /// Begins and ends with everything square. `None` if the cameras can't measure the face.
    async fn slack_of(&mut self, face: Face, tips: Tips) -> Result<Option<(Slack, Option<bool>)>, Halt> {
        let i = face.motor();
        let step = self.microsteps(LOOK_EVERY).max(1);
        let most = self.microsteps(Slack::MOST);
        self.jog(face, 0).await?;
        let Some(rest) = self.angles_now().await?.faces[i] else { return Ok(None) };

        // The overshoot: how far the motor goes before the face follows.
        let mut far = 0;
        let over = loop {
            if far > most {
                return Ok(None);
            }
            self.jog(face, step).await?;
            far += step;
            let Some(now) = self.angles_now().await?.faces[i] else { return Ok(None) };
            if now - rest >= MOVED {
                // The face may have rested anywhere in its slack.
                break self.degrees(far) - now;
            }
        };
        self.jog(face, -far).await?;

        // The return: how far to come back so that the tip stands square in the end. Whether a longer one
        // moves the tip forward or back depends on how tightly the tip sits, so try two and draw a line.
        let usual = Slack::usual(tips);
        let with = |overshoot_deg: f32, more: f32| Slack {
            overshoot_deg: overshoot_deg.clamp(0.0, Slack::MOST),
            return_deg: (overshoot_deg + more).clamp(0.0, Slack::MOST),
        };
        let more = usual.return_deg - usual.overshoot_deg;
        let first = with(over, more);
        let Some((late, tip)) = self.slow_quarter(face, 1, first).await? else { return Ok(None) };
        let over = first.overshoot_deg - late;
        let Some((late, other)) = self.slow_quarter(face, -1, with(over, more + TRY)).await? else {
            return Ok(None);
        };
        let over = over - late / 2.0;
        let slope = (other - tip) / TRY;
        // Without a slope the return makes no difference, as long as it isn't shorter than the overshoot.
        let more = if slope.abs() > LEAST_SLOPE { (more - tip / slope).clamp(0.0, MOST_MORE) } else { more };
        let found = with(over, more);
        for way in [1, -1] {
            let Some((late, tip)) = self.slow_quarter(face, way, found).await? else { return Ok(None) };
            if late.abs() > FACE_FINE || tip.abs() > TIP_LIMIT {
                return Ok(None);
            }
        }
        Ok(Some((found, (slope.abs() > LEAST_SLOPE).then_some(slope > 0.0))))
    }

    /// Turns one face slowly by a quarter and back, with the slack that is in use.
    async fn turn_there_and_back(&mut self, face: Face) -> Result<(), Halt> {
        let slack = self.tuning().pace().slack;
        let past = self.microsteps(slack.overshoot_deg);
        let ret = self.microsteps(slack.return_deg).max(past);
        for way in [1, -1] {
            for part in [self.microsteps(90.0) + past, -ret, ret - past] {
                self.jog(face, way * part).await?;
            }
            let angles = self.angles_now().await?;
            if let Verdict::Crooked(..) | Verdict::Lost(_) | Verdict::Jam(_) = judge(&angles, None) {
                let message = format!("The {} face doesn't turn on by a clean quarter.", problem::side(face));
                let fix = "Check that the tip sits tight, and that the motor current is set to 0.75 V.";
                return Err(Halt::Failed(problem::problem("tip_not_square", message, fix)));
            }
        }
        Ok(())
    }

    /// The second part of the Square step: turns every face by a quarter and back, and works out the
    /// slack if the cameras can. Returns what to say about it.
    pub async fn measure_slack(&mut self, tips: Tips) -> Result<String, Halt> {
        loop {
            let (mut found, mut carried) = (Vec::new(), None);
            for face in Face::MOTORS {
                self.arm("Press Start on the machine to go on.").await?;
                self.say(format!("Measuring the slack of the {} face.", problem::side(face)), Vec::new());
                match self.slack_of(face, tips).await? {
                    Some((slack, ring)) => {
                        found.push(slack);
                        carried = carried.or(ring);
                    }
                    None => break,
                }
            }
            if found.len() == Face::MOTORS.len() {
                let over: Vec<f32> = found.iter().map(|s| s.overshoot_deg).collect();
                let least = over.iter().copied().fold(f32::INFINITY, f32::min);
                let most = over.iter().copied().fold(0.0, f32::max);
                let slack = Slack {
                    overshoot_deg: tenth(median(over)),
                    return_deg: tenth(median(found.iter().map(|s| s.return_deg).collect())),
                };
                let set = self.calibration.set_mut(tips);
                (set.slack, set.carried) = (Some(slack), carried);
                return Ok(format!(
                    "Overshoot {:.1}°, from {least:.1}° to {most:.1}° on the six faces. Return {:.1}°.",
                    slack.overshoot_deg, slack.return_deg
                ));
            }
            // A face may have been left between two positions.
            self.find_square().await?;
            let usual = Slack::usual(tips);
            let question = format!(
                "The cameras can't measure the slack. The usual values are an overshoot of {:.1}° and a return of {:.1}°.",
                usual.overshoot_deg, usual.return_deg
            );
            let choices = [("usual", "Use the usual values"), ("again", "Measure again")];
            let choices = choices
                .map(|(value, label)| ChoiceOption { value: value.into(), label: label.into() })
                .into();
            if self.choose(question, choices).await? == "usual" {
                return self.try_usual_slack().await;
            }
        }
    }

    /// Sees if every face turns well with the usual values.
    pub async fn try_usual_slack(&mut self) -> Result<String, Halt> {
        for face in Face::MOTORS {
            self.arm("Press Start on the machine to go on.").await?;
            self.say(format!("Turning the {} face there and back.", problem::side(face)), Vec::new());
            self.turn_there_and_back(face).await?;
        }
        Ok("The slack wasn't measured, so the usual values are used.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_median_ignores_one_odd_face() {
        assert_eq!(median(vec![8.0, 7.0, 15.0, 8.0, 9.0, 8.0]), 8.0);
        assert_eq!(median(vec![3.0, 1.0]), 2.0);
    }
}
