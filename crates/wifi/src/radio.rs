//! What the real Wi-Fi and the mock have in common.

use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

use async_trait::async_trait;
use rand::Rng;
pub use twist_api::WifiLock;

/// Keeps itself out of the log.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(pub String);

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(a password)")
    }
}

impl Password {
    /// One that is easy to type: ten letters and digits, without those that look alike.
    pub fn random() -> Self {
        const LETTERS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
        let mut rng = rand::rng();
        Password((0..10).map(|_| char::from(LETTERS[rng.random_range(0..LETTERS.len())])).collect())
    }
}

/// A network that somebody wants the machine to join.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wish {
    pub name: String,
    /// `None` for one without a password, and for one that is known.
    pub password: Option<Password>,
    /// It doesn't tell its name.
    pub hidden: bool,
}

/// One transmitter. A network may have several of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heard {
    pub name: String,
    /// 0 to 100.
    pub strength: u8,
    pub lock: WifiLock,
}

/// What the radio is doing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Link {
    /// There is no radio.
    Missing,
    #[default]
    Nothing,
    Joining(String),
    /// It has an address there.
    Joined(String),
    Own,
}

#[derive(Clone, Debug, Default)]
pub struct Look {
    pub link: Link,
    /// A network cable has given the machine an address.
    pub cable: bool,
    pub ip: Option<IpAddr>,
    /// Empty while the machine's own network is open.
    pub heard: Vec<Heard>,
    /// The saved networks, the one that was chosen last at the front.
    pub known: Vec<String>,
    /// Devices in the machine's own network.
    pub guests: usize,
    /// The machine's own network was chosen, and comes before all others.
    pub own_chosen: bool,
}

/// The network that the machine opens itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    pub name: String,
    pub password: Password,
    /// The machine's address in it. `None` in the mock, whose network nobody can join.
    pub ip: Option<IpAddr>,
}

impl Own {
    /// The text of a QR code that lets a phone join.
    pub fn joining_code(&self) -> String {
        let escaped = |text: &str| {
            let mut out = String::new();
            for c in text.chars() {
                if matches!(c, '\\' | ';' | ',' | ':' | '"') {
                    out.push('\\');
                }
                out.push(c);
            }
            out
        };
        format!("WIFI:T:WPA;S:{};P:{};;", escaped(&self.name), escaped(&self.password.0))
    }
}

#[derive(Clone, Copy, Debug, thiserror::Error, PartialEq, Eq)]
pub enum JoinError {
    #[error("wrong password")]
    WrongPassword,
    #[error("out of reach")]
    OutOfReach,
    #[error("no address")]
    NoAddress,
    /// For some other reason, or for one that the radio doesn't tell.
    #[error("not let in")]
    Refused,
}

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
pub struct RadioError(pub String);

/// Every method may be given up at any point. [`Radio::look`] then tells what has become of it.
#[async_trait]
pub trait Radio: Send + Sync {
    async fn look(&self) -> Result<Look, RadioError>;

    /// Listens for networks, and returns when the next look tells what was heard.
    async fn search(&self) -> Result<(), RadioError>;

    /// Leaves the present network and tries this one, for no longer than `limit`. A power cut forgets it,
    /// unless it was saved before.
    async fn join(&self, wish: &Wish, limit: Duration) -> Result<(), JoinError>;

    /// Saves the network that was just joined, in place of others of its name, and puts it before all
    /// others. It's on the memory card when this returns. A power cut leaves the old or the new.
    async fn keep(&self) -> Result<(), RadioError>;

    /// Removes a network that was tried but not saved.
    async fn discard(&self) -> Result<(), RadioError>;

    async fn forget(&self, name: &str) -> Result<(), RadioError>;

    /// The machine's own network. Its password is made and saved the first time, and stays the same.
    async fn own(&self) -> Result<Own, RadioError>;

    /// Puts the machine's own network before all others, or behind them. It's on the memory card when this
    /// returns.
    async fn choose_own(&self, chosen: bool) -> Result<(), RadioError>;

    /// Opens the machine's own network.
    async fn open(&self) -> Result<Own, RadioError>;

    async fn close(&self) -> Result<(), RadioError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_understand_the_joining_code() {
        let own = |name: &str, password: &str| Own {
            name: name.into(),
            password: Password(password.into()),
            ip: None,
        };
        assert_eq!(own("Sir Twists-a-Lot", "abc").joining_code(), "WIFI:T:WPA;S:Sir Twists-a-Lot;P:abc;;");
        assert_eq!(own("a;b", r#"c:\"d,"#).joining_code(), r#"WIFI:T:WPA;S:a\;b;P:c\:\\\"d\,;;"#);
    }

    #[test]
    fn passwords_stay_out_of_the_log() {
        let password = Password::random();
        assert_eq!(password.0.len(), 10);
        assert_ne!(password, Password::random());
        let wish = Wish { name: "Shop".into(), password: Some(password.clone()), hidden: false };
        let own = Own { name: "x".into(), password: password.clone(), ip: None };
        assert!(!format!("{wish:?} {own:?}").contains(&password.0));
    }
}
