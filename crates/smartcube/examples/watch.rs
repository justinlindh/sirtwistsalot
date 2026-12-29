//! Finds a GAN smart cube, connects to it, and shows what it says until Ctrl-C.
//!
//! ```text
//! cargo run -p twist-smartcube --example watch            the only one near, or the closest
//! cargo run -p twist-smartcube --example watch -- GANi3   one whose name begins like this
//! ```
//!
//! Says nothing about any other device, and changes nothing on this computer: no pairing, no trust, no
//! settings. If the system didn't know the cube before, it's made to forget it at the end.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::Receiver;
use tokio::time::{Instant, sleep_until};
use twist_cube::Cube;
use twist_smartcube::bluez::BlueZ;
use twist_smartcube::events::up;
use twist_smartcube::keeper::{Keeper, News, Why};
use twist_smartcube::radio::Found;
use twist_smartcube::session::{Report, Timing, Turned};
use twist_smartcube::{Address, model};
use twist_types::Face;

/// How often to say how the cube is held, at most.
const HELD: Duration = Duration::from_millis(500);

#[derive(Default)]
struct Seen {
    turns: u32,
    guessed: u32,
    lost: u32,
    connections: u32,
    /// How much later than the quickest turn each one arrived, in milliseconds.
    delays: Vec<u64>,
}

struct Watch {
    names: HashMap<Address, String>,
    cube: Option<Cube>,
    began: Instant,
    /// The smallest difference so far between our clock and the cube's. Belongs to one connection.
    quickest: Option<i64>,
    last: Option<Turned>,
    side: Option<(Face, Instant)>,
    seen: Seen,
}

fn color(face: Face) -> &'static str {
    match face {
        Face::U => "white",
        Face::R => "red",
        Face::F => "green",
        Face::D => "yellow",
        Face::L => "orange",
        Face::B => "blue",
    }
}

/// The unfolded cube, in the colors of its stickers.
fn net(cube: &Cube) -> String {
    let row = |face: Face, row: usize| -> String {
        let paint = |s: Face| match s {
            Face::U => 255,
            Face::R => 160,
            Face::F => 34,
            Face::D => 226,
            Face::L => 208,
            Face::B => 27,
        };
        (0..3).map(|i| format!("\x1b[48;5;{}m  \x1b[0m", paint(cube.sticker(face, row * 3 + i)))).collect()
    };
    let gap = "      ";
    let mut out = String::new();
    for i in 0..3 {
        out += &format!("    {gap} {}\n", row(Face::U, i));
    }
    for i in 0..3 {
        let middle: Vec<String> = [Face::L, Face::F, Face::R, Face::B].map(|f| row(f, i)).into();
        out += &format!("    {}\n", middle.join(" "));
    }
    for i in 0..3 {
        out += &format!("    {gap} {}\n", row(Face::D, i));
    }
    out
}

impl Watch {
    fn hear(&mut self, news: News) {
        match news {
            News::Radio(true) => println!("Looking for a cube. Turn a side to wake it."),
            News::Radio(false) => println!("There is no Bluetooth, or it's switched off. Trying again."),
            // Handled by whoever chooses.
            News::Nearby(_) => {}
            News::Timing { timing, .. } => println!("{}", on_the_way(&timing)),
            News::Connected { address, name } => {
                println!("Connected to {name}, a {}.", model(&name));
                self.names.insert(address, name);
                self.seen.connections += 1;
                (self.quickest, self.last, self.side) = (None, None, None);
            }
            News::Gone { address, why } => {
                let name = self.names.get(&address).map_or("The cube", |n| n);
                let how = match why {
                    Why::Asleep => "fell asleep",
                    Why::Lost => "is gone",
                    Why::LetGo => "was let go, since nobody turned it for a while",
                };
                println!("{name} {how}. Turn a side to go on.");
            }
            News::Report { report, heard, .. } => self.report(report, heard),
        }
    }

    fn report(&mut self, report: Report, heard: Instant) {
        match report {
            Report::Is(cube) => {
                if self.last.is_some() {
                    self.seen.lost += 1;
                    println!("Some turns were lost for good. The cube is now:");
                } else {
                    println!("The cube believes to be:");
                }
                print!("{}", net(&cube));
                self.cube = Some(cube);
            }
            Report::Turned(turned) => self.turned(turned, heard),
            Report::Battery(percent) => println!("Battery {percent}%"),
            Report::Held(way) => {
                let side = up(way);
                if self.side.is_none_or(|(old, at)| old != side && at.elapsed() >= HELD) {
                    println!("Held with {} up", color(side));
                    self.side = Some((side, Instant::now()));
                }
            }
            Report::Goodbye | Report::Unreadable => {}
        }
    }

    fn turned(&mut self, turned: Turned, heard: Instant) {
        self.seen.turns += 1;
        let since = self.last.map(|l| format!("{:>6} ms", turned.clock - l.clock)).unwrap_or_default();
        let note = if turned.unsure > 0 {
            self.seen.guessed += 1;
            format!("  mended, time within {} ms", turned.unsure)
        } else {
            let offset = (heard - self.began).as_millis() as i64 - turned.clock as i64;
            let quickest = *self.quickest.insert(self.quickest.map_or(offset, |q| q.min(offset)));
            let delay = (offset - quickest) as u64;
            self.seen.delays.push(delay);
            format!("  delay +{delay} ms")
        };
        let solved = if turned.cube.is_solved() { "  SOLVED" } else { "" };
        println!("{:>5}  {:<2} {since:>9}{note}{solved}", self.seen.turns, turned.turn.to_string());
        self.cube = Some(turned.cube);
        self.last = Some(turned);
    }

    fn sum_up(&mut self) {
        let seen = &mut self.seen;
        println!(
            "\n{} turns, {} of them mended without a time. Turns lost for good: {} times. Connections: {}.",
            seen.turns, seen.guessed, seen.lost, seen.connections
        );
        seen.delays.sort_unstable();
        if let (Some(middle), Some(most)) = (seen.delays.get(seen.delays.len() / 2), seen.delays.last()) {
            let high = seen.delays[(seen.delays.len() - 1) * 95 / 100];
            println!(
                "Delay beyond the quickest turn: {middle} ms in the middle, {high} ms for 95 of 100, {most} ms at \
                 most.\nThe two clocks also drift apart a little in a long test, which counts here."
            );
        }
        if let Some(cube) = &self.cube {
            print!("At the end the cube believed to be{}:\n{}", solved(cube), net(cube));
        }
    }
}

fn solved(cube: &Cube) -> &'static str {
    if cube.is_solved() { " solved" } else { "" }
}

/// One way is about half of a question with its answer.
fn on_the_way(timing: &Timing) -> String {
    let [middle, high] = timing.later;
    let quickest = timing.answer.map_or("nobody knows how long".into(), |ms| {
        format!("about {} ms, half of the {ms} ms that a question with its answer took", ms / 2)
    });
    format!(
        "From the cube to this computer, over {} turns: the quickest took {quickest}. Beyond that it was \
         {middle} ms in the middle, and {high} ms for 95 of 100.",
        timing.turns
    )
}

/// The closest one with a fitting name.
fn best(found: Vec<Found>, wanted: &str) -> Option<Found> {
    if found.len() > 1 {
        let names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
        println!("Several cubes are awake: {}", names.join(", "));
    }
    found.into_iter().filter(|f| f.name.starts_with(wanted)).max_by_key(|f| f.signal)
}

async fn drain(news: &mut Receiver<News>, until: Instant) {
    tokio::select! {
        () = async { while news.recv().await.is_some() {} } => {}
        () = sleep_until(until) => println!("The connection didn't end in time."),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let wanted = std::env::args().nth(1).unwrap_or_default();
    if wanted.starts_with('-') {
        println!("Give the beginning of a cube's name, such as GANi3, or nothing at all.");
        return;
    }
    let (keeper, mut news) = Keeper::start(Arc::new(BlueZ::without_traces()), vec![]);
    let mut watch = Watch {
        names: HashMap::new(),
        cube: None,
        began: Instant::now(),
        quickest: None,
        last: None,
        side: None,
        seen: Seen::default(),
    };
    println!("Ctrl-C ends this.");
    loop {
        tokio::select! {
            one = news.recv() => match one {
                Some(News::Nearby(found)) => {
                    if let Some(cube) = best(found, &wanted) {
                        keeper.take(cube.address).await;
                    }
                }
                Some(News::Connected { address, name }) if !name.starts_with(&wanted) => {
                    println!("{name} isn't the one. Letting go of it.");
                    keeper.forget(address).await;
                }
                Some(one) => watch.hear(one),
                None => break,
            },
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    keeper.close().await;
    drain(&mut news, Instant::now() + Duration::from_secs(45)).await;
    watch.sum_up();
}
