use axum::{
    Json,
    extract::{Path, State, rejection::PathRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use lorebay_core::resolve_caller_namespace as read_namespace;
use lorebay_http::{ApiTime, IdempotencyKey, WriteOutcome};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use super::{AgentPath, agent_problem, named_problem};
use crate::AuthState;
use crate::domain::agent_runs::{self, AddRunError, NewRun};
use crate::domain::agents;
use crate::domain::caller::VerifiedCaller;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, not_found_problem};

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AddRunRequest {
    /// The space the run's sessions start in; may be left out for an agent in one space.
    space: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AddRunResponse {
    outcome: WriteOutcome,
    sign_in: agents::AgentSignIn,
    /// The one-time code the run exchanges; only the answer that made the run has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    /// When the code lapses.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    expires_at: Option<ApiTime>,
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/agents/{agent}/runs",
    operation_id = "add_run",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("agent" = String, Path, description = "The agent's ID or name"),
    ),
    request_body = AddRunRequest,
    responses(
        (status = 201, body = AddRunResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "agent_sign_in.too_many; Host Entitlements refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; session.fresh_sign_in_required; session.provider_sign_in_required; session.second_step_required; Host caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent_sign_in.too_many_connects", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 503, description = "idempotency.in_progress; server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn add_run(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<AgentPath>, PathRejection>,
    key: Option<IdempotencyKey>,
    Json(input): Json<AddRunRequest>,
) -> Result<Response, AuthProblem> {
    let Path(path) = path.map_err(|_| not_found_problem())?;
    let tenant = read_namespace(&state.library, &caller.library_caller(), &path.namespace).await?;
    let run = NewRun::builder()
        .agent(path.agent.as_str())
        .space(input.space.as_deref())
        .build();
    let kept = state.library.settings().core.write_replay;
    let key = key.unwrap_or_else(|| IdempotencyKey::mint(kept));
    let added = agent_runs::add_run(&state, &caller, (&tenant.id, run), key)
        .await
        .map_err(|error| match error {
            AddRunError::Agent(error) => named_problem(error),
            AddRunError::Limit(error) => error.into(),
        })?;
    let sign_in = agents::read_sign_in(&state, &caller, &added.sign_in.to_string(), false)
        .await
        .map_err(agent_problem)?;
    let response = AddRunResponse {
        outcome: WriteOutcome::Done,
        sign_in,
        code: added.code.map(|code| code.expose().clone()),
        expires_at: added.expires_at,
    };
    Ok((StatusCode::CREATED, no_store_headers(), Json(response)).into_response())
}
