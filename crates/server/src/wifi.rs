//! The Wi-Fi part of the API, and the way there for a phone in the machine's own network.

use std::sync::Arc;

use axum::extract::{Request, State as Shared};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Json, Response};
use twist_api::{Wifi, WifiForget, WifiJoin, WifiNow, WifiOwn};
use twist_wifi::{Keeper, OWN_NAME, Password, Wish};

use crate::App;
use crate::answer::{Answer, Body, Refusal};

type Ours = Shared<Arc<App>>;

/// Where the page shows nothing but the Wi-Fi.
const PAGE: &str = "/#/wifi";

fn keeper(app: &App) -> Answer<&Keeper> {
    app.wifi.as_ref().ok_or_else(|| Refusal::not_found("address"))
}

fn describe(app: &App, keeper: &Keeper) -> Wifi {
    let status = keeper.status().borrow().clone();
    Wifi {
        now: status.now,
        cable: status.cable,
        nearby: status.nearby,
        known: status.known,
        failed: status.failed,
        url: app.url.clone(),
        ip: status.ip,
        own: WifiOwn {
            name: OWN_NAME.into(),
            code: status.own.as_ref().map(|own| own.joining_code()),
            password: status.own.map(|own| own.password.0),
            chosen: status.own_chosen,
        },
    }
}

/// Asked for again and again while somebody looks at it, which keeps the list fresh.
pub async fn show(Shared(app): Ours) -> Answer<Json<Wifi>> {
    let keeper = keeper(&app)?;
    keeper.list_shown();
    Ok(Json(describe(&app, keeper)))
}

/// Answers before the machine leaves its present network.
pub async fn join(Shared(app): Ours, Body(wanted): Body<WifiJoin>) -> Answer<StatusCode> {
    let password = wanted.password.filter(|p| !p.is_empty()).map(Password);
    keeper(&app)?.join(Wish { name: wanted.name, password, hidden: wanted.hidden }).await?;
    Ok(StatusCode::ACCEPTED)
}

/// Answers like [`join`].
pub async fn use_own(Shared(app): Ours) -> Answer<StatusCode> {
    keeper(&app)?.use_own().await?;
    Ok(StatusCode::ACCEPTED)
}

pub async fn forget(Shared(app): Ours, Body(which): Body<WifiForget>) -> Answer<StatusCode> {
    keeper(&app)?.forget(which.name).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Phones ask for some address on the internet as soon as they join a network, and show whatever comes
/// back instead. In the machine's own network, every name leads here, and that is the Wi-Fi page.
pub async fn lead(Shared(app): Ours, request: Request, next: Next) -> Response {
    let Some(keeper) = &app.wifi else { return next.run(request).await };
    let host = request.headers().get(header::HOST).and_then(|h| h.to_str().ok());
    if is_own_name(host.unwrap_or_default()) {
        keeper.page_used();
        return next.run(request).await;
    }
    let way = {
        let status = keeper.status();
        let status = status.borrow();
        let ip = status.own.as_ref().and_then(|own| own.ip);
        ip.filter(|_| status.now == WifiNow::Own && request.method() == Method::GET)
    };
    match way {
        Some(ip) => {
            let headers = [
                (header::LOCATION, format!("http://{ip}{PAGE}")),
                (header::CACHE_CONTROL, "no-store".into()),
            ];
            (StatusCode::FOUND, headers).into_response()
        }
        None => next.run(request).await,
    }
}

/// Whether this can only mean the machine: an address in numbers, or a name without a place on the internet.
fn is_own_name(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    let bare = name.trim_start_matches('[').trim_end_matches(']');
    bare.parse::<std::net::IpAddr>().is_ok() || !name.contains('.') || name.ends_with(".local")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_on_the_internet_are_led_astray() {
        for own in [
            "sirtwist.local",
            "sirtwist.local:80",
            "10.42.0.1",
            "127.0.0.1:8080",
            "[::1]:80",
            "::1",
            "localhost",
            "",
        ] {
            assert!(is_own_name(own), "{own}");
        }
        for other in ["captive.apple.com", "connectivitycheck.gstatic.com:80", "www.msftconnecttest.com"] {
            assert!(!is_own_name(other), "{other}");
        }
    }
}
