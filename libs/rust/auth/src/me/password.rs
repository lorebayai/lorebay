use std::collections::BTreeMap;
use std::time::SystemTime;

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{Extensions, HeaderMap};
use axum::response::{IntoResponse, Response};
use lorebay_http::{
    IdempotencyCaller, IdempotencyKey, KeyedWrite, RequestDigest, RouteCall, WriteResult,
    check_idempotency_headers, feature_unsupported,
};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::sessions::{EndedCounts, SessionsEnded};
use crate::caller::{SignedInAccount, bearer};
use crate::domain::password_change::{PasswordRecovery, recover_password};
use crate::domain::recovery_proof::{hash_reference, recovery_flow};
use crate::domain::session_end::wait_for_next_second;
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, field_not_accepted_message, field_problem, internal_problem, read_json,
    string_field_message,
};
use crate::repository::session::SessionRepository;
use crate::{AuthState, SecondStepRoute, messages, verify_web_api_bearer};

/// The documented body; the handler reads it by member to tell the branches apart.
#[derive(Clone, Debug, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[expect(dead_code, reason = "utoipa request body schema")]
pub(crate) struct ChangePasswordRequest {
    /// The new password.
    #[schema(value_type = String)]
    password: Secret<String>,
    /// Reference from the sign-in that recovered the account.
    #[schema(value_type = String, min_length = 1)]
    recovery_reference: Secret<String>,
}

#[utoipa::path(
    patch, path = "/v1/me/password", operation_id = "change_password",
    params(("Idempotency-Key" = String, Header, description = "UUIDv7 for retrying the same password")),
    request_body = ChangePasswordRequest,
    responses(
        (status = 200, body = WriteResult<SessionsEnded>, headers(("Cache-Control" = String, description = "no-store"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; session.ended; caller.account_deleted; caller.account_stopped", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Host Entitlements refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only; session.fresh_sign_in_required; session.provider_sign_in_required; session.second_step_required; Host caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; password.unchanged; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn change(
    State(state): State<AuthState>,
    caller: Result<SignedInAccount, AuthProblem>,
    headers: HeaderMap,
    request: Request,
) -> Result<Response, AuthProblem> {
    let presented = (&headers, request.extensions().clone());
    let mut body: BTreeMap<String, Secret<Value>> = read_json(request, &state).await?;
    let code = body.remove("code");
    let reference = body.remove("recovery_reference");
    require_built_branch(&state, presented, code.as_ref(), reference.as_ref()).await?;
    let Some(flow) = recovery_flow(&state) else {
        return Err(feature_unsupported("recovery").into());
    };
    let caller = caller?;
    let (Some(key), _) = check_idempotency_headers(&headers)? else {
        return Err(field_problem(
            "Idempotency-Key",
            "required",
            message!(messages, "auth-validation-failed-idempotency-key"),
        )
        .into());
    };
    let password = string_field("password", body.remove("password"))?;
    let reference = reference.map(reference_field).transpose()?;
    if let Some(field) = body.keys().next() {
        return Err(field_problem(field, "invalid", field_not_accepted_message(field)).into());
    }

    let reference_hash =
        reference.map(|reference| hash_reference(&state.identity.hash_key, &reference));
    let write = route_write(caller, key, state.clock.now())?;
    let recovery = PasswordRecovery::builder()
        .account_id(caller.account_id)
        .session_id(caller.session_id)
        .credential(bearer(&headers))
        .password(password)
        .reference_hash(reference_hash)
        .write(write)
        .build();
    let ended = recover_password(&state, flow, recovery).await?;
    wait_for_next_second(&state, state.clock.now()).await;
    let ended = EndedCounts::builder()
        .browsers(ended.browsers)
        .cli_sign_ins(ended.cli_sign_ins)
        .tokens(ended.tokens)
        .build();
    let body = SessionsEnded::builder().ended(ended).build();
    Ok((no_store_headers(), Json(WriteResult::done(body))).into_response())
}

/// A code asks for a setup link's password and no proof for Settings, and neither is built.
async fn require_built_branch(
    state: &AuthState,
    (headers, extensions): (&HeaderMap, Extensions),
    code: Option<&Secret<Value>>,
    reference: Option<&Secret<Value>>,
) -> Result<(), AuthProblem> {
    match (code, reference) {
        (Some(_), Some(_)) => Err(field_problem(
            "code",
            "invalid",
            message!(messages, "auth-validation-failed-setup-code-or-recovery"),
        )
        .into()),
        (Some(_), None) => Err(feature_unsupported("sign_in").into()),
        (None, Some(_)) => Ok(()),
        (None, None) if is_recovery_session(state, headers, extensions).await? => Ok(()),
        (None, None) => Err(feature_unsupported("sign_in_security").into()),
    }
}

/// Whether the bearer's session came from a recovery, its second step passed or not.
async fn is_recovery_session(
    state: &AuthState,
    headers: &HeaderMap,
    mut extensions: Extensions,
) -> Result<bool, AuthProblem> {
    extensions.insert(SecondStepRoute);
    let Ok(Some(verified)) = verify_web_api_bearer(state, headers, &extensions).await else {
        return Ok(false);
    };
    let Ok(session_id) = Uuid::parse_str(&verified.session) else {
        return Ok(false);
    };
    let session = SessionRepository::builder()
        .connection(state.database.connection())
        .build()
        .by_id(session_id)
        .await
        .map_err(|error| internal_problem(&error, "password change session"))?;
    Ok(session.is_some_and(|session| session.recovery_expires_at.is_some()))
}

/// The password is a secret, so the write digests its route alone and keeps no form of it.
fn route_write(
    caller: SignedInAccount,
    key: IdempotencyKey,
    now: SystemTime,
) -> Result<KeyedWrite, AuthProblem> {
    let call = RouteCall::builder()
        .method("PATCH")
        .route("/v1/me/password")
        .object_ids(vec![caller.account_id, caller.session_id])
        .build();
    let digest = RequestDigest::route_only(&call)
        .map_err(|error| internal_problem(&error, "password change claim"))?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(caller.account_id))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(now)
        .build())
}

fn string_field(field: &str, value: Option<Secret<Value>>) -> Result<Secret<String>, AuthProblem> {
    match value.as_ref().map(Secret::expose) {
        Some(Value::String(value)) => Ok(Secret::from(value.clone())),
        _ => Err(field_problem(field, "invalid", string_field_message()).into()),
    }
}

fn reference_field(value: Secret<Value>) -> Result<Secret<String>, AuthProblem> {
    string_field("recovery_reference", Some(value))
        .ok()
        .filter(|reference| !reference.expose().trim().is_empty())
        .ok_or_else(|| {
            field_problem(
                "recovery_reference",
                "invalid",
                message!(messages, "auth-validation-failed-recovery-reference"),
            )
            .into()
        })
}
