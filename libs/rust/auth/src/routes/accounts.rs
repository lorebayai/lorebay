use std::net::IpAddr;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_core::{TenantError, TenantKind, TenantSlug, tenant_slug_availability};
use lorebay_database::begin_read;
use lorebay_http::{
    ClientIp, RequestLanguage, check_idempotency_headers, feature_unsupported, malformed, present,
    validation_failed,
};
use lorebay_messages::{Message, message};
use lorebay_problem::{InvalidField, Problem, ProblemDocument};
use lorebay_types::{Secret, Surface};
use sea_orm::{DbErr, SqlErr};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use utoipa::ToSchema;

use super::sessions::{CreateSessionResponse, device_headers, parse_sign_in_languages};
use crate::PasswordSettings;
use crate::bot_check::verify_bot_check;
use crate::database_accounts::{password_rule, prepare_password};
use crate::domain::appearance::drain_display_hints;
use crate::domain::profile::{validate_name, validate_time_zone};
use crate::domain::session::retry_at;
use crate::domain::sign_up::{
    SignUp, SignUpDetails, SignUpError, check_link, check_policy, confirmed_address_in_use, sign_up,
};
use crate::me::profile::{attach_username_suggestion, profile_problem, username_input_problem};
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, SETUP_LINK_ENDED, name_length_message, read_json, sign_up_not_allowed,
    time_zone_message,
};
use crate::rate_limit::{RateLimitError, SIGN_UP_PREFIX, check_rate_limit};
use crate::repository::setup_link::{CODE_LABEL, SetupLinkRepository};
use crate::sign_up_policy::address::address_key;
use crate::sign_up_policy::normalized_address;
use crate::{AccountFeature, AccountFlow, AuthState, FlowMode, messages};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateAccountRequest {
    name: String,
    email: String,
    username: String,
    #[schema(value_type = String)]
    password: Secret<String>,
    time_zone: String,
    #[serde(rename = "bot_check")]
    #[schema(value_type = Option<String>)]
    _bot_check: Option<Secret<String>>,
    #[schema(value_type = Option<String>)]
    code: Option<Secret<String>>,
    /// Receipt of an earlier sign-up. Accepted without replacing an account.
    #[serde(rename = "replaces")]
    #[schema(value_type = Option<String>)]
    _replaces: Option<Secret<String>>,
    /// Offered language chosen before signing in; adopted by the new account.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    language: Option<serde_json::Value>,
    /// Offered language matched from the browser's Accept-Language header.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    language_detected: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct SignUpChallenge {
    code: Option<IgnoredAny>,
    bot_check: Option<Secret<String>>,
}

#[derive(Serialize, ToSchema)]
struct CreateAccountResponse {
    email: String,
    email_confirmation: EmailConfirmation,
    #[schema(value_type = String)]
    sign_up: Secret<String>,
    #[serde(flatten)]
    session: CreateSessionResponse,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum EmailConfirmation {
    NotNeeded,
}

#[utoipa::path(
    post,
    path = "/v1/me/account",
    operation_id = "create_account",
    description = "Create a database account with a live setup link and start its browser session. With a code, the sign_in surface applies. Without a code, the sign_up surface applies.",
    security(()),
    params(("Lorebay-Device" = String, Header, description = "One 256-bit device identifier encoded as unpadded base64url")),
    request_body = CreateAccountRequest,
    responses(
        (status = 201, body = CreateAccountResponse, headers(("Cache-Control" = String, description = "no-store"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "sign_up.not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "setup_link.ended; tenant.slug_taken", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; bot_check.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.locked", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn create(
    State(state): State<AuthState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    language: Option<Extension<RequestLanguage>>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let headers = request.headers().clone();
    let request = read_sign_up_request(&state, address, &headers, request).await?;
    let code = request.code.as_ref().ok_or_else(sign_up_not_allowed)?;
    let languages = parse_sign_in_languages(
        &state,
        request.language.as_ref(),
        request.language_detected.as_ref(),
    )?;
    limit_sign_up(&state, address).await?;

    let code_hash = state
        .identity
        .hash_key
        .keyed_hash(CODE_LABEL, code.expose());
    let email = normalized_address(&request.email).map(|email| {
        let key = address_key(&state.identity.hash_key, &email);
        (email, key)
    });
    let details = read_sign_up(&state, &request, code, &code_hash, email).await?;
    let device = device_headers(&headers)?;
    let password = prepare_password(&state, None, request.password)
        .await
        .map_err(anyhow::Error::from)?;
    let mut receipt = [0; 32];
    getrandom::fill(&mut receipt).map_err(anyhow::Error::from)?;
    let drain = languages.language.is_some();
    let signup = SignUp {
        details,
        code,
        code_hash,
        password,
        device,
        language_detected: language.and_then(|Extension(language)| language.asked),
        languages,
    };
    let session = sign_up(&state, &signup)
        .await
        .map_err(|error| sign_up_problem(error, &state, signup.details.username.as_str()))?;
    if drain {
        drain_display_hints(&state).await;
    }
    Ok((
        StatusCode::CREATED,
        no_store_headers(),
        Json(CreateAccountResponse {
            email: signup.details.email,
            email_confirmation: EmailConfirmation::NotNeeded,
            sign_up: Secret::from(URL_SAFE_NO_PAD.encode(receipt)),
            session: session.into(),
        }),
    )
        .into_response())
}

async fn read_sign_up_request(
    state: &AuthState,
    address: IpAddr,
    headers: &HeaderMap,
    request: Request,
) -> Result<CreateAccountRequest, AuthProblem> {
    let checks_bots = state.bot_check.capabilities().provider.is_some();
    if !checks_bots {
        check_idempotency_headers(headers, state.library.settings().core.write_replay)?;
    }
    let released = &state.library.settings().released;
    if !released.contains(Surface("sign_in")) && !released.contains(Surface("sign_up")) {
        return Err(feature_unsupported("sign_in").into());
    }
    if !checks_bots {
        let request: CreateAccountRequest = read_json(request, state).await?;
        require_sign_up_surface(state, request.code.is_some())?;
        return Ok(request);
    }

    let body: Secret<Box<RawValue>> = read_json(request, state).await?;
    let json = body.expose().get();
    if !json.starts_with('{') {
        return Err(malformed().into());
    }
    let challenge: SignUpChallenge = serde_json::from_str(json).map_err(|_| malformed())?;
    require_sign_up_surface(state, challenge.code.is_some())?;
    verify_bot_check(state, challenge.bot_check.as_ref(), Some(address)).await?;
    check_idempotency_headers(headers, state.library.settings().core.write_replay)?;
    serde_json::from_str(json).map_err(|_| malformed().into())
}

fn require_sign_up_surface(state: &AuthState, has_code: bool) -> Result<(), AuthProblem> {
    let surface = if has_code { "sign_in" } else { "sign_up" };
    if !state.library.settings().released.contains(Surface(surface)) {
        return Err(feature_unsupported(surface).into());
    }
    require_database_sign_up(state)
}

fn require_database_sign_up(state: &AuthState) -> Result<(), AuthProblem> {
    let store = state.account_store();
    let capabilities = store.capabilities();
    if state.identity.database_accounts.is_none()
        || !capabilities.features.contains(&AccountFeature::SignUp)
        || store.flow_mode(AccountFlow::SignUp) != Some(FlowMode::Run)
        || capabilities.confirmation_link
    {
        return Err(feature_unsupported("sign_up").into());
    }
    Ok(())
}

async fn read_sign_up(
    state: &AuthState,
    request: &CreateAccountRequest,
    code: &Secret<String>,
    code_hash: &str,
    address: Option<(String, String)>,
) -> Result<SignUpDetails, AuthProblem> {
    let read = begin_read(state.database.connection())
        .await
        .map_err(anyhow::Error::from)?;
    let link = SetupLinkRepository::builder()
        .connection(&read)
        .build()
        .by_code_hash(code_hash)
        .await
        .map_err(anyhow::Error::from)?;
    let key = address.as_ref().map(|(_, key)| key.as_str());
    let problem = |error| sign_up_problem(error, state, &request.username);
    check_link(state, link, key).map_err(problem)?;
    if let Some((email, _)) = &address {
        check_policy(state, &read, email, code)
            .await
            .map_err(problem)?;
    }
    let email_taken = match key {
        Some(key) => confirmed_address_in_use(&read, key).await?,
        None => false,
    };
    let details = match validate_details(request, address, (email_taken, &state.settings.password))
    {
        Ok(details) => details,
        Err(problem) => {
            if TenantSlug::try_from(request.username.clone()).is_err() {
                let name = request.name.trim();
                let name = (!name.is_empty()).then_some(name);
                return Err(
                    attach_username_suggestion(&read, &request.username, name, problem).await,
                );
            }
            return Err(problem);
        }
    };
    let available = tenant_slug_availability(&read, &details.username, TenantKind::Personal)
        .await
        .map_err(anyhow::Error::from)?;
    if let Some(suggestion) = available.suggestion {
        return Err(profile_problem(
            TenantError::SlugTaken { suggestion }.into(),
            state,
            details.username.as_str(),
        ));
    }
    read.commit().await.map_err(anyhow::Error::from)?;
    Ok(details)
}

fn validate_details(
    request: &CreateAccountRequest,
    address: Option<(String, String)>,
    (email_taken, rule): (bool, &PasswordSettings),
) -> Result<SignUpDetails, AuthProblem> {
    let mut errors = Vec::new();
    let name = request.name.trim();
    if validate_name(name).is_err() {
        errors.push(invalid("name", name_length_message()));
    }
    if let Err(error) = password_rule(&request.password, rule) {
        errors.push(invalid("password", error.message()));
    }
    let username = TenantSlug::try_from(request.username.clone()).map_err(|error| {
        errors.extend(username_input_problem(error).into_problem().errors);
    });
    let time_zone = validate_time_zone(&request.time_zone).inspect_err(|_| {
        errors.push(invalid("time_zone", time_zone_message()));
    });
    if address.is_none() {
        errors.push(invalid(
            "email",
            message!(messages, "auth-validation-failed-email-required"),
        ));
    }
    if email_taken {
        errors.push(email_in_use());
    }
    match (address, username, time_zone) {
        (Some((email, email_key)), Ok(username), Ok(time_zone)) if errors.is_empty() => {
            Ok(SignUpDetails {
                name: name.into(),
                email,
                email_key,
                username,
                time_zone,
            })
        }
        _ => Err(validation_failed(errors).into()),
    }
}

fn invalid(field: &str, detail: impl Into<Message>) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code("invalid")
        .detail(detail)
        .build()
}

fn sign_up_problem(error: SignUpError, state: &AuthState, username: &str) -> AuthProblem {
    match error {
        SignUpError::Account(error) => account_problem(error, state, username),
        SignUpError::NotAllowed => sign_up_not_allowed().into(),
        SignUpError::LinkEnded => Problem::builder()
            .code(SETUP_LINK_ENDED)
            .detail(message!(messages, "setup-link-ended-sign-up"))
            .build()
            .into(),
        SignUpError::EmailInUse => validation_failed(vec![email_in_use()]).into(),
        SignUpError::Session(error) => error.into(),
        SignUpError::Internal(error) => error.into(),
    }
}

fn account_problem(error: anyhow::Error, state: &AuthState, username: &str) -> AuthProblem {
    if let Some(SqlErr::UniqueConstraintViolation(detail)) =
        error.downcast_ref::<DbErr>().and_then(DbErr::sql_err)
        && (detail.contains("account_email_key_key") || detail.contains("account.email_key"))
    {
        return validation_failed(vec![email_in_use()]).into();
    }
    match error.downcast::<TenantError>() {
        Ok(error) => profile_problem(error.into(), state, username),
        Err(error) => error.into(),
    }
}

fn email_in_use() -> InvalidField {
    InvalidField::builder()
        .field("email")
        .code("unavailable")
        .detail(message!(messages, "auth-validation-failed-email-in-use"))
        .build()
}

async fn limit_sign_up(state: &AuthState, address: IpAddr) -> Result<(), AuthProblem> {
    match check_rate_limit(
        state.identity.rate_limits.as_ref(),
        &state.identity.address_limit_key(SIGN_UP_PREFIX, address),
        &state.identity.settings.sign_up_window,
    )
    .await
    {
        Ok(()) => Ok(()),
        Err(RateLimitError::Exceeded { retry_after }) => Err(AuthProblem::locked(
            retry_after,
            retry_at(state.clock.as_ref(), retry_after)?,
        )),
        Err(RateLimitError::Unavailable(error)) => Err(error.into()),
    }
}
