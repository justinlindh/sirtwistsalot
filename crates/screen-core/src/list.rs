//! A list to choose from, put together from single entries.
use heapless::Vec;
use twist_screen::Name;

use crate::look::ListState;

/// As many as `count` can say.
const MAX: usize = u8::MAX as usize;

pub struct Names {
    revision: u16,
    count: u8,
    names: Vec<Name, MAX>,
}

impl Names {
    pub const fn new() -> Self {
        Names { revision: 0, count: 0, names: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.count = 0;
        self.names.clear();
    }

    /// Entries count in order only. After a gap the list stays unfinished until it is sent again.
    pub fn add(&mut self, revision: u16, index: u8, count: u8, name: Name) {
        if self.count == 0 || revision != self.revision || count != self.count {
            self.names.clear();
            self.revision = revision;
            self.count = count;
        }
        if index >= count {
            return;
        }
        let index = usize::from(index);
        if index == self.names.len() {
            let _ = self.names.push(name);
        } else if let Some(known) = self.names.get_mut(index) {
            *known = name;
        }
    }

    pub fn is_whole(&self) -> bool {
        self.count > 0 && self.names.len() == usize::from(self.count)
    }

    pub fn get(&self, index: u8) -> Option<&str> {
        if self.is_whole() { self.names.get(usize::from(index)).map(Name::as_str) } else { None }
    }

    pub fn state(&self) -> ListState {
        if self.is_whole() {
            ListState { revision: self.revision, count: self.count }
        } else {
            ListState { revision: 0, count: 0 }
        }
    }
}
