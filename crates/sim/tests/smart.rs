//! The simulated smart cubes, through the same keeper that looks after real ones.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::Receiver;
use tokio::time::{Instant, sleep, timeout};
use twist_api::{MockAction, MockFault, MockModel, MockSmartAction as Act};
use twist_cube::{Cube, notation};
use twist_machine::orientation::Orientation;
use twist_sim::machine::MockMachine;
use twist_sim::pico::MockPico;
use twist_sim::world::SharedWorld;
use twist_smartcube::Address;
use twist_smartcube::keeper::{Keeper, Known, News, Why};
use twist_smartcube::session::Report;

const I3: Address = Address([0xC0, 0, 0, 0, 0, 1]);
const CARRY: Address = Address([0xC0, 0, 0, 0, 0, 2]);

struct Bench {
    hands: Arc<MockMachine>,
    keeper: Keeper,
    news: Receiver<News>,
}

fn bench(known: &[Address]) -> Bench {
    let world = SharedWorld::default();
    let hands = MockMachine::start(world.clone(), MockPico::start(world));
    let known = known.iter().map(|a| Known { address: *a, forgotten: false }).collect();
    let (keeper, news) = Keeper::start(Arc::new(hands.smart()), known);
    Bench { hands, keeper, news }
}

impl Bench {
    fn act(&self, model: MockModel, act: Act) {
        self.hands.act(MockAction::SmartCube { model, act }).unwrap();
    }

    fn turn(&self, model: MockModel, text: &str) {
        self.act(model, Act::Turn { text: text.into() });
    }

    /// Goes on until there is news that fits.
    async fn until<T>(&mut self, limit: u64, fits: impl Fn(&News) -> Option<T>) -> T {
        let wait = async {
            loop {
                let news = self.news.recv().await.expect("the keeper has ended");
                if let Some(found) = fits(&news) {
                    return found;
                }
            }
        };
        timeout(Duration::from_secs(limit), wait).await.expect("nothing like that came in time")
    }

    async fn connected(&mut self, limit: u64) -> Address {
        let fits = |n: &News| if let News::Connected { address, .. } = n { Some(*address) } else { None };
        self.until(limit, fits).await
    }

    /// The cube after so many turns, and how many of them were guessed.
    async fn turns(&mut self, cube: Address, count: usize) -> (Cube, usize) {
        let (mut last, mut guessed) = (None, 0);
        for _ in 0..count {
            let turned = self
                .until(30, |n| match n {
                    News::Report { address, report: Report::Turned(t), .. } if *address == cube => Some(*t),
                    _ => None,
                })
                .await;
            last = Some(turned.cube);
            guessed += usize::from(turned.unsure > 0);
        }
        (last.unwrap(), guessed)
    }

    fn real(&self, model: MockModel) -> Cube {
        let smart = self.hands.state().borrow().smart.clone();
        smart.iter().find(|s| s.model == model).unwrap().cube.parse().unwrap()
    }
}

fn after(text: &str) -> Cube {
    Cube::solved().turned(notation::parse(text).unwrap().turns)
}

fn gone(news: &News) -> Option<Why> {
    if let News::Gone { why, .. } = news { Some(*why) } else { None }
}

const SEXY: &str = "R U R' U' R' F R2 U' R' U' R U R' F'";

#[tokio::test(start_paused = true)]
async fn a_new_cube_is_taken_by_itself_and_followed() {
    for (model, address) in [(MockModel::GanI3, I3), (MockModel::GanICarry4, CARRY)] {
        let mut b = bench(&[]);
        b.turn(model, "R");
        assert_eq!(b.connected(8).await, address);
        b.turn(model, SEXY);
        let (cube, guessed) = b.turns(address, 15).await;
        assert_eq!((cube, guessed), (after(&format!("R {SEXY}")), 0));
    }
}

#[tokio::test(start_paused = true)]
async fn a_known_cube_connects_within_seconds_of_a_turn_ten_times() {
    let mut b = bench(&[I3]);
    for _ in 0..10 {
        sleep(Duration::from_secs(20)).await;
        let began = Instant::now();
        b.turn(MockModel::GanI3, "U");
        assert_eq!(b.connected(5).await, I3);
        println!("connected after {:?}", began.elapsed());
        b.act(MockModel::GanI3, Act::Sleep);
        assert_eq!(b.until(5, gone).await, Why::Asleep);
    }
}

#[tokio::test(start_paused = true)]
async fn it_comes_back_after_a_loss_and_knows_what_happened_meanwhile() {
    let mut b = bench(&[]);
    b.turn(MockModel::GanICarry4, "R");
    b.connected(8).await;
    b.act(MockModel::GanICarry4, Act::CutOff);
    b.turn(MockModel::GanICarry4, "U F");
    b.connected(8).await;
    let is = |n: &News| if let News::Report { report: Report::Is(c), .. } = n { Some(*c) } else { None };
    assert_eq!(b.until(5, is).await, after("R U F"));
}

#[tokio::test(start_paused = true)]
async fn lost_packets_leave_the_right_cube() {
    for (model, address) in [(MockModel::GanI3, I3), (MockModel::GanICarry4, CARRY)] {
        let mut b = bench(&[]);
        b.turn(model, "R");
        assert_eq!(b.connected(8).await, address);
        b.act(model, Act::LosePackets { on: true });
        for _ in 0..5 {
            b.turn(model, SEXY);
        }
        sleep(Duration::from_secs(15)).await;
        b.act(model, Act::LosePackets { on: false });
        b.turn(model, "U");
        sleep(Duration::from_secs(5)).await;
        let mut last = None;
        while let Ok(news) = b.news.try_recv() {
            if let News::Report { report, .. } = news {
                last = match report {
                    Report::Turned(t) => Some(t.cube),
                    Report::Is(cube) => Some(cube),
                    _ => last,
                };
            }
        }
        assert_eq!(last, Some(b.real(model)));
    }
}

#[tokio::test(start_paused = true)]
async fn of_two_new_cubes_somebody_chooses_and_both_can_be_connected() {
    let mut b = bench(&[]);
    b.turn(MockModel::GanI3, "R");
    b.turn(MockModel::GanICarry4, "R");
    let near = b.until(8, |n| if let News::Nearby(list) = n { Some(list.len()) } else { None }).await;
    assert_eq!(near, 2);
    b.keeper.take(CARRY).await;
    assert_eq!(b.connected(8).await, CARRY);
    b.keeper.take(I3).await;
    assert_eq!(b.connected(20).await, I3);
    // Each is heard on its own.
    b.turn(MockModel::GanI3, "U F");
    b.turn(MockModel::GanICarry4, "D");
    assert_eq!(b.turns(I3, 2).await.0, after("R U F"));
    assert_eq!(b.real(MockModel::GanICarry4), after("R D"));
}

#[tokio::test(start_paused = true)]
async fn a_forgotten_cube_waits_until_it_is_chosen() {
    let mut b = bench(&[]);
    b.turn(MockModel::GanI3, "R");
    b.connected(8).await;
    b.keeper.forget(I3).await;
    let near = |n: &News| if let News::Nearby(list) = n { (!list.is_empty()).then_some(()) } else { None };
    b.until(20, near).await;
    b.turn(MockModel::GanI3, "R");
    let came = timeout(Duration::from_secs(30), b.connected(60)).await;
    assert!(came.is_err(), "it was taken again");
    b.keeper.take(I3).await;
    assert_eq!(b.connected(8).await, I3);
}

#[tokio::test(start_paused = true)]
async fn an_unplugged_radio_is_noticed_and_comes_back() {
    let mut b = bench(&[]);
    let radio = |n: &News| if let News::Radio(there) = n { Some(*there) } else { None };
    assert!(b.until(5, radio).await);
    b.turn(MockModel::GanI3, "R");
    b.connected(8).await;
    b.hands.act(MockAction::Fault { fault: MockFault::NoBluetooth, on: true }).unwrap();
    b.until(5, |n| matches!(n, News::Gone { .. }).then_some(())).await;
    assert!(!b.until(20, radio).await);
    b.hands.act(MockAction::Fault { fault: MockFault::NoBluetooth, on: false }).unwrap();
    b.turn(MockModel::GanI3, "R");
    assert_eq!(b.connected(15).await, I3);
}

#[tokio::test(start_paused = true)]
async fn closing_ends_everything() {
    let mut b = bench(&[]);
    b.turn(MockModel::GanI3, "R");
    b.connected(8).await;
    b.keeper.close().await;
    let end = async { while b.news.recv().await.is_some() {} };
    timeout(Duration::from_secs(5), end).await.expect("still going on");
}

impl Bench {
    /// Whether anything is said about the connection in this time.
    async fn quiet_for(&mut self, seconds: u64) -> bool {
        let said = |n: &News| matches!(n, News::Connected { .. } | News::Gone { .. }).then(|| n.clone());
        let wait = async {
            loop {
                let news = self.news.recv().await.expect("the keeper has ended");
                if let Some(news) = said(&news) {
                    return news;
                }
            }
        };
        let came = timeout(Duration::from_secs(seconds), wait).await;
        if let Ok(news) = &came {
            println!("said: {news:?}");
        }
        came.is_err()
    }
}

#[tokio::test(start_paused = true)]
async fn an_idle_cube_is_let_go_and_comes_back_when_it_is_woken() {
    for (model, address) in [(MockModel::GanI3, I3), (MockModel::GanICarry4, CARRY)] {
        let mut b = bench(&[address]);
        b.turn(model, "R");
        b.connected(8).await;
        let began = Instant::now();
        assert_eq!(b.until(320, gone).await, Why::LetGo);
        assert!(began.elapsed() > Duration::from_secs(290), "after {:?}", began.elapsed());
        // It's still awake for two minutes and longer, and then it sleeps.
        assert!(b.quiet_for(20 * 60).await);
        let began = Instant::now();
        b.turn(model, "U");
        assert_eq!(b.connected(5).await, address);
        println!("back after {:?}", began.elapsed());
        let is = |n: &News| if let News::Report { report: Report::Is(c), .. } = n { Some(*c) } else { None };
        assert_eq!(b.until(5, is).await, after("R U"));
    }
}

#[tokio::test(start_paused = true)]
async fn a_cube_that_is_turned_before_it_falls_asleep_comes_back_too() {
    for (model, address) in [(MockModel::GanI3, I3), (MockModel::GanICarry4, CARRY)] {
        let mut b = bench(&[address]);
        b.turn(model, "R");
        b.connected(8).await;
        assert_eq!(b.until(320, gone).await, Why::LetGo);
        assert!(b.quiet_for(20).await, "it was taken back at once");
        b.turn(model, "U");
        assert_eq!(b.connected(40).await, address);
        b.turn(model, "F");
        assert_eq!(b.turns(address, 1).await.0, after("R U F"));
    }
}

#[tokio::test(start_paused = true)]
async fn a_cube_in_use_is_kept() {
    let mut b = bench(&[I3]);
    b.turn(MockModel::GanI3, "R");
    b.connected(8).await;
    // Turned now and then.
    for _ in 0..4 {
        assert!(b.quiet_for(4 * 60).await);
        b.turn(MockModel::GanI3, "R");
    }
    // Busy without being turned.
    b.keeper.in_use([I3].into());
    assert!(b.quiet_for(10 * 60).await);
    b.keeper.in_use([].into());
    assert_eq!(b.until(15, gone).await, Why::LetGo);
}

/// The mock looks after its smart cubes every few milliseconds, and hands may be quicker than that.
#[tokio::test(start_paused = true)]
async fn a_cube_taken_out_right_after_its_last_turn_has_made_that_turn() {
    let world = SharedWorld::default();
    let hands = MockMachine::start(world.clone(), MockPico::start(world.clone()));
    let b_turn = notation::parse("B'").unwrap().turns[0];
    let after_it = [
        MockAction::TakeCube,
        MockAction::PutCube { scrambled: false, up: None, front: None },
        MockAction::SmartCube { model: MockModel::GanICarry4, act: Act::PutIn },
    ];
    for hand in after_it {
        hands.act(MockAction::SmartCube { model: MockModel::GanI3, act: Act::PutIn }).unwrap();
        let real = |inside: bool| {
            let smart = hands.state().borrow().smart.clone();
            let i3 = smart.into_iter().find(|s| s.model == MockModel::GanI3).unwrap();
            assert_eq!(i3.in_machine, inside);
            i3.cube.parse::<Cube>().unwrap()
        };
        let before = real(true);
        let after = {
            let mut world = world.lock();
            world.turn(b_turn);
            Orientation::new(world.up, world.front).unwrap().unload(&world.cube.unwrap())
        };
        hands.act(hand).unwrap();
        assert!(real(false) == after && after != before);
    }
}
