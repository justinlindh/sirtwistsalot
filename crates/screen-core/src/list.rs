//! A list of any length, of which the screen knows only the rows that it shows, and some around them.
use heapless::Vec;
use twist_screen::{FromScreen, ROWS, Row, Rows, Table};

use crate::look::ListState;

/// Rows come in pieces that begin at every multiple of [`ROWS`]. So many are kept, those used last.
const PIECES: usize = 8;
/// So many are asked for at once.
const ASKED: usize = 2;
const WANTED: usize = 4;
/// After this long without an answer, a piece is asked for again.
pub(crate) const AGAIN_MS: u64 = 500;

struct Piece {
    revision: u16,
    from: u16,
    rows: Vec<Row, ROWS>,
    /// Grows with each use.
    used: u32,
}

pub struct Shelf {
    table: Option<Table>,
    pieces: Vec<Piece, PIECES>,
    uses: u32,
    /// Pieces that were looked at and aren't here, by where they begin. The last one matters most.
    wanted: Vec<u16, WANTED>,
    asked: Vec<(u16, u64), ASKED>,
}

impl Shelf {
    pub const fn new() -> Self {
        Shelf { table: None, pieces: Vec::new(), uses: 0, wanted: Vec::new(), asked: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.table = None;
        self.pieces.clear();
        self.wanted.clear();
        self.asked.clear();
    }

    pub fn table(&self) -> Option<&Table> {
        self.table.as_ref()
    }

    pub fn on_table(&mut self, new: Table) {
        let same = |t: &Table| t.revision == new.revision && t.count == new.count;
        if !self.table.as_ref().is_some_and(same) {
            if self.table.as_ref().is_none_or(|t| t.about != new.about) {
                self.pieces.clear();
            }
            self.wanted.clear();
            self.asked.clear();
        }
        self.table = Some(new);
    }

    /// True if they belong to the list as it is now.
    pub fn on_rows(&mut self, new: Rows) -> bool {
        if self.table.as_ref().is_none_or(|t| t.revision != new.revision) {
            return false;
        }
        self.asked.retain(|(from, _)| *from != new.from);
        self.wanted.retain(|from| *from != new.from);
        self.uses = self.uses.wrapping_add(1);
        let piece = Piece { revision: new.revision, from: new.from, rows: new.rows, used: self.uses };
        if let Some(old) = self.pieces.iter_mut().find(|p| p.from == piece.from) {
            *old = piece;
        } else if let Err(piece) = self.pieces.push(piece)
            && let Some(oldest) = self.pieces.iter_mut().min_by_key(|p| p.used)
        {
            *oldest = piece;
        }
        true
    }

    /// One row, if it's here. If not, it's wanted from now on. Until the new list is here, the one before may
    /// stand in for it.
    pub fn row(&mut self, index: u16) -> Option<&Row> {
        let table = self.table.as_ref().filter(|t| index < t.count)?;
        let from = index - index % ROWS as u16;
        let piece = self.pieces.iter_mut().find(|p| p.from == from);
        let is_new = piece.as_ref().is_some_and(|p| p.revision == table.revision);
        if !is_new && !self.wanted.contains(&from) && !self.asked.iter().any(|(f, _)| *f == from) {
            if self.wanted.is_full() {
                self.wanted.remove(0);
            }
            let _ = self.wanted.push(from);
        }
        let piece = piece?;
        self.uses = self.uses.wrapping_add(1);
        piece.used = self.uses;
        piece.rows.get(usize::from(index - from))
    }

    /// Only a row of the present list, for a touch on it.
    pub fn picked(&self, revision: u16, index: u16) -> Option<&Row> {
        self.table.as_ref().filter(|t| t.revision == revision && index < t.count)?;
        let from = index - index % ROWS as u16;
        let piece = self.pieces.iter().find(|p| p.from == from && p.revision == revision)?;
        piece.rows.get(usize::from(index - from))
    }

    /// What to ask the Pi for now.
    pub fn due(&mut self, now: u64) -> Option<FromScreen> {
        for i in (0..self.asked.len()).rev() {
            let (from, at) = self.asked[i];
            if now.saturating_sub(at) >= AGAIN_MS {
                self.asked.swap_remove(i);
                if !self.wanted.contains(&from) && !self.wanted.is_full() {
                    let _ = self.wanted.push(from);
                }
            }
        }
        let table = self.table.as_ref()?;
        if self.asked.is_full() {
            return None;
        }
        let from = self.wanted.pop()?;
        let _ = self.asked.push((from, now));
        Some(FromScreen::Want { list: table.list, revision: table.revision, from })
    }

    pub fn state(&self) -> ListState {
        self.table.as_ref().map_or(ListState::NONE, |t| ListState {
            is_known: true,
            revision: t.revision,
            count: t.count,
            chosen: t.chosen.map_or(-1, i32::from),
        })
    }
}
