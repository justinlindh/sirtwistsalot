//! The cases to practice, and which ones were chosen last.

use std::sync::Arc;

use axum::Router;
use axum::extract::State as Shared;
use axum::response::Json;
use axum::routing::{get, put};
use twist_api::{Practice, PracticeCase, PracticeChoice, PracticeSet};

use crate::App;
use crate::answer::{Answer, Body, blocking};

pub fn routes() -> Router<Arc<App>> {
    Router::new().route("/practice", get(practice)).route("/practice/choice", put(choose))
}

fn cases(set: PracticeSet) -> Vec<PracticeCase> {
    let to_api =
        |case: twist_practice::Case| PracticeCase { id: case.id.into(), cube: case.cube.to_string() };
    twist_practice::cases(set).into_iter().map(to_api).collect()
}

async fn practice(Shared(app): Shared<Arc<App>>) -> Answer<Json<Practice>> {
    let all = blocking(move || Practice {
        pll: cases(PracticeSet::Pll),
        oll: cases(PracticeSet::Oll),
        f2l: cases(PracticeSet::F2l),
        choice: app.store.practice_choice(),
    });
    Ok(Json(all.await?))
}

/// Answers with the choice as it was kept.
async fn choose(
    Shared(app): Shared<Arc<App>>,
    Body(mut choice): Body<PracticeChoice>,
) -> Answer<Json<PracticeChoice>> {
    let kept = blocking(move || {
        twist_practice::only_known(&mut choice);
        app.store.save_practice_choice(&choice).map(|()| choice)
    });
    Ok(Json(kept.await??))
}
