//! How long the lights stay on while the machine is open: for as long as somebody does something in it.
//!
//! With the lights on, each loading photo is compared with the one before. Once nothing has moved for a while they
//! go off, and the cameras go on looking by the light of the room. Nobody works in there without any light.

use std::time::Duration;

use tokio::time::Instant;
use twist_vision::Scene;

use crate::owner::Owner;

/// So long after the last movement. The Pico turns the lights off by itself after this time as well.
const LIGHTS_FOR_LOADING: Duration = Duration::from_secs(120);
/// Whatever moves, the lights are off for good this long after the machine was opened.
const LONGEST: Duration = Duration::from_secs(20 * 60);
const LOOK_IN_THE_DARK_EVERY: Duration = Duration::from_secs(1);
/// The lights have really gone out by then.
const FADED: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(crate) struct Movement {
    /// When the machine was opened. `None` while it's closed.
    opened: Option<Instant>,
    /// The last picture, in whichever light.
    scene: Option<Scene>,
    next_look: Option<Instant>,
}

impl Owner {
    pub fn note_opened(&mut self) {
        self.movement = Movement { opened: Some(Instant::now()), ..Movement::default() };
        self.somebody_is_there();
    }

    pub fn note_closed(&mut self) {
        self.movement = Movement::default();
        self.loading_until = None;
    }

    /// Keeps the lights on for a while, or switches them on again, if the machine is open.
    pub fn somebody_is_there(&mut self) {
        let Some(opened) = self.movement.opened else { return };
        let now = Instant::now();
        let until = (now + LIGHTS_FOR_LOADING).min(opened + LONGEST);
        if until <= now {
            return;
        }
        if self.loading_until.replace(until).is_none() {
            // From here on it's seen again what goes in.
            (self.movement.scene, self.movement.next_look) = (None, None);
            self.looked_again = false;
            self.next_photo = now;
        }
        self.set_lights();
    }

    /// Nothing has moved for a while. If something changes in the dark, nobody sees what.
    pub fn end_loading_lights(&mut self) {
        self.loading_until = None;
        self.set_lights();
        self.start_watching();
        self.looked_again = true;
        self.movement.scene = None;
        self.movement.next_look = Some(Instant::now() + FADED);
    }

    /// Goes by a picture of the open machine.
    pub fn note_scene(&mut self, scene: Scene) {
        if self.movement.opened.is_none() {
            return;
        }
        let moved = self.movement.scene.as_ref().is_some_and(|before| scene.moved_since(before));
        self.movement.scene = Some(scene);
        if moved {
            self.somebody_is_there();
        }
    }

    /// Takes a picture without the lights now and then, so nobody notices.
    pub fn look_in_the_dark(&mut self) {
        let now = Instant::now();
        let lit = self.lit_since.is_some() || self.lights_until.is_some_and(|until| now < until);
        if lit && self.movement.next_look.is_some() {
            // Somebody has switched them on for something else.
            self.movement.scene = None;
            self.movement.next_look = Some(now + FADED);
        }
        let Some(opened) = self.movement.opened else { return };
        let due = self.movement.next_look.is_some_and(|at| now >= at) && now < opened + LONGEST;
        if due && !self.scene_running && !self.is_occupied() && self.missing_camera().is_none() {
            self.movement.next_look = Some(now + LOOK_IN_THE_DARK_EVERY);
            self.take_scene();
        }
    }
}
