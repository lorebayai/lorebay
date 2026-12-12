use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Datelike};
use lorebay_core::{PageOptions, read_namespace};
use lorebay_http::{
    ApiTime, CALLER_ACCOUNT_DELETED, Page, PageQuery, ProblemResponse, invalid_cursor,
    server_internal,
};
use lorebay_problem::{Problem, ProblemDocument};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use super::authorization::VendorResponse;
use crate::AuthState;
use crate::domain::agents::{self, Agent, AgentError};
use crate::domain::caller::{PersonCallerError, VerifiedCaller};
use crate::problem::{internal, not_found, person_only, tenant_problem};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentResponse {
    name: String,
    client_id: String,
    tool: AgentToolResponse,
    vendor: VendorResponse,
    posts: bool,
    #[schema(required = true)]
    posts_set_by: Option<String>,
    created_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentToolResponse {
    name: String,
    #[schema(required = true)]
    software_id: Option<String>,
    #[schema(required = true)]
    version: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentPath {
    namespace: String,
    agent: String,
}

impl TryFrom<Agent> for AgentResponse {
    type Error = ProblemResponse;

    fn try_from(agent: Agent) -> Result<Self, Self::Error> {
        let created_at = DateTime::from_timestamp_millis(agent.created_at)
            .filter(|time| (0..=9999).contains(&time.year()))
            .map(ApiTime)
            .ok_or_else(|| {
                tracing::error!(millis = agent.created_at, "stored time is out of range");
                ProblemResponse::from(server_internal())
            })?;
        Ok(Self::builder()
            .name(agent.name)
            .client_id(agent.client_id)
            .tool(
                AgentToolResponse::builder()
                    .name(agent.tool_name)
                    .software_id(agent.software_id)
                    .version(agent.software_version)
                    .build(),
            )
            .vendor(
                VendorResponse::builder()
                    .code(agent.vendor_code)
                    .name(agent.vendor_name)
                    .strength(agent.vendor_strength)
                    .build(),
            )
            .posts(agent.posts)
            .posts_set_by(agent.posts_set_by)
            .created_at(created_at)
            .build())
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/agents",
    operation_id = "list_agents",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<AgentResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn list(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
    page: Result<PageQuery, ProblemResponse>,
) -> Result<Json<Page<AgentResponse>>, Response> {
    let Path(namespace) = path.map_err(|_| not_found().into_response())?;
    read_namespace(&state.library, &caller.library_caller(), &namespace)
        .await
        .map_err(|error| tenant_problem(error).into_response())?;
    let page = page.map_err(IntoResponse::into_response)?;
    let options = PageOptions::builder()
        .page_size(u64::from(page.limit()))
        .cursor(page.cursor().map(str::to_owned))
        .build();
    let listed = agents::list(state.database.connection(), &caller, options)
        .await
        .map_err(agent_problem)?;
    let items = listed
        .items
        .into_iter()
        .map(AgentResponse::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(IntoResponse::into_response)?;
    Ok(Json(
        Page::builder()
            .items(items)
            .next_cursor(listed.next_cursor)
            .build(),
    ))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/agents/{agent}/disconnect",
    operation_id = "disconnect_agent",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("agent" = String, Path, description = "The agent's name"),
    ),
    responses(
        (status = 204, description = "Agent disconnected"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn disconnect(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<AgentPath>, PathRejection>,
) -> Result<StatusCode, Response> {
    let Path(path) = path.map_err(|_| not_found().into_response())?;
    read_namespace(&state.library, &caller.library_caller(), &path.namespace)
        .await
        .map_err(|error| tenant_problem(error).into_response())?;
    agents::revoke(&state.database, &caller, &path.agent)
        .await
        .map_err(agent_problem)?;
    Ok(StatusCode::NO_CONTENT)
}

fn agent_problem(error: AgentError) -> Response {
    match error {
        // RFC 9110 requires an authentication challenge on a 401 response.
        AgentError::AccountDeleted => (
            [(WWW_AUTHENTICATE, "Bearer")],
            ProblemResponse::from(
                Problem::builder()
                    .code(CALLER_ACCOUNT_DELETED)
                    .detail(error.to_string())
                    .build(),
            ),
        )
            .into_response(),
        AgentError::Caller(PersonCallerError::PersonRequired) => person_only().into_response(),
        error @ AgentError::Database(_) => internal(&error, "agent operation").into_response(),
        AgentError::InvalidCursor => invalid_cursor().into_response(),
        AgentError::NotFound(_) => not_found().into_response(),
        AgentError::Tenant(error) => tenant_problem(error).into_response(),
    }
}
