//! The smart cube in somebody's hand, and the machine's that follows it.

use twist_api::{Action, SmartCubes};
use twist_machine::Snapshot;
use twist_screen::Puppet;

use super::famous::stickers;

pub fn puppet(now: &Snapshot, cubes: &SmartCubes) -> Puppet {
    let run = now.run.as_ref().filter(|r| matches!(r.action, Action::Puppet));
    let follows = run.and_then(|r| r.puppet.as_ref());
    let hand = cubes.connected.iter().find(|c| !c.in_machine);
    Puppet {
        is_on: run.is_some(),
        hand: hand.and_then(|c| stickers(&c.cube)),
        inside: follows.and_then(|p| stickers(&p.cube)),
        behind: follows.and_then(|p| p.behind).map(|n| u8::try_from(n).unwrap_or(u8::MAX)),
    }
}
