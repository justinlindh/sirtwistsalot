//! Stands in for the network with a mock machine. Its solves are made up, and their turns are real.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use super::Lists;
use super::updates::Source;
use crate::store::famous::Fetched;

const MADE_UP: &str = include_str!("made_up.json");
/// How many of them are there from the beginning. The others come one by one.
const FIRST: usize = 12;

/// The program's own list, and so many of those that are made up. `None` if there aren't that many.
fn with_made_up(count: usize) -> serde_json::Result<Option<String>> {
    let made_up: Vec<Value> = serde_json::from_str(MADE_UP)?;
    let Some(made_up) = made_up.get(..count) else { return Ok(None) };
    let mut file: Value = serde_json::from_str(twist_famous::BUILT_IN)?;
    if let Some(solves) = file["solves"].as_array_mut() {
        solves.extend_from_slice(made_up);
    }
    Ok(Some(file.to_string()))
}

pub fn lists() -> Lists {
    let built_in = with_made_up(FIRST).ok().flatten().unwrap_or_default();
    Lists { built_in: built_in.into(), source: Some(Arc::new(StandIn)) }
}

/// Has one more solve each time somebody asks, until there are no more.
struct StandIn;

#[async_trait]
impl Source for StandIn {
    async fn newest(&self, known: Option<&str>) -> anyhow::Result<Option<Fetched>> {
        let count = known.and_then(|k| k.parse().ok()).unwrap_or(FIRST) + 1;
        Ok(with_made_up(count)?.map(|text| Fetched { text, etag: Some(count.to_string()) }))
    }
}
