use std::net::IpAddr;

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use lorebay_core::read_namespace;
use lorebay_http::{
    ApiTime, ClientIp, IdempotencyKey, RequestId, WriteOutcome, malformed, present,
};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::AuthState;
use crate::caller::SignedInAccount;
use crate::domain::caller::VerifiedCaller;
use crate::domain::step_up::{StepUpInput, create_step_up as create_domain_step_up};
use crate::messages;
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, empty_field_message, field_problem, internal_problem, not_found_problem,
    read_json, require_non_empty,
};
use crate::telemetry::{AuthFlow, record_problem_result};

type StepUpReferences = (Option<String>, Option<String>, Option<String>);

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct CreateStepUpRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false)]
    request: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false)]
    goal: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false)]
    space: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = String)]
    decision: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false)]
    proposal: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, min_length = 1, max_length = 256)]
    hash: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<i64>, minimum = 1)]
    version: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false)]
    edit_hash: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    password: Option<Secret<Value>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StepUpResponse {
    outcome: WriteOutcome,
    id: String,
    decision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    request: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    goal: Option<String>,
    expires_at: ApiTime,
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/step-ups",
    operation_id = "create_step_up",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7 for retrying the same step-up; required when an account without a password sends no password"),
    ),
    request_body = CreateStepUpRequest,
    responses(
        (status = 201, description = "Step-up recorded", body = StepUpResponse,
            headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only; session.fresh_sign_in_required when browser proof is missing or expired, with a one-decision challenge at sign_in.fresh_for = 0s; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.proposal_changed; goal.version_changed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed (including a missing Idempotency-Key for an account without a password); step_up.password_mismatch; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.locked. retry_at gives the time verification can be retried.", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "idempotency.in_progress; server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
/// Records a step-up for an Approval, a Knowledge or goal change, or a goal confirmation.
/// Approvals take `request` and `decision: "approve"`; goal changes also take `version` and an optional `edit_hash`; Knowledge also takes `proposal` and `hash`.
///
/// A live browser's proof can cover decisions within `sign_in.fresh_for`. At `0s`, each decision requires its own proof.
/// Accounts without a password must send an `Idempotency-Key` on the first call, or receive
/// `422 validation.failed` before any challenge. On `403 session.fresh_sign_in_required`,
/// request forced reauthentication where supported. `fresh_provider_round_trip` records the
/// Host's acceptance of a round trip that can reuse an open issuer session. Binding still
/// requires a qualifying sign-in time after the refusal.
/// When the refusal includes a challenge, register a new session with `fresh_challenge` on
/// `POST /v1/me/sessions` (reusing a registered session returns it before binding).
/// List qualifying first-factor methods in `fresh_methods` (default empty).
/// For string-only `amr`, list all methods and enable `fresh_auth_time` (default off).
/// Enable `fresh_without_auth_time` (default off) to bind using a qualifying timed `amr` entry alone.
/// Retry this route with the original `Idempotency-Key`.
pub(crate) async fn create(
    State(state): State<AuthState>,
    (account, caller): (SignedInAccount, VerifiedCaller),
    Extension(ClientIp(address)): Extension<ClientIp>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let request_id = request.extensions().get::<RequestId>().cloned();
    let result = create_step_up_response(&state, (account, &caller), address, path, request).await;
    record_problem_result(AuthFlow::StepUp, &result, request_id.as_ref());
    result
}

async fn create_step_up_response(
    state: &AuthState,
    (account, caller): (SignedInAccount, &VerifiedCaller),
    address: IpAddr,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let Path(namespace) = path.map_err(|_| not_found_problem())?;
    let tenant = read_namespace(&state.library, &caller.library_caller(), &namespace).await?;
    let tenant_id = uuid::Uuid::parse_str(&tenant.id)
        .map_err(|error| internal_problem(&error, "namespace ID"))?;
    let key = request.extensions().get::<IdempotencyKey>().copied();
    let body: CreateStepUpRequest = read_json(request, state).await?;
    let input = parse_input(address, tenant_id, key, &body)?;
    let step_up = create_domain_step_up(state, account, caller, input).await?;
    let response = StepUpResponse::builder()
        .outcome(WriteOutcome::Done)
        .id(step_up.id)
        .decision(step_up.decision)
        .request(step_up.request)
        .goal(step_up.goal)
        .expires_at(step_up.expires_at)
        .build();
    Ok((StatusCode::CREATED, no_store_headers(), Json(response)).into_response())
}

fn parse_input(
    address: IpAddr,
    tenant_id: uuid::Uuid,
    key: Option<IdempotencyKey>,
    body: &CreateStepUpRequest,
) -> Result<StepUpInput, AuthProblem> {
    let (request, goal, space) = parse_references(body)?;
    let decision = required_text_field("decision", body.decision.as_ref())?;
    let version = body
        .version
        .as_ref()
        .map(|value| {
            value.as_i64().filter(|v| *v > 0).ok_or_else(|| {
                AuthProblem::from(field_problem(
                    "version",
                    "invalid",
                    message!(messages, "auth-validation-failed-step-up-goal-field"),
                ))
            })
        })
        .transpose()?;
    let edit_hash = edit_hash_field(&decision, request.is_some(), version, body)?;
    let (proposal, hash) = proposal_fields(&decision, request.is_some(), body, version)?;
    let password = match body.password.as_ref().map(Secret::expose) {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => {
            require_non_empty("password", value)?;
            Some(Secret::from(value.clone()))
        }
        Some(_) => return Err(malformed().into()),
    };
    Ok(StepUpInput::builder()
        .address(address)
        .tenant_id(tenant_id)
        .request(request)
        .goal(goal)
        .space(space)
        .decision(decision)
        .proposal(proposal)
        .hash(hash)
        .version(version)
        .edit_hash(edit_hash)
        .password(password)
        .key(key)
        .build())
}

fn proposal_fields(
    decision: &str,
    has_request: bool,
    body: &CreateStepUpRequest,
    version: Option<i64>,
) -> Result<(Option<String>, Option<String>), AuthProblem> {
    Ok(match decision {
        "approve" if has_request && version.is_some() => {
            if body.proposal.is_some() || body.hash.is_some() {
                return Err(field_problem(
                    "version",
                    "invalid",
                    message!(messages, "auth-validation-failed-step-up-goal-field"),
                )
                .into());
            }
            (None, None)
        }
        "approve" if has_request => {
            if body.proposal.is_none() && body.hash.is_none() {
                (None, None)
            } else {
                (
                    Some(required_text_field("proposal", body.proposal.as_ref())?),
                    Some(required_text_field("hash", body.hash.as_ref())?),
                )
            }
        }
        "confirm" => {
            if version.is_some() {
                return Err(field_problem(
                    "version",
                    "invalid",
                    message!(messages, "auth-validation-failed-step-up-goal-field"),
                )
                .into());
            }
            for (field, value) in [("proposal", &body.proposal), ("hash", &body.hash)] {
                if value.is_some() {
                    return Err(field_problem(
                        field,
                        "invalid",
                        message!(messages, "auth-validation-failed-step-up-goal-field"),
                    )
                    .into());
                }
            }
            (None, None)
        }
        _ => {
            return Err(field_problem(
                "decision",
                "invalid",
                message!(messages, "auth-validation-failed-step-up-decision"),
            )
            .into());
        }
    })
}

fn parse_references(body: &CreateStepUpRequest) -> Result<StepUpReferences, AuthProblem> {
    let (request, goal, space) = match (&body.request, &body.goal, &body.space) {
        (Some(request), None, None) => (
            Some(required_text_field("request", Some(request))?),
            None,
            None,
        ),
        (None, Some(goal), space) => (
            None,
            Some(required_text_field("goal", Some(goal))?),
            Some(required_text_field("space", space.as_ref())?),
        ),
        (None, None, _) => (Some(required_text_field("request", None)?), None, None),
        _ => {
            return Err(field_problem(
                "request",
                "invalid",
                message!(messages, "auth-validation-failed-step-up-target"),
            )
            .into());
        }
    };
    Ok((request, goal, space))
}

fn required_text_field(field: &str, value: Option<&Value>) -> Result<String, AuthProblem> {
    match value {
        None | Some(Value::Null) => {
            Err(field_problem(field, "required", empty_field_message()).into())
        }
        Some(Value::String(value)) => {
            if value.trim().is_empty() {
                Err(field_problem(field, "required", empty_field_message()).into())
            } else {
                Ok(value.clone())
            }
        }
        Some(_) => Err(malformed().into()),
    }
}

fn edit_hash_field(
    decision: &str,
    has_request: bool,
    version: Option<i64>,
    body: &CreateStepUpRequest,
) -> Result<Option<String>, AuthProblem> {
    let edit_hash = body
        .edit_hash
        .as_ref()
        .map(|value| required_text_field("edit_hash", Some(value)))
        .transpose()?;
    if edit_hash.is_some() && (version.is_none() || decision != "approve" || !has_request) {
        return Err(field_problem(
            "edit_hash",
            "invalid",
            message!(messages, "auth-validation-failed-step-up-goal-field"),
        )
        .into());
    }
    Ok(edit_hash)
}
