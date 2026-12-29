//! Puppet: hands the turns of a smart cube to the machine, which follows them.

use std::collections::HashSet;

use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, mpsc};
use twist_api::Problem;
use twist_machine::problem::no_hand;
use twist_machine::{Hand, HandNews, Machine};
use twist_smartcube::Address;
use twist_smartcube::events::{Event, What};
use twist_smartcube::keeper::Why;

use crate::cubes::{Cubes, Watcher};

/// Follows the smart cube that somebody holds. It ends by itself after half a minute without a turn, and with
/// anything that stops the machine.
pub async fn start(machine: &Machine, cubes: &Cubes) -> Result<(), Problem> {
    let (address, cube, events) = cubes.in_hand().ok_or_else(no_hand)?;
    let (tell, news) = mpsc::unbounded_channel();
    machine.follow(Hand { cube, news }).await?;
    cubes.watch(Watcher::Puppet, HashSet::from([address]));
    cubes.only(Some(address));
    let cubes = cubes.clone();
    tokio::spawn(async move {
        pass_on(address, events, &cubes, &tell).await;
        cubes.watch(Watcher::Puppet, HashSet::new());
        cubes.only(None);
    });
    Ok(())
}

/// Until the machine doesn't listen any more.
async fn pass_on(
    address: Address,
    mut events: broadcast::Receiver<Event>,
    cubes: &Cubes,
    tell: &mpsc::UnboundedSender<HandNews>,
) {
    loop {
        let event = tokio::select! {
            event = events.recv() => event,
            () = tell.closed() => return,
        };
        let news = match event {
            Ok(event) if event.cube == address => match event.what {
                What::Turned(turned) => HandNews::Turned(turned.turn),
                What::Is(cube) => HandNews::Is(cube),
                // One that is only out of reach may come back, and says how it is then.
                What::Gone(Why::Asleep | Why::LetGo) => HandNews::Gone,
                _ => continue,
            },
            Ok(_) => continue,
            Err(RecvError::Lagged(_)) => {
                let now = cubes.now().into_iter().find(|(a, ..)| *a == address);
                let Some((_, cube, _)) = now else { continue };
                HandNews::Is(cube)
            }
            Err(RecvError::Closed) => return,
        };
        if tell.send(news).is_err() {
            return;
        }
    }
}
