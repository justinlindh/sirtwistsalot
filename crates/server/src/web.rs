//! The web page's files, built into the program.

use axum::http::{StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use rust_embed::RustEmbed;

use crate::answer::Refusal;

/// Release builds hold the files themselves. Development builds read them from the folder, so a
/// newly built page shows without building the program again.
#[derive(RustEmbed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Files;

const NOT_BUILT: &str = "<!DOCTYPE html>
<html lang=\"en\"><meta charset=\"utf-8\"><title>Sir Twists-a-Lot</title>
<body style=\"font: 18px sans-serif; max-width: 36em; margin: 3em auto; padding: 0 1em\">
<h1>The web page isn't built yet</h1>
<p>The program itself is running. To build its page, run this in the project folder, then start the
program again:</p>
<pre>cd web &amp;&amp; npm ci &amp;&amp; npm run build</pre>
</body></html>";

pub async fn page(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path == "api" || path.starts_with("api/") {
        return Refusal::not_found("address").into_response();
    }
    if let Some(file) = Files::get(path) {
        // The names of these change with their content.
        let keep =
            if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
        let kind = file.metadata.mimetype().to_string();
        return ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, keep.into())], file.data)
            .into_response();
    }
    if path.rsplit('/').next().is_some_and(|name| name.contains('.')) {
        return StatusCode::NOT_FOUND.into_response();
    }
    // Addresses such as /history belong to the page, which finds its own way.
    match Files::get("index.html") {
        Some(index) => ([(header::CACHE_CONTROL, "no-cache")], Html(index.data)).into_response(),
        None => Html(NOT_BUILT).into_response(),
    }
}
