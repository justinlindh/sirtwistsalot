//! Puppet, with a smart cube of the mock.

use twist_api::{MockModel, MockSmartAction};
use twist_screen::{AgainPage, Puppet};

use super::*;

impl Screen {
    async fn puppet(&mut self, fits: impl Fn(&Puppet) -> bool) -> Puppet {
        self.find(|m| match m {
            ToScreen::Puppet(puppet) if fits(&puppet) => Some(puppet),
            _ => None,
        })
        .await
    }
}

async fn turn(m: &Mocked, text: &str) {
    let act = MockSmartAction::Turn { text: text.into() };
    m.hand(MockAction::SmartCube { model: MockModel::GanICarry4, act }).await;
}

#[tokio::test(start_paused = true)]
async fn the_machine_copies_the_hand_and_the_screen_shows_both() {
    let m = Mocked::used("R").await;
    let mut s = m.screen().await;
    assert_eq!(s.puppet(|_| true).await, Puppet { is_on: false, hand: None, inside: None, behind: None });
    assert!(s.choose(Choice::Puppet).await.unwrap().message.contains("no cube to follow"));

    turn(&m, "U").await;
    let first = s.puppet(|p| p.hand.is_some()).await.hand;
    assert_eq!(s.choose(Choice::Puppet).await, None);
    s.puppet(|p| p.is_on && p.behind == Some(0) && p.inside == first).await;
    s.collect(500).await;

    let begun = Instant::now();
    turn(&m, "F").await;
    let turned = s.puppet(|p| p.hand != first).await.hand;
    assert!(begun.elapsed() < Duration::from_millis(100), "{:?}", begun.elapsed());
    s.puppet(|p| p.behind == Some(0) && p.inside == turned).await;
    s.send(FromScreen::Stop).await;
    s.puppet(|p| !p.is_on).await;
    assert_eq!(s.again("Puppet").await.page, AgainPage::Puppet);
}
