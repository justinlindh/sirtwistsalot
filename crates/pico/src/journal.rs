//! Where the motors stand, kept in flash through any power cut.
//!
//! Two sectors take turns. Each record goes to a page of its own after the last one, with a number that counts up
//! and a checksum. So a write that is cut off leaves the one before, and each sector is erased only once in
//! [`PAGES`] writes or so.
//!
//! - **The other sector is erased ahead of time,** while nothing is going on, so that no run waits for that. It's
//!   erased only when this one has a record that was read back and found right.
//! - **A write or an erase that was cut off** can leave cells that read well once and not the next time. So after
//!   a start the newest record is written once more, and the other sector is erased again whatever it shows.
//! - Nothing here waits. The main loop asks from time to time how far the flash is.

use twist_controller::Saved;
use twist_protocol::frame::checksum;

pub const PAGE: usize = 256;
pub const PAGES: usize = 16;
pub const SECTOR: usize = PAGE * PAGES;
pub const SECTORS: usize = 2;

const NUMBER: usize = 4;
const BODY: usize = NUMBER + Saved::BYTES;
/// Its number, what is saved, and a checksum over both.
pub const RECORD: usize = BODY + 4;
const BLANK: u8 = 0xff;

/// How many pages one save tries before it gives up.
const TRIES: u8 = 3;

/// The two sectors, as one piece of memory that starts at zero.
pub trait Flash {
    /// Only while it isn't busy.
    fn read(&mut self, at: usize, out: &mut [u8]);
    /// Starts to write within one page that is blank.
    fn program(&mut self, at: usize, bytes: &[u8]);
    /// Starts to make a sector blank.
    fn erase(&mut self, sector: usize);
    fn is_busy(&mut self) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Doing {
    Nothing,
    Writing { record: [u8; RECORD], saved: Saved },
    Erasing { sector: usize },
}

pub struct Journal {
    /// The sector in use, and its next page. That may be past the end.
    sector: usize,
    page: usize,
    /// This sector has a good record.
    holds: bool,
    /// That one was written since the start.
    proven: bool,
    /// The other sector is blank.
    spare: bool,
    number: u32,
    doing: Doing,
    /// What is still to be written, and how often that may be tried.
    waiting: Option<(Saved, u8)>,
    /// Somebody wants to know when it's written.
    asked: bool,
}

const fn place(sector: usize, page: usize) -> usize {
    sector * SECTOR + page * PAGE
}

fn to_bytes(number: u32, saved: &Saved) -> [u8; RECORD] {
    let mut record = [0; RECORD];
    record[..NUMBER].copy_from_slice(&number.to_le_bytes());
    record[NUMBER..BODY].copy_from_slice(&saved.to_bytes());
    let crc = checksum(&record[..BODY]);
    record[BODY..].copy_from_slice(&crc.to_le_bytes());
    record
}

fn from_bytes(record: &[u8; RECORD]) -> Option<(u32, Saved)> {
    let (body, crc) = record.split_last_chunk::<4>()?;
    if checksum(body) != u32::from_le_bytes(*crc) {
        return None;
    }
    let (number, saved) = body.split_first_chunk::<NUMBER>()?;
    Some((u32::from_le_bytes(*number), Saved::from_bytes(saved)?))
}

fn is_blank(flash: &mut impl Flash, sector: usize, page: usize) -> bool {
    let mut part = [0; 64];
    (0..PAGE).step_by(part.len()).all(|at| {
        flash.read(place(sector, page) + at, &mut part);
        part.iter().all(|b| *b == BLANK)
    })
}

impl Journal {
    /// Finds the newest record. The flash shouldn't be busy. If it is, nothing can be found.
    pub fn open(flash: &mut impl Flash) -> (Self, Option<Saved>) {
        let mut newest: Option<(u32, Saved, usize)> = None;
        for sector in 0..SECTORS {
            for page in 0..PAGES {
                let mut record = [0; RECORD];
                flash.read(place(sector, page), &mut record);
                if let Some((number, saved)) = from_bytes(&record)
                    && newest.as_ref().is_none_or(|(n, ..)| number > *n)
                {
                    newest = Some((number, saved, sector));
                }
            }
        }
        let sector = newest.map_or(0, |(.., sector)| sector);
        // After the last page that anything was written to, whole or not.
        let used = (0..PAGES).rev().find(|page| !is_blank(flash, sector, *page));
        let saved = newest.map(|(_, saved, _)| saved);
        let journal = Journal {
            sector,
            // Without any record nobody knows what the sector has been through.
            page: if saved.is_some() { used.map_or(0, |page| page + 1) } else { PAGES },
            holds: saved.is_some(),
            proven: false,
            spare: false,
            number: newest.map_or(0, |(number, ..)| number),
            doing: Doing::Nothing,
            waiting: saved.map(|s| (s, TRIES)),
            asked: false,
        };
        (journal, saved)
    }

    /// Takes the place of whatever still waits to be written.
    pub fn save(&mut self, saved: Saved) {
        self.waiting = Some((saved, TRIES));
        self.asked = true;
    }

    /// Goes on with whatever there is to do, and tells when a save is over and if it worked. `resting` allows
    /// it to erase ahead of time.
    pub fn poll(&mut self, flash: &mut impl Flash, resting: bool) -> Option<bool> {
        let idle = self.doing == Doing::Nothing && self.waiting.is_none() && self.spare;
        if idle || flash.is_busy() {
            return None;
        }
        let mut over = None;
        match core::mem::replace(&mut self.doing, Doing::Nothing) {
            Doing::Nothing => {}
            Doing::Erasing { sector } if sector == self.sector => self.page = 0,
            Doing::Erasing { .. } => self.spare = true,
            Doing::Writing { record, saved } => {
                let mut found = [0; RECORD];
                flash.read(place(self.sector, self.page), &mut found);
                self.page += 1;
                over = self.written(saved, found == record);
            }
        }
        if let Some((saved, _)) = self.waiting {
            if self.page < PAGES {
                self.number += 1;
                let record = to_bytes(self.number, &saved);
                flash.program(place(self.sector, self.page), &record);
                self.doing = Doing::Writing { record, saved };
            } else if !self.holds {
                // The other one may have the only good record.
                self.erase(flash, self.sector);
            } else if self.spare {
                // The full sector keeps its records until the next one has a good one.
                (self.sector, self.page) = (1 - self.sector, 0);
                (self.holds, self.proven, self.spare) = (false, false, false);
            } else {
                self.erase(flash, 1 - self.sector);
            }
        } else if resting && over.is_none() && self.proven && !self.spare {
            self.erase(flash, 1 - self.sector);
        }
        over
    }

    fn written(&mut self, record: Saved, worked: bool) -> Option<bool> {
        self.holds |= worked;
        self.proven |= worked;
        let (saved, tries) = self.waiting.as_mut()?;
        if *saved != record {
            // Something newer has come meanwhile.
            return None;
        }
        *tries -= 1;
        if !worked && *tries > 0 {
            return None;
        }
        self.waiting = None;
        core::mem::take(&mut self.asked).then_some(worked)
    }

    fn erase(&mut self, flash: &mut impl Flash, sector: usize) {
        flash.erase(sector);
        self.doing = Doing::Erasing { sector };
    }
}
