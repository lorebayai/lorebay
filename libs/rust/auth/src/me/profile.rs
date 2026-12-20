use axum::Json;
use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    AccountCall, ActorChannel, CallerError, PersonError, TenantError, TenantInputError, TenantSlug,
    WriteOperation,
};
use lorebay_http::{ApiTime, IdempotencyCaller, IdempotencyKey, RouteCall, WriteResult};
use lorebay_problem::{Problem, ProblemDocument};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use typed_builder::TypedBuilder;
use url::Position;
use utoipa::ToSchema;

use crate::AuthState;
use crate::caller::PersonAccount;
use crate::domain::named_agents::build_keyed_write;
use crate::domain::profile::{
    ProfileChange, ProfileError, change_profile_keyed, read_profile, validate_name,
    validate_time_zone,
};
use crate::entity::account;
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, PROFILE_USERNAME_FIXED, field_problem, idempotency_problem, internal_problem,
    not_found_problem, read_json,
};

/// An account's profile, with its Personal namespace slug as the username.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountRecord {
    id: String,
    name: String,
    username: String,
    username_confirmed: bool,
    #[schema(required = true)]
    email: Option<String>,
    /// Always null.
    #[schema(required = true)]
    email_change: Option<Value>,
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
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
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
) -> Result<Json<AccountRecord>, AuthProblem> {
    let (account, username) = read_profile(&state, caller.account_id)
        .await
        .map_err(|error| profile_problem(error, &state, ""))?;
    Ok(Json(AccountRecord::from_parts(account, username)))
}

impl AccountRecord {
    pub(crate) fn from_parts(account: account::Model, username: String) -> Self {
        Self::builder()
            .id(account.id.to_string())
            .name(account.name)
            .username(username)
            .username_confirmed(account.username_confirmed_at.is_some())
            .email(account.email)
            .email_change(None)
            .time_zone(account.time_zone)
            .photo(None)
            .updated_at(ApiTime(account.updated_at.to_utc()))
            .build()
    }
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
}

#[utoipa::path(
    patch, path = "/v1/me/profile", operation_id = "change_profile",
    request_body = ChangeProfileRequest,
    responses(
        (status = 200, body = WriteResult<AccountRecord>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; session.ended; cli_sign_in.ended; caller.account_deleted", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Host Entitlements refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; Host caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "profile.username_fixed; tenant.slug_taken", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
)]
pub(crate) async fn change(
    State(state): State<AuthState>,
    caller: PersonAccount,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let body: Map<String, Value> = read_json(request, &state).await?;
    let change = parse_change(&body)?;
    let username = change
        .username
        .as_ref()
        .map_or("", TenantSlug::as_str)
        .to_owned();
    let payload = json!({"name": change.name, "username": change.username.as_ref().map(TenantSlug::as_str), "time_zone": change.time_zone});
    let keyed = key
        .map(|key| {
            build_keyed_write(
                IdempotencyCaller::Account(caller.account_id),
                &payload,
                key,
                RouteCall::builder()
                    .method("PATCH")
                    .route("/v1/me/profile")
                    .object_ids([caller.account_id])
                    .build(),
                state.clock.now(),
            )
        })
        .transpose()
        .map_err(|error| internal_problem(error.as_ref(), "profile claim"))?;
    let call = AccountCall {
        account_id: caller.account_id,
        operation: WriteOperation::ChangeProfile.into(),
        channel: if caller.cli_tenant_id.is_some() {
            ActorChannel::Cli
        } else {
            ActorChannel::Web
        },
    };
    change_profile_keyed(
        &state,
        caller.account_id,
        change,
        keyed.as_ref(),
        Some(call),
    )
    .await
    .map_err(|error| profile_problem(error, &state, &username))?;
    let (account, username) = read_profile(&state, caller.account_id)
        .await
        .map_err(|error| profile_problem(error, &state, &username))?;
    Ok((
        no_store_headers(),
        Json(WriteResult::done(AccountRecord::from_parts(
            account, username,
        ))),
    )
        .into_response())
}

fn parse_change(body: &Map<String, Value>) -> Result<ProfileChange, AuthProblem> {
    for (field, value) in body {
        if !matches!(field.as_str(), "name" | "username" | "time_zone") {
            return Err(field_problem(field, "unknown", "Unknown profile field.").into());
        }
        if !value.is_string() {
            return Err(field_problem(field, "invalid", "Send a string.").into());
        }
    }
    let request: ChangeProfileRequest = serde_json::from_value(Value::Object(body.clone()))
        .map_err(|error| internal_problem(&error, "profile input"))?;
    let name = request.name.as_deref();
    if let Some(name) = name {
        validate_name(name).map_err(|_| invalid_name())?;
    }
    let username = request
        .username
        .as_deref()
        .map(|value| TenantSlug::try_from(value.to_owned()).map_err(username_input_problem))
        .transpose()?;
    let time_zone = request
        .time_zone
        .as_deref()
        .map(|value| validate_time_zone(value).map_err(|_| invalid_time_zone()))
        .transpose()?;
    Ok(ProfileChange::builder()
        .name(name.map(str::to_owned))
        .username(username)
        .time_zone(time_zone)
        .build())
}

fn invalid_name() -> AuthProblem {
    field_problem("name", "invalid", "A name has 1 to 100 characters.").into()
}

fn invalid_time_zone() -> AuthProblem {
    field_problem("time_zone", "invalid", "Give an IANA time zone.").into()
}

pub(crate) fn username_input_problem(error: TenantInputError) -> AuthProblem {
    let detail = match error {
        TenantInputError::ReservedSlug => "That username is reserved.".to_owned(),
        error => error.to_string(),
    };
    field_problem("username", "invalid", detail).into()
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
        ProfileError::NotFound => not_found_problem().into(),
        ProfileError::InvalidTimeZone => invalid_time_zone(),
        ProfileError::Person(PersonError::InvalidName) => invalid_name(),
        ProfileError::Tenant(TenantError::SlugTaken { suggestion }) => {
            let host = &state.bases.web[Position::BeforeHost..Position::AfterPort];
            AuthProblem::slug_taken(
                format!("{host}/{username} is taken. Try {host}/{suggestion}."),
                suggestion,
            )
        }
        ProfileError::Tenant(TenantError::Input(error)) => username_input_problem(error),
        ProfileError::UsernameFixed => Problem::builder()
            .code(PROFILE_USERNAME_FIXED)
            .detail(error.to_string())
            .build()
            .into(),
        error => internal_problem(&error, "profile change").into(),
    }
}
