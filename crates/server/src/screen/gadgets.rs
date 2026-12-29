//! Tells the screen which mats and smart cubes there are. What of it is worth a notice, the screen decides.

use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, watch};
use twist_api::MatPhase;
use twist_screen::{Gadgets, Mat, SmartCube, Whereabouts};
use twist_smartcube::events::{Event, What};
use twist_smartcube::keeper::Why;
use twist_smartcube::{Address, model};

use super::text::name;

/// So many cubes fit into the message. The ones that came last count.
const MOST_CUBES: usize = 3;

/// The screen knows the machine's two jacks. A mat elsewhere, such as the mock one beside them, takes the place
/// of a jack that is free.
fn mats(there: &[twist_api::Mat]) -> [Mat; 2] {
    let mut places = [1, 2].map(|jack| there.iter().find(|m| m.jack == jack));
    for other in there.iter().filter(|m| m.jack > 2) {
        if let Some(free) = places.iter_mut().rfind(|p| p.is_none()) {
            *free = Some(other);
        }
    }
    places.map(|mat| match mat {
        None => Mat::Absent,
        Some(mat) if mat.phase == MatPhase::Running => Mat::Running,
        Some(_) => Mat::There,
    })
}

/// Stays the same for a cube, and differs between any two that somebody owns.
fn id(cube: Address) -> u32 {
    let [_, _, a, b, c, d] = cube.0;
    u32::from_be_bytes([a, b, c, d])
}

fn hear(cubes: &mut Vec<(Address, SmartCube)>, event: &Event) {
    if let What::Connected { name: called } = &event.what {
        cubes.retain(|(address, _)| *address != event.cube);
        let cube =
            SmartCube { id: id(event.cube), name: name(model(called)), battery: None, at: Whereabouts::Here };
        cubes.insert(0, (event.cube, cube));
        cubes.truncate(MOST_CUBES);
    }
    let Some((_, cube)) = cubes.iter_mut().find(|(address, _)| *address == event.cube) else { return };
    match event.what {
        What::Battery(percent) => cube.battery = Some(percent),
        What::Gone(why) => {
            cube.at = match why {
                Why::Asleep => Whereabouts::Asleep,
                Why::Lost => Whereabouts::Lost,
                Why::LetGo => Whereabouts::LetGo,
            }
        }
        _ => {}
    }
}

/// `solving` has the cubes with which a solve is being timed.
pub fn follow(
    mut there: watch::Receiver<Vec<twist_api::Mat>>,
    mut events: broadcast::Receiver<Event>,
    mut solving: watch::Receiver<Vec<Address>>,
) -> watch::Receiver<Gadgets> {
    let (told, gadgets) = watch::channel(Gadgets::default());
    tokio::spawn(async move {
        let mut cubes = Vec::new();
        loop {
            tokio::select! {
                Ok(()) = there.changed() => {}
                Ok(()) = solving.changed() => {}
                event = events.recv() => match event {
                    Ok(event) => hear(&mut cubes, &event),
                    // One that went meanwhile shows until it says something again.
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => return,
                },
            }
            for (address, cube) in &mut cubes {
                // One that is lost stays lost, whatever was going on.
                cube.at = match (cube.at, solving.borrow_and_update().contains(address)) {
                    (Whereabouts::Here | Whereabouts::Solving, true) => Whereabouts::Solving,
                    (Whereabouts::Solving, false) => Whereabouts::Here,
                    (at, _) => at,
                };
            }
            let new = Gadgets {
                mats: mats(&there.borrow_and_update()),
                cubes: cubes.iter().map(|(_, cube)| cube.clone()).collect(),
            };
            told.send_if_modified(|old| {
                let changed = *old != new;
                *old = new;
                changed
            });
        }
    });
    gadgets
}

#[cfg(test)]
mod tests {
    use twist_api::Mat as Shown;

    use super::*;

    const ONE: Address = Address([0xC0, 0, 0, 0, 0, 1]);
    const TWO: Address = Address([0xC0, 0, 0, 0, 0, 2]);

    #[tokio::test]
    async fn the_screen_hears_of_everything_and_why_a_cube_went() {
        let (mats, there) = watch::channel(Vec::new());
        let (events, heard) = broadcast::channel(16);
        let (solving, solved) = watch::channel(Vec::new());
        let mut gadgets = follow(there, heard, solved);
        let tell = |cube, what| drop(events.send(Event { cube, at: 0, what }));

        tell(ONE, What::Connected { name: "GANi3-1234".into() });
        tell(ONE, What::Battery(80));
        let now =
            gadgets.wait_for(|g| g.cubes.first().is_some_and(|c| c.battery.is_some())).await.unwrap().clone();
        let one = SmartCube { id: id(ONE), name: name("GAN i3"), battery: Some(80), at: Whereabouts::Here };
        assert_eq!((now.cubes[0].clone(), now.mats), (one.clone(), [Mat::Absent; 2]));

        let mat = |jack, phase| Shown { jack, phase, ms: 0, thousandths: true };
        mats.send_replace(vec![mat(1, MatPhase::Stopped), mat(2, MatPhase::Running)]);
        gadgets.wait_for(|g| g.mats == [Mat::There, Mat::Running]).await.unwrap();
        // The one in the mock panel, beside a real one.
        mats.send_replace(vec![mat(1, MatPhase::Stopped), mat(3, MatPhase::Running)]);
        gadgets.wait_for(|g| g.mats == [Mat::There, Mat::Running]).await.unwrap();
        mats.send_replace(vec![mat(2, MatPhase::Stopped), mat(3, MatPhase::Running)]);
        gadgets.wait_for(|g| g.mats == [Mat::Running, Mat::There]).await.unwrap();

        solving.send_replace(vec![ONE]);
        gadgets.wait_for(|g| g.cubes[0].at == Whereabouts::Solving).await.unwrap();
        tell(ONE, What::Gone(Why::Lost));
        gadgets.wait_for(|g| g.cubes[0].at == Whereabouts::Lost).await.unwrap();
        solving.send_replace(Vec::new());
        tell(TWO, What::Connected { name: "GANic4-1".into() });
        tell(TWO, What::Gone(Why::LetGo));
        let now =
            gadgets.wait_for(|g| g.cubes.len() == 2 && g.cubes[0].at == Whereabouts::LetGo).await.unwrap();
        assert_eq!((now.cubes[0].name.as_str(), now.cubes[1].at), ("GAN i Carry 4", Whereabouts::Lost));
    }
}
