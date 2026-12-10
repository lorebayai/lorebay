use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};
use axum::Json;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header, request::Parts};
use axum::response::{IntoResponse, Response};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, CustomRequest, CustomResult,
    ErrorCode, Implementation, ListResourcesResult, ListToolsResult, PaginatedRequestParams,
    ProtocolVersion, ReadResourceRequestParams, ReadResourceResponse, ServerCapabilities,
    ServerConfig,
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
    Caller, CallerError, FileStreams, KNOWLEDGE_FIELDS_MAX_JSON_BYTES,
    KNOWLEDGE_NAME_MAX_CHARACTERS, LibraryState, TenantError,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{CALLER_ACCOUNT_DELETED, ProblemResponse};
use lorebay_problem::Problem;
use lorebay_types::Released;

use arguments::Arguments;
use error::{ToolError, not_found_response, timeout_response};
use registry::{RegisteredTool, ToolHandler, ToolRegistry};

pub use mcp_tool::*;
pub use routes::*;
pub use state::*;

// TODO(#351): serve MCP at each namespace's address, then drop this path.
pub const MCP_PATH: &str = "/mcp";

const MCP_ENVELOPE_MAX_BYTES: usize = 4096;
const MCP_REQUEST_BODY_MAX_BYTES: usize =
    KNOWLEDGE_FIELDS_MAX_JSON_BYTES + KNOWLEDGE_NAME_MAX_CHARACTERS * 12 + MCP_ENVELOPE_MAX_BYTES;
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
        let caller = context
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
        let result = match self.run(tool, caller, request).await {
            Ok(result) => result,
            Err(error) => {
                if error.is_timeout()
                    && let Some(timeout) = context
                        .extensions
                        .get::<Parts>()
                        .and_then(|parts| parts.extensions.get::<PoolTimeout>())
                {
                    timeout.0.store(true, Ordering::Relaxed);
                }
                error.into_result()
            }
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
    async fn run(
        &self,
        tool: &RegisteredTool,
        caller: Caller,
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
                let arguments = Arguments::parse(*name, &tool.definition, request.arguments)?;
                tools::call(&self.state, &self.streams, &caller, *name, arguments).await
            }
            ToolHandler::Host(host) => {
                let arguments = Value::Object(request.arguments.unwrap_or_default());
                (host.handler)(caller, arguments)
                    .await
                    .map(CallToolResult::structured)
                    .map_err(|error| ToolError::from_host(&host.name, &error))
            }
        }
    }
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

async fn authenticated(
    state: &LibraryState,
    mut request: Request,
    handle: impl AsyncFnOnce(Request) -> Response,
) -> Response {
    let caller = match state
        .resolve_caller(request.headers(), request.extensions())
        .await
    {
        Ok(Some(caller)) => caller,
        Ok(None) => return challenge(state),
        Err(error) => {
            if is_database_timeout(error.as_ref()) {
                tracing::warn!(%error, "caller resolution failed");
                return timeout_response();
            }
            if matches!(
                error.downcast_ref::<CallerError>(),
                Some(CallerError::AccountDeleted)
            ) {
                return account_deleted(state);
            }
            if matches!(
                error.downcast_ref::<TenantError>(),
                Some(TenantError::NotFound)
            ) {
                return not_found_response();
            }
            tracing::error!(%error, "caller resolution failed");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    request.extensions_mut().insert(caller);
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
    let timeout = PoolTimeout(Arc::new(AtomicBool::new(false)));
    request.extensions_mut().insert(timeout.clone());
    let response = handle(request).await;
    if timeout.0.load(Ordering::Relaxed) {
        timeout_response()
    } else {
        response
    }
}

#[derive(Clone)]
struct PoolTimeout(Arc<AtomicBool>);

/// Answers 401 with a `caller.account_deleted` problem and this server's protected-resource metadata challenge.
pub fn account_deleted(state: &LibraryState) -> Response {
    let problem = Problem::builder()
        .code(CALLER_ACCOUNT_DELETED)
        .detail(CallerError::AccountDeleted.to_string())
        .build();
    (
        [(header::WWW_AUTHENTICATE, resource_challenge(state))],
        ProblemResponse::from(problem),
    )
        .into_response()
}

/// Answers 401 with this server's protected-resource metadata challenge.
pub fn challenge(state: &LibraryState) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, resource_challenge(state))],
    )
        .into_response()
}

fn resource_challenge(state: &LibraryState) -> String {
    let origin = state.settings().public_url.trim_end_matches('/');
    let metadata = metadata_path(&state.settings().mcp_path);
    format!("Bearer resource_metadata=\"{origin}{metadata}\"")
}

mod arguments;
mod catalog;
mod error;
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
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ResourceMethodError {
    error: &'static str,
    error_description: &'static str,
}

async fn protected_resource(State(state): State<LibraryState>) -> Json<ProtectedResourceResponse> {
    let settings = state.settings();
    Json(
        ProtectedResourceResponse::builder()
            .resource(format!(
                "{}{}",
                settings.public_url.trim_end_matches('/'),
                settings.mcp_path
            ))
            .authorization_servers([settings.authorization_server.clone()])
            .build(),
    )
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

fn metadata_path(mcp_path: &str) -> String {
    format!("/.well-known/oauth-protected-resource{mcp_path}")
}
