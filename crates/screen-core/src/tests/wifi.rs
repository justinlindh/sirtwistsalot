//! The Wi-Fi, and the machine's own.

use rand::Rng;
use rand::seq::IndexedRandom;
use twist_screen::{Net, OwnNet, Wifi};

use super::*;

fn wifi(now: Net, own_open: bool) -> Wifi {
    let own = OwnNet {
        name: "Sir Twists-a-Lot".try_into().unwrap(),
        password: "krabbe7plu".try_into().unwrap(),
        code: "WIFI:T:WPA;S:Sir Twists-a-Lot;P:krabbe7plu;;".try_into().unwrap(),
    };
    Wifi {
        now,
        name: "Home at last".try_into().unwrap(),
        ip: "192.168.1.20".try_into().unwrap(),
        own: Some(own),
        own_open,
        own_chosen: false,
        failed: heapless::String::new(),
    }
}

pub fn anything(rng: &mut impl Rng) -> Option<Wifi> {
    let now = *[Net::Missing, Net::Alone, Net::Joining, Net::Joined, Net::Own].choose(rng).unwrap();
    let mut all = wifi(now, rng.random());
    all.own_chosen = rng.random();
    if rng.random_bool(0.2) {
        all.own = None;
    }
    rng.random_bool(0.9).then_some(all)
}

fn title(desk: &Desk) -> std::string::String {
    text(&desk.look().wifi_title).into()
}

#[test]
fn the_page_is_behind_the_settings_and_opens_the_machines_own() {
    let mut desk = Desk::ready();
    desk.go(&[A::OpenSettings, A::OpenWifi]);
    assert_eq!(desk.page(), P::Settings, "there is nothing to show without a Wi-Fi");
    desk.send(ToScreen::Wifi(Some(wifi(Net::Joined, false))));
    desk.go(&[A::OpenWifi]);
    assert_eq!((desk.page(), title(&desk).as_str()), (P::Wifi, "Home at last"));
    assert!(text(&desk.look().wifi_text).contains("192.168.1.20"));
    desk.tap(A::UseOwnNet);
    assert_eq!(desk.heard(), [FromScreen::UseOwnNet]);
    desk.send(ToScreen::Wifi(Some(Wifi { own_chosen: true, ..wifi(Net::Own, true) })));
    let look = desk.look();
    assert_eq!(look.word_about, ScreenWord::Nothing, "the page says it already");
    assert_eq!((title(&desk).as_str(), text(&look.own_password)), ("Its own Wi-Fi is open", "krabbe7plu"));
    assert!(look.own_net_open && !look.can_open_own_net);
}

#[test]
fn its_own_network_is_said_once_and_a_tap_leads_there() {
    let mut desk = Desk::ready();
    let own = || ToScreen::Wifi(Some(wifi(Net::Own, true)));
    desk.send(own());
    let word = |desk: &Desk| desk.look().word_about;
    assert_eq!((desk.page(), word(&desk)), (P::Home, ScreenWord::Wifi));
    desk.tap(A::Word);
    assert_eq!((desk.page(), word(&desk)), (P::Wifi, ScreenWord::Nothing));
    // While it looks for a known one, it says that it's still open.
    desk.send(own());
    assert_eq!(word(&desk), ScreenWord::Nothing);
    desk.send(ToScreen::Wifi(Some(wifi(Net::Joined, false))));
    desk.go(&[A::GoHome]);
    desk.send(own());
    assert_eq!(word(&desk), ScreenWord::Wifi);
    desk.pass_with(LONG_REFUSAL_MS + 1000, &view(Mode::Ready));
    assert_eq!(word(&desk), ScreenWord::Nothing, "it goes by itself");
}

#[test]
fn every_state_has_its_words() {
    let mut desk = Desk::ready();
    for (now, words) in [
        (Net::Missing, "The Wi-Fi doesn't answer"),
        (Net::Alone, "Not in any Wi-Fi yet"),
        (Net::Joining, "Getting into Home at last"),
        (Net::Joined, "Home at last"),
    ] {
        desk.send(ToScreen::Wifi(Some(wifi(now, false))));
        assert_eq!(title(&desk), words);
    }
}
