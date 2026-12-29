//! Fetches the newest list of famous solves, about once a day.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use async_trait::async_trait;
use rand::Rng;
use reqwest::header::{ETAG, IF_NONE_MATCH};
use reqwest::redirect::Policy;
use reqwest::{Client, ClientBuilder, StatusCode};

use super::{Famous, Lists, mock};
use crate::store::famous::Fetched;

/// The only address that the program ever asks by itself.
const ADDRESS: &str = "https://raw.githubusercontent.com/justinlindh/sirtwistsalot/main/famous/solves.json";
const LARGEST: usize = 512 * 1024;
const SLOWEST: Duration = Duration::from_secs(30);
const LONGEST_ETAG: usize = 200;

/// After a start, this long passes at least. The machine has better things to do then, and the network may
/// still be coming up.
const FIRST: Duration = Duration::from_secs(30);
/// Machines that are switched on at the same time don't all ask at once.
const AFTER_START: Duration = Duration::from_secs(5 * 60);
const SPREAD: Duration = Duration::from_secs(2 * 3600);
const AFTER_FAILURE: Duration = Duration::from_secs(3600);

/// Who may be asked for newer lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Updates {
    /// The address above.
    On,
    /// Something that stands in for it, with solves that are made up.
    StandIn,
    Off,
}

impl Updates {
    /// Reads the setting. By itself, a mock asks nobody, since it may be on somebody's own computer. A word
    /// that makes no sense means off, because whoever wrote it wanted something else than usual.
    pub fn read(word: &str, mock: bool) -> Updates {
        match word.trim().to_ascii_lowercase().as_str() {
            "auto" if mock => Updates::StandIn,
            "auto" | "on" | "yes" | "true" | "1" => Updates::On,
            _ => Updates::Off,
        }
    }

    pub fn lists(self) -> Lists {
        match self {
            Updates::On => {
                let web =
                    Web::new().inspect_err(|e| tracing::warn!("nobody can be asked for new solves: {e}"));
                Lists { source: web.ok().map(|web| Arc::new(web) as Arc<dyn Source>), ..Lists::built_in() }
            }
            Updates::StandIn => mock::lists(),
            Updates::Off => Lists::built_in(),
        }
    }
}

/// Knows of newer lists.
#[async_trait]
pub trait Source: Send + Sync {
    /// `known` is what came with the last list. `None` if there is nothing newer.
    async fn newest(&self, known: Option<&str>) -> anyhow::Result<Option<Fetched>>;
}

pub struct Web {
    client: Client,
    address: String,
}

impl Web {
    pub fn new() -> reqwest::Result<Web> {
        Ok(Web { client: Web::client().https_only(true).build()?, address: ADDRESS.into() })
    }

    /// Says nothing about the machine but the program's name and version.
    fn client() -> ClientBuilder {
        Client::builder()
            .user_agent(concat!("sirtwist/", env!("CARGO_PKG_VERSION")))
            .redirect(Policy::none())
            .timeout(SLOWEST)
    }
}

#[async_trait]
impl Source for Web {
    async fn newest(&self, known: Option<&str>) -> anyhow::Result<Option<Fetched>> {
        let mut request = self.client.get(&self.address);
        if let Some(etag) = known {
            request = request.header(IF_NONE_MATCH, etag);
        }
        let mut answer = request.send().await?;
        match answer.status() {
            StatusCode::NOT_MODIFIED => return Ok(None),
            StatusCode::OK => {}
            other => bail!("the answer was {other}"),
        }
        let etag = answer.headers().get(ETAG).and_then(|e| e.to_str().ok());
        let etag = etag.filter(|e| e.len() <= LONGEST_ETAG).map(String::from);
        let mut bytes = Vec::new();
        while let Some(more) = answer.chunk().await? {
            if bytes.len() + more.len() > LARGEST {
                bail!("the list is larger than {LARGEST} bytes");
            }
            bytes.extend_from_slice(&more);
        }
        let text = String::from_utf8(bytes).context("the list isn't text")?;
        Ok(Some(Fetched { text, etag }))
    }
}

fn up_to(longest: Duration) -> Duration {
    rand::rng().random_range(Duration::ZERO..longest)
}

/// Goes on for as long as the program runs.
pub async fn follow(famous: Arc<Famous>) {
    let mut wait = FIRST + up_to(AFTER_START);
    loop {
        match famous.due_in_ms() {
            Ok(0) => {}
            Err(_) => wait = wait.max(AFTER_FAILURE),
            Ok(ms) => wait = wait.max(Duration::from_millis(ms as u64) + up_to(SPREAD)),
        }
        tokio::time::sleep(wait).await;
        wait = match famous.look_for_news().await {
            Ok(_) => FIRST,
            Err(e) => {
                // Most machines without a network never get one.
                tracing::debug!("looking for new famous solves failed: {e:#}");
                AFTER_FAILURE + up_to(AFTER_FAILURE)
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use axum::extract::State;
    use axum::http::HeaderMap;
    use axum::response::{IntoResponse, Response};

    use super::*;

    /// A server on this computer. Each path shows something else.
    #[derive(Clone, Default)]
    struct Server(Arc<Mutex<Vec<HeaderMap>>>);

    impl Server {
        async fn answer(State(this): State<Server>, uri: axum::http::Uri, headers: HeaderMap) -> Response {
            let known = headers.get(IF_NONE_MATCH).is_some_and(|e| e == "\"one\"");
            this.0.lock().unwrap().push(headers);
            match uri.path() {
                "/list" if known => StatusCode::NOT_MODIFIED.into_response(),
                "/list" => ([(ETAG, "\"one\"")], "a list").into_response(),
                "/moved" => (StatusCode::FOUND, [("location", "/list")]).into_response(),
                "/large" => vec![b'a'; LARGEST + 1].into_response(),
                "/largest" => vec![b'a'; LARGEST].into_response(),
                "/binary" => vec![0xff, 0xfe].into_response(),
                "/silent" => std::future::pending().await,
                _ => StatusCode::NOT_FOUND.into_response(),
            }
        }

        async fn start() -> (Server, String) {
            let server = Server::default();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = format!("http://{}", listener.local_addr().unwrap());
            let router = axum::Router::new().fallback(Server::answer).with_state(server.clone());
            tokio::spawn(async move { axum::serve(listener, router).await });
            (server, address)
        }
    }

    fn web(address: String) -> Web {
        Web { client: Web::client().build().unwrap(), address }
    }

    #[tokio::test]
    async fn fetches_a_list_only_once() {
        let (server, address) = Server::start().await;
        let web = web(format!("{address}/list"));
        let first = web.newest(None).await.unwrap().unwrap();
        assert_eq!((first.text.as_str(), first.etag.as_deref()), ("a list", Some("\"one\"")));
        assert_eq!(web.newest(first.etag.as_deref()).await.unwrap(), None);
        // It tells nothing else.
        let headers = server.0.lock().unwrap();
        let mut names: Vec<_> = headers[1].keys().map(|k| k.as_str()).collect();
        names.sort();
        assert_eq!(names, ["accept", "host", "if-none-match", "user-agent"]);
        assert_eq!(headers[1]["user-agent"], format!("sirtwist/{}", env!("CARGO_PKG_VERSION")));
    }

    #[tokio::test]
    async fn anything_odd_is_an_error() {
        let (_server, address) = Server::start().await;
        for path in ["nothing", "moved", "large", "binary"] {
            assert!(web(format!("{address}/{path}")).newest(None).await.is_err(), "{path}");
        }
        let largest = web(format!("{address}/largest")).newest(None).await.unwrap().unwrap();
        assert_eq!((largest.text.len(), largest.etag), (LARGEST, None));
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_server_isnt_waited_for() {
        let (_server, address) = Server::start().await;
        assert!(web(format!("{address}/silent")).newest(None).await.is_err());
    }

    #[tokio::test]
    async fn the_real_one_only_goes_over_https() {
        assert!(ADDRESS.starts_with("https://"));
        let (server, address) = Server::start().await;
        let plain = Web { address: format!("{address}/list"), ..Web::new().unwrap() };
        assert!(plain.newest(None).await.is_err());
        assert!(server.0.lock().unwrap().is_empty());
    }

    #[test]
    fn a_mock_asks_nobody_unless_told_to() {
        for (word, real, mock) in [
            ("auto", Updates::On, Updates::StandIn),
            ("on", Updates::On, Updates::On),
            ("off", Updates::Off, Updates::Off),
            (" ON ", Updates::On, Updates::On),
            ("no", Updates::Off, Updates::Off),
            ("", Updates::Off, Updates::Off),
        ] {
            assert_eq!((Updates::read(word, false), Updates::read(word, true)), (real, mock), "{word:?}");
        }
        assert!(Updates::Off.lists().source.is_none());
    }
}
