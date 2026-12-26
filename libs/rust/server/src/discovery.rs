use anyhow::{Context, Result};
use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use lorebay_mcp::McpTool;
use lorebay_types::{Bases, Parts, Released, Surface};
use serde_json::json;

use crate::capabilities;
use crate::skill::{self, SkillDocument, get_skill};
use crate::{AppState, HostExtension, HostRoute, ServerConfig};

pub(crate) const DISCOVERY_PATH: &str = "/v1/discovery";

pub(crate) fn build(
    parts: &Parts,
    routes: &[HostRoute],
    extensions: &[HostExtension],
    surfaces: &[Surface],
    edition: &str,
    config: &ServerConfig,
) -> Result<(Bytes, SkillDocument)> {
    let bases = parts.get::<Bases>().context("missing Bases")?;
    let released = parts.get::<Released>().context("missing Released")?;
    let commands =
        if released.contains(Surface("web_api")) && released.contains(Surface("server_settings")) {
            vec![json!({"group":"server", "verb":"setup-link", "surface":"server_settings"})]
        } else {
            Vec::new()
        };
    let released_extensions: Vec<_> = extensions
        .iter()
        .filter(|ext| ext.surface.is_none_or(|surface| released.contains(surface)))
        .map(|ext| {
            json!({
                "name": ext.name,
                "description": ext.description,
                "surface": ext.surface.map(|surface| surface.0),
                "tools": [],
                "commands": [],
            })
        })
        .collect();
    let answer = json!({
        "edition":edition,
        "bases":{
            "web":bases.web.as_str().trim_end_matches('/'),
            "api":bases.api.as_str().trim_end_matches('/'),
            "mcp":bases.mcp.as_str().trim_end_matches('/'),
            "previews":bases.previews.as_ref().map(|base| base.as_str().trim_end_matches('/')),
        },
        "surfaces":surfaces.iter().map(|surface| surface.0).collect::<Vec<_>>(),
        "capabilities":capabilities::read(parts, routes, &released)?,
        "extensions":released_extensions,
        "commands":commands,
        "help_email":config.help_email,
        "default_language":config.default_language,
    });
    let discovery = serde_json::to_vec(&answer)
        .map(Bytes::from)
        .context("could not serialize discovery")?;
    let tools = parts.get::<Vec<McpTool>>().unwrap_or_default();
    let skill = SkillDocument(skill::build(&answer, &tools, &released));
    Ok((discovery, skill))
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/discovery", get(get_discovery))
        .route("/skill", get(get_skill))
}

#[utoipa::path(get, path = "/v1/discovery", operation_id = "get_discovery", security(()), responses(
    (status = 200, description = "The server's bases, released surfaces and capabilities", body = Object)
))]
pub(crate) async fn get_discovery(State(answer): State<Bytes>) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/json")], answer)
}
