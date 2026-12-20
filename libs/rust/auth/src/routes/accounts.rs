use std::net::IpAddr;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use lorebay_core::{TenantError, TenantSlug, WriteOperation, tenant_slug_availability};
use lorebay_database::begin_read;
use lorebay_http::{ClientIp, feature_unsupported, validation_failed};
use lorebay_problem::{ErrorCode, InvalidField, Problem, ProblemDocument};
use lorebay_types::{Secret, Surface};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set, SqlErr};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::sessions::{CreateSessionResponse, device_headers};
use crate::database_accounts::{PreparedPassword, password_rule, prepare_password};
use crate::domain::account::{NewAccountRow, account_scoped_record, create_database_account};
use crate::domain::profile::{validate_name, validate_time_zone};
use crate::domain::session::{SessionCreated, retry_at, write_session_and_device};
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::setup_link;
use crate::hosted::DeviceHeaders;
use crate::me::profile::{profile_problem, username_input_problem};
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, SETUP_LINK_ENDED, read_json, sign_up_not_allowed};
use crate::rate_limit::{RateLimitError, SIGN_UP_PREFIX, check_rate_limit};
use crate::repository::account::AccountRepository;
use crate::repository::setup_link::{CODE_LABEL, SetupLinkRepository};
use crate::sign_up_policy::address::address_key;
use crate::sign_up_policy::{SignUpError, check_sign_up, normalized_address};
use crate::{AccountFeature, AccountFlow, AuthState, FlowMode, InboundError};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateAccountRequest {
    name: String,
    email: String,
    username: String,
    #[schema(value_type = String)]
    password: Secret<String>,
    time_zone: String,
    #[schema(value_type = Option<String>)]
    bot_check: Option<Secret<String>>,
    #[schema(value_type = Option<String>)]
    code: Option<Secret<String>>,
    /// Receipt of an earlier sign-up. Accepted without replacing an account.
    #[serde(rename = "replaces")]
    #[schema(value_type = Option<String>)]
    _replaces: Option<Secret<String>>,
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
    request: Request,
) -> Result<Response, AuthProblem> {
    let released = &state.library.settings().released;
    if !released.contains(Surface("sign_in")) && !released.contains(Surface("sign_up")) {
        return Err(feature_unsupported("sign_in").into());
    }
    let headers = request.headers().clone();
    let request: CreateAccountRequest = read_json(request, &state).await?;
    let surface = if request.code.is_some() {
        "sign_in"
    } else {
        "sign_up"
    };
    if !released.contains(Surface(surface)) {
        return Err(feature_unsupported(surface).into());
    }
    require_database_sign_up(&state)?;
    let code = request.code.as_ref().ok_or_else(sign_up_not_allowed)?;
    verify_bot_check(&state, request.bot_check.as_ref(), address).await?;
    limit_sign_up(&state, address).await?;

    let code_hash = state
        .identity
        .hash_key
        .keyed_hash(CODE_LABEL, code.expose());
    let email = normalized_address(&request.email).map(|email| {
        let key = address_key(&state.identity.hash_key, &email);
        (email, key)
    });
    let details = read_sign_up(&state, &request, &code_hash, email).await?;
    let device = device_headers(&headers)?;
    let password = prepare_password(&state, None, request.password)
        .await
        .map_err(anyhow::Error::from)?;
    let mut receipt = [0; 32];
    getrandom::fill(&mut receipt).map_err(anyhow::Error::from)?;
    let transaction = state
        .database
        .begin_write()
        .await
        .map_err(anyhow::Error::from)?;
    let sign_up = SignUp {
        details,
        code,
        code_hash,
        password,
        device,
    };
    let result = write_sign_up(&state, &transaction, &sign_up).await;
    let session = finish_write(&state.library, transaction, result, "sign-up").await?;
    Ok((
        StatusCode::CREATED,
        no_store_headers(),
        Json(CreateAccountResponse {
            email: sign_up.details.email,
            email_confirmation: EmailConfirmation::NotNeeded,
            sign_up: Secret::from(URL_SAFE_NO_PAD.encode(receipt)),
            session: session.into(),
        }),
    )
        .into_response())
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

struct SignUp<'a> {
    details: SignUpDetails,
    code: &'a Secret<String>,
    code_hash: String,
    password: PreparedPassword,
    device: DeviceHeaders<'a>,
}

struct SignUpDetails {
    name: String,
    email: String,
    email_key: String,
    username: TenantSlug,
    time_zone: String,
}

async fn read_sign_up(
    state: &AuthState,
    request: &CreateAccountRequest,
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
    check_link(state, link, key)?;
    let email_taken = match key {
        Some(key) => confirmed_address_in_use(&read, key).await?,
        None => false,
    };
    let details = validate_details(request, address, email_taken)?;
    let available = tenant_slug_availability(&read, &details.username)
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
    email_taken: bool,
) -> Result<SignUpDetails, AuthProblem> {
    let mut errors = Vec::new();
    let name = request.name.trim();
    if validate_name(name).is_err() {
        errors.push(invalid("name", "A name has 1 to 100 characters."));
    }
    if let Err(error) = password_rule(&request.password) {
        errors.push(invalid("password", error.to_string()));
    }
    let username = TenantSlug::try_from(request.username.clone()).map_err(|error| {
        errors.extend(username_input_problem(error).into_problem().errors);
    });
    let time_zone = validate_time_zone(&request.time_zone).inspect_err(|_| {
        errors.push(invalid("time_zone", "Give an IANA time zone."));
    });
    if address.is_none() {
        errors.push(invalid("email", "Give an email address."));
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

fn invalid(field: &str, detail: impl Into<String>) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code("invalid")
        .detail(detail)
        .build()
}

fn check_link(
    state: &AuthState,
    link: Option<setup_link::Model>,
    email_key: Option<&str>,
) -> Result<setup_link::Model, AuthProblem> {
    let link = link.ok_or_else(sign_up_not_allowed)?;
    if link.used_at.is_some()
        || link.expires_at <= DateTime::<Utc>::from(state.clock.now())
        || link.signed_up_account_id.is_some()
    {
        return Err(Problem::builder()
            .code(SETUP_LINK_ENDED)
            .detail("This setup link has ended.")
            .build()
            .into());
    }
    if link
        .email_key
        .as_deref()
        .is_some_and(|key| Some(key) != email_key)
    {
        return Err(sign_up_not_allowed().into());
    }
    Ok(link)
}

async fn confirmed_address_in_use(
    transaction: &DatabaseTransaction,
    email_key: &str,
) -> Result<bool, AuthProblem> {
    Ok(AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_verified_email_key(email_key)
        .await
        .map_err(anyhow::Error::from)?
        .is_some())
}

async fn write_sign_up(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    sign_up: &SignUp<'_>,
) -> Result<PreparedWrite<SessionCreated>, AuthProblem> {
    let details = &sign_up.details;
    let links = SetupLinkRepository::builder()
        .connection(transaction)
        .build();
    let link = links
        .lock_by_code_hash(&sign_up.code_hash)
        .await
        .map_err(anyhow::Error::from)?;
    let link = check_link(state, link, Some(&details.email_key))?;
    check_sign_up(state, transaction, &details.email, Some(sign_up.code))
        .await
        .map_err(|error| match error {
            SignUpError::NotAllowed => AuthProblem::from(InboundError::SignUpNotAllowed),
            SignUpError::Internal(error) => error.into(),
        })?;
    if confirmed_address_in_use(transaction, &details.email_key).await? {
        return Err(validation_failed(vec![email_in_use()]).into());
    }

    let now = DateTime::<Utc>::from(state.clock.now()).fixed_offset();
    let verified = link.email_key.is_some();
    let row = NewAccountRow::builder()
        .name(details.name.clone())
        .email(Some(details.email.clone()))
        .email_key(verified.then(|| details.email_key.clone()))
        .email_verified_at(verified.then_some(now))
        .username_confirmed(true)
        .time_zone(details.time_zone.clone())
        .created_at(now)
        .build();
    let mut account = create_database_account(
        &state.library,
        transaction,
        &details.username,
        row,
        Some(&sign_up.password),
    )
    .await
    .map_err(|error| account_problem(error, state, details.username.as_str()))?;
    let mut update = link.into_active_model();
    update.signed_up_account_id = Set(Some(account.value));
    update.updated_at = Set(now);
    links.update(update).await.map_err(anyhow::Error::from)?;
    let session =
        write_session_and_device(state, transaction, account.value, &sign_up.device, None).await?;
    account.records.push(account_scoped_record(
        WriteOperation::CreateSession,
        account.value,
        "session",
        session.session_id,
    ));
    Ok(account.with_value(session))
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
        .detail("An account already uses this address.")
        .build()
}

async fn verify_bot_check(
    state: &AuthState,
    token: Option<&Secret<String>>,
    address: IpAddr,
) -> Result<(), AuthProblem> {
    if state.bot_check.capabilities().provider.is_none() {
        return Ok(());
    }
    if let Some(token) = token
        && !token.expose().is_empty()
        && matches!(
            state.bot_check.verify(token.expose(), Some(address)).await,
            Ok(true)
        )
    {
        return Ok(());
    }
    Err(Problem::builder()
        .code(BOT_CHECK_FAILED)
        .detail("We couldn't finish the security check. Your details are kept.")
        .build()
        .into())
}

const BOT_CHECK_FAILED: ErrorCode = ErrorCode {
    code: "bot_check.failed",
    status: 422,
    title: "Security check failed",
    exit_code: 2,
};

async fn limit_sign_up(state: &AuthState, address: IpAddr) -> Result<(), AuthProblem> {
    match check_rate_limit(
        state.identity.rate_limits.as_ref(),
        &state.identity.address_limit_key(SIGN_UP_PREFIX, address),
        &state.identity.registration_window,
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
