use lorebay_http::WriteOutcome;
use std::collections::BTreeMap;
use std::net::IpAddr;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::{DateTime, Utc};
use lorebay_core::{CallerError, STEP_UP_SURFACE, valid_link_token};
use lorebay_http::{
    ApiTime, ClientIp, RequestId, check_idempotency_headers, feature_unsupported, malformed,
    present,
};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_problem::ProblemDocument;
use lorebay_types::{Secret, Surface};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::account_store::FlowMode;
use crate::bot_check::verify_bot_check;
use crate::caller::bearer;
use crate::domain::appearance::drain_display_hints;
use crate::domain::confirmation;
use crate::domain::person_sign_in::{self, Tokens};
use crate::domain::recovery_proof::recovery_flow;
use crate::domain::session::{
    PasswordSessionInput, SessionCreated, SignInLanguages, create_password_session,
    create_recovery_session, reset_address_limit, valid_device_id,
};
use crate::fresh_sign_in::MAX_CHALLENGE_BYTES;
use crate::hosted::{
    DeviceHeaders, HostedSession, HostedSessionError, HostedSessionInput, start_hosted_session,
};
use crate::me::appearance::parse_language;
use crate::oauth::no_store_headers;
use crate::oidc_verifier::valid_method;
use crate::problem::{
    AuthProblem, field_not_accepted_message, field_problem, internal_problem, read_json,
    require_non_empty,
};
use crate::telemetry::{AuthFlow, record_problem_result};
use crate::{AuthState, SignInKind, messages};

const CLIENT_AGENT_HEADER: &str = "Lorebay-Client-Agent";
const DEVICE_HEADER: &str = "Lorebay-Device";
const HOSTED_METHOD: &str = "hosted";
const PASSWORD_METHOD: &str = "password";
const RECOVERY_METHOD: &str = "recovery";

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub(crate) struct CreateSessionRequest {
    #[serde(flatten)]
    #[schema(inline)]
    fields: SessionFields,
    /// Challenge token for password sign-in when the server enables bot checks.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    bot_check: Option<Secret<Value>>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
struct SessionFields {
    #[serde(flatten)]
    #[schema(value_type = BTreeMap<String, Value>)]
    extra: BTreeMap<String, Secret<Value>>,
    /// Challenge from the Web API's fresh sign-in refusal.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, min_length = 1, max_length = 8192)]
    fresh_challenge: Option<Secret<Value>>,
    /// Nonempty username required for password sign-in.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    login: Option<Value>,
    /// The sign-in method: `password`, `hosted`, `recovery` or `email_link`.
    method: String,
    /// The one-time code, for method `recovery` or `email_link`.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    code: Option<Secret<Value>>,
    /// Nonempty password required for password sign-in.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    password: Option<Secret<Value>>,
    /// When a recovery link's password reset lapses, at most an hour ahead; only for `hosted`, without `provider`.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, format = DateTime, nullable = false)]
    recovery_expires_at: Option<Value>,
    /// For method `hosted`, the `sign_in_methods.oidc` provider ID from discovery that the person used.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    provider: Option<Value>,
    /// Token of the request link this sign-in started from.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, min_length = 8, max_length = 8)]
    request_link: Option<Value>,
    /// Offered language chosen before signing in; adopted only if the account has none.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    language: Option<Value>,
    /// Offered language matched from the browser's Accept-Language header.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false, min_length = 1)]
    language_detected: Option<Value>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CreateSessionResponse {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, nullable = false)]
    access_token: Option<Secret<String>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    expires_at: Option<ApiTime>,
    outcome: WriteOutcome,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    recovery_expires_at: Option<ApiTime>,
    /// Proves the recovery to `change_password`; only on the response that recorded the session.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, nullable = false)]
    recovery_reference: Option<Secret<String>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, nullable = false)]
    refresh_token: Option<Secret<String>>,
    session: SessionSummary,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RefreshRequest {
    #[schema(value_type = String, min_length = 1)]
    refresh_token: Secret<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TokenResponse {
    outcome: WriteOutcome,
    #[schema(value_type = String)]
    access_token: Secret<String>,
    #[schema(value_type = String)]
    refresh_token: Secret<String>,
    token_type: &'static str,
    expires_in: u64,
}

/// The session a setup code signs in, with its tokens inside it.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SignedInSession {
    #[serde(flatten)]
    #[schema(inline)]
    summary: SessionSummary,
    #[schema(value_type = String)]
    access_token: Secret<String>,
    #[schema(value_type = String)]
    refresh_token: Secret<String>,
    expires_at: ApiTime,
}

impl From<SessionCreated> for SignedInSession {
    fn from(created: SessionCreated) -> Self {
        Self::builder()
            .summary(session_summary(&created))
            .access_token(created.access_token)
            .refresh_token(created.refresh_token)
            .expires_at(created.expires_at)
            .build()
    }
}

/// The session a setup code signs in, nested under `session` for account creation.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CreatedAccountSession {
    session: SessionSummary,
    #[schema(value_type = String)]
    access_token: Secret<String>,
    #[schema(value_type = String)]
    refresh_token: Secret<String>,
    expires_at: ApiTime,
}

impl From<SessionCreated> for CreatedAccountSession {
    fn from(created: SessionCreated) -> Self {
        Self::builder()
            .session(session_summary(&created))
            .access_token(created.access_token)
            .refresh_token(created.refresh_token)
            .expires_at(created.expires_at)
            .build()
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionSummary {
    id: String,
    method: String,
    new_device: bool,
    signed_in_at: ApiTime,
}

impl From<Tokens> for TokenResponse {
    fn from(tokens: Tokens) -> Self {
        Self::builder()
            .outcome(WriteOutcome::Done)
            .access_token(tokens.access_token)
            .refresh_token(tokens.refresh_token)
            .token_type("Bearer")
            .expires_in(tokens.expires_in)
            .build()
    }
}

impl From<SessionCreated> for CreateSessionResponse {
    fn from(created: SessionCreated) -> Self {
        Self::builder()
            .outcome(WriteOutcome::Done)
            .session(session_summary(&created))
            .recovery_expires_at(
                created
                    .recovery
                    .as_ref()
                    .map(|proof| ApiTime(proof.expires_at)),
            )
            .recovery_reference(created.recovery.map(|proof| proof.reference))
            .access_token(Some(created.access_token))
            .refresh_token(Some(created.refresh_token))
            .expires_at(Some(created.expires_at))
            .build()
    }
}

impl From<HostedSessionError> for AuthProblem {
    fn from(error: HostedSessionError) -> Self {
        match error {
            error @ HostedSessionError::RecoveryExpiry => {
                field_problem("recovery_expires_at", "invalid", error.message()).into()
            }
            HostedSessionError::Inbound(error) => Self::from(error),
            HostedSessionError::Internal(error) => {
                internal_problem(error.as_ref(), "hosted session creation").into()
            }
            HostedSessionError::SessionEnded => CallerError::SessionEnded.into(),
            HostedSessionError::Unauthorized => Self::unauthorized(),
        }
    }
}

#[utoipa::path(
    post,
    path = "/v1/me/sessions",
    operation_id = "create_session",
    security((), ("bearer" = [])),
    params(
        ("Lorebay-Device" = String, Header, description = "One 256-bit device identifier encoded as unpadded base64url"),
        ("Lorebay-Client-Agent" = Option<String>, Header, nullable = false, description = "Client user-agent information"),
    ),
    request_body(
        content = CreateSessionRequest,
        description = "For method password, use anonymous authentication and supply login and password. For method email_link, supply method and code to confirm the address and sign in. For method recovery, supply method and code; the response includes a recovery reference and the link deadline, and this session is never a fresh sign-in. For method hosted, supply the bearer token from the outside identity provider in Authorization, omit login and password, and optionally name the provider, which becomes the session's method. Every method accepts optional language and language_detected tags from the server's offered locales. Send only the fields for the selected method and those optional language fields.",
    ),
    responses(
        (status = 200, description = "Existing hosted session. The response omits access_token, refresh_token, and expires_at.", body = CreateSessionResponse),
        (status = 201, description = "New session. Password sign-in includes access_token, refresh_token, and expires_at. Hosted sign-in omits them.", body = CreateSessionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; session.ended; sign_in.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "sign_in.email_unconfirmed; sign_up.not_allowed; sign_up.provider_email_unverified", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic for an unknown, used, expired or ended emailed code", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "bot_check.failed; validation.failed, including a fresh_challenge that is not a string of 1 to 8192 bytes", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.locked. retry_at gives the time password sign-in can be retried.", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))
        ),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported, including a hosted provider while social_sign_in is off", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn create(
    State(state): State<AuthState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    headers: HeaderMap,
    request: Request,
) -> Result<Response, AuthProblem> {
    let request_id = request.extensions().get::<RequestId>().cloned();
    let result = create_session(&state, address, &headers, request).await;
    record_problem_result(AuthFlow::SignIn, &result, request_id.as_ref());
    result
}

async fn create_session(
    state: &AuthState,
    address: IpAddr,
    headers: &HeaderMap,
    request: Request,
) -> Result<Response, AuthProblem> {
    let request = if state.bot_check.capabilities().provider.is_some() {
        let CreateSessionRequest {
            mut fields,
            bot_check,
        } = read_json(request, state).await?;
        if fields.method == PASSWORD_METHOD {
            let token = bot_check
                .as_ref()
                .map(Secret::expose)
                .filter(|value| !value.is_null())
                .map(|value| {
                    password_field(Some(value)).map(|token| Secret::from(token.to_owned()))
                })
                .transpose()?;
            verify_bot_check(state, token.as_ref(), Some(address)).await?;
        } else if let Some(token) = bot_check {
            fields.extra.insert("bot_check".to_owned(), token);
        }
        fields
    } else {
        read_json(request, state).await?
    };
    // A gated field answers for its surface before any field is checked.
    require_provider_surface(state, &request)?;
    require_link_surface(state, &request)?;
    require_step_up_surface(state, &request)?;
    check_idempotency_headers(headers, state.library.settings().core.write_replay)?;
    let device = device_headers(headers)?;
    let languages = parse_sign_in_languages(
        state,
        request.language.as_ref(),
        request.language_detected.as_ref(),
    )?;
    dispatch_create(state, headers, &device, (&request, languages), address).await
}

async fn dispatch_create(
    state: &AuthState,
    headers: &HeaderMap,
    device: &DeviceHeaders<'_>,
    (request, languages): (&SessionFields, SignInLanguages),
    address: IpAddr,
) -> Result<Response, AuthProblem> {
    match request.method.as_str() {
        RECOVERY_METHOD | "email_link" => {
            create_link_session(state, device, request, languages).await
        }
        HOSTED_METHOD => create_hosted(state, headers, device, (request, languages), address).await,
        method => {
            let fresh_challenge = parse_fresh_challenge(request)?;
            let login = password_field(request.login.as_ref())?;
            let password = password_field(request.password.as_ref().map(Secret::expose))?;
            let request_link = parse_request_link(request.request_link.as_ref())?;
            if method != PASSWORD_METHOD {
                let detail = message!(messages, "auth-validation-failed-sign-in-method");
                return Err(field_problem("method", "invalid", detail).into());
            }
            if let Some(field) = unaccepted_password_member(request) {
                return Err(unaccepted_field(field));
            }
            create_password(
                state,
                PasswordSessionInput::builder()
                    .address(address)
                    .client_agent(device.client_agent)
                    .device_id(device.device_id)
                    .login(login)
                    .password(Secret::from(password.to_owned()))
                    .fresh_challenge(fresh_challenge)
                    .request_link(request_link)
                    .languages(languages)
                    .build(),
            )
            .await
        }
    }
}

fn parse_sign_in_languages(
    state: &AuthState,
    language: Option<&Value>,
    detected: Option<&Value>,
) -> Result<SignInLanguages, AuthProblem> {
    let language = language
        .map(|value| parse_language(state, "language", value))
        .transpose()?;
    let detected = detected
        .map(|value| parse_language(state, "language_detected", value))
        .transpose()?;
    Ok(SignInLanguages::builder()
        .language(language)
        .detected(detected)
        .build())
}

#[utoipa::path(
    post,
    path = "/v1/me/sessions/refresh",
    operation_id = "refresh_session",
    security(()),
    request_body = RefreshRequest,
    responses(
        (status = 200, description = "Refreshed browser session.", body = TokenResponse,
            headers(("Cache-Control" = String, description = "no-store"), ("Pragma" = String, description = "no-cache"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
    extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn refresh(
    State(state): State<AuthState>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let request: RefreshRequest = read_json(request, &state).await?;
    require_non_empty("refresh_token", request.refresh_token.expose())?;
    let tokens = person_sign_in::refresh_browser_session(
        &state,
        &state.database,
        request.refresh_token.expose(),
    )
    .await?;
    Ok((no_store_headers(), Json(TokenResponse::from(tokens))).into_response())
}

async fn create_link_session(
    state: &AuthState,
    device: &DeviceHeaders<'_>,
    request: &SessionFields,
    languages: SignInLanguages,
) -> Result<Response, AuthProblem> {
    let forbidden = request
        .extra
        .keys()
        .next()
        .map(String::as_str)
        .or(request.login.is_some().then_some("login"))
        .or(request.password.is_some().then_some("password"))
        .or(request.provider.is_some().then_some("provider"))
        .or(request
            .recovery_expires_at
            .is_some()
            .then_some("recovery_expires_at"))
        .or(request.request_link.is_some().then_some("request_link"))
        .or(request
            .fresh_challenge
            .is_some()
            .then_some("fresh_challenge"));
    if let Some(field) = forbidden {
        return Err(unaccepted_field(field));
    }
    let code = password_field(request.code.as_ref().map(Secret::expose))?;
    require_non_empty("code", code)?;
    let drain = languages.language.is_some();
    let code = Secret::from(code.to_owned());
    let created = if request.method == "email_link" {
        confirmation::create_session(state, &code, device, languages).await?
    } else {
        create_recovery_session(state, &code, device, languages).await?
    };
    if drain {
        drain_display_hints(state).await;
    }
    Ok((
        StatusCode::CREATED,
        no_store_headers(),
        Json(CreateSessionResponse::from(created)),
    )
        .into_response())
}

async fn create_password(
    state: &AuthState,
    input: PasswordSessionInput<'_>,
) -> Result<Response, AuthProblem> {
    require_non_empty("login", &input.login)?;
    require_non_empty("password", input.password.expose())?;
    let drain = input.languages.language.is_some();
    let created = create_password_session(state, input).await?;
    if drain {
        drain_display_hints(state).await;
    }
    Ok((
        StatusCode::CREATED,
        no_store_headers(),
        Json(CreateSessionResponse::from(created)),
    )
        .into_response())
}

async fn create_hosted(
    state: &AuthState,
    headers: &HeaderMap,
    device: &DeviceHeaders<'_>,
    (request, languages): (&SessionFields, SignInLanguages),
    address: IpAddr,
) -> Result<Response, AuthProblem> {
    let fresh_challenge = parse_fresh_challenge(request)?;
    let forbidden = request
        .extra
        .keys()
        .next()
        .map(String::as_str)
        .or(request.code.is_some().then_some("code"))
        .or(request.login.is_some().then_some("login"))
        .or(request.password.is_some().then_some("password"))
        // A recovery start names no provider or request link.
        .or(request
            .recovery_expires_at
            .as_ref()
            .and(request.provider.as_ref())
            .map(|_| "provider"))
        .or(request
            .recovery_expires_at
            .as_ref()
            .and(request.request_link.as_ref())
            .map(|_| "request_link"));
    if let Some(field) = forbidden {
        return Err(unaccepted_field(field));
    }
    let request_link = parse_request_link(request.request_link.as_ref())?;
    let provider = listed_provider(state, request.provider.as_ref())?;
    let bearer = bearer(headers).ok_or_else(AuthProblem::unauthorized)?;
    let recovery_expires_at = request
        .recovery_expires_at
        .as_ref()
        .map(parse_recovery_expiry)
        .transpose()?;
    let drain = languages.language.is_some();
    let input = HostedSessionInput::builder()
        .fresh_challenge(fresh_challenge)
        .request_link(request_link)
        .provider(provider)
        .recovery_expires_at(recovery_expires_at)
        .languages(languages)
        .build();
    let hosted = start_hosted_session(state, &bearer, device, input).await?;
    if hosted.created {
        reset_address_limit(state, address).await?;
        if drain {
            drain_display_hints(state).await;
        }
    }
    Ok(hosted_response(hosted))
}

fn hosted_response(hosted: HostedSession) -> Response {
    let status = if hosted.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    let response = CreateSessionResponse::builder()
        .outcome(WriteOutcome::Done)
        .session(
            SessionSummary::builder()
                .id(hosted.session_id.to_string())
                .method(hosted.method)
                .new_device(hosted.new_device)
                .signed_in_at(hosted.signed_in_at)
                .build(),
        )
        .recovery_expires_at(
            hosted
                .recovery
                .as_ref()
                .map(|proof| ApiTime(proof.expires_at)),
        )
        .recovery_reference(hosted.recovery.map(|proof| proof.reference))
        .build();
    (status, no_store_headers(), Json(response)).into_response()
}

fn unaccepted_password_member(request: &SessionFields) -> Option<&str> {
    let provider = request.provider.is_some().then_some("provider");
    let claim = request
        .recovery_expires_at
        .is_some()
        .then_some("recovery_expires_at");
    let extra = request.extra.keys().next().map(String::as_str);
    extra
        .or(provider)
        .or(claim)
        .or(request.code.is_some().then_some("code"))
}

fn require_link_surface(state: &AuthState, request: &SessionFields) -> Result<(), AuthProblem> {
    if request.method == "email_link" {
        if !state
            .library
            .settings()
            .released
            .contains(Surface("sign_in"))
        {
            return Err(feature_unsupported("sign_in").into());
        }
        return super::confirmation_links::require_confirmation_store(state);
    }
    let claimed = request.method == HOSTED_METHOD && request.recovery_expires_at.is_some();
    let released = &state.library.settings().released;
    let mode = if request.method == RECOVERY_METHOD {
        Some(FlowMode::Run)
    } else if claimed {
        Some(FlowMode::Hosted)
    } else {
        None
    };
    if mode.is_some() && (!released.contains(Surface("recovery")) || recovery_flow(state) != mode) {
        return Err(feature_unsupported("recovery").into());
    }
    Ok(())
}

fn parse_recovery_expiry(value: &Value) -> Result<DateTime<Utc>, AuthProblem> {
    ApiTime::deserialize(value).map(|time| time.0).map_err(|_| {
        field_problem(
            "recovery_expires_at",
            "invalid",
            message!(messages, "auth-validation-failed-time-example"),
        )
        .into()
    })
}

fn password_field(value: Option<&Value>) -> Result<&str, AuthProblem> {
    match value {
        None | Some(Value::Null) => Ok(""),
        Some(Value::String(value)) => Ok(value),
        Some(_) => Err(malformed().into()),
    }
}

fn parse_fresh_challenge(request: &SessionFields) -> Result<Option<Secret<&str>>, AuthProblem> {
    let Some(value) = &request.fresh_challenge else {
        return Ok(None);
    };
    value
        .expose()
        .as_str()
        .filter(|value| (1..=MAX_CHALLENGE_BYTES).contains(&value.len()))
        .map(|value| Some(Secret::from(value)))
        .ok_or_else(|| {
            field_problem(
                "fresh_challenge",
                "invalid",
                message!(
                    messages,
                    "auth-validation-failed-fresh-challenge",
                    max =
                        MessageValue::Count(i64::try_from(MAX_CHALLENGE_BYTES).unwrap_or(i64::MAX))
                ),
            )
            .into()
        })
}

fn require_provider_surface(state: &AuthState, request: &SessionFields) -> Result<(), AuthProblem> {
    let gated = request.method == HOSTED_METHOD && request.provider.is_some();
    let released = &state.library.settings().released;
    if gated && !released.contains(Surface("social_sign_in")) {
        return Err(feature_unsupported("social_sign_in").into());
    }
    Ok(())
}

fn require_step_up_surface(state: &AuthState, request: &SessionFields) -> Result<(), AuthProblem> {
    let gated = matches!(request.method.as_str(), PASSWORD_METHOD | HOSTED_METHOD)
        && request.request_link.is_some();
    let released = &state.library.settings().released;
    if gated && !released.contains(STEP_UP_SURFACE) {
        return Err(feature_unsupported("step_up").into());
    }
    Ok(())
}

fn parse_request_link(value: Option<&Value>) -> Result<Option<&str>, AuthProblem> {
    let Some(value) = value else {
        return Ok(None);
    };
    value
        .as_str()
        .filter(|token| valid_link_token(token))
        .map(Some)
        .ok_or_else(|| {
            field_problem(
                "request_link",
                "invalid",
                message!(messages, "auth-validation-failed-request-link"),
            )
            .into()
        })
}

fn listed_provider<'a>(
    state: &AuthState,
    provider: Option<&'a Value>,
) -> Result<Option<&'a str>, AuthProblem> {
    let Some(value) = provider else {
        return Ok(None);
    };
    let listed = |id: &&str| {
        state
            .sign_in_methods
            .iter()
            .map(|method| method.capabilities())
            .filter(|offered| offered.kind == SignInKind::Oidc)
            .any(|offered| offered.providers.iter().any(|provider| provider.id == *id))
    };
    value
        .as_str()
        .filter(|id| valid_method(id) && listed(id))
        .map(Some)
        .ok_or_else(|| {
            field_problem(
                "provider",
                "invalid",
                message!(messages, "auth-validation-failed-provider"),
            )
            .into()
        })
}

fn unaccepted_field(field: &str) -> AuthProblem {
    field_problem(field, "invalid", field_not_accepted_message(field)).into()
}

fn session_summary(created: &SessionCreated) -> SessionSummary {
    SessionSummary::builder()
        .id(created.session_id.to_string())
        .method(created.method.clone())
        .signed_in_at(created.signed_in_at)
        .new_device(created.new_device)
        .build()
}

pub(crate) fn device_headers(headers: &HeaderMap) -> Result<DeviceHeaders<'_>, AuthProblem> {
    Ok(DeviceHeaders::builder()
        .device_id(device_header(headers)?)
        .client_agent(
            headers
                .get(CLIENT_AGENT_HEADER)
                .and_then(|value| value.to_str().ok()),
        )
        .build())
}

fn device_header(headers: &HeaderMap) -> Result<&str, AuthProblem> {
    let mut values = headers.get_all(DEVICE_HEADER).iter();
    let Some(first) = values.next() else {
        return Err(field_problem(
            DEVICE_HEADER,
            "required",
            message!(messages, "auth-validation-failed-device-required"),
        )
        .into());
    };
    if values.next().is_some() {
        return Err(field_problem(
            DEVICE_HEADER,
            "invalid",
            message!(messages, "auth-validation-failed-device-once"),
        )
        .into());
    }
    first
        .to_str()
        .ok()
        .filter(|value| valid_device_id(value))
        .ok_or_else(|| {
            field_problem(
                DEVICE_HEADER,
                "invalid",
                message!(messages, "auth-validation-failed-device-shape"),
            )
            .into()
        })
}
