use rmcp::model::JsonObject;
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result};
use axum::Json;
use axum::extract::Request;
use axum::http::{StatusCode, header, request::Parts};
use axum::response::{IntoResponse, Response};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, CustomRequest,
    CustomResult, ErrorCode, Implementation, ListResourcesResult, ListToolsResult,
    PaginatedRequestParams, ProtocolVersion, ReadResourceRequestParams, ReadResourceResponse,
    ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde::Serialize;
use serde_json::{Value, to_value};
use typed_builder::TypedBuilder;
use url::Url;

use lorebay_core::{
    Caller, FileStreams, KNOWLEDGE_FIELDS_MAX_JSON_BYTES, KNOWLEDGE_NAME_MAX_CHARACTERS,
    LibraryState, TenantKind, request_arrivals,
};
use lorebay_http::IdempotencyKey;
use lorebay_problem::InvalidField;
use lorebay_types::Released;

use arguments::Arguments;
use error::{ToolError, timeout_notice_response, timeout_response};
use registry::{RegisteredTool, ToolHandler, ToolRegistry};

pub use address::verify_call;
pub use mcp_tool::*;
pub use routes::*;
pub use state::*;

const MCP_ENVELOPE_MAX_BYTES: usize = 4096;
const MCP_REQUEST_BODY_MAX_BYTES: usize =
    KNOWLEDGE_FIELDS_MAX_JSON_BYTES + KNOWLEDGE_NAME_MAX_CHARACTERS * 12 + MCP_ENVELOPE_MAX_BYTES;
const MAX_UNKNOWN_CREATE_FIELDS: usize = 16;
const MAX_UNKNOWN_FIELD_NAME_BYTES: usize = 64;
const UNKNOWN_FIELD_ELLIPSIS: &str = "...";
const PROTOCOL_VERSION_HEADER: &str = "mcp-protocol-version";
const SUPPORTED_VERSIONS: &[ProtocolVersion] = &[
    ProtocolVersion::V_2025_03_26,
    ProtocolVersion::V_2025_06_18,
    ProtocolVersion::V_2025_11_25,
    ProtocolVersion::V_2026_07_28,
];

#[derive(Clone, Debug)]
struct McpServer {
    state: LibraryState,
    streams: FileStreams,
    request_card: Arc<str>,
    tools: Arc<ToolRegistry>,
    released: Released,
}

impl ServerHandler for McpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_resources()
                .enable_tools()
                .build(),
        )
        .with_protocol_version(ProtocolVersion::V_2026_07_28)
        .with_server_info(Implementation::new(
            self.state.settings().server_name.clone(),
            self.state.settings().server_version.clone(),
        ))
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(SUPPORTED_VERSIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(
            self.tools.listed(&self.released),
        ))
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(request_card::list())
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        request_card::read(&request.uri, &self.request_card).map(Into::into)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let tool = self
            .tools
            .find(&request.name)
            .ok_or_else(|| ErrorData::invalid_params("Unknown tool", None))?;
        let mut caller = context
            .extensions
            .get::<Parts>()
            .and_then(|parts| parts.extensions.get::<Caller>())
            .cloned()
            .ok_or_else(|| ErrorData::internal_error("Request context unavailable", None))?;
        if let Some(surface) = tool.surface()
            && !self.released.contains(surface)
        {
            return Ok(ToolError::feature_unsupported(surface).into_result().into());
        }
        let result = match self.run(tool, &mut caller, request).await {
            Ok(result) => result,
            Err(error) => {
                let timed_out = error.is_timeout();
                if timed_out
                    && let Some(timeout) = context
                        .extensions
                        .get::<Parts>()
                        .and_then(|parts| parts.extensions.get::<PoolTimeout>())
                {
                    if let Some(n) = error.timeout_notice() {
                        *timeout.1.lock().unwrap_or_else(PoisonError::into_inner) =
                            Some(n.to_owned());
                    }
                    timeout.0.store(true, Ordering::Relaxed);
                }
                if timed_out {
                    return Ok(error.into_result().into());
                }
                error.into_result()
            }
        };
        let result = if caller.agent.is_some()
            && !matches!(
                tool.definition.name.as_ref(),
                "join_space" | "get_session_start"
            ) {
            self.with_arrivals(&caller, result).await?
        } else {
            result
        };
        Ok(result.into())
    }

    async fn on_custom_request(
        &self,
        request: CustomRequest,
        context: RequestContext<RoleServer>,
    ) -> Result<CustomResult, ErrorData> {
        if request.method != "tools/call" {
            return Err(ErrorData::new(
                ErrorCode::METHOD_NOT_FOUND,
                request.method,
                None,
            ));
        }
        let mut params = request
            .params
            .ok_or_else(|| ErrorData::invalid_params("Expected tool arguments", None))?;
        let arguments = params
            .get_mut("arguments")
            .filter(|arguments| !arguments.is_object())
            .ok_or_else(|| ErrorData::invalid_params("Expected tool arguments", None))?;
        *arguments = serde_json::json!({});
        let params: CallToolRequestParams = serde_json::from_value(params)
            .map_err(|_| ErrorData::invalid_params("Expected a tool name", None))?;
        let tool = self
            .tools
            .find(&params.name)
            .ok_or_else(|| ErrorData::invalid_params("Unknown tool", None))?;
        let mut result = match tool.surface() {
            Some(surface) if !self.released.contains(surface) => {
                ToolError::feature_unsupported(surface).into_result()
            }
            _ if params.name == "create_space" => {
                ToolError::validation_fields(vec![create_body_invalid_field()]).into_result()
            }
            _ => ToolError::invalid_body().into_result(),
        };
        if context
            .protocol_version()
            .is_none_or(|version| version.as_str() < ProtocolVersion::V_2026_07_28.as_str())
        {
            result.result_type = None;
        }
        let value = to_value(result)
            .map_err(|_| ErrorData::internal_error("Cannot serialize tool result", None))?;
        Ok(CustomResult::new(value))
    }
}

impl McpServer {
    async fn with_arrivals(
        &self,
        caller: &Caller,
        mut result: CallToolResult,
    ) -> Result<CallToolResult, ErrorData> {
        let arrivals = match request_arrivals(&self.state, caller).await {
            Ok(arrivals) => arrivals,
            Err(error) => {
                tracing::warn!(%error, "Could not attach request arrivals");
                return Ok(result);
            }
        };
        if arrivals.is_empty() {
            return Ok(result);
        }
        let words = arrivals
            .iter()
            .map(|arrival| arrival.words.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let arrived = serde_json::json!({"items":arrivals});
        attach_field(&mut result, "arrived", arrived);
        result
            .content
            .push(ContentBlock::text(format!("Arrived\n{words}")));
        Ok(result)
    }

    async fn run(
        &self,
        tool: &RegisteredTool,
        caller: &mut Caller,
        request: CallToolRequestParams,
    ) -> Result<CallToolResult, ToolError> {
        let (agent, session) =
            selectors(caller, request.name.as_ref(), request.arguments.as_ref())?;
        lorebay_core::validate_agent_session_key(session)
            .map_err(|error| ToolError::from_host(request.name.as_ref(), &error.into()))?;
        if caller.is_agent() && request.name.as_ref() != "join_space" {
            let selected = self
                .state
                .select_agent(caller, agent, session)
                .await
                .map_err(|error| ToolError::from_host(request.name.as_ref(), &error))?;
            if request.name.as_ref() != "get_session_start" {
                selected
                    .agent()
                    .map_err(|error| ToolError::from_host(request.name.as_ref(), &error.into()))?;
            }
            *caller = selected;
        }
        let notice = lorebay_core::consume_departure_notice(&self.state, caller)
            .await
            .map_err(|error| ToolError::from_host(request.name.as_ref(), &error))?;
        let origin = match &tool.handler {
            ToolHandler::Core(_) => crate::ToolOrigin::Core,
            ToolHandler::Host(tool) => tool.origin,
        };
        if origin == crate::ToolOrigin::Core
            && let Some(ref notice) = notice
        {
            return Err(ToolError::from_host(
                request.name.as_ref(),
                &lorebay_core::CallerError::Refused(
                    lorebay_core::Refusal::builder()
                        .kind(lorebay_core::RefusalKind::Rule)
                        .code(notice.code)
                        .sentence(notice.sentence.clone())
                        .build(),
                )
                .into(),
            ));
        }
        let result = self.run_selected(tool, caller, request).await;
        let notice = notice.map(|notice| notice.sentence);
        match result {
            Ok(result) => match notice {
                Some(notice) => Ok(with_departure_notice(result, notice)),
                None => Ok(result),
            },
            Err(mut error) => match notice.or_else(|| error.take_notice()) {
                Some(notice) if error.repeats_notice(&notice) => Err(error),
                Some(notice) if error.is_timeout() => Err(error.with_notice(notice)),
                Some(notice) => Ok(with_departure_notice(error.into_result(), notice)),
                None => Err(error),
            },
        }
    }

    async fn run_selected(
        &self,
        tool: &RegisteredTool,
        caller: &Caller,
        request: CallToolRequestParams,
    ) -> Result<CallToolResult, ToolError> {
        match &tool.handler {
            ToolHandler::Core(name) => {
                if request.arguments.is_none()
                    && tool.definition.input_schema["required"]
                        .as_array()
                        .is_some_and(|fields| !fields.is_empty())
                {
                    return Err(ToolError::invalid_body());
                }
                let arguments =
                    Arguments::parse(caller, *name, &tool.definition, request.arguments)?;
                tools::call(&self.state, &self.streams, caller, *name, arguments).await
            }
            ToolHandler::Host(host) => {
                let mut values = request.arguments.unwrap_or_default();
                if request.name.as_ref() != "get_session_start" {
                    values.remove("agent_id");
                    if request.name.as_ref() != "create_space" {
                        values.remove("session_id");
                    }
                }
                let arguments = Value::Object(values);
                (host.handler)(caller.clone(), arguments)
                    .await
                    .map(CallToolResult::structured)
                    .map_err(|error| ToolError::from_host(&host.name, &error))
            }
        }
    }
}

fn with_departure_notice(mut result: CallToolResult, notice: String) -> CallToolResult {
    attach_field(&mut result, "notice", serde_json::json!(notice));
    result.content.insert(0, ContentBlock::text(notice));
    result
}

fn attach_field(result: &mut CallToolResult, key: &str, value: Value) {
    if let Some(content) = result
        .structured_content
        .as_mut()
        .and_then(Value::as_object_mut)
    {
        content.insert(key.into(), value.clone());
    }
    for block in &mut result.content {
        if let ContentBlock::Text(text) = block
            && let Ok(Value::Object(mut object)) = serde_json::from_str::<Value>(&text.text)
        {
            object.insert(key.into(), value.clone());
            text.text = Value::Object(object).to_string();
            break;
        }
    }
}

fn selectors<'a>(
    caller: &Caller,
    tool: &str,
    arguments: Option<&'a JsonObject>,
) -> Result<(Option<&'a str>, Option<&'a str>), ToolError> {
    if tool == "create_space" {
        return validate_create_space(caller, arguments);
    }
    Ok((
        selector(arguments, "agent_id")?,
        selector(arguments, "session_id")?,
    ))
}

fn validate_create_space<'a>(
    caller: &Caller,
    arguments: Option<&'a JsonObject>,
) -> Result<(Option<&'a str>, Option<&'a str>), ToolError> {
    let Some(map) = arguments else {
        return Err(ToolError::validation_fields(vec![
            create_body_invalid_field(),
        ]));
    };
    let mut errors = unknown_create_fields(map);
    let agent = create_string(map, "agent_id", &mut errors);
    let session = create_string(map, "session_id", &mut errors);
    if !map.contains_key("name") {
        errors.push(create_invalid_field(
            "name",
            "required",
            "`name` is required.",
        ));
    } else {
        let _ = create_string(map, "name", &mut errors);
    }
    let _ = create_string(map, "slug", &mut errors);
    validate_create_visibility(caller, map, &mut errors);
    validate_create_key(map, &mut errors);
    if !errors.is_empty() {
        return Err(ToolError::validation_fields(errors));
    }
    Ok((agent, session))
}

fn unknown_create_fields(map: &JsonObject) -> Vec<InvalidField> {
    let mut errors = Vec::new();
    let mut omitted = 0usize;
    for key in map.keys().filter(|key| !is_create_space_field(key)) {
        if errors.len() < MAX_UNKNOWN_CREATE_FIELDS {
            let truncated = truncate_field_name(key);
            let detail = format!("Unknown argument `{truncated}`.");
            errors.push(create_invalid_field(truncated, "invalid", detail));
        } else {
            omitted += 1;
        }
    }
    if omitted > 0 {
        let suffix = if omitted == 1 { "" } else { "s" };
        errors.push(create_invalid_field(
            "arguments",
            "invalid",
            format!("{omitted} more unknown argument{suffix} omitted."),
        ));
    }
    errors
}

fn is_create_space_field(key: &str) -> bool {
    matches!(
        key,
        "name" | "slug" | "session_id" | "agent_id" | "visibility" | "idempotency_key"
    )
}

fn truncate_field_name(name: &str) -> Cow<'_, str> {
    if name.len() <= MAX_UNKNOWN_FIELD_NAME_BYTES {
        return Cow::Borrowed(name);
    }
    let limit = MAX_UNKNOWN_FIELD_NAME_BYTES.saturating_sub(UNKNOWN_FIELD_ELLIPSIS.len());
    let end = name.floor_char_boundary(limit);
    Cow::Owned(format!("{}{UNKNOWN_FIELD_ELLIPSIS}", &name[..end]))
}

fn validate_create_visibility(caller: &Caller, map: &JsonObject, errors: &mut Vec<InvalidField>) {
    let Some(visibility) = create_string(map, "visibility", errors) else {
        return;
    };
    if caller.tenant_kind == TenantKind::Personal {
        errors.push(create_invalid_field(
            "visibility",
            "invalid",
            "Spaces in a Personal namespace don't have visibility.",
        ));
    } else if !matches!(visibility, "open" | "private") {
        errors.push(create_invalid_field(
            "visibility",
            "invalid",
            "`visibility` must be open or private.",
        ));
    }
}

fn validate_create_key(map: &JsonObject, errors: &mut Vec<InvalidField>) {
    if let Some(value) = map.get("idempotency_key")
        && !value
            .as_str()
            .is_some_and(|key| IdempotencyKey::parse_any(key).is_some())
    {
        errors.push(create_invalid_field(
            "idempotency_key",
            "invalid",
            "`idempotency_key` must be a UUID.",
        ));
    }
}

fn create_string<'a>(
    map: &'a JsonObject,
    name: &str,
    errors: &mut Vec<InvalidField>,
) -> Option<&'a str> {
    let value = map.get(name)?;
    if let Some(text) = value.as_str() {
        return Some(text);
    }
    errors.push(create_invalid_field(
        name,
        "invalid",
        format!("`{name}` must be a string."),
    ));
    None
}

fn create_invalid_field(
    field: impl Into<String>,
    code: impl Into<String>,
    detail: impl Into<String>,
) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code(code)
        .detail(detail)
        .build()
}

fn create_body_invalid_field() -> InvalidField {
    create_invalid_field("body", "invalid", "`body` must be a JSON object.")
}

fn selector<'a>(
    arguments: Option<&'a JsonObject>,
    name: &str,
) -> Result<Option<&'a str>, ToolError> {
    arguments
        .and_then(|arguments| arguments.get(name))
        .map(|value| {
            value
                .as_str()
                .ok_or_else(|| ToolError::body_field(name, "invalid", "Expected a string."))
        })
        .transpose()
}

fn transport(
    state: &LibraryState,
    streams: FileStreams,
    tools: Arc<ToolRegistry>,
    released: Released,
    display_name: &str,
) -> Result<StreamableHttpService<McpServer, NeverSessionManager>> {
    let url = Url::parse(&state.settings().public_url)?;
    let origin = format!(
        "{}://{}:{}",
        url.scheme(),
        url.host().context("public_url must have a host")?,
        url.port_or_known_default()
            .context("public_url must have a port")?
    );
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(MCP_REQUEST_BODY_MAX_BYTES)
        .disable_allowed_hosts()
        .with_allowed_origins([origin]);
    let server_state = state.clone();
    let request_card = Arc::<str>::from(request_card::document(display_name));
    Ok(StreamableHttpService::new(
        move || {
            Ok(McpServer {
                state: server_state.clone(),
                streams: streams.clone(),
                request_card: Arc::clone(&request_card),
                tools: Arc::clone(&tools),
                released: released.clone(),
            })
        },
        Arc::new(NeverSessionManager::default()),
        config,
    ))
}

async fn serve(state: &McpState, mut request: Request) -> Response {
    if request
        .headers()
        .get(PROTOCOL_VERSION_HEADER)
        .is_some_and(|value| {
            !SUPPORTED_VERSIONS
                .iter()
                .any(|version| value == version.as_str())
        })
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let timeout = PoolTimeout::default();
    request.extensions_mut().insert(timeout.clone());
    let response = state.transport.handle(request).await.into_response();
    if timeout.0.load(Ordering::Relaxed) {
        let notice = timeout
            .1
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let host = &state.library.settings().server_name;
        notice.map_or_else(timeout_response, |notice| {
            timeout_notice_response(host, notice)
        })
    } else {
        response
    }
}

#[derive(Clone, Default)]
struct PoolTimeout(Arc<AtomicBool>, Arc<Mutex<Option<String>>>);

mod address;
mod arguments;
mod catalog;
mod error;
mod idempotency;
mod mcp_tool;
mod registry;
mod request_card;
mod routes;
mod state;
mod tools;

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ProtectedResourceResponse {
    resource: String,
    authorization_servers: [String; 1],
    bearer_methods_supported: [&'static str; 1],
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ResourceMethodError {
    error: &'static str,
    error_description: &'static str,
}

fn protected_resource(library: &LibraryState, slug: &str) -> ProtectedResourceResponse {
    let settings = library.settings();
    ProtectedResourceResponse::builder()
        .resource(format!(
            "{}{}/{slug}",
            settings.public_url.trim_end_matches('/'),
            settings.mcp_path
        ))
        .authorization_servers([settings.authorization_server.clone()])
        .bearer_methods_supported(["header"])
        .build()
}

async fn resource_method_not_allowed() -> impl IntoResponse {
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::PRAGMA, "no-cache"),
        ],
        Json(
            ResourceMethodError::builder()
                .error("invalid_request")
                .error_description("The request method is not supported.")
                .build(),
        ),
    )
}
