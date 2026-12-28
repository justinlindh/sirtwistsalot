//! Gives the screen the program that came with this version.
//!
//! One message at a time goes out, and the screen answers each with the next byte that it expects. So a
//! lost message costs a wait, and a lost connection costs nothing that has arrived already.

use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;
use twist_protocol::frame::checksum;
use twist_screen::{CHUNK, ToScreen};

/// Making room for a new program takes the screen a while.
const ERASING: Duration = Duration::from_secs(30);
const WRITING: Duration = Duration::from_secs(1);
/// Checking the whole program.
const CHECKING: Duration = Duration::from_secs(30);
const REPEATS: u32 = 5;
/// No program for the screen comes near this.
const LARGEST: u64 = 32 * 1024 * 1024;

/// Where ESP-IDF puts these in the file that it builds.
const MAGIC: u8 = 0xe9;
const CHIP_ESP32_P4: u16 = 0x0012;
const DESCRIPTION: usize = 32;
const DESCRIPTION_MAGIC: u32 = 0xabcd_5432;
const VERSION: usize = DESCRIPTION + 16;

/// A program for the screen, as ESP-IDF builds it.
pub struct Program {
    pub version: String,
    /// The chips that it runs on, as in the screen's `Hello`.
    revisions: RangeInclusive<u16>,
    bytes: Vec<u8>,
}

impl Program {
    pub fn read(bytes: Vec<u8>) -> Option<Self> {
        let u16_at = |i: usize| bytes.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let magic = bytes.get(DESCRIPTION..DESCRIPTION + 4)?;
        if bytes[0] != MAGIC || u16_at(12)? != CHIP_ESP32_P4 || magic != DESCRIPTION_MAGIC.to_le_bytes() {
            return None;
        }
        let version = bytes.get(VERSION..VERSION + 32)?.split(|b| *b == 0).next()?;
        let version = std::str::from_utf8(version).ok().filter(|v| !v.is_empty())?.to_string();
        Some(Program { version, revisions: u16_at(15)?..=u16_at(17)?, bytes })
    }

    /// The one in this folder that is for this chip. Blocks.
    pub fn find(folder: &Path, chip: u16) -> Option<Self> {
        let mut files: Vec<_> = std::fs::read_dir(folder).ok()?.flatten().map(|f| f.path()).collect();
        files.sort();
        files.into_iter().find_map(|path| {
            let name = path.file_name()?.to_str()?;
            let small = path.metadata().is_ok_and(|m| m.is_file() && m.len() <= LARGEST);
            if !name.starts_with("screen") || !name.ends_with(".bin") || !small {
                return None;
            }
            Program::read(std::fs::read(&path).ok()?).filter(|p| p.revisions.contains(&chip))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// To send next: the beginning, the chunk at this place, or the end.
    Begin,
    Chunk(u32),
    End,
    /// An answer is due by then.
    Began(Instant),
    Sent {
        offset: u32,
        until: Instant,
        repeats: u32,
    },
    Ended(Instant),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The screen has all of it, and restarts.
    Done,
    Failed,
}

pub struct Update {
    pub program: Arc<Program>,
    stage: Stage,
    repeats: u32,
}

impl Update {
    pub fn new(program: Arc<Program>) -> Self {
        Update { program, stage: Stage::Begin, repeats: 0 }
    }

    pub fn has_begun(&self) -> bool {
        self.stage != Stage::Begin
    }

    pub fn progress(&self) -> f32 {
        let at = match self.stage {
            Stage::Begin | Stage::Began(_) => 0,
            Stage::Chunk(offset) | Stage::Sent { offset, .. } => offset,
            Stage::End | Stage::Ended(_) => self.len(),
        };
        at as f32 / self.len().max(1) as f32
    }

    fn len(&self) -> u32 {
        self.program.bytes.len() as u32
    }

    /// When `next` or `overdue` has something to do again without an answer.
    pub fn deadline(&self) -> Option<Instant> {
        match self.stage {
            Stage::Began(until) | Stage::Ended(until) | Stage::Sent { until, .. } => Some(until),
            _ => None,
        }
    }

    /// Something to send, if it's this side's turn.
    pub fn next(&mut self, now: Instant) -> Option<ToScreen> {
        let (message, stage) = match self.stage {
            Stage::Begin => {
                let crc = checksum(&self.program.bytes);
                (ToScreen::UpdateBegin { bytes: self.len(), crc }, Stage::Began(now + ERASING))
            }
            Stage::Chunk(offset) => {
                let rest = &self.program.bytes[offset as usize..];
                let bytes = rest[..rest.len().min(CHUNK)].iter().copied().collect();
                let sent = Stage::Sent { offset, until: now + WRITING, repeats: self.repeats };
                (ToScreen::UpdateChunk { offset, bytes }, sent)
            }
            Stage::End => (ToScreen::UpdateEnd, Stage::Ended(now + CHECKING)),
            Stage::Began(_) | Stage::Sent { .. } | Stage::Ended(_) => return None,
        };
        self.stage = stage;
        Some(message)
    }

    /// Repeats a chunk that got no answer in time. Anything else has failed by then.
    pub fn overdue(&mut self, now: Instant) -> Option<Outcome> {
        if self.deadline().is_none_or(|until| now < until) {
            return None;
        }
        match self.stage {
            Stage::Sent { offset, repeats, .. } if repeats < REPEATS => {
                self.repeats = repeats + 1;
                self.stage = Stage::Chunk(offset);
                None
            }
            _ => Some(Outcome::Failed),
        }
    }

    pub fn answered(&mut self, next: Result<u32, ()>) -> Option<Outcome> {
        let next = match next {
            Ok(next) if next <= self.len() => next,
            _ => return self.has_begun().then_some(Outcome::Failed),
        };
        match self.stage {
            // An answer to an earlier copy of the same chunk. Sending it again for that would double
            // everything from here on.
            Stage::Sent { offset, .. } if next == offset => {}
            Stage::Began(_) | Stage::Sent { .. } => {
                self.repeats = 0;
                self.stage = if next == self.len() { Stage::End } else { Stage::Chunk(next) };
            }
            Stage::Ended(_) if next == self.len() => return Some(Outcome::Done),
            // Something is missing after all.
            Stage::Ended(_) => self.stage = Stage::Chunk(next),
            _ => {}
        }
        None
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A file such as ESP-IDF builds, with nothing useful in it.
    pub fn file(version: &str, revisions: RangeInclusive<u16>, length: usize) -> Vec<u8> {
        let mut bytes: Vec<u8> = (0..length).map(|i| (i * 7 + i / 256) as u8).collect();
        bytes[0] = MAGIC;
        bytes[12..14].copy_from_slice(&CHIP_ESP32_P4.to_le_bytes());
        bytes[15..17].copy_from_slice(&revisions.start().to_le_bytes());
        bytes[17..19].copy_from_slice(&revisions.end().to_le_bytes());
        bytes[DESCRIPTION..DESCRIPTION + 4].copy_from_slice(&DESCRIPTION_MAGIC.to_le_bytes());
        bytes[VERSION..VERSION + 32].fill(0);
        bytes[VERSION..VERSION + version.len()].copy_from_slice(version.as_bytes());
        bytes
    }

    #[test]
    fn each_chip_gets_the_program_that_is_built_for_it() {
        let folder = tempfile::tempdir().unwrap();
        let put = |name: &str, bytes: Vec<u8>| std::fs::write(folder.path().join(name), bytes).unwrap();
        put("pico.elf", vec![1; 500]);
        put("screen-a.bin", vec![0xe9; 500]);
        put("screen-b.bin", vec![]);
        put("screen-old-chips.bin", file("2.0-old", 0..=199, 500));
        put("screen-new-chips.bin", file("2.0-new", 300..=399, 500));
        let version = |chip| Program::find(folder.path(), chip).map(|p| p.version);
        assert_eq!(version(103).as_deref(), Some("2.0-old"));
        assert_eq!(version(301).as_deref(), Some("2.0-new"));
        assert_eq!(version(200), None);
        assert!(Program::find(&folder.path().join("missing"), 301).is_none());
    }

    #[test]
    fn a_late_answer_to_a_repeated_chunk_doubles_nothing() {
        let program = Program::read(file("2", 0..=999, 1000)).unwrap();
        let (mut update, now) = (Update::new(Arc::new(program)), Instant::now());
        update.next(now).unwrap();
        update.answered(Ok(0));
        update.next(now).unwrap();
        assert_eq!(update.overdue(now + WRITING), None);
        assert!(matches!(update.next(now), Some(ToScreen::UpdateChunk { offset: 0, .. })));
        assert_eq!((update.answered(Ok(256)), update.answered(Ok(256))), (None, None));
        assert!(matches!(update.next(now), Some(ToScreen::UpdateChunk { offset: 256, .. })));
        assert_eq!((update.answered(Ok(256)), update.next(now)), (None, None));
    }

    #[test]
    fn what_is_missing_at_the_end_is_sent_again() {
        let program = Program::read(file("2", 0..=999, 1000)).unwrap();
        let (mut update, now) = (Update::new(Arc::new(program)), Instant::now());
        update.next(now).unwrap();
        update.answered(Ok(1000));
        assert_eq!(update.next(now), Some(ToScreen::UpdateEnd));
        assert_eq!(update.answered(Ok(768)), None);
        let last = update.next(now);
        assert!(matches!(&last, Some(ToScreen::UpdateChunk { offset: 768, bytes }) if bytes.len() == 232));
        assert_eq!((update.answered(Ok(1000)), update.next(now)), (None, Some(ToScreen::UpdateEnd)));
        assert_eq!(update.answered(Ok(1000)), Some(Outcome::Done));
    }

    #[test]
    fn nonsense_from_the_screen_ends_the_update() {
        let program = Arc::new(Program::read(file("2", 0..=999, 1000)).unwrap());
        for answer in [Ok(1001), Err(())] {
            let mut update = Update::new(program.clone());
            assert_eq!(update.answered(answer), None, "nothing has begun");
            update.next(Instant::now()).unwrap();
            assert_eq!(update.answered(answer), Some(Outcome::Failed));
        }
    }
}
