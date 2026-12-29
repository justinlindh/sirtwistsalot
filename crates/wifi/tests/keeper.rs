//! What the machine does about its Wi-Fi, on the mock's made-up networks and in simulated time.

use std::sync::Arc;
use std::time::Duration;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use tokio::time::{Instant, sleep, timeout};
use twist_api::{WifiLock, WifiNow};
use twist_sim::air::{MockAir, Network, PASSWORD, Trouble};
use twist_sim::world::{SharedWorld, World};
use twist_wifi::{Keeper, Link, Password, Status, Times, Wish};

struct Place {
    world: SharedWorld,
    air: Arc<MockAir>,
    keeper: Keeper,
}

fn wish(name: &str, password: Option<&str>) -> Wish {
    Wish { name: name.into(), password: password.map(|p| Password(p.into())), hidden: false }
}

impl Place {
    fn of(world: SharedWorld, air: MockAir) -> Self {
        let air = Arc::new(air);
        let keeper = Keeper::start(air.clone(), Times::default());
        Place { world, air, keeper }
    }

    fn home() -> Self {
        let world = SharedWorld::new(World::default());
        Place::of(world.clone(), MockAir::new(world))
    }

    /// Switched on somewhere else.
    fn elsewhere() -> Self {
        let home = Place::home();
        home.world.lock().away = true;
        Place::of(home.world.clone(), MockAir::switched_on(home.world.clone(), home.air.card()))
    }

    fn status(&self) -> Status {
        self.keeper.status().borrow().clone()
    }

    /// How long it takes until this is true.
    async fn until(&self, what: impl Fn(&Status) -> bool) -> Duration {
        let began = Instant::now();
        let mut status = self.keeper.status();
        let found = timeout(Duration::from_secs(3600), status.wait_for(what)).await;
        assert!(found.is_ok_and(|f| f.is_ok()), "it never came: {:?}", self.status());
        began.elapsed()
    }

    async fn until_in(&self, name: &str) -> Duration {
        self.until(|s| matches!(&s.now, WifiNow::Joined { name: n, .. } if n == name)).await
    }

    async fn until_own(&self) -> Duration {
        self.until(|s| s.now == WifiNow::Own && s.own.is_some() && s.own_open).await
    }

    fn known(&self) -> Vec<String> {
        self.air.card().known.into_iter().map(|(name, _)| name).collect()
    }
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[tokio::test(start_paused = true)]
async fn a_new_network_is_saved_once_it_works() {
    let p = Place::home();
    p.until_in("Twist Home").await;
    sleep(secs(1)).await;
    p.keeper.join(wish("Neighbor's Wi-Fi", Some(PASSWORD))).await.unwrap();
    p.until_in("Neighbor's Wi-Fi").await;
    sleep(secs(1)).await;
    assert_eq!(p.known(), ["Neighbor's Wi-Fi", "Twist Home", "Grandma"]);
    assert!(p.status().failed.is_none());

    // After switching off and on, the latest choice counts, though both can be heard.
    let next = Place::of(p.world.clone(), MockAir::switched_on(p.world.clone(), p.air.card()));
    next.until_in("Neighbor's Wi-Fi").await;
}

#[tokio::test(start_paused = true)]
async fn whatever_goes_wrong_it_goes_back() {
    for (name, password, code) in [
        ("Neighbor's Wi-Fi", "wrong password", "wifi_password"),
        ("Broken Router", PASSWORD, "wifi_no_address"),
        ("Vanishing Act", PASSWORD, "wifi_out_of_reach"),
        ("Never heard of", PASSWORD, "wifi_out_of_reach"),
    ] {
        let p = Place::home();
        p.until_in("Twist Home").await;
        let before = p.air.card();
        p.keeper.join(wish(name, Some(password))).await.unwrap();
        p.until(|s| matches!(s.now, WifiNow::Joining { .. })).await;
        let took = p.until_in("Twist Home").await;
        assert!(took < secs(35), "{name}: {took:?}");
        let failed = p.status().failed.unwrap();
        assert_eq!((failed.name.as_str(), failed.problem.code.as_str()), (name, code));
        assert!(failed.problem.message.contains(name) && !format!("{failed:?}").contains(password));
        assert_eq!(p.air.card(), before);
        // It stays there, and the next try takes the message away.
        sleep(secs(600)).await;
        p.until_in("Twist Home").await;
        p.keeper.join(wish("Open Sesame", None)).await.unwrap();
        p.until_in("Open Sesame").await;
        assert!(p.status().failed.is_none());
    }
}

#[tokio::test(start_paused = true)]
async fn a_new_password_replaces_the_old_only_if_it_works() {
    let p = Place::home();
    p.until_in("Twist Home").await;
    let before = p.air.card();
    p.keeper.join(wish("Twist Home", Some("not this one"))).await.unwrap();
    assert!(
        matches!(p.status().now, WifiNow::Joining { .. }),
        "the page has to see at once that it's under way"
    );
    p.until(|s| s.failed.is_some() && matches!(s.now, WifiNow::Joined { .. })).await;
    assert_eq!(p.air.card(), before);
    p.keeper.join(wish("Twist Home", Some(PASSWORD))).await.unwrap();
    p.until(|s| matches!(s.now, WifiNow::Joining { .. })).await;
    p.until_in("Twist Home").await;
    sleep(secs(1)).await;
    assert_eq!(p.air.card(), before);
}

#[tokio::test(start_paused = true)]
async fn hidden_networks_are_asked_for_by_name() {
    let p = Place::home();
    p.until_in("Twist Home").await;
    assert!(p.status().nearby.iter().all(|n| n.name != "Secret Lair"));
    p.keeper.join(Wish { hidden: true, ..wish("Secret Lair", Some(PASSWORD)) }).await.unwrap();
    p.until_in("Secret Lair").await;
}

#[tokio::test(start_paused = true)]
async fn at_a_new_place_it_opens_its_own_network_after_a_minute() {
    let p = Place::elsewhere();
    let took = p.until_own().await;
    assert!((secs(58)..secs(68)).contains(&took), "{took:?}");
    let own = p.status().own.unwrap();
    assert_eq!(own.name, "Sir Twists-a-Lot");
    // What is around was heard before, so a phone that joins can choose from it.
    assert_eq!(p.status().nearby[0].name, "Cube Shop");

    p.keeper.join(wish("Cube Shop", Some("mistyped it"))).await.unwrap();
    p.until(|s| s.failed.is_some()).await;
    assert!(p.until_own().await < secs(10));
    p.keeper.join(wish("Cube Shop", Some(PASSWORD))).await.unwrap();
    p.until_in("Cube Shop").await;
    assert!(!p.status().own_open);

    // The next time it finds that one by itself. Somewhere else, its own has the same password as before.
    let next = Place::of(p.world.clone(), MockAir::switched_on(p.world.clone(), p.air.card()));
    assert!(next.until_in("Cube Shop").await < secs(10));
    next.air.networks(|all| all.clear());
    next.until_own().await;
    assert_eq!(next.status().own.unwrap().password, own.password);
}

#[tokio::test(start_paused = true)]
async fn a_router_that_starts_late_is_found() {
    let p = Place::home();
    let gone = p.air.clone();
    gone.networks(|all| all.retain(|n| n.name != "Twist Home"));
    p.until_own().await;
    sleep(secs(20)).await;
    p.air.networks(|all| all.push(Network::new("Twist Home", 80, WifiLock::Password)));
    let took = p.until_in("Twist Home").await;
    assert!(took < secs(5 * 60), "{took:?}");
}

#[tokio::test(start_paused = true)]
async fn it_looks_once_more_before_it_opens_its_own() {
    let p = Place::home();
    p.air.lazy();
    p.air.networks(|all| all.retain(|n| n.name != "Twist Home"));
    sleep(secs(55)).await;
    p.air.networks(|all| all.push(Network::new("Twist Home", 80, WifiLock::Password)));
    let took = p.until_in("Twist Home").await;
    assert!(took < secs(15), "{took:?}");
    assert!(!p.status().own_open);
}

#[tokio::test(start_paused = true)]
async fn it_stays_open_while_somebody_uses_it() {
    let p = Place::home();
    p.air.networks(|all| all.retain(|n| n.name != "Twist Home"));
    p.until_own().await;
    p.air.guests(1);
    p.air.networks(|all| all.push(Network::new("Twist Home", 80, WifiLock::Password)));
    for _ in 0..60 {
        p.keeper.page_used();
        sleep(secs(30)).await;
        assert_eq!(p.air.link(), Link::Own);
    }
    // The phone is still in it, but nobody looks at the page. So the machine goes home.
    let took = p.until_in("Twist Home").await;
    assert!((secs(9 * 60)..secs(12 * 60)).contains(&took), "{took:?}");
}

#[tokio::test(start_paused = true)]
async fn looking_for_known_ones_ends_when_somebody_chooses() {
    let p = Place::elsewhere();
    p.until_own().await;
    // In the middle of a look around
    p.until(|s| s.now != WifiNow::Own).await;
    assert!(p.status().own_open, "the touchscreen has to go on showing the code");
    p.keeper.join(wish("Cube Shop", Some(PASSWORD))).await.unwrap();
    assert!(p.until_in("Cube Shop").await < secs(8));

    let p = Place::elsewhere();
    p.until_own().await;
    p.until(|s| s.now != WifiNow::Own).await;
    p.keeper.join(wish("Cube Shop", Some("wrong again"))).await.unwrap();
    p.until(|s| s.failed.is_some()).await;
    assert!(p.until_own().await < secs(5), "its own network has to come back at once");
}

#[tokio::test(start_paused = true)]
async fn what_it_tries_by_itself_holds_nobody_up() {
    let p = Place::home();
    p.air.networks(|all| all.retain(|n| n.name != "Twist Home"));
    p.until_own().await;
    let home = Network::new("Twist Home", 80, WifiLock::Password);
    p.air.networks(|all| all.push(Network { trouble: Some(Trouble::NoAddress), ..home }));
    while p.air.link() != Link::Joining("Twist Home".into()) {
        sleep(secs(1)).await;
    }
    assert_eq!(p.status().now, WifiNow::Alone);
    p.keeper.join(wish("Open Sesame", None)).await.unwrap();
    assert!(p.until_in("Open Sesame").await < secs(8));
}

#[tokio::test(start_paused = true)]
async fn with_a_cable_it_needs_no_network_of_its_own() {
    let p = Place::elsewhere();
    p.air.plug_cable(true);
    sleep(secs(600)).await;
    assert_ne!(p.air.link(), Link::Own);
    assert!(p.status().cable);

    p.air.plug_cable(false);
    let took = p.until_own().await;
    assert!(took > secs(55), "{took:?}");
    p.air.plug_cable(true);
    p.until(|s| s.now == WifiNow::Alone).await;
    sleep(secs(600)).await;
    assert_ne!(p.air.link(), Link::Own);
}

/// At a competition, whose own Wi-Fi may be of no use.
#[tokio::test(start_paused = true)]
async fn its_own_network_stays_if_somebody_wants_it() {
    let mut p = Place::home();
    p.until_in("Twist Home").await;
    p.keeper.use_own().await.unwrap();
    assert!(matches!(p.status().now, WifiNow::Joining { .. }));
    assert_eq!(p.keeper.use_own().await.unwrap_err().code, "busy");
    p.until_own().await;
    // Nobody uses it, a known one is near, and somebody plugs in a cable.
    sleep(secs(1800)).await;
    p.air.plug_cable(true);
    sleep(secs(600)).await;
    assert_eq!((p.air.link(), p.status().own_chosen), (Link::Own, true));

    for _ in 0..3 {
        p = Place::of(p.world.clone(), MockAir::switched_on(p.world.clone(), p.air.card()));
        assert!(p.until_own().await < secs(10));
        sleep(secs(600)).await;
        assert_eq!(p.air.link(), Link::Own);
    }

    p.keeper.join(wish("Neighbor's Wi-Fi", Some("wrong password"))).await.unwrap();
    p.until(|s| s.failed.is_some()).await;
    assert!(p.until_own().await < secs(5));
    assert!(p.status().own_chosen, "only a network that works ends it");
    p.keeper.join(wish("Twist Home", None)).await.unwrap();
    p.until_in("Twist Home").await;
    p = Place::of(p.world.clone(), MockAir::switched_on(p.world.clone(), p.air.card()));
    p.until_in("Twist Home").await;
    sleep(secs(600)).await;
    assert_eq!((p.air.link(), p.status().own_chosen), (Link::Joined("Twist Home".into()), false));
}

/// Somebody at a new place has seen that it opened by itself, and wants to keep it.
#[tokio::test(start_paused = true)]
async fn its_own_network_can_be_kept_without_interrupting_it() {
    let p = Place::elsewhere();
    p.until_own().await;
    p.keeper.use_own().await.unwrap();
    assert_eq!(p.status().now, WifiNow::Own);
    p.until(|s| s.own_chosen).await;
    for _ in 0..600 {
        sleep(secs(1)).await;
        assert_eq!(p.air.link(), Link::Own);
    }
}

#[tokio::test(start_paused = true)]
async fn forgetting() {
    let p = Place::home();
    p.until_in("Twist Home").await;
    let refused = p.keeper.forget("Twist Home".into()).await.unwrap_err();
    assert_eq!(refused.code, "wifi_in_use");
    p.keeper.forget("Grandma".into()).await.unwrap();
    assert_eq!((p.known(), p.status().known), (vec!["Twist Home".into()], vec!["Twist Home".into()]));

    // Over a cable it may go. Without any known network, there is nothing to wait for.
    p.air.plug_cable(true);
    p.until(|s| s.cable).await;
    p.keeper.forget("Twist Home".into()).await.unwrap();
    p.until(|s| s.now == WifiNow::Alone).await;
    p.air.plug_cable(false);
    let took = p.until_own().await;
    assert!(took < secs(35), "{took:?}");
}

#[tokio::test(start_paused = true)]
async fn what_can_not_work_is_refused_before_anything_changes() {
    let p = Place::home();
    p.until_in("Twist Home").await;
    let refused = async |w: Wish| p.keeper.join(w).await.unwrap_err();
    assert_eq!(refused(wish("Campus", Some(PASSWORD))).await.code, "wifi_not_possible");
    assert_eq!(refused(wish("", None)).await.code, "invalid_wifi");
    assert_eq!(refused(wish(&"x".repeat(33), None)).await.code, "invalid_wifi");
    assert_eq!(refused(wish("Neighbor's Wi-Fi", None)).await.code, "invalid_wifi");
    for bad in ["short", &"x".repeat(65), "pässwörter"] {
        let problem = refused(wish("Neighbor's Wi-Fi", Some(bad))).await;
        assert_eq!(problem.code, "invalid_wifi");
        assert!(!problem.message.contains(bad));
    }
    p.keeper.join(wish("Open Sesame", Some("not needed"))).await.unwrap();
    p.until(|s| matches!(s.now, WifiNow::Joining { .. })).await;
    assert_eq!(refused(wish("Twist Home", None)).await.code, "busy");
    p.until_in("Open Sesame").await;
    assert_eq!(p.air.card().known[0], ("Open Sesame".into(), None));
}

#[tokio::test(start_paused = true)]
async fn a_radio_that_answers_late_is_no_trouble() {
    let p = Place::home();
    p.air.silent(true);
    sleep(secs(50)).await;
    assert_eq!(p.status().now, WifiNow::Alone);
    p.air.silent(false);
    assert!(p.until_in("Twist Home").await < secs(5));
    p.air.silent(true);
    let took = p.until(|s| s.now == WifiNow::Missing).await;
    assert!((secs(55)..secs(80)).contains(&took), "{took:?}");
    assert_eq!(p.keeper.join(wish("Open Sesame", None)).await.unwrap_err().code, "wifi_missing");
    p.air.silent(false);
    p.until_in("Twist Home").await;
}

/// Cuts the power at random moments, whatever the machine is doing.
#[tokio::test(start_paused = true)]
async fn a_power_cut_leaves_the_old_or_the_new() {
    let seed = rand::random();
    println!("seed {seed}");
    let mut rng = StdRng::seed_from_u64(seed);
    let mut p = Place::home();
    let (mut old, mut new) = (0, 0);
    for _ in 0..400 {
        p.until(|s| matches!(s.now, WifiNow::Joined { .. })).await;
        let before = p.air.card();
        let names = ["Neighbor's Wi-Fi", "Twist Home", "Broken Router", "Open Sesame"];
        let name = names[rng.random_range(0..names.len())];
        let password = [PASSWORD, "wrong password"][rng.random_range(0..2)];
        let _ = p.keeper.join(wish(name, Some(password))).await;
        // Half of them right around the moment of saving, which is 3.5 s after the wish.
        let ms = if rng.random() { rng.random_range(0..40_000) } else { rng.random_range(3490..3570) };
        sleep(Duration::from_millis(ms)).await;

        let card = p.air.card();
        // Nobody is asked, and nothing has to be repaired.
        p = Place::of(p.world.clone(), MockAir::switched_on(p.world.clone(), card.clone()));
        let took = p.until(|s| matches!(s.now, WifiNow::Joined { .. })).await;
        assert!(took < secs(10), "{took:?} with {card:?}");
        if card == before {
            old += 1;
            continue;
        }
        new += 1;
        assert_eq!(card.known[0], (name.into(), (name != "Open Sesame").then(|| PASSWORD.into())));
        for (known, _) in &before.known {
            assert!(card.known.iter().any(|(n, _)| n == known), "{known} was lost");
        }
    }
    println!("{old} times the old, {new} times the new");
    assert!(old > 20 && new > 20);
}
