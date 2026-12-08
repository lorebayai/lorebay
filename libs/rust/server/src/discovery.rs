use anyhow::{Context, Result};
use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use lorebay_types::{Bases, Parts, Released, Surface};
use serde_json::json;

use crate::capabilities;
use crate::{AppState, HostRoute};

pub(crate) const DISCOVERY_PATH: &str = "/v1/discovery";

pub(crate) fn build(parts: &Parts, routes: &[HostRoute], surfaces: &[Surface]) -> Result<Bytes> {
    let bases = parts.get::<Bases>().context("missing Bases")?;
    let released = parts.get::<Released>().context("missing Released")?;
    let answer = json!({
        "edition":EDITION,
        "bases":{
            "web":bases.web.as_str().trim_end_matches('/'),
            "api":bases.api.as_str().trim_end_matches('/'),
            "mcp":bases.mcp.as_str().trim_end_matches('/'),
            "previews":bases.previews.as_ref().map(|base| base.as_str().trim_end_matches('/')),
        },
        "surfaces":surfaces.iter().map(|surface| surface.0).collect::<Vec<_>>(),
        "capabilities":capabilities::read(parts, routes, &released)?,
        "extensions":[],
        "commands":[],
    });
    serde_json::to_vec(&answer)
        .map(Bytes::from)
        .context("could not serialize discovery")
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/discovery", get(get_discovery))
}

const EDITION: &str = "self-hosted";

async fn get_discovery(State(answer): State<Bytes>) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/json")], answer)
}
