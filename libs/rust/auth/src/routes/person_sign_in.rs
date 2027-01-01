use axum::Json;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use lorebay_core::resolve_caller_namespace;
use lorebay_http::{
    ApiTime, IdempotencyKey, OutcomeResponse, Page, PageQuery, ProblemResponse, WriteResult,
};
use lorebay_problem::ProblemDocument;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::AuthState;
use crate::caller::PersonAccount;
use crate::domain::caller::VerifiedCaller;
use crate::domain::person_sign_in;
use crate::domain::stored::stored_id;
use crate::entity::person_sign_in::Model;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, not_found_problem};
use crate::telemetry::{AuthFlow, record_problem_result};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CliSignInRecord {
    id: String,
    device: String,
    created_at: ApiTime,
    last_used_at: ApiTime,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TokenListKind {
    CliSignIn,
    Token,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CliSignInListItem {
    kind: TokenListKind,
    /// Whether this CLI sign-in is making the call.
    current: bool,
    #[serde(flatten)]
    sign_in: CliSignInRecord,
}

impl From<Model> for CliSignInRecord {
    fn from(row: Model) -> Self {
        Self::builder()
            .id(row.id.to_string())
            .device(row.device_name)
            .created_at(ApiTime(row.created_at.to_utc()))
            .last_used_at(ApiTime(row.last_used_at.to_utc()))
            .build()
    }
}

#[utoipa::path(delete,path="/v1/sign-in",operation_id="log_out",responses(
    (status=200,body=OutcomeResponse),
    (status=401,description="auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended",body=ProblemDocument),
    (status=422,description="idempotency.key_reused; idempotency.key_expired; validation.failed",body=ProblemDocument),
    (status=503,description="idempotency.in_progress; server.timeout",body=ProblemDocument,headers(("Retry-After"=u64,description="Seconds before retrying")))
))]
pub(crate) async fn log_out(
    State(state): State<AuthState>,
    caller: PersonAccount,
    key: Option<IdempotencyKey>,
) -> Result<Json<OutcomeResponse>, AuthProblem> {
    let result = person_sign_in::log_out(&state, &state.database, caller, key)
        .await
        .map_err(AuthProblem::from);
    record_problem_result(AuthFlow::SessionEnd, &result, None);
    result?;
    Ok(Json(OutcomeResponse::done()))
}

#[utoipa::path(
    delete,
    path = "/v1/namespaces/{namespace}/cli-sign-ins/{cli_sign_in}",
    operation_id = "delete_cli_sign_in",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("cli_sign_in" = String, Path)),
    responses(
        (status = 200, body = WriteResult<CliSignInRecord>),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "A refusal's own code, for a conflict", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
)]
pub(crate) async fn delete_cli_sign_in(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path((namespace, cli_sign_in)): Path<(String, String)>,
    key: Option<IdempotencyKey>,
) -> Result<Response, AuthProblem> {
    let result = end_cli_sign_in(&state, &caller, &namespace, &cli_sign_in, key).await;
    record_problem_result(AuthFlow::SessionEnd, &result, None);
    result
}

async fn end_cli_sign_in(
    state: &AuthState,
    caller: &VerifiedCaller,
    namespace: &str,
    cli_sign_in: &str,
    key: Option<IdempotencyKey>,
) -> Result<Response, AuthProblem> {
    let library_caller = caller.library_caller();
    resolve_caller_namespace(&state.library, &library_caller, namespace).await?;
    let person = caller.person()?;
    let sign_in_id =
        stored_id(cli_sign_in).ok_or_else(|| AuthProblem::from(not_found_problem()))?;
    let caller = (&library_caller, person.account_id.as_str());
    let row = person_sign_in::delete_cli_sign_in(state, caller, sign_in_id, key).await?;
    Ok((
        no_store_headers(),
        Json(WriteResult::done(CliSignInRecord::from(row))),
    )
        .into_response())
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/tokens",
    operation_id = "list_tokens",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), PageQuery),
    responses(
        (status = 200, body = Page<super::personal_tokens::TokenListItem>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "A refusal's own code, for a conflict", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn list_tokens(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Path(namespace): Path<String>,
    query: Result<PageQuery, ProblemResponse>,
) -> Result<Response, ProblemResponse> {
    super::personal_tokens::list(&state, &caller, &namespace, query?).await
}
