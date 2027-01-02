use std::collections::HashSet;

use anyhow::{Context, Result};
use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use lorebay_auth::MCP_SURFACE;
use lorebay_config::{format_duration, format_size};
use lorebay_mcp::{McpTool, ToolOrigin};
use lorebay_types::{Bases, Parts, Released, Surface};
use serde_json::{Value, json};

use crate::agents::HookLimits;
use crate::capabilities;
use crate::skill::{self, SkillDocument, get_skill};
use crate::{AppState, HostExtension, HostRoute, ServerConfig};

pub(crate) const DISCOVERY_PATH: &str = "/v1/discovery";

pub(crate) fn build(
    parts: &Parts,
    routes: &[HostRoute],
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
    let extensions = parts.get::<Vec<HostExtension>>().unwrap_or_default();
    let tools = parts.get::<Vec<McpTool>>().unwrap_or_default();
    let released_tools = released_extension_tools(&tools, &released);
    let (released_extensions, standalone_tools) =
        partition_extensions(&extensions, &released_tools, &released);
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
        "limits":limits(parts)?,
        "extensions":released_extensions,
        "commands":commands,
        "help_email":config.help_email,
        "docs_url":config.docs_url_enabled(),
        "default_language":config.default_language,
    });
    let discovery = serde_json::to_vec(&answer)
        .map(Bytes::from)
        .context("could not serialize discovery")?;
    let skill = SkillDocument(skill::build(&answer, &standalone_tools));
    Ok((discovery, skill))
}

fn limits(parts: &Parts) -> Result<Value> {
    let auth = parts
        .get::<lorebay_auth::Settings>()
        .context("missing auth settings")?;
    let core = parts
        .get::<lorebay_core::Settings>()
        .context("missing core settings")?;
    let live = parts
        .get::<lorebay_live::Settings>()
        .context("missing live settings")?;
    let http = parts
        .get::<lorebay_http::HttpLimits>()
        .context("missing HTTP limits")?;
    let timers = parts
        .get::<lorebay_auth::AgentSignInTimers>()
        .context("missing agent timers")?;
    let hook = parts.get::<HookLimits>().context("missing hook limits")?;
    Ok(json!({
        "password_min_length": auth.password.min_length,
        "password_max_length": auth.password.max_length,
        "step": format_duration(auth.step),
        "claim_lease": format_duration(core.tasks.claim_lease),
        "undo": format_duration(core.requests.undo),
        "done_shown_for": format_duration(core.tasks.done_shown_for),
        "catch_up": format_duration(core.catch_up),
        "disconnect_unused_after": format_duration(timers.disconnect),
        "home_widgets": core.spaces.home_widgets,
        "home_pins": core.spaces.home_pins,
        "largest_file": format_size(core.files.largest_file),
        "largest_preview": format_size(core.files.largest_preview),
        "inline_upload": format_size(core.files.inline_upload),
        "part_size": format_size(core.files.part_size),
        "scanned_text": format_size(core.files.scanned_text as u64),
        "export_ready_for": format_duration(core.files.export_ready_for),
        "write_replay": format_duration(core.write_replay),
        "viewer_shown_for": format_duration(live.viewer_shown_for),
        "spaces_followed": live.spaces_followed,
        "request_timeout": format_duration(http.request_timeout),
        "hook": {
            "reminder_every": format_duration(hook.reminder_every),
            "pause_after_failure": format_duration(hook.pause_after_failure),
            "refresh_every": format_duration(hook.refresh_every),
        },
        "texts": text_limits(&core.texts),
    }))
}

fn text_limits(texts: &lorebay_core::TextSettings) -> Value {
    json!({
        "title": texts.title, "note": texts.note, "knowledge_entry": texts.knowledge_entry,
        "rules": texts.rules, "name": texts.name, "about": texts.about,
        "summary": texts.summary, "suggestion": texts.suggestion, "reason": texts.reason,
        "brief": texts.brief, "comment": texts.comment, "personal_context": texts.personal_context,
        "knowledge_path": texts.knowledge_path,
        "link": {"address": format_size(texts.link_address as u64), "detail": format_size(texts.link_detail as u64)},
        "passage": texts.passage, "unit": texts.unit, "search": texts.search,
        "cut": {"title": texts.cut_title, "label": texts.cut_label},
    })
}

fn released_extension_tools<'a>(tools: &'a [McpTool], released: &Released) -> Vec<&'a McpTool> {
    if !released.contains(MCP_SURFACE) {
        return Vec::new();
    }
    tools
        .iter()
        .filter(|tool| {
            tool.origin == ToolOrigin::HostExtension
                && tool
                    .surface
                    .is_none_or(|surface| released.contains(surface))
        })
        .collect()
}

fn partition_extensions<'a>(
    extensions: &[HostExtension],
    released_tools: &[&'a McpTool],
    released: &Released,
) -> (Vec<Value>, Vec<(&'a str, &'a str)>) {
    let mut matched = HashSet::new();
    let entries = extensions
        .iter()
        .filter(|ext| ext.surface.is_none_or(|surface| released.contains(surface)))
        .map(|ext| {
            matched.insert(ext.surface);
            let ext_tools: Vec<_> = released_tools
                .iter()
                .filter(|tool| tool.surface == ext.surface)
                .map(|tool| json!({"name": tool.name, "description": tool.description}))
                .collect();
            json!({
                "name": ext.name,
                "description": ext.description,
                "surface": ext.surface.map(|surface| surface.0),
                "tools": ext_tools,
                "commands": [],
            })
        })
        .collect();
    let standalone = released_tools
        .iter()
        .filter(|tool| !matched.contains(&tool.surface))
        .map(|tool| (tool.name.as_str(), tool.description.as_str()))
        .collect();
    (entries, standalone)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/discovery", get(get_discovery))
        .route("/skill", get(get_skill))
}

#[utoipa::path(get, path = "/v1/discovery", operation_id = "get_discovery", security(()), responses(
    (status = 200, description = "The server's bases, released surfaces, capabilities and limits", body = Object)
))]
pub(crate) async fn get_discovery(State(answer): State<Bytes>) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/json")], answer)
}
