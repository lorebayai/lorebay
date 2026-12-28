use std::net::IpAddr;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_core::{PersonError, TenantError, TenantKind, TenantSlug, tenant_slug_availability};
use lorebay_database::{DatabaseTimeout, begin_read};
use lorebay_http::{
    ClientIp, RequestLanguage, WriteOutcome, check_idempotency_headers, feature_unsupported,
    malformed, validation_failed,
};
use lorebay_messages::{Message, message};
use lorebay_problem::{InvalidField, Problem, ProblemDocument};
use lorebay_types::{Secret, Surface};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use tokio::time::{Instant, sleep_until, timeout_at};
use utoipa::ToSchema;

use super::sessions::{CreatedAccountSession, device_headers};
use crate::PasswordSettings;
use crate::bot_check::verify_bot_check;
use crate::database_accounts::{
    password_rule, prepare_password, recovery_window as response_window,
};
use crate::domain::profile::{validate_name, validate_time_zone};
use crate::domain::session::retry_at;
use crate::domain::sign_up::{
    SignUp, SignUpDetails, SignUpError, address_conflict, check_link, confirmed_address_in_use,
    policy, sign_up,
};
use crate::domain::{sign_up_discard, sign_up_email};
use crate::me::profile::{attach_username_suggestion, profile_problem, username_input_problem};
use crate::oauth::no_store_headers;
use crate::problem::{
    AuthProblem, SETUP_LINK_ENDED, name_too_long_message, person_name_message, read_json,
    sign_up_not_allowed, time_zone_message,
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
    /// Receipt of an earlier unconfirmed sign-up to discard.
    #[schema(value_type = Option<String>)]
    replaces: Option<Secret<String>>,
}

#[derive(Deserialize)]
struct SignUpChallenge {
    code: Option<IgnoredAny>,
    bot_check: Option<Secret<String>>,
}

#[derive(Serialize, ToSchema)]
struct CreateAccountResponse {
    outcome: WriteOutcome,
    email: String,
    email_confirmation: EmailConfirmation,
    #[schema(value_type = String)]
    sign_up: Secret<String>,
    #[serde(flatten)]
    #[serde(skip_serializing_if = "Option::is_none")]
    session: Option<CreatedAccountSession>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum EmailConfirmation {
    LinkSent,
    NotNeeded,
}

#[utoipa::path(
    post,
    path = "/v1/me/account",
    operation_id = "create_account",
    description = "Create an account and send its confirmation link. A live setup link starts its browser session at once. With a code, the sign_in surface applies. Without a code, the sign_up surface applies.",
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
    let code = request.code.as_ref();
    if code.is_none() && !state.account_store().capabilities().confirmation_link {
        return Err(sign_up_not_allowed().into());
    }
    limit_sign_up(&state, address).await?;

    let code_hash = code.map(|code| {
        state
            .identity
            .hash_key
            .keyed_hash(CODE_LABEL, code.expose())
    });
    let email = normalized_address(&request.email).map(|email| {
        let key = address_key(&state.identity.hash_key, &email);
        (email, key)
    });
    let details = read_sign_up(&state, &request, code, code_hash.as_deref(), email).await?;
    let email = details.email.clone();
    let device = device_headers(&headers)?;
    let password = prepare_password(&state, None, request.password)
        .await
        .map_err(anyhow::Error::from)?;
    let mut receipt = [0; 32];
    getrandom::fill(&mut receipt).map_err(anyhow::Error::from)?;
    let receipt = URL_SAFE_NO_PAD.encode(receipt);
    let (session, confirmation) = if let (Some(code), Some(code_hash)) = (code, code_hash) {
        let signup = SignUp {
            details,
            code,
            code_hash,
            replaces: request.replaces.as_ref(),
            password,
            device,
            language_detected: language.and_then(|Extension(language)| language.asked),
        };
        let (session, sent) = sign_up(&state, &signup)
            .await
            .map_err(|error| sign_up_problem(error, &state, signup.details.username.as_str()))?;
        (Some(session.into()), sent)
    } else {
        open_account(
            &state,
            (details, password),
            &receipt,
            request.replaces,
            language.and_then(|Extension(language)| language.asked),
        )
        .await?;
        (None, true)
    };
    Ok(account_created(email, receipt, session, confirmation))
}

fn account_created(
    email: String,
    receipt: String,
    session: Option<CreatedAccountSession>,
    confirmation: bool,
) -> Response {
    (
        StatusCode::CREATED,
        no_store_headers(),
        Json(CreateAccountResponse {
            outcome: WriteOutcome::Done,
            email,
            email_confirmation: if confirmation {
                EmailConfirmation::LinkSent
            } else {
                EmailConfirmation::NotNeeded
            },
            sign_up: Secret::from(receipt),
            session,
        }),
    )
        .into_response()
}

async fn open_account(
    state: &AuthState,
    (details, password): (SignUpDetails, crate::PreparedPassword),
    receipt: &str,
    replaces: Option<Secret<String>>,
    detected: Option<lorebay_messages::Locale>,
) -> Result<(), AuthProblem> {
    let deadline = Instant::now()
        + response_window(
            state.database.write_time(),
            state.settings.quick_request_timeout,
        );
    let task_state = state.clone();
    let username = details.username.clone();
    let receipt = receipt.to_owned();
    let task = tokio::spawn(async move {
        sign_up_email::open(
            &task_state,
            sign_up_email::OpenSignUp {
                details: &details,
                password: &password,
                receipt: &receipt,
                replaces: replaces.as_ref(),
                language: detected,
            },
            deadline,
        )
        .await
    });
    let outcome = timeout_at(deadline, task).await;
    sleep_until(deadline).await;
    outcome
        .map_err(|_| anyhow::Error::from(DatabaseTimeout))?
        .map_err(anyhow::Error::from)?
        .map_err(|error| sign_up_problem(error, state, username.as_str()))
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
    {
        return Err(feature_unsupported("sign_up").into());
    }
    Ok(())
}

async fn read_sign_up(
    state: &AuthState,
    request: &CreateAccountRequest,
    code: Option<&Secret<String>>,
    code_hash: Option<&str>,
    address: Option<(String, String)>,
) -> Result<SignUpDetails, AuthProblem> {
    let read = begin_read(state.database.connection())
        .await
        .map_err(anyhow::Error::from)?;
    let link = match code_hash {
        Some(hash) => SetupLinkRepository { connection: &read }
            .by_code_hash(hash)
            .await
            .map_err(anyhow::Error::from)?,
        None => None,
    };
    let key = address.as_ref().map(|(_, key)| key.as_str());
    let problem = |error| sign_up_problem(error, state, &request.username);
    let may_discard = if code.is_some() {
        check_link(state, link, key)
            .map_err(problem)?
            .email_key
            .is_some()
    } else {
        true
    };
    if let Some((email, _)) = &address {
        policy(state, &read, email, code).await.map_err(problem)?;
    }
    let email_taken = match key {
        Some(key) if code.is_some() => confirmed_address_in_use(&read, key).await?,
        _ => false,
    };
    let details = validate_read_details(state, &read, request, address, email_taken).await?;
    check_sign_up_username(
        state,
        &read,
        &details,
        may_discard.then_some(details.email_key.as_str()),
        request.replaces.as_ref(),
    )
    .await?;
    read.commit().await.map_err(anyhow::Error::from)?;
    Ok(details)
}

async fn validate_read_details(
    state: &AuthState,
    read: &sea_orm::DatabaseTransaction,
    request: &CreateAccountRequest,
    address: Option<(String, String)>,
    email_taken: bool,
) -> Result<SignUpDetails, AuthProblem> {
    match validate_details(
        request,
        address,
        (email_taken, &state.settings.password),
        state.library.settings().core.texts.name,
    ) {
        Ok(details) => Ok(details),
        Err(problem) => {
            if TenantSlug::try_from(request.username.clone()).is_err() {
                let name = request.name.trim();
                let name = (!name.is_empty()).then_some(name);
                return Err(attach_username_suggestion(
                    read,
                    &request.username,
                    name,
                    problem,
                    state.library.settings().core.new_name_tries,
                )
                .await);
            }
            Err(problem)
        }
    }
}

async fn check_sign_up_username(
    state: &AuthState,
    read: &sea_orm::DatabaseTransaction,
    details: &SignUpDetails,
    discard_key: Option<&str>,
    replaces: Option<&Secret<String>>,
) -> Result<(), AuthProblem> {
    let discards = sign_up_discard::candidates(state, read, discard_key, replaces).await?;
    let owner = sign_up_discard::username_owner(read, details.username.as_str()).await?;
    if owner.is_some_and(|owner| discards.contains(&owner.id)) {
        return Ok(());
    }
    let available = tenant_slug_availability(
        read,
        &details.username,
        TenantKind::Personal,
        state.library.settings().core.new_name_tries,
    )
    .await
    .map_err(anyhow::Error::from)?;
    if let Some(suggestion) = available.suggestion {
        return Err(profile_problem(
            TenantError::SlugTaken { suggestion }.into(),
            state,
            details.username.as_str(),
        ));
    }
    Ok(())
}

fn validate_details(
    request: &CreateAccountRequest,
    address: Option<(String, String)>,
    (email_taken, rule): (bool, &PasswordSettings),
    name_limit: usize,
) -> Result<SignUpDetails, AuthProblem> {
    let mut errors = Vec::new();
    let name = request.name.trim();
    match validate_name(name, name_limit) {
        Ok(()) => {}
        Err(PersonError::NameTooLong(over)) => {
            errors.push(
                InvalidField::builder()
                    .field("name")
                    .code("invalid")
                    .detail(name_too_long_message(over))
                    .build(),
            );
        }
        Err(_) => errors.push(invalid("name", person_name_message())),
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
    if address_conflict(&error) {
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

pub(super) async fn limit_sign_up(state: &AuthState, address: IpAddr) -> Result<(), AuthProblem> {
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
