//! A duel from the touchscreen, with its own two clocks.

use twist_screen::{AgainPage, Duel, DuelPhase};

use super::*;

impl Screen {
    async fn duel(&mut self, fits: impl Fn(&Duel) -> bool) -> Duel {
        self.find(|m| match m {
            ToScreen::Duel(Some(duel)) if fits(&duel) => Some(duel),
            _ => None,
        })
        .await
    }

    async fn round(&mut self, phase: DuelPhase) -> Duel {
        self.duel(|d| d.phase == Some(phase)).await
    }

    async fn clock(&mut self, side: u8, running: bool) {
        self.send(FromScreen::Clock { running, ago_ms: 0, side: Some(side) }).await;
    }
}

#[tokio::test(start_paused = true)]
async fn two_taps_two_clocks_and_a_winner() {
    // Two turns, since a random scramble of this planner has three.
    let m = Mocked::used("R U2").await;
    crate::hands::follow(m.machine.clone(), m.store.clone());
    let mut s = m.screen().await;
    s.find(|m| (m == ToScreen::Duel(None)).then_some(())).await;
    assert_eq!(s.choose(Choice::Duel).await, None);
    let swap = s.round(DuelPhase::Swap).await;
    assert_eq!(
        (swap.sides.map(|side| side.player.to_string()), swap.scramble.as_str()),
        (["Player 1".into(), "Player 2".into()], "")
    );
    assert_eq!(s.again("Duel").await.page, AgainPage::Duel);

    s.collect(500).await;
    m.lid(false).await;
    m.hand(MockAction::TakeCube).await;
    s.collect(1500).await;
    m.hand(MockAction::PutCube { scrambled: false, up: Some(Face::U), front: Some(Face::F) }).await;
    s.collect(3000).await;
    m.lid(true).await;
    m.until(|now| now.machine.blocked.is_none()).await;
    assert_eq!(s.choose(Choice::SecondCube).await, None);
    s.round(DuelPhase::Ready).await;

    s.clock(0, true).await;
    let now = s.duel(|d| d.sides[0].running_ms.is_some()).await;
    assert_eq!((now.sides[0].clock.as_str(), now.sides[1].running_ms), ("Touchscreen", None));
    s.collect(1000).await;
    s.clock(1, true).await;
    s.duel(|d| d.sides[1].running_ms.is_some()).await;
    s.collect(4000).await;
    for (side, ms) in [(1, 4000), (0, 5100)] {
        s.clock(side, false).await;
        let time = FromScreen::ByHand { number: 1 + u16::from(side), ms, ago_ms: 0, side: Some(side) };
        assert_eq!(s.ask(time.clone()).await, None);
        // Sent once more, it's still one time.
        assert_eq!(s.ask(time).await, None);
    }
    let done = s.round(DuelPhase::Done).await;
    assert_eq!((done.winner, done.sides.each_ref().map(|side| side.ms)), (Some(1), [Some(5100), Some(4000)]));
    assert!(!done.scramble.is_empty());
    s.duel(|d| d.sides[1].wins == 1 && d.sides[0].wins == 0).await;
    let sessions = m.store.times(0).unwrap().sessions;
    assert!(sessions.iter().any(|kept| kept.name == "Duels" && kept.solves == 2), "{sessions:?}");
    assert_eq!(s.ask(FromScreen::LeaveDuel).await, None);
    s.find(|m| (m == ToScreen::Duel(None)).then_some(())).await;
}
