use std::time::SystemTime;

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use lorebay_core::{WriteKeyError, close_write_key};
use lorebay_http as http_messages;
use lorebay_http::{
    IdempotencyCaller, IdempotencyKey, KeyFate, ProblemResponse, RunKey, WriteOutcome,
};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::WebApiState;
use crate::extract::{ApiPath, NamespaceCaller};
use crate::problems::ApiProblem;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WriteKeyPath {
    write_key: String,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WriteKeyState {
    Accepted,
    NotReceived,
    Refused,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WriteKeyOutcomeResponse {
    outcome: WriteOutcome,
    namespace_id: String,
    key: String,
    state: WriteKeyState,
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new().route(
        "/namespaces/{namespace}/write-keys/{write_key}/outcome",
        post(outcome::<S>),
    )
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/write-keys/{write_key}/outcome",
    operation_id = "write_key_outcome",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("write_key" = String, Path, description = "The decision's UUIDv7 Idempotency-Key"),
    ),
    responses(
        (status = 200, body = WriteKeyOutcomeResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn outcome<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<WriteKeyPath>,
) -> Result<Json<WriteKeyOutcomeResponse>, ApiProblem> {
    caller.person()?;
    let kept = state.library().settings().core.write_replay;
    let key = IdempotencyKey::parse(&path.write_key, kept).ok_or_else(|| {
        ApiProblem::invalid(
            "key",
            "invalid",
            message!(http_messages, "validation-failed-idempotency-key"),
        )
    })?;
    let account = caller.account_id.as_deref().ok_or_else(|| {
        ApiProblem::internal(anyhow::anyhow!("Missing caller account identity").as_ref())
    })?;
    let account_id = Uuid::parse_str(account).map_err(anyhow::Error::from)?;
    let tenant_id = Uuid::parse_str(&caller.tenant_id).map_err(anyhow::Error::from)?;
    let holder = RunKey::builder()
        .caller(IdempotencyCaller::Account(account_id))
        .key(key)
        .build();
    let fate = close_write_key(state.library(), holder, tenant_id, SystemTime::now())
        .await
        .map_err(|error| match error {
            WriteKeyError::Idempotency(error) => ProblemResponse::from(error).into(),
            WriteKeyError::Internal(error) => ApiProblem::internal(error.as_ref()),
        })?;
    let state = match fate {
        KeyFate::Accepted(_) => WriteKeyState::Accepted,
        KeyFate::NotReceived => WriteKeyState::NotReceived,
        KeyFate::Refused => WriteKeyState::Refused,
    };
    Ok(Json(
        WriteKeyOutcomeResponse::builder()
            .outcome(WriteOutcome::Done)
            .namespace_id(caller.tenant_id.clone())
            .key(key.get().to_string())
            .state(state)
            .build(),
    ))
}
