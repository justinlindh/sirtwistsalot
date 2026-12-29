//! The Bluetooth of Linux, through its service BlueZ. Nothing is paired or trusted, and no setting is changed.

use std::collections::HashSet;
use std::time::Duration;

use async_trait::async_trait;
use bluer::gatt::remote::{Characteristic, CharacteristicWriteRequest};
use bluer::gatt::{CharacteristicReader, WriteOp};
use bluer::{Adapter, AdapterEvent, Device, DiscoveryFilter, DiscoveryTransport, ErrorKind, Session};
use futures_util::StreamExt;
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::time::timeout;

use crate::Address;
use crate::packet::Generation;
use crate::radio::{Found, Link, Radio, RadioError};

/// How the names of all cubes begin that this program knows.
const NAMES: &str = "GAN";
/// For questions that BlueZ answers by itself.
const ANSWER: Duration = Duration::from_secs(3);
const CONNECT: Duration = Duration::from_secs(10);
/// Finding out what the cube offers, which takes many small questions.
const SERVICES: Duration = Duration::from_secs(10);
const SEARCH_END: Duration = Duration::from_secs(1);
const WRITE: Duration = Duration::from_secs(2);

/// The computer's first Bluetooth adapter.
pub struct BlueZ {
    open: Mutex<Option<Open>>,
    /// Why there was no Bluetooth the last time, to say each reason only once.
    why: Mutex<Option<RadioError>>,
    keep_traces: bool,
}

#[derive(Clone)]
struct Open {
    _session: Session,
    adapter: Adapter,
    /// Devices that BlueZ knew before this program looked for any.
    before: HashSet<bluer::Address>,
}

impl BlueZ {
    /// BlueZ remembers the cubes, which makes the next connection quicker.
    pub fn new() -> Self {
        BlueZ { open: Mutex::default(), why: Mutex::default(), keep_traces: true }
    }

    /// Makes BlueZ forget each cube after its connection, unless it knew the cube before.
    pub fn without_traces() -> Self {
        BlueZ { open: Mutex::default(), why: Mutex::default(), keep_traces: false }
    }

    async fn open(&self) -> Result<Open, RadioError> {
        let mut open = self.open.lock().await;
        if let Some(open) = &*open {
            return Ok(open.clone());
        }
        let new = in_time(ANSWER, async {
            let session = Session::new().await?;
            let adapter = session.default_adapter().await?;
            // Set before the first search, so that BlueZ passes over anything else that is near.
            let filter = DiscoveryFilter {
                transport: DiscoveryTransport::Le,
                pattern: Some(NAMES.into()),
                ..DiscoveryFilter::default()
            };
            adapter.set_discovery_filter(filter).await?;
            let before = adapter.device_addresses().await?.into_iter().collect();
            Ok(Open { _session: session, adapter, before })
        })
        .await;
        let mut why = self.why.lock().await;
        match new {
            Ok(new) => {
                *why = None;
                *open = Some(new.clone());
                Ok(new)
            }
            // Whatever the reason, there is no Bluetooth to be had.
            Err(e) => {
                if why.as_ref() != Some(&e) {
                    tracing::info!("Bluetooth can't be used: {e}");
                }
                *why = Some(e);
                Err(RadioError::Missing)
            }
        }
    }

    /// Begins afresh the next time, for example because the adapter was unplugged.
    async fn drop_session(&self) {
        *self.open.lock().await = None;
    }

    async fn search(&self, found: &mpsc::Sender<Found>) -> Result<(), RadioError> {
        let Open { adapter, .. } = self.open().await?;
        if !in_time(ANSWER, adapter.is_powered()).await? {
            return Err(RadioError::Missing);
        }
        let mut events = Box::pin(in_time(ANSWER, adapter.discover_devices_with_changes()).await?);
        while let Some(event) = events.next().await {
            let AdapterEvent::DeviceAdded(address) = event else { continue };
            // One that vanishes meanwhile is of no interest.
            if let Ok(Some(cube)) = in_time(ANSWER, describe(&adapter, address)).await
                && found.send(cube).await.is_err()
            {
                return Ok(());
            }
        }
        Err(RadioError::Missing)
    }
}

impl Default for BlueZ {
    fn default() -> Self {
        BlueZ::new()
    }
}

/// `None` for anything that isn't a cube, or that BlueZ only remembers.
async fn describe(adapter: &Adapter, address: bluer::Address) -> bluer::Result<Option<Found>> {
    let device = adapter.device(address)?;
    let Some(name) = device.name().await?.filter(|n| n.starts_with(NAMES)) else { return Ok(None) };
    let (signal, connected) = (device.rssi().await?, device.is_connected().await?);
    let near = signal.is_some() || connected;
    Ok(near.then_some(Found { address: Address(address.0), name, signal, connected }))
}

fn failed(e: bluer::Error) -> RadioError {
    match e.kind {
        ErrorKind::NotReady | ErrorKind::NotFound | ErrorKind::NotAvailable => RadioError::Missing,
        _ => RadioError::Failed(e.to_string()),
    }
}

async fn in_time<T>(limit: Duration, call: impl Future<Output = bluer::Result<T>>) -> Result<T, RadioError> {
    timeout(limit, call).await.map_err(|_| RadioError::Timeout)?.map_err(failed)
}

#[async_trait]
impl Radio for BlueZ {
    async fn look(&self, found: mpsc::Sender<Found>) -> RadioError {
        let error = match self.search(&found).await {
            Ok(()) => return RadioError::Failed("nobody listens".into()),
            Err(e) => e,
        };
        self.drop_session().await;
        error
    }

    async fn connect(&self, cube: &Found) -> Result<Link, RadioError> {
        let open = self.open().await?;
        let address = bluer::Address(cube.address.0);
        let forget = !self.keep_traces && !open.before.contains(&address);
        let (ready, answer) = oneshot::channel();
        let (done, closed) = oneshot::channel::<()>();
        // In a task of its own, so that it tidies up even if nobody waits any longer.
        tokio::spawn(async move {
            let _done = done;
            let Ok(device) = open.adapter.device(address) else { return };
            search_over(&open.adapter).await;
            match prepare(&device).await {
                Ok(way) => carry(way, closed, ready).await,
                Err(e) => drop(ready.send(Err(e))),
            }
            let _ = in_time(ANSWER, device.disconnect()).await;
            if forget {
                let _ = in_time(ANSWER, open.adapter.remove_device(address)).await;
            }
        });
        answer.await.unwrap_or(Err(RadioError::Failed("the connection was given up".into())))
    }
}

/// The end of a search takes a moment, and few radios can connect before it. Another program may be searching
/// too, so this doesn't wait for long.
async fn search_over(adapter: &Adapter) {
    let over = async {
        while in_time(ANSWER, adapter.is_discovering()).await.unwrap_or(false) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let _ = timeout(SEARCH_END, over).await;
}

/// What there is to know about an open connection.
struct Way {
    generation: Generation,
    addresses: Vec<Address>,
    reports: CharacteristicReader,
    commands: Characteristic,
    op: WriteOp,
}

async fn prepare(device: &Device) -> Result<Way, RadioError> {
    let mut addresses = vec![Address(device.address().0)];
    let advertised = in_time(ANSWER, device.manufacturer_data()).await?.unwrap_or_default();
    // Where the two differ, the cube means the one that it says itself.
    if let Some(own) = advertised.iter().find_map(|(company, data)| advertised_address(*company, data))
        && own != addresses[0]
    {
        addresses.insert(0, own);
    }
    if !in_time(ANSWER, device.is_connected()).await? {
        in_time(CONNECT, device.connect()).await?;
    }
    for service in in_time(SERVICES, device.services()).await? {
        let id = in_time(ANSWER, service.uuid()).await?.as_u128();
        let Some(generation) = Generation::ALL.into_iter().find(|g| g.services().service == id) else {
            continue;
        };
        let ids = generation.services();
        let (mut reports, mut commands) = (None, None);
        for one in in_time(ANSWER, service.characteristics()).await? {
            match in_time(ANSWER, one.uuid()).await?.as_u128() {
                id if id == ids.reports => reports = Some(one),
                id if id == ids.commands => commands = Some(one),
                _ => {}
            }
        }
        let (Some(reports), Some(commands)) = (reports, commands) else { continue };
        let flags = in_time(ANSWER, commands.flags()).await?;
        let op = if flags.write_without_response { WriteOp::Command } else { WriteOp::Request };
        // A wire of its own for the reports. The usual way goes through the message bus, which is slower and may
        // make one out of two that come at once.
        let reports = in_time(ANSWER, reports.notify_io()).await?;
        return Ok(Way { generation, addresses, reports, commands, op });
    }
    Err(RadioError::Unknown)
}

/// GAN's cubes put their address at the end of what they say about their maker, last byte first.
fn advertised_address(company: u16, data: &[u8]) -> Option<Address> {
    let bytes = data.get(3..9).filter(|_| company & 0xFF == 0x01)?;
    let mut address: [u8; 6] = bytes.try_into().ok()?;
    address.reverse();
    Some(Address(address))
}

/// Passes packets on until either side has enough.
async fn carry(way: Way, closed: oneshot::Receiver<()>, ready: oneshot::Sender<Result<Link, RadioError>>) {
    let Way { generation, addresses, reports, commands, op } = way;
    let (packets, inbox) = mpsc::channel(256);
    let (outbox, mut orders) = mpsc::channel::<Vec<u8>>(16);
    let closed = tokio::spawn(async move { drop(closed.await) });
    if ready.send(Ok(Link { generation, addresses, packets: inbox, commands: outbox, closed })).is_err() {
        return;
    }
    let write = CharacteristicWriteRequest { op_type: op, ..CharacteristicWriteRequest::default() };
    // Apart from each other, since the answer to a command may take as long as several turns.
    let read = async {
        while let Ok(packet) = reports.recv().await {
            // An empty one is the end of the wire.
            if packet.is_empty() || packets.send(packet).await.is_err() {
                break;
            }
        }
    };
    let send = async {
        while let Some(order) = orders.recv().await {
            if let Err(e) = in_time(WRITE, commands.write_ext(&order, &write)).await {
                tracing::debug!("a command to the smart cube was lost: {e}");
            }
        }
    };
    tokio::select! {
        () = read => {}
        () = send => {}
        () = packets.closed() => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cube_says_its_address_backwards() {
        let data = [0x01, 0x02, 0x03, 0xEF, 0xDE, 0x00, 0x34, 0x12, 0xAB];
        assert_eq!(advertised_address(0x0001, &data).unwrap().to_string(), "AB:12:34:00:DE:EF");
        assert_eq!(advertised_address(0x5A01, &data).unwrap().to_string(), "AB:12:34:00:DE:EF");
        assert_eq!(advertised_address(0x004C, &data), None);
        assert_eq!(advertised_address(0x0001, &data[..8]), None);
    }
}
