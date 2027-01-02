use axum::extract::rejection::PathRejection;
use axum::extract::{FromRequestParts, Path, Request, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use lorebay_core::NamespaceIdentity;
use lorebay_http::WriteOutcome;
use lorebay_http::{ApiTime, ClientIp, IdempotencyKey, RequestLanguage, present};
use lorebay_problem::ProblemDocument;
use lorebay_types::{Clock, Secret};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::AuthState;
use crate::caller::SignedInAccount;
use crate::domain::device_sign_in::{
    self, DeviceDecision, DeviceDetails, DeviceError, DeviceTarget, DeviceVerification,
};
use crate::domain::session::retry_at;
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, internal_problem, not_found_problem, read_json, require_non_empty,
};
use crate::rate_limit::RateLimitError;

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeviceDecisionRequest {
    decision: Decision,
    /// Target namespace slug or ID; required to confirm when several active namespaces exist.
    #[builder(default = None)]
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false)]
    namespace: Option<Option<String>>,
}

#[utoipa::path(
    get,
    path = "/v1/me/device-requests/{user_code}",
    operation_id = "create_cli_sign_in",
    description = "Read a pending CLI sign-in and its active namespaces, or the step messages of a CLI step owned by this account.",
    params(("user_code" = String, Path, description = "The code shown by the CLI")),
    responses(
        (status = 200, description = "Pending device sign-in request", body = DeviceResponse,
            headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))
        ),
        (status = 401, description = "auth.unauthorized, caller.account_deleted, caller.account_stopped, cli_sign_in.ended, or session.ended", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "session.fresh_sign_in_required, caller.browser_only or a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic for an unknown, expired or declined request, or one already used by another account", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "sign_in.already_used when the signed-in account already confirmed this code", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.locked. retry_at gives the time verification can be retried.", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))
        ),
        (status = 500, description = "server.internal", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = Object, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn read(
    State(state): State<AuthState>,
    caller: SignedInAccount,
    Extension(ClientIp(address)): Extension<ClientIp>,
    language: Option<Extension<RequestLanguage>>,
    path: Result<Path<Secret<String>>, PathRejection>,
) -> Result<Response, AuthProblem> {
    let Path(user_code) = path.map_err(|_| not_found_problem())?;
    let asked = language.and_then(|Extension(language)| language.asked);
    let language = RequestLanguage { asked };
    let details = device_sign_in::read_device_request(
        &state,
        &caller,
        DeviceVerification::builder()
            .user_code(user_code)
            .address(address)
            .build(),
        language.locale(),
    )
    .await
    .map_err(|error| device_problem(state.clock.as_ref(), error))?;
    // Only a step's question follows the request.
    let mut headers = HeaderMap::new();
    if matches!(details.target, DeviceTarget::Step(_)) {
        language.apply(&mut headers);
    }
    let response = DeviceResponse::from(details);
    Ok((no_store_headers(), headers, Json(response)).into_response())
}

#[utoipa::path(
    post,
    path = "/v1/me/device-requests/{user_code}",
    operation_id = "create_cli_sign_in_decide",
    description = "Confirm or decline a pending CLI sign-in or CLI step. Sign-in confirmation chooses a namespace. A step takes no namespace, follows the fresh sign-in policy for web actions, and issues no credentials.",
    params(("user_code" = String, Path, description = "The code shown by the CLI")),
    request_body = DeviceDecisionRequest,
    responses(
        (status = 200, description = "Decision recorded", body = DeviceDecisionResponse,
            headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))
        ),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized, caller.account_deleted, caller.account_stopped, cli_sign_in.ended, or session.ended", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "session.fresh_sign_in_required, caller.browser_only or a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic for an unknown, expired or declined request, one already used by another account, or an unavailable namespace", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "sign_in.already_used when the signed-in account already confirmed this code", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed for an empty namespace, a missing namespace when confirming with several active namespaces, a namespace on a CLI step, or malformed idempotency headers; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.locked. retry_at gives the time verification can be retried.", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))
        ),
        (status = 500, description = "server.internal", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = Object, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn decide(
    State(state): State<AuthState>,
    caller: SignedInAccount,
    Extension(ClientIp(address)): Extension<ClientIp>,
    path: Result<Path<Secret<String>>, PathRejection>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let (mut parts, body) = request.into_parts();
    let key = Option::<IdempotencyKey>::from_request_parts(&mut parts, &state)
        .await
        .unwrap_or_else(|never| match never {});
    let request = Request::from_parts(parts, body);
    let Path(user_code) = path.map_err(|_| not_found_problem())?;
    let input: DeviceDecisionRequest = read_json(request, &state).await?;
    let namespace_supplied = input.namespace.is_some();
    let namespace = input.namespace.flatten();
    if let Some(namespace) = &namespace {
        require_non_empty("namespace", namespace)?;
    }
    let decision = match input.decision {
        Decision::Confirm => DeviceDecision::Approve,
        Decision::Decline => DeviceDecision::Decline,
    };
    device_sign_in::decide_device_request(
        &state,
        &caller,
        DeviceVerification::builder()
            .user_code(user_code)
            .address(address)
            .namespace(namespace)
            .namespace_supplied(namespace_supplied)
            .build(),
        decision,
        key,
    )
    .await
    .map_err(|error| device_problem(state.clock.as_ref(), error))?;
    Ok((
        no_store_headers(),
        Json(
            DeviceDecisionResponse::builder()
                .outcome(WriteOutcome::Done)
                .decision(input.decision)
                .build(),
        ),
    )
        .into_response())
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema)]
#[schema(as = DeviceRequestDecision)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Confirm,
    Decline,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DeviceResponse {
    #[schema(value_type = String)]
    user_code: Secret<String>,
    device_name: String,
    expires_at: ApiTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    namespaces: Option<Vec<NamespaceIdentity>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    step: Option<DeviceStepResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DeviceStepResponse {
    /// The whole question the code page asks, in the request's language.
    question: String,
    /// The action button label, in the request's language.
    action: String,
    /// The title shown once confirmed, in the request's language.
    confirmed: String,
    /// The shortened target label for this step when the step names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub target: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DeviceDecisionResponse {
    /// Always `done`.
    outcome: WriteOutcome,
    decision: Decision,
}

impl From<DeviceDetails> for DeviceResponse {
    fn from(details: DeviceDetails) -> Self {
        let (namespaces, step) = match details.target {
            DeviceTarget::Namespaces(namespaces) => (Some(namespaces), None),
            DeviceTarget::Step(step) => (
                None,
                Some(
                    DeviceStepResponse::builder()
                        .question(step.question)
                        .action(step.action)
                        .confirmed(step.confirmed)
                        .target(step.target)
                        .build(),
                ),
            ),
        };
        Self::builder()
            .user_code(details.user_code)
            .device_name(details.device_name)
            .expires_at(details.expires_at)
            .namespaces(namespaces)
            .step(step)
            .build()
    }
}

pub(super) fn device_problem(clock: &dyn Clock, error: DeviceError) -> AuthProblem {
    match error {
        DeviceError::RateLimit(RateLimitError::Exceeded { retry_after }) => {
            match retry_at(clock, retry_after) {
                Ok(retry_at) => AuthProblem::locked(retry_after, retry_at),
                Err(error) => internal_problem(error.as_ref(), "device code rate limit").into(),
            }
        }
        other => AuthProblem::from(other),
    }
}
