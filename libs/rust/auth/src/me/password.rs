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
use lorebay_types::{Secret, Surface};
use serde::Serialize;
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::sessions::EndedCounts;
use crate::account_store::{AccountFeature, AccountFlow, FlowMode, PasswordChangeReason};
use crate::caller::{SignedInAccount, bearer};
use crate::domain::appearance::drain_display_hints;
use crate::domain::password_change::{PasswordChange, change_password};
use crate::domain::password_setup::{PasswordSetup, set_up_password};
use crate::domain::person_sign_in::holds_passwords;
use crate::domain::recovery_proof::{hash_reference, recovery_flow};
use crate::domain::session_end::wait_for_next_second;
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, field_not_accepted_message, field_problem, internal_problem, read_json,
    string_field_message,
};
use crate::repository::session::SessionRepository;
use crate::routes::sessions::{SignedInSession, device_headers, parse_sign_in_languages};
use crate::{AuthState, SecondStepRoute, account_store, messages, verify_web_api_bearer};

/// The documented body; the handler reads it by member to tell the branches apart.
#[derive(Clone, Debug, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[expect(dead_code, reason = "utoipa request body schema")]
pub(crate) struct ChangePasswordRequest {
    /// The new password.
    #[schema(value_type = String)]
    password: Secret<String>,
    /// The code of a setup link that names the account, sent signed out in place of a reference.
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    code: Option<Secret<String>>,
    /// Reference from the sign-in that recovered the account.
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    recovery_reference: Option<Secret<String>>,
    /// Offered language chosen before signing in; accepted only with a setup code.
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    language: Option<String>,
    /// Offered language matched from the browser's Accept-Language header; accepted only with a setup code.
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    language_detected: Option<String>,
}

/// What `change_password` answers: a setup code also signs the browser in.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PasswordChanged {
    ended: EndedCounts,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    session: Option<SignedInSession>,
}

#[utoipa::path(
    patch, path = "/v1/me/password", operation_id = "change_password",
    params(
        ("Idempotency-Key" = String, Header, description = "UUIDv7 for retrying the same password"),
        ("Lorebay-Device" = Option<String>, Header, nullable = false, description = "The browser's device ID, sent with a setup code"),
    ),
    request_body = ChangePasswordRequest,
    responses(
        (status = 200, body = WriteResult<PasswordChanged>, headers(("Cache-Control" = String, description = "no-store"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; session.ended; caller.account_deleted; caller.account_stopped", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Host Entitlements refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only; session.fresh_sign_in_required; session.provider_sign_in_required; session.second_step_required; Host caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "setup_link.ended for a used, expired or replaced code", body = ProblemDocument, content_type = "application/problem+json"),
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
    let released = &state.library.settings().released;
    let setup = released.contains(Surface("sign_in")) && holds_passwords(&state);
    let recovery = recovery_flow(&state).filter(|_| released.contains(Surface("recovery")));
    let settings =
        settings_password_flow(&state).filter(|_| released.contains(Surface("sign_in_security")));
    if !setup && recovery.is_none() && settings.is_none() {
        return Err(feature_unsupported("recovery").into());
    }
    let presented = (&headers, request.extensions().clone());
    let mut body: BTreeMap<String, Secret<Value>> = read_json(request, &state).await?;
    let code = body.remove("code");
    let reference = body.remove("recovery_reference");
    let (flow, reason) = match (code, &reference) {
        (Some(_), Some(_)) => {
            return Err(field_problem(
                "code",
                "invalid",
                message!(messages, "auth-validation-failed-setup-code-or-recovery"),
            )
            .into());
        }
        (Some(_), None) if !setup => return Err(feature_unsupported("sign_in").into()),
        (Some(code), None) => return change_by_code(&state, &headers, code, body).await,
        (None, Some(_)) => recovery_branch(recovery)?,
        (None, None) => session_branch(&state, presented, recovery, settings).await?,
    };
    let caller = caller?;
    let key = require_key(&state, &headers)?;
    let password = string_field("password", body.remove("password"))?;
    let reference = reference.map(reference_field).transpose()?;
    refuse_other_fields(&body)?;

    let reference_hash =
        reference.map(|reference| hash_reference(&state.identity.hash_key, &reference));
    let write = route_write(caller, key, state.clock.now(), reason)?;
    let change = PasswordChange::builder()
        .account_id(caller.account_id)
        .session_id(caller.session_id)
        .credential(bearer(&headers))
        .password(password)
        .reference_hash(reference_hash)
        .write(write)
        .reason(reason)
        .build();
    let ended = change_password(&state, flow, change).await?;
    wait_for_next_second(&state, state.clock.now()).await;
    let body = PasswordChanged::builder()
        .ended(ended_record(ended))
        .build();
    Ok(answer(body))
}

/// Signed out: a setup link's code stands for the sign-in.
async fn change_by_code(
    state: &AuthState,
    headers: &HeaderMap,
    code: Secret<Value>,
    mut body: BTreeMap<String, Secret<Value>>,
) -> Result<Response, AuthProblem> {
    // The link works once, so the key is checked for its form and nothing is replayed.
    require_key(state, headers)?;
    let device = device_headers(headers)?;
    let code = code_field(code)?;
    let password = string_field("password", body.remove("password"))?;
    let language = body.remove("language");
    let detected = body.remove("language_detected");
    refuse_other_fields(&body)?;
    let languages = parse_sign_in_languages(
        state,
        language.as_ref().map(Secret::expose),
        detected.as_ref().map(Secret::expose),
    )?;
    let drain = languages.language.is_some();
    let setup = PasswordSetup::builder()
        .code(code)
        .password(password)
        .device(device)
        .languages(languages)
        .build();
    let set_up = set_up_password(state, setup).await?;
    if drain {
        drain_display_hints(state).await;
    }
    let body = PasswordChanged::builder()
        .ended(ended_record(set_up.ended))
        .session(Some(SignedInSession::from(set_up.session)))
        .build();
    Ok(answer(body))
}

fn settings_password_flow(state: &AuthState) -> Option<FlowMode> {
    let store = &state.identity.account_store;
    if !store
        .capabilities()
        .features
        .contains(&AccountFeature::Password)
    {
        return None;
    }
    if store.clone().database_accounts().is_some() {
        return Some(FlowMode::Run);
    }
    store
        .flow_mode(AccountFlow::SessionToken)
        .filter(|mode| *mode == FlowMode::Hosted)
}

fn recovery_branch(
    recovery: Option<FlowMode>,
) -> Result<(FlowMode, PasswordChangeReason), AuthProblem> {
    recovery
        .map(|flow| (flow, PasswordChangeReason::Recovery))
        .ok_or_else(|| feature_unsupported("recovery").into())
}

async fn session_branch(
    state: &AuthState,
    (headers, extensions): (&HeaderMap, Extensions),
    recovery: Option<FlowMode>,
    settings: Option<FlowMode>,
) -> Result<(FlowMode, PasswordChangeReason), AuthProblem> {
    if is_recovery_session(state, headers, extensions).await? {
        return recovery_branch(recovery);
    }
    settings
        .map(|flow| (flow, PasswordChangeReason::Settings))
        .ok_or_else(|| feature_unsupported("sign_in_security").into())
}

fn require_key(state: &AuthState, headers: &HeaderMap) -> Result<IdempotencyKey, AuthProblem> {
    let kept = state.library.settings().core.write_replay;
    let (Some(key), _) = check_idempotency_headers(headers, kept)? else {
        return Err(field_problem(
            "Idempotency-Key",
            "required",
            message!(messages, "auth-validation-failed-idempotency-key"),
        )
        .into());
    };
    Ok(key)
}

fn refuse_other_fields(body: &BTreeMap<String, Secret<Value>>) -> Result<(), AuthProblem> {
    let Some(field) = body.keys().next() else {
        return Ok(());
    };
    Err(field_problem(field, "invalid", field_not_accepted_message(field)).into())
}

fn ended_record(ended: account_store::EndedCounts) -> EndedCounts {
    EndedCounts::builder()
        .browsers(ended.browsers)
        .cli_sign_ins(ended.cli_sign_ins)
        .tokens(ended.tokens)
        .build()
}

fn answer(body: PasswordChanged) -> Response {
    (no_store_headers(), Json(WriteResult::done(body))).into_response()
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

/// Keeps the session ID for replay checks while digesting account and reason for challenge binding.
fn route_write(
    caller: SignedInAccount,
    key: IdempotencyKey,
    now: SystemTime,
    reason: PasswordChangeReason,
) -> Result<KeyedWrite, AuthProblem> {
    let call = RouteCall::builder()
        .method("PATCH")
        .route("/v1/me/password")
        .object_ids(vec![caller.account_id, caller.session_id])
        .build();
    let digest = if reason == PasswordChangeReason::Settings {
        let challenge_call = RouteCall::builder()
            .method("PATCH")
            .route("/v1/me/password")
            .object_ids(vec![caller.account_id])
            .build();
        RequestDigest::of(&challenge_call, &"settings")
    } else {
        RequestDigest::route_only(&call)
    }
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

fn code_field(value: Secret<Value>) -> Result<Secret<String>, AuthProblem> {
    let code = string_field("code", Some(value))?;
    if code.expose().trim().is_empty() {
        let message = message!(messages, "auth-validation-failed-empty");
        return Err(field_problem("code", "invalid", message).into());
    }
    Ok(code)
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
