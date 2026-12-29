//! What the screen shows of the Wi-Fi.

use tokio::sync::watch;
use twist_api::WifiNow;
use twist_screen::{Net, OwnNet, Wifi};
use twist_wifi::{Keeper, Status};

use super::text::{name, sentences};

pub fn wifi(status: &Status) -> Wifi {
    let (now, of) = match &status.now {
        WifiNow::Missing => (Net::Missing, ""),
        WifiNow::Alone => (Net::Alone, ""),
        WifiNow::Joining { name } => (Net::Joining, name.as_str()),
        WifiNow::Joined { name, .. } => (Net::Joined, name.as_str()),
        WifiNow::Own => (Net::Own, ""),
    };
    Wifi {
        now,
        name: name(of),
        ip: status.ip.as_deref().map(name).unwrap_or_default(),
        own: status.own.as_ref().and_then(|own| {
            Some(OwnNet {
                name: name(&own.name),
                // These two have to be whole, or they're of no use.
                password: own.password.0.as_str().try_into().ok()?,
                code: own.joining_code().as_str().try_into().ok()?,
            })
        }),
        own_open: status.own_open,
        own_chosen: status.own_chosen,
        failed: status.failed.as_ref().map(|f| sentences(&f.problem.message)).unwrap_or_default(),
    }
}

/// Waits for the next change, or forever if there is no Wi-Fi to speak of.
pub async fn changed(status: &mut Option<watch::Receiver<Status>>) {
    if let Some(status) = status
        && status.changed().await.is_ok()
    {
        return;
    }
    std::future::pending().await
}

pub fn status(keeper: Option<&Keeper>) -> Option<watch::Receiver<Status>> {
    keeper.map(Keeper::status)
}
