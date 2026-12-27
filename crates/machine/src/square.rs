//! Finding square again, by looking at the tips and moving them slowly.

use std::time::Duration;

use tokio::time::Instant;
use twist_protocol::{LogLevel, ToPico};
use twist_types::Face;

use crate::owner::{Halt, Owner};
use crate::problem::{self, problem};

const DEGREES_PER_FULL_STEP: f32 = 1.8;
/// Close enough for the motor to pull the tip the rest of the way.
const CLOSE: f32 = 1.5;
const MOST_ROUNDS: u32 = 6;
const LONGEST_JOG: Duration = Duration::from_secs(20);

impl Owner {
    /// Turns one motor slowly by this many degrees, clockwise positive. Zero only switches the motors
    /// on, which pulls every tip to where its motor holds it.
    pub async fn jog(&mut self, face: Face, degrees: f32) -> Result<(), Halt> {
        let microsteps =
            (degrees / DEGREES_PER_FULL_STEP * f32::from(self.tuning().microsteps)).round() as i32;
        self.jogged = None;
        self.reading_fresh = false;
        self.corrected = None;
        self.send(ToPico::Jog { face, microsteps }).await?;
        let until = Instant::now() + LONGEST_JOG;
        while self.jogged != Some(face) {
            if Instant::now() >= until {
                self.post(ToPico::Stop);
                return Err(Halt::Failed(problem::went_quiet()));
            }
            self.pump().await?;
        }
        Ok(())
    }

    /// Brings every tip to square, checked with the cameras, and tells the Pico so.
    pub async fn find_square(&mut self) -> Result<(), Halt> {
        if let Some(camera) = self.missing_camera() {
            return Err(Halt::Failed(problem::camera_missing(camera)));
        }
        // The cameras can only judge tips that the motors have held.
        self.jog(Face::U, 0.0).await?;
        let mut unseen = None;
        for _ in 0..MOST_ROUNDS {
            let frames = self.photograph().await?;
            let errors = self.tip_errors(&frames).await?;
            unseen = Face::MOTORS.into_iter().zip(errors).find(|(_, e)| e.is_none()).map(|(f, _)| f);
            let off: Vec<_> = Face::MOTORS
                .into_iter()
                .zip(errors)
                .filter_map(|(f, e)| e.filter(|e| e.abs() > CLOSE).map(|e| (f, e)))
                .collect();
            if off.is_empty() && unseen.is_none() {
                self.send(ToPico::ConfirmSquare).await?;
                self.note(LogLevel::Info, "Every tip is square.");
                return Ok(());
            }
            for (face, error) in off {
                self.jog(face, -error).await?;
            }
        }
        Err(Halt::Failed(match unseen {
            Some(face) => problem(
                "tip_not_seen",
                format!("The cameras can't see if the {} tip is square.", problem::side(face)),
                "Check that nothing is in the way and the lights come on, then press Start again.",
            ),
            None => problem::square_not_found(),
        }))
    }
}
