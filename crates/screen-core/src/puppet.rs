//! Puppet: a cube in the hand, and the one in the machine that follows it.
use core::fmt::Write;

use heapless::String;
use twist_screen::Puppet;

use crate::look::{self, Look};
use crate::twist::{TURN_MS, Twister};
use crate::words;

/// The hand has already done the turn when it arrives here, so the picture hurries after it.
const QUICK_MS: u64 = 110;
/// A turn or two that is done at once is no news.
const PATIENCE_MS: u64 = 350;

pub(crate) struct Pair {
    now: Option<Puppet>,
    hand: Twister,
    inside: Twister,
    /// Since when the two haven't been alike.
    apart: Option<u64>,
}

fn stands(twister: &mut Twister, now: u64, cube: Option<[u8; 54]>) {
    match cube {
        Some(cube) => twister.stands(now, &cube),
        None => twister.forget(),
    }
}

impl Pair {
    pub const fn new() -> Self {
        Pair { now: None, hand: Twister::new(QUICK_MS), inside: Twister::new(TURN_MS), apart: None }
    }

    pub fn forget(&mut self) {
        *self = Pair::new();
    }

    pub fn is_on(&self) -> bool {
        self.now.as_ref().is_some_and(|p| p.is_on)
    }

    pub fn hear(&mut self, now: u64, puppet: Puppet) {
        stands(&mut self.hand, now, puppet.hand.as_ref().and_then(look::whole));
        stands(&mut self.inside, now, puppet.inside.as_ref().and_then(look::whole));
        let alike = puppet.behind == Some(0);
        self.apart = if alike || !puppet.is_on { None } else { self.apart.or(Some(now)) };
        self.now = Some(puppet);
    }

    pub fn look(&self, now: u64, look: &mut Look) {
        look.puppet_is_on = self.is_on();
        if let Some(pose) = self.hand.pose(now) {
            (look.has_hand, look.hand, look.hand_behind) = (true, pose.cube, pose.behind);
        }
        if let Some(pose) = self.inside.pose(now) {
            (look.has_inside, look.inside, look.inside_behind) = (true, pose.cube, pose.behind);
        }
        words::copy(
            &mut look.puppet_words,
            match (look.puppet_is_on, look.has_hand) {
                (true, _) => "Turn the cube in your hand. The machine copies it.",
                (false, true) => "It copies what you do, until you rest for half a minute.",
                (false, false) => "Needs a smart cube. Turn one near the machine, and it connects by itself.",
            },
        );
        let Some(puppet) = self.now.as_ref().filter(|p| p.is_on) else { return };
        let mut text = String::<24>::new();
        let waits = self.apart.is_some_and(|since| now.saturating_sub(since) >= PATIENCE_MS);
        // The longest is shorter than its room.
        let _ = match puppet.behind {
            _ if puppet.inside.is_none() => write!(text, "Looking at the cube"),
            _ if !waits => write!(text, "Just like yours"),
            Some(1) => write!(text, "1 turn behind"),
            Some(n) => write!(text, "{n} turns behind"),
            None => write!(text, "Finding the way"),
        };
        words::copy(&mut look.puppet_state, &text);
    }
}
