use std::collections::BTreeMap;

use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use lorebay_http::{ClientIp, IdempotencyItem, IdempotencyKey, OutcomeResponse};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::Deserialize;
use serde_json::Value;
use utoipa::ToSchema;

use super::present_field;
use crate::AuthState;
use crate::domain::sign_in_attempts::{check_sign_in_attempt, report_failed_sign_in};
use crate::messages;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, field_not_accepted_message, field_problem, read_json};

const FAILED_OUTCOME: &str = "failed";

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub(crate) struct SignInAttemptRequest {
    #[serde(flatten)]
    #[schema(ignore)]
    extra: BTreeMap<String, Secret<Value>>,
    /// The nonblank username or email the person typed.
    #[serde(default, deserialize_with = "present_field")]
    #[schema(required = true, value_type = String, min_length = 1)]
    login: Option<Value>,
    /// Omit to ask whether a password may be tried now; `failed` reports a refused password.
    #[serde(default, deserialize_with = "present_field")]
    #[schema(value_type = Option<String>, nullable = false, pattern = "^failed$")]
    outcome: Option<Value>,
}

#[utoipa::path(
    post,
    path = "/v1/me/sign-in-attempts",
    operation_id = "record_sign_in_attempt",
    security(()),
    params(
        ("Lorebay-Client-Address" = Option<String>, Header, description = "Client IP address forwarded by the web process"),
        ("Idempotency-Key" = String, Header, description = "UUIDv7. A repeated failure report with the same key within one hour counts nothing again"),
    ),
    request_body = SignInAttemptRequest,
    responses(
        (status = 200, description = "The password may be tried, or the failure is counted.", body = OutcomeResponse, headers(("Cache-Control" = String, description = "no-store"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.locked, only when asking. retry_at gives the time a password can be tried.", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))
        ),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn record(
    State(state): State<AuthState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    key: Option<IdempotencyKey>,
    item: Option<IdempotencyItem>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let Some(key) = key else {
        let detail = message!(messages, "auth-validation-failed-idempotency-key-header");
        return Err(field_problem("Idempotency-Key", "required", detail).into());
    };
    if item.is_some() {
        let detail = message!(messages, "auth-validation-failed-idempotency-item");
        return Err(field_problem("Idempotency-Item", "not_allowed", detail).into());
    }
    let request: SignInAttemptRequest = read_json(request, &state).await?;
    let login = request
        .login
        .as_ref()
        .and_then(Value::as_str)
        .filter(|login| !login.trim().is_empty())
        .ok_or_else(|| {
            field_problem(
                "login",
                "required",
                message!(messages, "auth-validation-failed-login-required"),
            )
        })?;
    let failed = match &request.outcome {
        None => false,
        Some(outcome) if outcome == FAILED_OUTCOME => true,
        Some(_) => {
            return Err(field_problem(
                "outcome",
                "invalid",
                message!(messages, "auth-validation-failed-outcome-failed"),
            )
            .into());
        }
    };
    if let Some(field) = request.extra.keys().next() {
        return Err(field_problem(field, "invalid", field_not_accepted_message(field)).into());
    }
    if failed {
        report_failed_sign_in(&state, address, login, key.get()).await?;
    } else {
        check_sign_in_attempt(&state, address, login).await?;
    }
    Ok((no_store_headers(), Json(OutcomeResponse::done())).into_response())
}
