//! What the program and a worker say to each other, over a socket that is the worker's standard input. The
//! pictures for reading go through memory that both share, which is its standard output.
//!
//! Both sides come from the same build, so there are no versions.

use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::shots::{Exposure, Settings, Taken};

/// Size of the pictures used for reading: a quarter of the sensor's width, so the whole of what it sees.
pub const WIDTH: usize = 1152;
pub const HEIGHT: usize = 648;
/// Bytes of a picture, as 8-bit sRGB without gaps.
pub const PICTURE: usize = WIDTH * HEIGHT * 3;
/// Bytes of the shared memory.
pub const MEMORY: usize = 4 * PICTURE;

/// Longer than any message.
const LONGEST: u32 = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToWorker {
    Set(Settings),
    /// Both exposures, with no light in them from before `since_ns` on the monotonic clock.
    Ask {
        id: u64,
        since_ns: u64,
    },
    /// Whether anybody looks at the live picture.
    Watched(bool),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FromWorker {
    /// There is no camera in this socket. Names the ones that are there.
    NoCamera(Vec<String>),
    /// The camera runs, and this is what it is.
    Started(String),
    /// Several times a second while frames keep coming. `good` once they have the right settings.
    Alive { latest: Taken, good: bool },
    /// A picture is at [`place`] in the shared memory.
    Picture {
        id: u64,
        exposure: Exposure,
        taken: Taken,
        /// When the frame came from the camera, and when it had been copied.
        came_ns: u64,
        copied_ns: u64,
    },
    /// The live picture as JPEG comes with this.
    Live { taken: Taken, sharpness: f32 },
}

/// Where a picture is in the shared memory. The answers to two questions in a row have places of their own.
pub fn place(id: u64, exposure: Exposure) -> usize {
    ((id % 2) as usize * 2 + exposure as usize) * PICTURE
}

fn encode<T: Serialize>(message: &T, attached: &[u8]) -> io::Result<Vec<u8>> {
    let text = serde_json::to_vec(message)?;
    let mut out = Vec::with_capacity(8 + text.len() + attached.len());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend((attached.len() as u32).to_le_bytes());
    out.extend(text);
    out.extend(attached);
    Ok(out)
}

fn lengths(head: [u8; 8]) -> io::Result<[usize; 2]> {
    let (words, _) = head.as_chunks::<4>();
    let both = [0, 1].map(|i| u32::from_le_bytes(words[i]));
    if both.iter().any(|n| *n > LONGEST) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a message"));
    }
    Ok(both.map(|n| n as usize))
}

pub fn write<T: Serialize>(to: &mut impl Write, message: &T, attached: &[u8]) -> io::Result<()> {
    to.write_all(&encode(message, attached)?)
}

pub fn read<T: DeserializeOwned>(from: &mut impl Read) -> io::Result<(T, Vec<u8>)> {
    let mut head = [0; 8];
    from.read_exact(&mut head)?;
    let [text, attached] = lengths(head)?.map(|n| vec![0; n]);
    let (mut text, mut attached) = (text, attached);
    from.read_exact(&mut text)?;
    from.read_exact(&mut attached)?;
    Ok((serde_json::from_slice(&text)?, attached))
}

/// The same on the program's side.
pub mod later {
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

    use super::*;

    pub async fn write<T: Serialize>(to: &mut (impl AsyncWrite + Unpin), message: &T) -> io::Result<()> {
        to.write_all(&encode(message, &[])?).await
    }

    /// Must not be dropped halfway, or the next message starts in the middle.
    pub async fn read<T: DeserializeOwned>(from: &mut (impl AsyncRead + Unpin)) -> io::Result<(T, Vec<u8>)> {
        let mut head = [0; 8];
        from.read_exact(&mut head).await?;
        let [mut text, mut attached] = lengths(head)?.map(|n| vec![0; n]);
        from.read_exact(&mut text).await?;
        from.read_exact(&mut attached).await?;
        Ok((serde_json::from_slice(&text)?, attached))
    }
}

/// Now, on the clock that frames are timed with.
pub fn now_ns() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    now.tv_sec as u64 * 1_000_000_000 + now.tv_nsec as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_arrive_as_they_were_sent() {
        let mut pipe = Vec::new();
        let live = FromWorker::Live {
            taken: Taken { sent_ns: u64::MAX, exposure_us: 1, gain: 1.5, focus: None },
            sharpness: 2.0,
        };
        write(&mut pipe, &live, b"picture").unwrap();
        write(&mut pipe, &FromWorker::NoCamera(vec!["other".into()]), &[]).unwrap();
        let mut from = &pipe[..];
        assert_eq!(read(&mut from).unwrap(), (live, b"picture".to_vec()));
        assert_eq!(read(&mut from).unwrap(), (FromWorker::NoCamera(vec!["other".into()]), vec![]));
        assert!(read::<FromWorker>(&mut from).is_err());
        assert!(read::<FromWorker>(&mut &[0xff; 20][..]).is_err());
    }

    #[test]
    fn pictures_have_places_of_their_own() {
        let mut places: Vec<usize> =
            [4, 5].into_iter().flat_map(|id| Exposure::BOTH.map(|e| place(id, e))).collect();
        places.sort_unstable();
        assert_eq!(places, [0, 1, 2, 3].map(|n| n * PICTURE));
        assert_eq!(places[3] + PICTURE, MEMORY);
    }
}
