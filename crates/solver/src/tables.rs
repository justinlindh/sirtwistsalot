//! What every turn does to each number in [`crate::state`], and how far each state is from its phase's end.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::Relaxed};
use std::thread;

use crate::state::*;

/// States of phase 1 without the corner twist, counting those that differ only by a symmetry once.
const MIDDLE_CLASSES: usize = 64430;
/// Corner orders, counted the same way.
const CORNER_CLASSES: usize = 2768;
/// Phase 2 distances above this aren't stored.
const PHASE2_KNOWN: u8 = 10;
/// The place number of the four middle edges when all are between the U and D faces, in order.
pub const MIDDLE_HOME: usize = FOURS - 24;

/// Tables with a row for each number have one entry per turn, in the order of [`TURNS`].
#[derive(PartialEq)]
pub struct Tables {
    pub twist_turn: Vec<u16>,
    pub flip_turn: Vec<u16>,
    /// For the places of any four edges.
    pub four_turn: Vec<u16>,
    pub corner_turn: Vec<u16>,
    /// For the order of the U and D edges. Only the phase 2 turns are filled in.
    pub edge_turn: Vec<u16>,
    /// The order of the U and D edges, from the places of the U edges and the order of the D edges.
    pub merge: Vec<u16>,
    /// `class * 16 + symmetry` for each combination of middle edge places and flip.
    middle_class: Vec<u32>,
    /// The twist seen through each upright symmetry.
    twist_held: Vec<u16>,
    /// `class * 16 + symmetry` for each corner order.
    corner_class: Vec<u16>,
    /// The order of the U and D edges seen through each upright symmetry.
    edge_held: Vec<u16>,
    /// Phase 2 turns needed for the corners and middle edges alone.
    pub corner_middle: Vec<u8>,
    /// Phase 1 distance modulo 3, two bits each.
    phase1: Vec<u8>,
    /// Phase 2 distance, four bits each. 15 means more than [`PHASE2_KNOWN`].
    phase2: Vec<u8>,
}

/// Marks the kind and version of the file.
const MAGIC: &[u8; 16] = b"twist tables  1\n";
const FILE_NAME: &str = "solver-tables.bin";

impl Tables {
    pub fn load(dir: &Path) -> io::Result<Tables> {
        Tables::load_or(dir, Tables::build)
    }

    /// Reads the tables. If they are missing or damaged, creates them with `build` and saves them.
    fn load_or(dir: &Path, build: impl FnOnce() -> Tables) -> io::Result<Tables> {
        fs::create_dir_all(dir)?;
        let path = dir.join(FILE_NAME);
        if let Ok(tables) = File::open(&path).and_then(|mut file| Tables::read(&mut file)) {
            return Ok(tables);
        }
        // Creating the file first finds out about a read-only folder before the long wait.
        let temporary = Temporary::new(dir)?;
        let tables = build();
        temporary.finish(&tables, &path)?;
        Ok(tables)
    }

    fn build() -> Tables {
        let symmetries = Symmetry::all_upright();
        // The symmetry that undoes each one.
        let undo: [usize; 16] = std::array::from_fn(|a| {
            let probe = State::SOLVED.turn(1).turn(5).turn(6);
            let undoes = |b: &usize| symmetries[*b].apply(&symmetries[a].apply(&probe)) == probe;
            (0..16).find(undoes).expect("symmetries form a group")
        });

        let twist_turn = turn_table(TWISTS, State::with_twist, State::twist);
        let flip_turn = turn_table(FLIPS, |n| State::with_flip_and_middle(n, [8, 9, 10, 11]), State::flip);
        let corner_turn = turn_table(
            ORDERS,
            |n| State::with_corner_order(unrank_eight(n)),
            |s| rank_eight(s.corner_order()),
        );
        let edge_turn = turn_table(
            ORDERS,
            |n| State::with_edge_order(unrank_eight(n)),
            // Meaningless after turns that phase 2 doesn't use.
            |s| rank_eight(s.edge_order()).min(ORDERS - 1),
        );
        let places = places_of_four();
        let four_turn = four_turn(&places);

        let mut merge = vec![0; ORDERS];
        for n in 0..ORDERS {
            let state = State::with_edge_order(unrank_eight(n));
            merge[state.four(0) * 24 + state.four(4) % 24] = n as u16;
        }

        let twist_held = held_table(TWISTS, |n| {
            let state = State::with_twist(n);
            symmetries.each_ref().map(|s| s.apply(&state).twist())
        });
        let edge_held = held_table(ORDERS, |n| {
            let state = State::with_edge_order(unrank_eight(n));
            symmetries.each_ref().map(|s| rank_eight(s.apply(&state).edge_order()))
        });

        let middle = Classes::new(CHOICES * FLIPS, &undo, |n| {
            let state = State::with_flip_and_middle(n % FLIPS, places[n / FLIPS * 24]);
            symmetries.each_ref().map(|s| {
                let held = s.apply(&state);
                held.four(8) / 24 * FLIPS + held.flip()
            })
        });
        assert_eq!(middle.first.len(), MIDDLE_CLASSES);
        let corners = Classes::new(ORDERS, &undo, |n| {
            let state = State::with_corner_order(unrank_eight(n));
            symmetries.each_ref().map(|s| rank_eight(s.apply(&state).corner_order()))
        });
        assert_eq!(corners.first.len(), CORNER_CLASSES);

        let mut tables = Tables {
            twist_turn,
            flip_turn,
            four_turn,
            corner_turn,
            edge_turn,
            merge,
            middle_class: middle.of.iter().map(|c| *c as u32).collect(),
            twist_held,
            corner_class: corners.of.iter().map(|c| *c as u16).collect(),
            edge_held,
            corner_middle: Vec::new(),
            phase1: Vec::new(),
            phase2: Vec::new(),
        };
        tables.corner_middle = tables.measure_corner_middle();
        tables.phase1 = tables.measure_phase1(&middle);
        tables.phase2 = tables.measure_phase2(&corners);
        tables
    }

    fn phase1_index(&self, flip: usize, twist: usize, middle: usize) -> usize {
        let class = self.middle_class[middle / 24 * FLIPS + flip] as usize;
        class / 16 * TWISTS + self.twist_held[twist * 16 + class % 16] as usize
    }

    /// Turns needed to finish phase 1, modulo 3.
    #[inline]
    pub fn phase1_mod3(&self, flip: usize, twist: usize, middle: usize) -> u8 {
        let index = self.phase1_index(flip, twist, middle);
        self.phase1[index / 4] >> (index % 4 * 2) & 3
    }

    /// Turns needed to finish phase 1.
    pub fn phase1_distance(&self, mut flip: usize, mut twist: usize, mut middle: usize) -> u8 {
        let mut distance = 0;
        while (flip, twist, middle / 24) != (0, 0, MIDDLE_HOME / 24) {
            let closer = (self.phase1_mod3(flip, twist, middle) + 2) % 3;
            let next = (0..18)
                .map(|t| {
                    let flip = self.flip_turn[flip * 18 + t] as usize;
                    let twist = self.twist_turn[twist * 18 + t] as usize;
                    (flip, twist, self.four_turn[middle * 18 + t] as usize)
                })
                .find(|(flip, twist, middle)| self.phase1_mod3(*flip, *twist, *middle) == closer);
            (flip, twist, middle) = next.expect("every state but the last has one closer to it");
            distance += 1;
        }
        distance
    }

    fn phase2_index(&self, corners: usize, edges: usize) -> usize {
        let class = self.corner_class[corners] as usize;
        class / 16 * ORDERS + self.edge_held[edges * 16 + class % 16] as usize
    }

    /// Turns needed to finish phase 2 apart from the middle edges, or 15 if more than ten.
    #[inline]
    pub fn phase2_distance(&self, corners: usize, edges: usize) -> u8 {
        let index = self.phase2_index(corners, edges);
        self.phase2[index / 2] >> (index % 2 * 4) & 15
    }

    fn measure_corner_middle(&self) -> Vec<u8> {
        let mut out = vec![u8::MAX; ORDERS * 24];
        out[0] = 0;
        let mut edge = vec![0];
        while !edge.is_empty() {
            let mut next = Vec::new();
            for index in edge {
                for t in (0..18).filter(|t| in_phase2(*t)) {
                    let corners = self.corner_turn[index / 24 * 18 + t] as usize;
                    let middle = self.four_turn[(MIDDLE_HOME + index % 24) * 18 + t] as usize - MIDDLE_HOME;
                    let to = corners * 24 + middle;
                    if out[to] == u8::MAX {
                        out[to] = out[index] + 1;
                        next.push(to);
                    }
                }
            }
            edge = next;
        }
        out
    }

    fn measure_phase1(&self, classes: &Classes) -> Vec<u8> {
        let table = Packed::<2>::new(MIDDLE_CLASSES * TWISTS);
        let class_of_home = self.phase1_index(0, 0, MIDDLE_HOME);
        table.set(class_of_home, 0);
        let mut done = 1;
        for depth in 0u8.. {
            // Once most are known, it is quicker to look from the unknown ones.
            let backward = done > MIDDLE_CLASSES * TWISTS / 2;
            let (here, next) = (depth % 3, (depth + 1) % 3);
            let found = in_parallel(MIDDLE_CLASSES, |class| {
                let first = classes.first[class];
                let (choice, flip) = (first / FLIPS, first % FLIPS);
                let step = |twist: usize, t: usize| {
                    self.phase1_index(
                        self.flip_turn[flip * 18 + t] as usize,
                        self.twist_turn[twist * 18 + t] as usize,
                        self.four_turn[choice * 24 * 18 + t] as usize,
                    )
                };
                let mut found = 0;
                let mut twist = 0;
                while twist < TWISTS {
                    let index = class * TWISTS + twist;
                    if !backward && index.is_multiple_of(4) && table.byte_is_unknown(index) {
                        twist += 4;
                        continue;
                    }
                    let value = table.get(index);
                    if backward {
                        if value == 3 && (0..18).any(|t| table.get(step(twist, t)) == here) {
                            found += usize::from(table.set(index, next));
                        }
                    } else if value == here {
                        for t in 0..18 {
                            let to = step(twist, t);
                            if table.get(to) != 3 {
                                continue;
                            }
                            let (class, twist) = (to / TWISTS, to % TWISTS);
                            for s in classes.symmetries_of(class) {
                                let twin = class * TWISTS + self.twist_held[twist * 16 + s] as usize;
                                found += usize::from(table.set(twin, next));
                            }
                        }
                    }
                    twist += 1;
                }
                found
            });
            done += found;
            if found == 0 {
                break;
            }
        }
        assert_eq!(done, MIDDLE_CLASSES * TWISTS);
        table.finish()
    }

    fn measure_phase2(&self, classes: &Classes) -> Vec<u8> {
        let table = Packed::<4>::new(CORNER_CLASSES * ORDERS);
        table.set(self.phase2_index(0, 0), 0);
        for depth in 0..PHASE2_KNOWN {
            in_parallel(CORNER_CLASSES, |class| {
                let corners = classes.first[class];
                let mut edges = 0;
                while edges < ORDERS {
                    let index = class * ORDERS + edges;
                    if index.is_multiple_of(2) && table.byte_is_unknown(index) {
                        edges += 2;
                        continue;
                    }
                    if table.get(index) == depth {
                        for t in (0..18).filter(|t| in_phase2(*t)) {
                            let to = self.phase2_index(
                                self.corner_turn[corners * 18 + t] as usize,
                                self.edge_turn[edges * 18 + t] as usize,
                            );
                            if table.get(to) != 15 {
                                continue;
                            }
                            let (class, edges) = (to / ORDERS, to % ORDERS);
                            for s in classes.symmetries_of(class) {
                                let twin = class * ORDERS + self.edge_held[edges * 16 + s] as usize;
                                table.set(twin, depth + 1);
                            }
                        }
                    }
                    edges += 1;
                }
                0
            });
        }
        table.finish()
    }

    fn read(file: &mut impl Read) -> io::Result<Tables> {
        let mut magic = [0; 16];
        let mut sum = [0; 8];
        file.read_exact(&mut magic)?;
        file.read_exact(&mut sum)?;
        if magic != *MAGIC {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut checksum = Checksum::default();
        let mut bytes = |count: usize| {
            let mut bytes = vec![0; count];
            file.read_exact(&mut bytes)?;
            checksum.add(&bytes);
            io::Result::Ok(bytes)
        };
        let mut numbers = |count: usize| {
            let bytes = bytes(2 * count)?;
            io::Result::Ok(bytes.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).collect())
        };
        let tables = Tables {
            twist_turn: numbers(TWISTS * 18)?,
            flip_turn: numbers(FLIPS * 18)?,
            four_turn: numbers(FOURS * 18)?,
            corner_turn: numbers(ORDERS * 18)?,
            edge_turn: numbers(ORDERS * 18)?,
            merge: numbers(ORDERS)?,
            twist_held: numbers(TWISTS * 16)?,
            corner_class: numbers(ORDERS)?,
            edge_held: numbers(ORDERS * 16)?,
            middle_class: {
                let bytes = bytes(4 * CHOICES * FLIPS)?;
                bytes.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
            },
            corner_middle: bytes(ORDERS * 24)?,
            phase1: bytes((MIDDLE_CLASSES * TWISTS).div_ceil(4))?,
            phase2: bytes((CORNER_CLASSES * ORDERS).div_ceil(2))?,
        };
        if checksum.0.to_le_bytes() != sum || file.read(&mut [0])? != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(tables)
    }

    fn write(&self, file: &mut impl Write) -> io::Result<()> {
        let numbers = [
            &self.twist_turn,
            &self.flip_turn,
            &self.four_turn,
            &self.corner_turn,
            &self.edge_turn,
            &self.merge,
            &self.twist_held,
            &self.corner_class,
            &self.edge_held,
        ];
        let mut parts: Vec<Vec<u8>> =
            numbers.iter().map(|n| n.iter().flat_map(|v| v.to_le_bytes()).collect()).collect();
        parts.push(self.middle_class.iter().flat_map(|v| v.to_le_bytes()).collect());
        let parts = parts.iter().chain([&self.corner_middle, &self.phase1, &self.phase2]);
        let mut checksum = Checksum::default();
        parts.clone().for_each(|p| checksum.add(p));
        file.write_all(MAGIC)?;
        file.write_all(&checksum.0.to_le_bytes())?;
        for part in parts {
            file.write_all(part)?;
        }
        Ok(())
    }
}

/// Catches damage, not tampering.
#[derive(Default)]
struct Checksum(u64);

impl Checksum {
    fn add(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks();
        for word in words {
            self.mix(u64::from_le_bytes(*word));
        }
        rest.iter().for_each(|b| self.mix(u64::from(*b)));
        self.mix(bytes.len() as u64);
    }

    fn mix(&mut self, word: u64) {
        self.0 = (self.0 ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
    }
}

/// A file that disappears again unless it is finished.
struct Temporary {
    file: File,
    path: std::path::PathBuf,
}

impl Temporary {
    fn new(dir: &Path) -> io::Result<Self> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let unique = format!("{}-{}", std::process::id(), COUNT.fetch_add(1, Relaxed));
        let path = dir.join(format!("{FILE_NAME}.{unique}.tmp"));
        Ok(Temporary { file: File::create(&path)?, path })
    }

    fn finish(mut self, tables: &Tables, path: &Path) -> io::Result<()> {
        tables.write(&mut self.file)?;
        self.file.sync_all()?;
        fs::rename(&self.path, path)
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        // Already gone if it was renamed.
        let _ = fs::remove_file(&self.path);
    }
}

fn turn_table(count: usize, state: impl Fn(usize) -> State, number: impl Fn(&State) -> usize) -> Vec<u16> {
    (0..count)
        .flat_map(|n| {
            let state = state(n);
            std::array::from_fn::<_, 18, _>(|t| number(&state.turn(t)) as u16)
        })
        .collect()
}

fn held_table(count: usize, held: impl Fn(usize) -> [usize; 16]) -> Vec<u16> {
    (0..count).flat_map(|n| held(n).map(|n| n as u16)).collect()
}

/// The places that each number from [`rank_four`] stands for.
fn places_of_four() -> Vec<[u8; 4]> {
    let mut places = vec![[0; 4]; FOURS];
    for n in 0..12usize.pow(4) {
        let at = [n / 1728, n / 144 % 12, n / 12 % 12, n % 12].map(|p| p as u8);
        if (0..4).all(|i| !at[..i].contains(&at[i])) {
            places[rank_four(at)] = at;
        }
    }
    places
}

fn four_turn(places: &[[u8; 4]]) -> Vec<u16> {
    let moved: [[u8; 12]; 18] = std::array::from_fn(|t| {
        let mut to = [0; 12];
        for (slot, sticker) in State::SOLVED.turn(t).edges.iter().step_by(2).enumerate() {
            to[(sticker / 2) as usize] = slot as u8;
        }
        to
    });
    places.iter().flat_map(|at| moved.map(|to| rank_four(at.map(|p| to[p as usize])) as u16)).collect()
}

/// Groups numbers that a symmetry turns into each other.
struct Classes {
    /// `class * 16 + symmetry` for each number. The symmetry turns it into the first of its class.
    of: Vec<usize>,
    /// The first number of each class.
    first: Vec<usize>,
    /// A bit for each symmetry that leaves the first number as it is.
    unchanged: Vec<u16>,
}

impl Classes {
    fn new(count: usize, undo: &[usize; 16], held: impl Fn(usize) -> [usize; 16]) -> Self {
        let mut classes = Classes { of: vec![usize::MAX; count], first: Vec::new(), unchanged: Vec::new() };
        for n in 0..count {
            if classes.of[n] != usize::MAX {
                continue;
            }
            let class = classes.first.len();
            let mut unchanged = 0;
            for (s, twin) in held(n).into_iter().enumerate() {
                unchanged |= u16::from(twin == n) << s;
                if classes.of[twin] == usize::MAX {
                    classes.of[twin] = class * 16 + undo[s];
                }
            }
            classes.first.push(n);
            classes.unchanged.push(unchanged);
        }
        classes
    }

    /// The symmetries that leave the first number of a class as it is.
    fn symmetries_of(&self, class: usize) -> impl Iterator<Item = usize> {
        let mask = self.unchanged[class];
        (0..16).filter(move |s| mask >> s & 1 == 1)
    }
}

/// Small numbers that several threads can fill in together. All bits set means unknown.
struct Packed<const BITS: usize>(Vec<AtomicU8>);

impl<const BITS: usize> Packed<BITS> {
    const PER_BYTE: usize = 8 / BITS;
    const UNKNOWN: u8 = (1 << BITS) - 1;

    fn new(count: usize) -> Self {
        Packed((0..count.div_ceil(Self::PER_BYTE)).map(|_| AtomicU8::new(u8::MAX)).collect())
    }

    fn get(&self, index: usize) -> u8 {
        self.0[index / Self::PER_BYTE].load(Relaxed) >> (index % Self::PER_BYTE * BITS) & Self::UNKNOWN
    }

    fn byte_is_unknown(&self, index: usize) -> bool {
        self.0[index / Self::PER_BYTE].load(Relaxed) == u8::MAX
    }

    /// Returns whether the value was unknown. Threads must agree on the value, since clearing bits is
    /// all this does.
    fn set(&self, index: usize, value: u8) -> bool {
        let shift = index % Self::PER_BYTE * BITS;
        let clear = !((value ^ Self::UNKNOWN) << shift);
        let old = self.0[index / Self::PER_BYTE].fetch_and(clear, Relaxed);
        old >> shift & Self::UNKNOWN == Self::UNKNOWN
    }

    fn finish(self) -> Vec<u8> {
        self.0.into_iter().map(AtomicU8::into_inner).collect()
    }
}

/// Calls `work` for every number below `count`, and adds up what it returns.
fn in_parallel(count: usize, work: impl Fn(usize) -> usize + Sync) -> usize {
    let next = AtomicUsize::new(0);
    let total = AtomicUsize::new(0);
    let run = || {
        const BATCH: usize = 64;
        loop {
            let start = next.fetch_add(BATCH, Relaxed);
            if start >= count {
                break;
            }
            total.fetch_add((start..count.min(start + BATCH)).map(&work).sum(), Relaxed);
        }
    };
    thread::scope(|scope| {
        let helpers = thread::available_parallelism().map_or(1, |n| n.get()).min(8) - 1;
        for _ in 0..helpers {
            // One thread is enough if the system won't give more.
            let _ = thread::Builder::new().spawn_scoped(scope, run);
        }
        run();
    });
    total.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tables of the right size that solve nothing.
    fn stand_in() -> Tables {
        let numbers = |count: usize| (0..count).map(|n| n as u16).collect::<Vec<u16>>();
        Tables {
            twist_turn: numbers(TWISTS * 18),
            flip_turn: numbers(FLIPS * 18),
            four_turn: numbers(FOURS * 18),
            corner_turn: numbers(ORDERS * 18),
            edge_turn: numbers(ORDERS * 18),
            merge: numbers(ORDERS),
            middle_class: vec![0x1234_5678; CHOICES * FLIPS],
            twist_held: numbers(TWISTS * 16),
            corner_class: numbers(ORDERS),
            edge_held: numbers(ORDERS * 16),
            corner_middle: vec![1; ORDERS * 24],
            phase1: vec![2; (MIDDLE_CLASSES * TWISTS).div_ceil(4)],
            phase2: vec![3; (CORNER_CLASSES * ORDERS).div_ceil(2)],
        }
    }

    #[test]
    fn the_file_is_created_once_and_repaired_when_damaged() {
        let base = std::env::temp_dir().join(format!("twist-solver-test-{}", std::process::id()));
        let dir = base.join("not/there/yet");
        let mut builds = 0;
        let mut load = || {
            let tables = Tables::load_or(&dir, || {
                builds += 1;
                stand_in()
            });
            assert!(tables.unwrap() == stand_in());
            builds
        };
        assert_eq!((load(), load()), (1, 1));

        let file = dir.join(FILE_NAME);
        let good = fs::read(&file).unwrap();
        let changed = |at: usize| {
            let mut bytes = good.clone();
            bytes[at] ^= 1;
            bytes
        };
        let longer = [&good[..], &[0]].concat();
        let cases = [changed(0), changed(20), changed(good.len() / 2), changed(good.len() - 1), longer];
        let short = [good[..good.len() / 3].to_vec(), Vec::new()];
        for (i, damaged) in cases.into_iter().chain(short).enumerate() {
            fs::write(&file, damaged).unwrap();
            assert_eq!(load(), i + 2);
            assert!(fs::read(&file).unwrap() == good);
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "a temporary file was left behind");
        }
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn shared_values_are_set_once() {
        let table = Packed::<2>::new(9);
        assert!(table.byte_is_unknown(5));
        assert!(table.set(5, 1));
        assert!(!table.set(5, 1));
        assert_eq!([4, 5, 6].map(|i| table.get(i)), [3, 1, 3]);
        assert!(!table.byte_is_unknown(5));
    }

    #[test]
    fn work_is_shared_out_completely() {
        assert_eq!(in_parallel(1000, |n| n), 499_500);
        assert_eq!(in_parallel(0, |n| n), 0);
    }
}
