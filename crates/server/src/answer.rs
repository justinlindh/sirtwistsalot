//! Turns problems into answers with a fitting status code, and requests into values. Whatever goes
//! wrong, the body is a [`Problem`].

use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;
use twist_api::Problem;
use twist_machine::problem::{internal, problem, storage};
use twist_machine::store::StoreError;

#[derive(Debug, Serialize)]
pub struct Refusal {
    #[serde(flatten)]
    problem: Problem,
    /// For typed turns: how many characters come before the mistake.
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<usize>,
}

pub type Answer<T> = Result<T, Refusal>;

impl Refusal {
    pub fn at(problem: Problem, at: Option<usize>) -> Self {
        Refusal { problem, at }
    }

    pub fn not_found(what: &str) -> Self {
        problem("not_found", format!("There is no such {what}."), "Reload the page.").into()
    }
}

impl From<Problem> for Refusal {
    fn from(problem: Problem) -> Self {
        Refusal { problem, at: None }
    }
}

impl From<StoreError> for Refusal {
    fn from(e: StoreError) -> Self {
        tracing::error!("the database failed: {e}");
        storage().into()
    }
}

fn status(code: &str) -> StatusCode {
    match code {
        "bad_request" => StatusCode::BAD_REQUEST,
        "wrong_origin" => StatusCode::FORBIDDEN,
        "not_found" => StatusCode::NOT_FOUND,
        "method_not_allowed" => StatusCode::METHOD_NOT_ALLOWED,
        "too_large" => StatusCode::PAYLOAD_TOO_LARGE,
        "invalid_setting" | "invalid_wifi" | "bad_notation" | "bad_cube" | "impossible_cube" | "no_turns" | "too_long"
        | "bad_solve" => StatusCode::UNPROCESSABLE_ENTITY,
        "link_down" | "camera_missing" | "camera_timeout" => StatusCode::SERVICE_UNAVAILABLE,
        "storage" | "internal" | "order_failed" => StatusCode::INTERNAL_SERVER_ERROR,
        // Everything else is about the present state of the machine.
        _ => StatusCode::CONFLICT,
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        (status(&self.problem.code), Json(self)).into_response()
    }
}

fn unreadable(why: impl std::fmt::Display) -> Refusal {
    tracing::debug!("unreadable request: {why}");
    problem("bad_request", "The page sent something this program doesn't understand.", "Reload the page.")
        .into()
}

/// A JSON body.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = Refusal;

    async fn from_request(request: Request, state: &S) -> Answer<Self> {
        let bytes = Bytes::from_request(request, state).await.map_err(|e| {
            if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                return problem("too_large", "That is too big.", "Choose a smaller file.").into();
            }
            unreadable(e)
        })?;
        // Not the parser's own words, which may repeat a password.
        serde_json::from_slice(&bytes)
            .map(Body)
            .map_err(|e| unreadable(format!("{:?} error in column {}", e.classify(), e.column())))
    }
}

/// Values from the address.
pub struct At<T>(pub T);

impl<T: DeserializeOwned + Send, S: Send + Sync> FromRequestParts<S> for At<T> {
    type Rejection = Refusal;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Answer<Self> {
        Path::from_request_parts(parts, state)
            .await
            .map(|Path(v)| At(v))
            .map_err(|_| Refusal::not_found("page"))
    }
}

/// Values after the question mark.
pub struct Asked<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for Asked<T> {
    type Rejection = Refusal;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Answer<Self> {
        Query::from_request_parts(parts, state).await.map(|Query(v)| Asked(v)).map_err(unreadable)
    }
}

/// Runs something that blocks, such as a question to the database.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Answer<T> {
    tokio::task::spawn_blocking(work).await.map_err(|_| internal().into())
}
