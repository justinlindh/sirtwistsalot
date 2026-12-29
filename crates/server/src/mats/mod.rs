//! The speed mats: listens to each jack, and tells the page what the mats show.
//!
//! Each jack has a task of its own. Nothing waits for it, and without a mat it does nothing.

pub mod serial;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout};
use twist_api::{MatPhase, TimeSource};
use twist_machine::Clock;
use twist_machine::hardware::MatPort;
use twist_mats::{Decoder, Mat, Phase, Shown};

use crate::hands::ClockId;
use crate::store::SqliteStore;
use crate::store::times::{BELIEVABLE_MS, NewTime};

/// How often a silent wire is checked for a mat that has gone.
const LOOK: Duration = Duration::from_millis(100);
/// A wire that ends at once isn't tried again without a pause.
const PAUSE: Duration = Duration::from_millis(200);

/// Takes each finished time once.
pub type Keep = Arc<dyn Fn(Solve) + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Solve {
    pub jack: u8,
    /// Exactly as the mat shows it.
    pub ms: u32,
    /// When it ended, in Unix milliseconds.
    pub at: i64,
}

/// Puts every time that can be right into the database. That may take a moment, and the mats don't wait for it.
pub fn keep_in(store: Arc<SqliteStore>) -> Keep {
    Arc::new(move |solve| {
        if !BELIEVABLE_MS.contains(&solve.ms) {
            return;
        }
        let store = store.clone();
        tokio::task::spawn_blocking(move || {
            let clock = Some(ClockId::Mat(solve.jack));
            let new = NewTime { clock, ..NewTime::new(TimeSource::Mat, solve.at, solve.ms) };
            if let Err(e) = store.add_time(&new) {
                tracing::error!("The time {} ms from the mat in jack {} is lost: {e}", solve.ms, solve.jack);
            }
        });
    })
}

/// Listens to these jacks from now on. `clock` is the machine's, since a solve is compared with when it was
/// opened. The answer has the mats that are plugged in, in the jacks' order.
pub fn start(jacks: Vec<Arc<dyn MatPort>>, keep: Keep, clock: Clock) -> watch::Receiver<Vec<twist_api::Mat>> {
    let told = Arc::new(watch::channel(Vec::new()).0);
    for (jack, port) in (1..).zip(jacks) {
        tokio::spawn(listen(jack, port, keep.clone(), clock.clone(), told.clone()));
    }
    told.subscribe()
}

async fn listen(
    jack: u8,
    port: Arc<dyn MatPort>,
    keep: Keep,
    clock: Clock,
    told: Arc<watch::Sender<Vec<twist_api::Mat>>>,
) {
    let start = Instant::now();
    // These outlive the wire, so a loose plug in an adapter costs no time.
    let (mut decoder, mut mat) = (Decoder::new(), Mat::new());
    loop {
        let mut wire = {
            let mut open = port.open();
            loop {
                match timeout(LOOK, &mut open).await {
                    Ok(wire) => break wire,
                    Err(_) if mat.shown().is_none() => break open.await,
                    Err(_) => {
                        mat.pass(start.elapsed());
                        tell(&told, jack, mat.shown());
                    }
                }
            }
        };
        let mut bytes = [0; 64];
        loop {
            let read = match timeout(LOOK, wire.read(&mut bytes)).await {
                Ok(Ok(0) | Err(_)) => break,
                Ok(Ok(n)) => &bytes[..n],
                Err(_) => &[],
            };
            for frame in decoder.frames(read) {
                if let Some(time) = mat.hear(start.elapsed(), frame) {
                    let ago = start.elapsed().saturating_sub(time.at).as_millis() as i64;
                    keep(Solve { jack, ms: time.ms, at: clock() - ago });
                }
            }
            mat.pass(start.elapsed());
            tell(&told, jack, mat.shown());
        }
        sleep(PAUSE).await;
    }
}

fn tell(told: &watch::Sender<Vec<twist_api::Mat>>, jack: u8, shown: Option<Shown>) {
    let new = shown.map(|s| twist_api::Mat {
        jack,
        phase: match s.phase {
            Phase::Reset => MatPhase::Reset,
            Phase::Hands => MatPhase::Hands,
            Phase::Ready => MatPhase::Ready,
            Phase::Running => MatPhase::Running,
            Phase::Stopped => MatPhase::Stopped,
        },
        ms: s.ms,
        thousandths: s.thousandths,
    });
    told.send_if_modified(|mats| {
        if mats.iter().find(|m| m.jack == jack) == new.as_ref() {
            return false;
        }
        mats.retain(|m| m.jack != jack);
        mats.extend(new);
        mats.sort_by_key(|m| m.jack);
        true
    });
}
