//! The mock's wire: a WebSocket that carries the same bytes, from the screen in the mock panel.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::extract::State as Shared;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep, timeout};
use twist_machine::hardware::{ScreenPort, Wire};
use twist_machine::problem::problem;

use crate::App;
use crate::answer::{Answer, Refusal};

/// What a serial port keeps for a program that doesn't read at once.
const BUFFER: usize = 4096;
/// Bytes per millisecond on the real wire, with its start and stop bits.
const PACE: u64 = 92;
/// No message is longer than one frame, but a browser may join a few.
const LARGEST: usize = 64 * 1024;

const SLOWEST: Duration = Duration::from_secs(5);
/// Tells the page not to connect again by itself, or two of them would take turns.
const REPLACED: u16 = 4000;

/// Holds one screen at a time.
pub struct SocketPort {
    plug: mpsc::UnboundedSender<DuplexStream>,
    plugged: tokio::sync::Mutex<mpsc::UnboundedReceiver<DuplexStream>>,
    /// Ends the present one when it's dropped.
    present: Mutex<Option<oneshot::Sender<()>>>,
}

impl Default for SocketPort {
    fn default() -> Self {
        let (plug, plugged) = mpsc::unbounded_channel();
        SocketPort { plug, plugged: tokio::sync::Mutex::new(plugged), present: Mutex::new(None) }
    }
}

#[async_trait]
impl ScreenPort for SocketPort {
    async fn open(&self) -> Box<dyn Wire> {
        match self.plugged.lock().await.recv().await {
            Some(wire) => Box::new(wire),
            None => std::future::pending().await,
        }
    }
}

impl SocketPort {
    /// The screen's end of a new wire. Whoever had one before is unplugged. The other part ends when
    /// that happens to this one.
    pub fn plug_in(&self) -> (DuplexStream, oneshot::Receiver<()>) {
        let (near, far) = duplex(BUFFER);
        let (present, replaced) = oneshot::channel();
        *self.present.lock().unwrap_or_else(|e| e.into_inner()) = Some(present);
        let _ = self.plug.send(near);
        (far, replaced)
    }
}

pub async fn connect(
    Shared(app): Shared<Arc<App>>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Answer<Response> {
    let port = app.mock_screen.clone().ok_or_else(|| Refusal::not_found("address"))?;
    let upgrade = upgrade.map_err(|_| {
        problem("bad_request", "This address is only for the mock touchscreen.", "Open the main page.")
    })?;
    Ok(upgrade.max_message_size(LARGEST).on_upgrade(move |socket| carry(port, socket)))
}

async fn carry(port: Arc<SocketPort>, mut socket: WebSocket) {
    let (mut wire, mut replaced) = port.plug_in();
    let mut bytes = [0; 1024];
    loop {
        tokio::select! {
            _ = &mut replaced => {
                let reason = "another screen took over".into();
                let close = Message::Close(Some(CloseFrame { code: REPLACED, reason }));
                let _ = timeout(SLOWEST, socket.send(close)).await;
                return;
            }
            read = wire.read(&mut bytes) => match read {
                Ok(n) if n > 0 => {
                    let sent = socket.send(Message::Binary(bytes[..n].to_vec().into()));
                    if !matches!(timeout(SLOWEST, sent).await, Ok(Ok(()))) {
                        return;
                    }
                }
                _ => break,
            },
            message = socket.recv() => match message {
                Some(Ok(Message::Binary(sent))) => {
                    // No faster than the real wire, whatever the browser does.
                    sleep(Duration::from_millis(sent.len() as u64 / PACE)).await;
                    if wire.write_all(&sent).await.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
        }
    }
    let _ = timeout(SLOWEST, socket.send(Message::Close(None))).await;
}
