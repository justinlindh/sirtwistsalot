//! A session and a pretended cube, with a bad connection between them.

use rand::{Rng, SeedableRng, rngs::StdRng};
use twist_cube::Cube;
use twist_smartcube::Address;
use twist_smartcube::packet::Generation;
use twist_smartcube::pretend::Pretend;
use twist_smartcube::session::{Report, Session, Turned};
use twist_types::{Amount, Face, Turn};

const HOME: Address = Address([0xD1, 2, 3, 4, 5, 6]);
/// How long a packet is on its way.
const WAY_MS: u64 = 15;

fn rng() -> StdRng {
    let seed = rand::rng().random();
    println!("seed {seed}");
    StdRng::seed_from_u64(seed)
}

struct Air {
    cube: Pretend,
    session: Session,
    now: u64,
    /// On their way, with the time they arrive.
    down: Vec<(u64, Vec<u8>)>,
    up: Vec<(u64, Vec<u8>)>,
    /// Packets of the cube that get lost, out of 100.
    loss: u32,
    rng: StdRng,
    reports: Vec<Report>,
    asked: usize,
    hung_up: bool,
    /// When each turn was really made.
    made: Vec<u64>,
}

impl Air {
    fn new(generation: Generation, believed: Cube, counter: u8, loss: u32) -> Self {
        let mut air = Air {
            cube: Pretend::new(generation, HOME, believed).counting_from(counter),
            session: Session::new(generation, &[HOME], 0),
            now: 0,
            down: vec![],
            up: vec![],
            loss: 0,
            rng: rng(),
            reports: vec![],
            asked: 0,
            hung_up: false,
            made: vec![],
        };
        air.pass(200);
        air.loss = loss;
        air
    }

    fn drop_or_send(&mut self, packet: Vec<u8>) {
        if self.rng.random_range(0..100) >= self.loss {
            self.down.push((self.now + WAY_MS, packet));
        }
    }

    fn turn(&mut self, turn: Turn) {
        self.made.push(self.now);
        let packet = self.cube.turn(turn, 1_000_000 + self.now);
        self.drop_or_send(packet);
    }

    /// Lets time go by.
    fn pass(&mut self, ms: u64) {
        for _ in 0..ms {
            self.now += 1;
            let now = self.now;
            for (_, packet) in self.down.extract_if(.., |(at, _)| *at <= now).collect::<Vec<_>>() {
                self.session.receive(&packet, now);
            }
            for (_, packet) in self.up.extract_if(.., |(at, _)| *at <= now).collect::<Vec<_>>() {
                match self.cube.answer(&packet) {
                    Ok(answer) => answer.into_iter().for_each(|a| self.drop_or_send(a)),
                    Err(_) => self.hung_up = true,
                }
            }
            if self.session.due() <= now {
                self.session.tick(now);
            }
            for packet in self.session.outgoing() {
                self.asked += 1;
                self.up.push((now + WAY_MS, packet));
            }
            self.reports.extend(self.session.reports());
        }
    }

    fn turned(&self) -> Vec<Turned> {
        self.reports.iter().filter_map(|r| if let Report::Turned(t) = r { Some(*t) } else { None }).collect()
    }

    fn last_cube(&self) -> Cube {
        let cube = |r: &Report| match r {
            Report::Turned(t) => Some(t.cube),
            Report::Is(c) => Some(*c),
            _ => None,
        };
        self.reports.iter().rev().find_map(cube).unwrap()
    }
}

fn random_turn(rng: &mut StdRng) -> Turn {
    Turn::new(Face::ALL[rng.random_range(0..6)], if rng.random() { Amount::Cw } else { Amount::Ccw })
}

#[test]
fn starts_with_the_cube_and_its_battery() {
    for generation in Generation::ALL {
        let cube = Cube::solved().turned([Turn::new(Face::R, Amount::Cw)]);
        let air = Air::new(generation, cube, 77, 0);
        assert_eq!(air.reports, [Report::Is(cube), Report::Battery(80)]);
    }
}

#[test]
fn a_thousand_turns_without_a_gap() {
    for generation in Generation::ALL {
        let mut air = Air::new(generation, Cube::solved(), 250, 0);
        let (mut turns, mut times) = (vec![], vec![]);
        for _ in 0..1000 {
            let turn = random_turn(&mut air.rng);
            turns.push(turn);
            times.push(air.now);
            air.turn(turn);
            let pause = air.rng.random_range(15..200);
            air.pass(pause);
        }
        air.pass(3000);
        let turned = air.turned();
        assert_eq!(turned.iter().map(|t| t.turn).collect::<Vec<_>>(), turns);
        assert!(turned.iter().all(|t| t.unsure == 0));
        // The cube's clock is kept to the millisecond.
        for (pair, times) in turned.windows(2).zip(times.windows(2)) {
            assert_eq!(pair[1].clock - pair[0].clock, times[1] - times[0]);
        }
        assert_eq!(air.last_cube(), air.cube.believed);
        assert!(!air.hung_up);
    }
}

#[test]
fn a_turn_is_passed_on_the_moment_it_arrives() {
    for generation in Generation::ALL {
        let mut air = Air::new(generation, Cube::solved(), 5, 0);
        for _ in 0..50 {
            let before = air.turned().len();
            let turn = random_turn(&mut air.rng);
            air.turn(turn);
            air.pass(WAY_MS - 1);
            assert_eq!(air.turned().len(), before);
            air.pass(1);
            assert_eq!(air.turned().len(), before + 1);
        }
    }
}

#[test]
fn lost_packets_are_mended() {
    for generation in Generation::ALL {
        for start in [0, 100, 240, 255] {
            let mut air = Air::new(generation, Cube::solved(), start, 20);
            let mut turns = vec![];
            for _ in 0..300 {
                let turn = random_turn(&mut air.rng);
                turns.push(turn);
                air.turn(turn);
                let pause = air.rng.random_range(40..300);
                air.pass(pause);
            }
            air.loss = 0;
            air.pass(6000);
            assert_eq!(air.last_cube(), air.cube.believed, "{generation:?} from {start}");
            assert!(!air.hung_up, "{generation:?} from {start} asked for turns that never were");
            let turned = air.turned();
            assert!(turned.windows(2).all(|w| w[0].clock <= w[1].clock));
            // Giving up on a turn is allowed when even the repeats get lost, but it must stay rare.
            let lost = air.reports.iter().filter(|r| matches!(r, Report::Is(_))).count() - 1;
            assert!(lost <= 3, "{generation:?} from {start}: gave up {lost} times");
            if lost == 0 {
                assert_eq!(turned.last().unwrap().cube, Cube::solved().turned(turns));
            }
        }
    }
}

#[test]
fn a_lost_turn_that_nothing_follows_is_found_by_asking() {
    for generation in Generation::ALL {
        let mut air = Air::new(generation, Cube::solved(), 9, 0);
        let (r, u) = (Turn::new(Face::R, Amount::Cw), Turn::new(Face::U, Amount::Ccw));
        air.turn(r);
        air.pass(100);
        air.loss = 100;
        air.turn(u);
        air.loss = 0;
        air.pass(3000);
        let turned = air.turned();
        assert_eq!(
            turned.iter().map(|t| (t.turn, t.unsure > 0)).collect::<Vec<_>>(),
            [(r, false), (u, true)]
        );
        // The next one counts on from there.
        air.turn(r);
        air.pass(3000);
        assert_eq!(air.turned().len(), 3);
        assert_eq!(air.last_cube(), air.cube.believed);
        assert_eq!(air.reports.iter().filter(|r| matches!(r, Report::Is(_))).count(), 1);
    }
}

#[test]
fn too_many_lost_turns_show_the_whole_cube_instead() {
    for generation in Generation::ALL {
        let mut air = Air::new(generation, Cube::solved(), 30, 0);
        for lose in [false, true, false] {
            air.loss = if lose { 100 } else { 0 };
            for _ in 0..if lose { 40 } else { 3 } {
                let turn = random_turn(&mut air.rng);
                air.turn(turn);
                air.pass(60);
            }
        }
        air.pass(3000);
        assert_eq!(air.last_cube(), air.cube.believed);
        assert!(air.reports.iter().filter(|r| matches!(r, Report::Is(_))).count() >= 2);
        assert!(!air.hung_up);
    }
}

#[test]
fn a_long_pause_is_measured_by_our_own_clock() {
    let mut air = Air::new(Generation::Two, Cube::solved(), 0, 0);
    let turn = Turn::new(Face::F, Amount::Cw);
    air.turn(turn);
    air.pass(100_000);
    air.turn(turn);
    air.pass(100);
    let turned = air.turned();
    assert_eq!(turned[1].clock - turned[0].clock, 100_000);
}

#[test]
fn a_resting_cube_is_left_in_peace() {
    for generation in Generation::ALL {
        let mut air = Air::new(generation, Cube::solved(), 0, 0);
        air.turn(Turn::new(Face::F, Amount::Cw));
        air.pass(3000);
        let before = air.asked;
        air.pass(4 * 60_000);
        assert_eq!(air.asked, before);
    }
}

#[test]
fn how_it_is_held_and_the_battery_come_through() {
    let mut air = Air::new(Generation::Two, Cube::solved(), 0, 0);
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let packet = air.cube.held([0.0, half, 0.0, half]);
    air.drop_or_send(packet);
    air.pass(20);
    let Some(Report::Held(way)) = air.reports.last() else { panic!("{:?}", air.reports) };
    assert!((way[1] - half).abs() < 1e-3 && (way[3] - half).abs() < 1e-3);
    air.cube.battery = 9;
    air.pass(5 * 60_000);
    assert_eq!(air.reports.last(), Some(&Report::Battery(9)));
}

/// How far the time of each turn is off, and how far it may be, measured from a turn whose time is exact.
fn errors(air: &Air, from: usize) -> Vec<(u64, u64)> {
    let turned = air.turned();
    assert_eq!((turned.len(), turned[from].unsure), (air.made.len(), 0));
    let since = |at: u64, zero: u64| at as i64 - zero as i64;
    let error = |(turn, made): (&Turned, &u64)| {
        let off = since(turn.clock, turned[from].clock) - since(*made, air.made[from]);
        (off.unsigned_abs(), u64::from(turn.unsure))
    };
    turned.iter().zip(&air.made).map(error).collect()
}

/// The machine mixes the cube, a person looks at it for a while and then solves it. Some packet is lost.
#[test]
fn a_lost_first_or_last_turn_gets_nearly_the_right_time() {
    for generation in Generation::ALL {
        for n in 0..80 {
            let mut air = Air::new(generation, Cube::solved(), n, 0);
            for _ in 0..3 {
                let turn = random_turn(&mut air.rng);
                air.turn(turn);
                air.pass(80);
            }
            air.session.watch(true, air.now);
            let look = air.rng.random_range(3_000..20_000);
            air.pass(look);
            let lost = 3 + usize::from(n % 2) * 11;
            for i in 3..15 {
                air.loss = if i == lost { 100 } else { 0 };
                let turn = random_turn(&mut air.rng);
                air.turn(turn);
                air.loss = 0;
                let pause = air.rng.random_range(80..400);
                air.pass(if i == 14 { 800 } else { pause });
            }
            for (i, (off, may)) in errors(&air, 7).into_iter().enumerate() {
                assert!(off <= may && may <= 450, "{generation:?}, turn {i}: off by {off} ms of {may}");
                assert!(may == 0 || i == lost);
            }
            assert_eq!(air.last_cube(), air.cube.believed);
        }
    }
}

#[test]
fn a_time_is_never_further_off_than_it_says() {
    for generation in Generation::ALL {
        for n in 0..60 {
            let mut air = Air::new(generation, Cube::solved(), n, 0);
            let mut last = random_turn(&mut air.rng);
            air.turn(last);
            air.pass(300);
            air.loss = 20;
            air.session.watch(n % 2 == 0, air.now);
            for _ in 0..60 {
                // Lost turns that undo each other never show.
                let other_way = |t: &Turn| t.face.index() % 3 != last.face.index() % 3;
                last = std::iter::repeat_with(|| random_turn(&mut air.rng)).find(other_way).unwrap();
                air.turn(last);
                let pause = air.rng.random_range(40..900);
                air.pass(pause);
            }
            air.loss = 0;
            air.pass(5000);
            // Giving up is allowed when all the repeats get lost.
            if air.reports.iter().filter(|r| matches!(r, Report::Is(_))).count() == 1 {
                let errors = errors(&air, 0);
                assert!(errors.iter().all(|(off, may)| off <= may), "{generation:?}: {errors:?}");
            }
        }
    }
}
