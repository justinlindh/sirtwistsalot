//! Refuses requests that a browser sends on behalf of another website.

use axum::extract::Request;
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use twist_machine::problem::problem;

use crate::answer::Refusal;

pub async fn guard(request: Request, next: Next) -> Response {
    let reads = matches!(*request.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    let harmless = reads && !request.headers().contains_key(header::UPGRADE);
    // Over HTTP/2 the host is part of the address.
    let host = request.uri().authority().map(|a| a.as_str().to_string());
    if harmless || is_own_page(request.headers(), host.as_deref()) {
        return next.run(request).await;
    }
    tracing::warn!("refused a request from {:?}", request.headers().get(header::ORIGIN));
    Refusal::from(problem(
        "wrong_origin",
        "Another website tried to use the machine, so nothing was done.",
        "Open the machine's own page and try there.",
    ))
    .into_response()
}

/// Browsers always name the origin of such requests. Programs without one aren't browsers.
fn is_own_page(headers: &HeaderMap, authority: Option<&str>) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else { return true };
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok()).or(authority);
    let (Ok(origin), Some(host)) = (origin.to_str(), host) else { return false };
    let Some((scheme, site)) = origin.split_once("://") else { return false };
    let default_port = match scheme {
        "http" => ":80",
        "https" => ":443",
        _ => return false,
    };
    let bare = |s: &str| s.strip_suffix(default_port).unwrap_or(s).to_ascii_lowercase();
    bare(site) == bare(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(origin: Option<&str>, host: &str) -> bool {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, host.parse().unwrap());
        if let Some(o) = origin {
            headers.insert(header::ORIGIN, o.parse().unwrap());
        }
        is_own_page(&headers, None)
    }

    #[test]
    fn only_the_same_host_and_port_count() {
        assert!(own(None, "sirtwist.local"));
        assert!(own(Some("http://sirtwist.local"), "sirtwist.local"));
        assert!(own(Some("http://sirtwist.local"), "sirtwist.local:80"));
        assert!(own(Some("http://SirTwist.local"), "sirtwist.local"));
        assert!(own(Some("http://127.0.0.1:8080"), "127.0.0.1:8080"));
        assert!(!own(Some("http://127.0.0.1:5173"), "127.0.0.1:8080"));
        assert!(!own(Some("https://evil.example"), "sirtwist.local"));
        assert!(!own(Some("http://sirtwist.local.evil.example"), "sirtwist.local"));
        assert!(!own(Some("null"), "sirtwist.local"));
    }
}
