use axum::Json;
use axum::extract::{Request, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    AccountCall, ActorChannel, CallerError, PersonError, TenantError, TenantInputError, TenantSlug,
    WriteOperation,
};
use lorebay_database::begin_read;
use lorebay_http::{
    ApiTime, IdempotencyCaller, IdempotencyKey, RouteCall, WriteResult, feature_unsupported,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_problem::{Problem, ProblemDocument};
use lorebay_types::Secret;
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use url::Position;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::AuthState;
use crate::account_store::{AccountFeature, AccountFlow, EmailChangeAddress, FlowMode};
use crate::caller::{PersonAccount, bearer};
use crate::domain::email_change::{EmailChangeInput, request_email_change};
use crate::domain::named_agents::build_keyed_write;
use crate::domain::profile::{
    ProfileChange, ProfileError, ProfileSnapshot, change_profile_keyed, read_profile,
    validate_name_form, validate_time_zone,
};
use crate::inbound::usernames::suggest_username;
use crate::messages;
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, PROFILE_USERNAME_FIXED, TENANT_SLUG_LIMIT, field_problem, idempotency_problem,
    internal_problem, name_too_long_message, not_found_problem, person_name_message, read_json,
    string_field_message, time_zone_message,
};
use crate::sign_up_policy::address::normalized_address;

/// A pending email change on an account's profile.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct EmailChangeRecord {
    new_address: String,
    confirmed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[builder(default = None)]
    links_sent: Option<Vec<String>>,
}

/// An account's profile, with the slug of the person's own org as the username.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountRecord {
    id: String,
    name: String,
    username: String,
    username_confirmed: bool,
    #[schema(required = true)]
    email: Option<String>,
    #[schema(required = true)]
    email_change: Option<EmailChangeRecord>,
    time_zone: String,
    #[schema(required = true)]
    photo: Option<String>,
    updated_at: ApiTime,
}

#[utoipa::path(
    get,
    path = "/v1/me/profile",
    operation_id = "get_profile",
    responses(
        (status = 200, body = AccountRecord),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn read(
    State(state): State<AuthState>,
    caller: PersonAccount,
    headers: HeaderMap,
) -> Result<Json<AccountRecord>, AuthProblem> {
    let profile = read_profile(&state, caller.account_id)
        .await
        .map_err(|error| profile_problem(error, &state, ""))?;
    Ok(Json(
        AccountRecord::read(&state, browser_credential(&caller, &headers), profile).await,
    ))
}

pub(crate) fn browser_credential(
    caller: &PersonAccount,
    headers: &HeaderMap,
) -> Option<Secret<String>> {
    bearer(headers).filter(|_| caller.cli_tenant_id.is_none())
}

impl AccountRecord {
    pub(crate) async fn read(
        state: &AuthState,
        credential: Option<Secret<String>>,
        profile: ProfileSnapshot,
    ) -> Self {
        let email_change = match profile.email_change {
            Some(row) => {
                let confirmed = confirmed_email_change_addresses(
                    state,
                    credential.as_ref(),
                    &profile.account.id.to_string(),
                    profile.account.email.as_deref(),
                    &row.new_address,
                )
                .await;
                Some(
                    EmailChangeRecord::builder()
                        .new_address(row.new_address)
                        .confirmed(confirmed)
                        .build(),
                )
            }
            None => None,
        };
        Self::builder()
            .id(profile.account.id.to_string())
            .name(profile.account.name)
            .username(profile.username)
            .username_confirmed(profile.account.username_confirmed_at.is_some())
            .email(profile.account.email)
            .email_change(email_change)
            .time_zone(profile.account.time_zone)
            .photo(None)
            .updated_at(ApiTime(profile.account.updated_at.to_utc()))
            .build()
    }
}

async fn confirmed_email_change_addresses(
    state: &AuthState,
    credential: Option<&Secret<String>>,
    account_id: &str,
    current_address: Option<&str>,
    new_address: &str,
) -> Vec<String> {
    let call =
        state
            .identity
            .account_store
            .email_change_confirmed(credential, account_id, new_address);
    let reported = match timeout(state.settings.quick_request_timeout, call).await {
        Ok(Ok(confirmed)) => confirmed,
        Ok(Err(_)) => {
            tracing::warn!(
                reason = "store_failed",
                "email change confirmation read failed"
            );
            return Vec::new();
        }
        Err(_) => {
            tracing::warn!(reason = "timeout", "email change confirmation read failed");
            return Vec::new();
        }
    };
    let mut addresses = Vec::new();
    if reported.contains(&EmailChangeAddress::Current)
        && let Some(current) = current_address
    {
        addresses.push(current.to_owned());
    }
    if reported.contains(&EmailChangeAddress::New)
        && !addresses.iter().any(|existing| existing == new_address)
    {
        addresses.push(new_address.to_owned());
    }
    addresses
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeProfileRequest {
    #[schema(nullable = false)]
    name: Option<String>,
    #[schema(nullable = false)]
    username: Option<String>,
    #[schema(nullable = false)]
    time_zone: Option<String>,
    #[expect(dead_code, reason = "utoipa request body schema for email changes")]
    #[schema(nullable = false)]
    email: Option<String>,
}

#[utoipa::path(
    patch, path = "/v1/me/profile", operation_id = "change_profile",
    description = "An email change on database accounts requires a browser session, a fresh sign-in and an Idempotency-Key. The current confirmed address changes nothing.",
    request_body = ChangeProfileRequest,
    responses(
        (status = 200, body = WriteResult<AccountRecord>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; session.ended; cli_sign_in.ended; caller.account_deleted; caller.account_stopped", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Host Entitlements refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; caller.browser_only; session.fresh_sign_in_required; session.provider_sign_in_required; Host caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "profile.email_unavailable; profile.username_fixed; tenant.slug_limit; tenant.slug_taken", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.locked", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
)]
pub(crate) async fn change(
    State(state): State<AuthState>,
    caller: PersonAccount,
    key: Option<IdempotencyKey>,
    headers: HeaderMap,
    request: Request,
) -> Result<Response, AuthProblem> {
    let body: Map<String, Value> = read_json(request, &state).await?;
    if body.contains_key("email") {
        let record = change_email(&state, &caller, key, &headers, &body).await?;
        return Ok((no_store_headers(), Json(WriteResult::done(record))).into_response());
    }
    let change = match parse_change(&body) {
        Ok(change) => change,
        Err(ParseChangeError::Username(problem, raw)) => {
            return Err(with_username_suggestion(&state, &raw, None, problem).await);
        }
        Err(ParseChangeError::Other(problem)) => return Err(problem),
    };
    let username = change
        .username
        .as_ref()
        .map_or("", TenantSlug::as_str)
        .to_owned();
    let payload = json!({"name": change.name, "username": change.username.as_ref().map(TenantSlug::as_str), "time_zone": change.time_zone});
    let keyed = key
        .map(|key| keyed_write(&state, caller.account_id, &payload, key))
        .transpose()
        .map_err(|error| internal_problem(error.as_ref(), "profile claim"))?;
    change_profile_keyed(
        &state,
        caller.account_id,
        change,
        keyed.as_ref(),
        Some(account_call(&caller)),
    )
    .await
    .map_err(|error| profile_problem(error, &state, &username))?;
    let profile = read_profile(&state, caller.account_id)
        .await
        .map_err(|error| profile_problem(error, &state, &username))?;
    Ok((
        no_store_headers(),
        Json(WriteResult::done(
            AccountRecord::read(&state, browser_credential(&caller, &headers), profile).await,
        )),
    )
        .into_response())
}

async fn change_email(
    state: &AuthState,
    caller: &PersonAccount,
    key: Option<IdempotencyKey>,
    headers: &HeaderMap,
    body: &Map<String, Value>,
) -> Result<AccountRecord, AuthProblem> {
    let store = &state.identity.account_store;
    let Some(mode) = store.flow_mode(AccountFlow::EmailChange).filter(|_| {
        store
            .capabilities()
            .features
            .contains(&AccountFeature::EmailChange)
    }) else {
        return Err(feature_unsupported("email_change").into());
    };
    let local = state.identity.database_accounts.is_some();
    if (mode == FlowMode::Hosted || local) && caller.cli_tenant_id.is_some() {
        return Err(AuthProblem::browser_only(state));
    }
    let key = if local {
        Some(super::password::require_key(state, headers)?)
    } else {
        key
    };
    let address = parse_email_address(body)?;
    let payload = json!({"email": address});
    let keyed = key
        .map(|key| keyed_write(state, caller.account_id, &payload, key))
        .transpose()
        .map_err(|error| internal_problem(error.as_ref(), "profile email claim"))?;
    let input = EmailChangeInput::builder()
        .account_id(caller.account_id)
        .session_id(caller.cli_tenant_id.is_none().then_some(caller.session_id))
        .credential(browser_credential(caller, headers))
        .address(address)
        .key(
            key.unwrap_or_else(|| IdempotencyKey::mint(state.library.settings().core.write_replay)),
        )
        .keyed(keyed)
        .call(account_call(caller))
        .build();
    let pending_id = request_email_change(state, input).await?;
    let profile = read_profile(state, caller.account_id)
        .await
        .map_err(|error| profile_problem(error, state, ""))?;
    let links_sent = profile
        .email_change
        .as_ref()
        .filter(|row| Some(row.id) == pending_id)
        .map(|row| serde_json::from_value::<Vec<String>>(row.addresses.clone()))
        .transpose()
        .map_err(|error| internal_problem(&error, "profile email links"))?;
    let mut record = AccountRecord::read(state, browser_credential(caller, headers), profile).await;
    if let Some(email_change) = &mut record.email_change {
        email_change.links_sent = links_sent;
    }
    Ok(record)
}

fn parse_email_address(body: &Map<String, Value>) -> Result<String, AuthProblem> {
    if body.len() > 1 {
        return Err(field_problem(
            "email",
            "invalid",
            message!(messages, "auth-validation-failed-email-alone"),
        )
        .into());
    }
    let Some(raw) = body.get("email").and_then(Value::as_str) else {
        return Err(field_problem("email", "invalid", string_field_message()).into());
    };
    normalized_address(raw).ok_or_else(|| {
        field_problem(
            "email",
            "invalid",
            message!(messages, "auth-validation-failed-email-example"),
        )
        .into()
    })
}

fn keyed_write(
    state: &AuthState,
    account_id: Uuid,
    payload: &Value,
    key: IdempotencyKey,
) -> Result<lorebay_http::KeyedWrite, anyhow::Error> {
    build_keyed_write(
        IdempotencyCaller::Account(account_id),
        payload,
        key,
        RouteCall::builder()
            .method("PATCH")
            .route("/v1/me/profile")
            .object_ids([account_id])
            .build(),
        state.clock.now(),
    )
}

fn account_call(caller: &PersonAccount) -> AccountCall {
    AccountCall {
        account_id: caller.account_id,
        operation: WriteOperation::ChangeProfile.into(),
        channel: if caller.cli_tenant_id.is_some() {
            ActorChannel::Cli
        } else {
            ActorChannel::Web
        },
    }
}

enum ParseChangeError {
    Other(AuthProblem),
    Username(AuthProblem, String),
}

fn parse_change(body: &Map<String, Value>) -> Result<ProfileChange, ParseChangeError> {
    for (field, value) in body {
        if !matches!(field.as_str(), "name" | "username" | "time_zone") {
            return Err(ParseChangeError::Other(
                field_problem(
                    field,
                    "unknown",
                    message!(messages, "auth-validation-failed-profile-field"),
                )
                .into(),
            ));
        }
        if !value.is_string() {
            return Err(ParseChangeError::Other(
                field_problem(field, "invalid", string_field_message()).into(),
            ));
        }
    }
    let request: ChangeProfileRequest = serde_json::from_value(Value::Object(body.clone()))
        .map_err(|error| {
            ParseChangeError::Other(internal_problem(&error, "profile input").into())
        })?;
    let name = request.name.as_deref();
    if let Some(name) = name {
        validate_name_form(name).map_err(|_| ParseChangeError::Other(invalid_name()))?;
    }
    let username = request
        .username
        .as_deref()
        .map(|value| {
            TenantSlug::try_from(value.to_owned()).map_err(|error| {
                ParseChangeError::Username(username_input_problem(error), value.to_owned())
            })
        })
        .transpose()?;
    let time_zone = request
        .time_zone
        .as_deref()
        .map(|value| {
            validate_time_zone(value).map_err(|_| ParseChangeError::Other(invalid_time_zone()))
        })
        .transpose()?;
    Ok(ProfileChange::builder()
        .name(name.map(str::to_owned))
        .username(username)
        .time_zone(time_zone)
        .build())
}

fn invalid_name() -> AuthProblem {
    field_problem("name", "invalid", person_name_message()).into()
}

fn invalid_time_zone() -> AuthProblem {
    field_problem("time_zone", "invalid", time_zone_message()).into()
}

pub(crate) fn username_input_problem(error: TenantInputError) -> AuthProblem {
    let detail = match error {
        TenantInputError::ReservedSlug => {
            message!(messages, "auth-validation-failed-username-reserved")
        }
        error => error.message(),
    };
    field_problem("username", "invalid", detail).into()
}

pub(crate) async fn attach_username_suggestion(
    tx: &DatabaseTransaction,
    raw: &str,
    name: Option<&str>,
    problem: AuthProblem,
    batch: u64,
) -> AuthProblem {
    let Ok(suggestion) = suggest_username(tx, Some(raw), name, batch).await else {
        return problem;
    };
    let mut inner = problem.into_problem();
    #[expect(
        clippy::disallowed_methods,
        reason = "the suggestion is a name, not a sentence"
    )]
    let value = Message::verbatim(suggestion.as_str().to_owned());
    inner.suggestion = Some(value);
    inner.into()
}

pub(crate) async fn with_username_suggestion(
    state: &AuthState,
    raw: &str,
    name: Option<&str>,
    problem: AuthProblem,
) -> AuthProblem {
    let Ok(read) = begin_read(state.database.connection()).await else {
        return problem;
    };
    let enriched = attach_username_suggestion(
        &read,
        raw,
        name,
        problem,
        state.library.settings().core.new_name_tries,
    )
    .await;
    let _ = read.commit().await;
    enriched
}

pub(crate) fn profile_problem(
    error: ProfileError,
    state: &AuthState,
    username: &str,
) -> AuthProblem {
    match error {
        ProfileError::Idempotency(error) => idempotency_problem(error),
        ProfileError::Caller(error) => error.into(),
        ProfileError::AccountDeleted => CallerError::AccountDeleted.into(),
        ProfileError::AccountStopped => CallerError::AccountStopped.into(),
        ProfileError::NotFound => not_found_problem().into(),
        ProfileError::InvalidTimeZone => invalid_time_zone(),
        ProfileError::Person(PersonError::InvalidName) => invalid_name(),
        ProfileError::Person(PersonError::NameTooLong(over)) => {
            field_problem("name", "invalid", name_too_long_message(over)).into()
        }
        ProfileError::Tenant(TenantError::SlugTaken { suggestion }) => {
            let host = &state.bases.web[Position::BeforeHost..Position::AfterPort];
            AuthProblem::slug_taken(
                message!(
                    messages,
                    "auth-tenant-slug-taken-username",
                    host = MessageValue::Text(host.to_owned()),
                    username = MessageValue::Text(username.to_owned()),
                    suggestion = MessageValue::Text(suggestion.clone())
                ),
                suggestion,
            )
        }
        ProfileError::Tenant(TenantError::SlugLimit { max, .. }) => Problem::builder()
            .code(TENANT_SLUG_LIMIT)
            .detail(message!(
                messages,
                "auth-tenant-slug-limit-username",
                max = MessageValue::Count(i64::from(max.get()))
            ))
            .build()
            .into(),
        ProfileError::Tenant(TenantError::Input(error)) => username_input_problem(error),
        ProfileError::UsernameFixed => Problem::builder()
            .code(PROFILE_USERNAME_FIXED)
            .detail(error.message())
            .build()
            .into(),
        error => internal_problem(&error, "profile change").into(),
    }
}
