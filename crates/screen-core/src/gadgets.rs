//! What is connected besides the machine's own parts, and when that is worth a word.
//!
//! A plug that sits loose or a cube at the edge of its reach comes and goes. Whoever is at the machine hears of
//! that once, and not at every turn.
use core::fmt::Write;

use heapless::Vec;
use twist_screen::{Gadgets, Mat, SmartCube, Whereabouts};

use crate::look::{Look, ScreenGadget};
use crate::words;

/// A notice goes by itself after this.
pub(crate) const SHOWN_MS: u64 = 4000;
/// One that had to wait for longer than this is no news anymore.
pub(crate) const STALE_MS: u64 = 10_000;
/// Something isn't lost before it has been away for this long.
pub(crate) const GONE_MS: u64 = 3000;
/// Whatever comes back within this time was hardly away.
pub(crate) const AGAIN_MS: u64 = 60_000;
/// A cube tells its battery a moment after it has connected.
pub(crate) const BATTERY_MS: u64 = 1500;
/// As on the web page, in percent.
const LOW: u8 = 15;

/// Two jacks, the cubes that the Pi tells of, and as many that it has stopped telling of.
const MOST: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Id {
    /// By its jack, from 0.
    Mat(u8),
    Cube(u32),
}

struct Known {
    id: Id,
    name: heapless::String<16>,
    battery: Option<u8>,
    is_here: bool,
    /// A solve is being timed with it.
    solving: bool,
    /// When it went.
    left: u64,
    /// The machine let go of it, so its return is no news.
    let_go: bool,
    /// It went in the middle of a solve, and nobody has been told.
    missed: bool,
    /// Somebody has been told that it's lost.
    said: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct News {
    id: Id,
    is_lost: bool,
    at: u64,
}

pub struct Watch {
    known: Vec<Known, MOST>,
    waiting: Vec<News, MOST>,
    shown: Option<News>,
    /// What is there when the Pi speaks for the first time has been there before.
    begun: bool,
}

impl Watch {
    pub const fn new() -> Self {
        Watch { known: Vec::new(), waiting: Vec::new(), shown: None, begun: false }
    }

    /// The Pi is silent. What it says next is where things stand, and no news.
    pub fn forget(&mut self) {
        self.waiting.clear();
        self.shown = None;
        self.begun = false;
    }

    /// `timing` while a solve is timed on the screen itself.
    pub fn hear(&mut self, now: u64, gadgets: &Gadgets, timing: bool) {
        for (jack, mat) in (0u8..).zip(gadgets.mats) {
            let at = match mat {
                Mat::Absent => Whereabouts::Lost,
                Mat::There => Whereabouts::Here,
                Mat::Running => Whereabouts::Solving,
            };
            let mat = SmartCube { id: 0, name: Default::default(), battery: None, at };
            self.note(now, Id::Mat(jack), &mat, false);
        }
        for cube in &gadgets.cubes {
            self.note(now, Id::Cube(cube.id), cube, timing);
        }
        // Somebody has told the machine to forget these.
        for known in &mut self.known {
            if let Id::Cube(id) = known.id
                && known.is_here
                && !gadgets.cubes.iter().any(|c| c.id == id)
            {
                (known.is_here, known.left, known.let_go, known.missed) = (false, now, false, false);
            }
        }
        self.begun = true;
    }

    fn note(&mut self, now: u64, id: Id, new: &SmartCube, timing: bool) {
        let is_here = matches!(new.at, Whereabouts::Here | Whereabouts::Solving);
        let Some(known) = self.known.iter_mut().find(|k| k.id == id) else {
            if is_here {
                self.meet(now, id, new);
            }
            return;
        };
        known.battery = new.battery;
        if known.is_here && !is_here {
            known.left = now;
            known.let_go = new.at == Whereabouts::LetGo;
            known.missed = new.at == Whereabouts::Lost && (known.solving || timing);
        }
        let returns = is_here && !known.is_here;
        known.solving = new.at == Whereabouts::Solving;
        known.is_here = is_here;
        if returns {
            let was_away = !known.let_go && now.saturating_sub(known.left) >= AGAIN_MS;
            let is_news = known.said || was_away;
            (known.said, known.missed) = (false, false);
            if is_news {
                self.tell(News { id, is_lost: false, at: now });
            }
        }
    }

    /// The first time that this one is there.
    fn meet(&mut self, now: u64, id: Id, new: &SmartCube) {
        if self.known.is_full() {
            // The one that has been away for the longest.
            let away = self.known.iter().enumerate().filter(|(_, k)| !k.is_here);
            let Some((oldest, _)) = away.min_by_key(|(_, k)| k.left) else { return };
            self.known.swap_remove(oldest);
        }
        let _ = self.known.push(Known {
            id,
            name: new.name.clone(),
            battery: new.battery,
            is_here: true,
            solving: new.at == Whereabouts::Solving,
            left: 0,
            let_go: false,
            missed: false,
            said: false,
        });
        self.tell(News { id, is_lost: false, at: now });
    }

    fn tell(&mut self, news: News) {
        if self.begun {
            // Whatever was to be said about it before is out of date.
            self.waiting.retain(|n| n.id != news.id);
            let _ = self.waiting.push(news);
        }
    }

    fn get(&self, id: Id) -> Option<&Known> {
        self.known.iter().find(|k| k.id == id)
    }

    /// Notices come and go here. `covered` while something must not be disturbed. True if one has just come up.
    pub fn tick(&mut self, now: u64, covered: bool) -> bool {
        for i in 0..self.known.len() {
            let known = &mut self.known[i];
            if known.missed && now.saturating_sub(known.left) >= GONE_MS {
                (known.missed, known.said) = (false, true);
                let id = known.id;
                self.tell(News { id, is_lost: true, at: now });
            }
        }
        if self.shown.is_some_and(|n| covered || now.saturating_sub(n.at) >= SHOWN_MS) {
            self.shown = None;
        }
        self.waiting.retain(|n| now.saturating_sub(n.at) <= STALE_MS);
        // The clock of a mat runs, which is a solve like any other.
        if covered || self.shown.is_some() || self.is_mat_running() {
            return false;
        }
        while let Some(news) = self.waiting.first().copied() {
            let known = self.get(news.id);
            let waits_for_battery = matches!(news.id, Id::Cube(_))
                && !news.is_lost
                && known.is_some_and(|k| k.is_here && k.battery.is_none())
                && now.saturating_sub(news.at) < BATTERY_MS;
            if waits_for_battery {
                return false;
            }
            let still_true = known.is_some_and(|k| k.is_here != news.is_lost);
            self.waiting.remove(0);
            if still_true {
                self.shown = Some(News { at: now, ..news });
                return true;
            }
        }
        false
    }

    fn is_mat_running(&self) -> bool {
        self.known.iter().any(|k| matches!(k.id, Id::Mat(_)) && k.is_here && k.solving)
    }

    /// The notice was tapped, and goes. True if it leads to the timer.
    pub fn tapped(&mut self) -> bool {
        self.shown.take().is_some_and(|n| matches!(n.id, Id::Mat(_)))
    }

    pub fn look(&self, look: &mut Look) {
        let here = || self.known.iter().filter(|k| k.is_here);
        look.mats = here().filter(|k| matches!(k.id, Id::Mat(_))).count() as u8;
        if let Some(cube) = here().find(|k| matches!(k.id, Id::Cube(_))) {
            look.has_smart_cube = true;
            look.cube_battery = cube.battery.map_or(-1, i16::from);
            look.cube_battery_low = cube.battery.is_some_and(|b| b <= LOW);
        }
        let Some((news, known)) = self.shown.and_then(|n| Some((n, self.get(n.id)?))) else { return };
        look.news = true;
        let name = match news.id {
            Id::Cube(_) => {
                look.news_about = ScreenGadget::SmartCube;
                known.name.as_str()
            }
            // With only one plugged in, nobody cares about the jack.
            Id::Mat(1) if self.get(Id::Mat(0)).is_some_and(|k| k.is_here) => "Second mat",
            Id::Mat(_) => "Mat",
        };
        words::copy(&mut look.news_name, name);
        match known.battery.filter(|_| !news.is_lost) {
            _ if news.is_lost => words::copy(&mut look.news_text, "connection lost"),
            None => words::copy(&mut look.news_text, "connected"),
            Some(battery) => {
                let mut text = heapless::String::<32>::new();
                // There is room for any number.
                let _ = write!(text, "connected, {battery}%");
                words::copy(&mut look.news_text, &text);
            }
        }
    }
}
