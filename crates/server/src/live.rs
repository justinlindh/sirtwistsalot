//! What goes on for as long as somebody watches: events and camera pictures.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::State as Shared;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{Instant, interval_at, timeout};
use twist_api::{CameraId, Event};
use twist_machine::problem;

use crate::App;
use crate::answer::{Answer, At, Refusal};

/// Keeps the connection known to be alive, on both ends.
const PING: Duration = Duration::from_secs(5);
const SLOWEST: Duration = Duration::from_secs(10);

pub async fn events(
    Shared(app): Shared<Arc<App>>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Answer<Response> {
    let upgrade = upgrade.map_err(|_| {
        problem::problem("bad_request", "This address is only for live events.", "Open the main page.")
    })?;
    Ok(upgrade.on_upgrade(move |socket| follow(app, socket)))
}

async fn send(socket: &mut WebSocket, event: &Event) -> bool {
    match serde_json::to_string(event) {
        Ok(text) => matches!(timeout(SLOWEST, socket.send(Message::text(text))).await, Ok(Ok(()))),
        Err(e) => {
            tracing::error!("an event couldn't be sent: {e}");
            true
        }
    }
}

async fn follow(app: Arc<App>, mut socket: WebSocket) {
    let mut logs = app.logs.subscribe();
    let mut mock = app.panel.as_ref().map(|p| p.state());
    if let Some(m) = &mut mock {
        m.mark_unchanged();
    }
    let mut times = app.store.times_changed();
    let mut races = app.races.clone();
    races.mark_unchanged();
    let mut practice = app.store.practice_changed();
    let mut duels = app.duels.clone();
    duels.mark_unchanged();
    let mut mats = app.mats.clone();
    mats.mark_unchanged();
    let mut clocks = app.clocks.clone();
    clocks.mark_unchanged();
    // Before the state, so that nothing falls in between. Hearing something twice does no harm.
    let (_, mut cubes) = app.cubes.subscribe();
    let mut famous = app.famous.changed();
    let (now, mut events) = app.machine.subscribe();
    if !send(&mut socket, &Event::State(app.state_of(now))).await {
        return;
    }
    let mut ping = interval_at(Instant::now() + PING, PING);
    let mut answered = true;
    loop {
        let mock_changed = async {
            if let Some(m) = &mut mock
                && m.changed().await.is_ok()
            {
                return m.borrow_and_update().clone();
            }
            std::future::pending().await
        };
        let event = tokio::select! {
            event = events.recv() => match event {
                Ok(event) => event,
                // Too slow to get every change, so start over with the whole state.
                Err(RecvError::Lagged(_)) => {
                    let (now, rest) = app.machine.subscribe();
                    events = rest;
                    Event::State(app.state_of(now))
                }
                Err(RecvError::Closed) => return,
            },
            now = clocks.changed() => Event::SmartClocks(now),
            Ok(()) = mats.changed() => Event::Mats(mats.borrow_and_update().clone()),
            event = cubes.recv() => match event {
                Ok(event) => event,
                Err(RecvError::Lagged(_)) => Event::SmartCubes(app.cubes.describe()),
                Err(RecvError::Closed) => return,
            },
            state = mock_changed => Event::Mock(state),
            Ok(()) = times.changed() => Event::TimesChanged,
            race = races.changed() => Event::Race(race),
            duel = duels.changed() => Event::Duel(duel),
            Ok(()) = famous.changed() => Event::FamousChanged,
            Ok(()) = practice.changed() => Event::PracticeChanged,
            line = logs.recv() => match line {
                Ok(line) => Event::Log(line),
                Err(_) => continue,
            },
            message = socket.recv() => match message {
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {
                    answered = true;
                    continue;
                }
            },
            _ = ping.tick() => {
                let gone = !std::mem::take(&mut answered);
                if gone || !matches!(timeout(SLOWEST, socket.send(Message::Ping(Default::default()))).await, Ok(Ok(()))) {
                    return;
                }
                continue;
            }
        };
        if !send(&mut socket, &event).await {
            return;
        }
    }
}

const BOUNDARY: &str = "--picture\r\n";

/// Live pictures as MJPEG, which browsers show in a plain image.
pub async fn stream(Shared(app): Shared<Arc<App>>, At(camera): At<CameraId>) -> Answer<Response> {
    let mut pictures = app.machine.camera(camera);
    pictures.mark_changed();
    let status = app.machine.snapshot().machine;
    let up = match camera {
        CameraId::Top => status.top_camera_up,
        CameraId::Lower => status.lower_camera_up,
    };
    if !up {
        return Err(Refusal::from(problem::camera_missing(camera)));
    }
    let parts = stream::unfold((pictures, true), |(mut pictures, first)| async move {
        loop {
            pictures.changed().await.ok()?;
            let Some(jpeg) = pictures.borrow_and_update().clone() else { continue };
            // Browsers show a picture once they see the boundary after it.
            let mut part = if first { BOUNDARY.as_bytes().to_vec() } else { Vec::new() };
            part.extend(
                format!("Content-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", jpeg.len()).bytes(),
            );
            part.extend_from_slice(&jpeg);
            part.extend_from_slice(b"\r\n");
            part.extend_from_slice(BOUNDARY.as_bytes());
            return Some((Ok::<_, std::convert::Infallible>(part), (pictures, false)));
        }
    });
    let kind = [
        (header::CONTENT_TYPE, "multipart/x-mixed-replace; boundary=picture"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    Ok((kind, Body::from_stream(parts)).into_response())
}
