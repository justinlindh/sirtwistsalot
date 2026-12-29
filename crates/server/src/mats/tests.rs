use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use tokio::time::timeout;
use twist_api::{MockMatAction, MockMatKind};
use twist_machine::wall_clock;
use twist_mats::{Frame, Sign};
use twist_sim::mat::MockMat;

use super::serial::SerialMat;
use super::*;

/// Everything that was kept, by jack.
#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<(u8, u32)>>>);

impl Kept {
    fn keep(&self) -> Keep {
        let kept = self.0.clone();
        Arc::new(move |solve| kept.lock().unwrap().push((solve.jack, solve.ms)))
    }

    fn all(&self) -> Vec<(u8, u32)> {
        self.0.lock().unwrap().clone()
    }
}

async fn ms(ms: u64) {
    sleep(Duration::from_millis(ms)).await;
}

/// A solve that takes this long, from the reset until its time is known. Gives what the display shows.
async fn solve(mat: &MockMat, takes: u64) -> u32 {
    mat.act(&MockMatAction::Reset);
    ms(300).await;
    mat.act(&MockMatAction::Touch { hands: [true; 2] });
    ms(1000).await;
    mat.act(&MockMatAction::Touch { hands: [false; 2] });
    ms(takes).await;
    mat.act(&MockMatAction::Touch { hands: [true; 2] });
    ms(200).await;
    mat.act(&MockMatAction::Touch { hands: [false; 2] });
    // Long enough for a few frames to arrive whole.
    ms(1500).await;
    mat.look().ms
}

const KINDS: [MockMatKind; 3] = [MockMatKind::Full, MockMatKind::StartStop, MockMatKind::TimeOnly];

#[tokio::test(start_paused = true)]
async fn every_time_of_the_mock_mat_is_kept_once() {
    let (mat, kept) = (MockMat::new(), Kept::default());
    let mats = start(vec![mat.clone()], kept.keep(), wall_clock());
    mat.act(&MockMatAction::Plug { plugged: true });
    let mut shown = Vec::new();
    for noisy in [false, true] {
        mat.act(&MockMatAction::Noise { on: noisy });
        for to in KINDS {
            for thousandths in [true, false] {
                mat.act(&MockMatAction::Swap { to, thousandths });
                for i in 0..10 {
                    shown.push((1, solve(&mat, 1500 + 777 * i).await));
                }
                // The last time stands there for long.
                ms(20_000).await;
                let last = shown.last().unwrap().1;
                let stands = twist_api::Mat { jack: 1, phase: MatPhase::Stopped, ms: last, thousandths };
                assert_eq!(*mats.borrow(), [stands]);
            }
        }
    }
    assert_eq!(kept.all(), shown);
}

#[tokio::test(start_paused = true)]
async fn a_mat_comes_and_goes_with_its_plug() {
    let (mat, kept) = (MockMat::new(), Kept::default());
    let mats = start(vec![mat.clone()], kept.keep(), wall_clock());
    ms(5000).await;
    assert_eq!(*mats.borrow(), []);
    for i in 1..=3 {
        mat.act(&MockMatAction::Plug { plugged: true });
        ms(500).await;
        assert_eq!(mats.borrow().len(), 1);
        // The time from before still stands there, and doesn't count again.
        assert_eq!(kept.all().len(), i - 1);
        solve(&mat, 3000).await;
        assert_eq!(kept.all().len(), i);
        mat.act(&MockMatAction::Plug { plugged: false });
        ms(1500).await;
        assert_eq!(*mats.borrow(), []);
    }
}

#[tokio::test(start_paused = true)]
async fn two_mats_run_side_by_side() {
    let (left, right, kept) = (MockMat::new(), MockMat::new(), Kept::default());
    let mats = start(vec![left.clone(), right.clone()], kept.keep(), wall_clock());
    right.act(&MockMatAction::Plug { plugged: true });
    ms(500).await;
    assert_eq!(mats.borrow().iter().map(|m| m.jack).collect::<Vec<_>>(), [2]);
    left.act(&MockMatAction::Plug { plugged: true });
    let (a, b) = tokio::join!(solve(&left, 9000), solve(&right, 5000));
    assert_eq!(kept.all(), [(2, b), (1, a)]);
    assert_eq!(mats.borrow().iter().map(|m| m.jack).collect::<Vec<_>>(), [1, 2]);
}

/// The far end of a pretend serial port, and the path of the near one.
fn pretend() -> (File, PathBuf) {
    let far = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC).unwrap();
    grantpt(&far).unwrap();
    unlockpt(&far).unwrap();
    let path = ptsname(&far, Vec::new()).unwrap().into_string().unwrap();
    (File::from(far), path.into())
}

#[tokio::test]
async fn a_serial_port_may_come_late_and_be_pulled_out_and_come_back() {
    let folder = tempfile::tempdir().unwrap();
    let link = folder.path().join("port");
    let mut mats = start(vec![Arc::new(SerialMat::new(&link))], Kept::default().keep(), wall_clock());
    ms(50).await;
    for time in [1230, 4560] {
        let (mut far, path) = pretend();
        std::os::unix::fs::symlink(path, &link).unwrap();
        let sending = tokio::spawn(async move {
            loop {
                far.write_all(&Frame { sign: Sign::Stopped, ms: time, thousandths: true }.bytes()).unwrap();
                ms(50).await;
            }
        });
        let shows = mats.wait_for(|m| m.iter().any(|m| m.ms == time));
        timeout(Duration::from_secs(10), shows).await.expect("the mat is seen").unwrap();
        std::fs::remove_file(&link).unwrap();
        sending.abort();
        let gone = mats.wait_for(|m| m.is_empty());
        timeout(Duration::from_secs(10), gone).await.expect("the mat is gone").unwrap();
    }
}
