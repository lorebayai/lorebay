use std::error::Error as StdError;
use std::time::Duration;

use axum::Json;
use axum::extract::{FromRequest, Request};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Datelike, SecondsFormat};
use lorebay_core::{
    CallerError, OverLimit, PersonError, Refusal, ServerWordPlace, ServerWords, ServerWordsInput,
    TenantError,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{
    AUTH_UNAUTHORIZED, ApiJson, ApiTime, CALLER_BROWSER_ONLY, IDEMPOTENCY_IN_PROGRESS,
    IDEMPOTENCY_KEY_EXPIRED, IDEMPOTENCY_KEY_REUSED, IDEMPOTENCY_NOT_RECORDED, IdempotencyError,
    NOT_FOUND_GENERIC, ProblemNotice, ProblemResponse, SESSION_FRESH_SIGN_IN_REQUIRED,
    browser_only_detail, feature_unsupported, invalid_cursor, invalid_limit,
    prepend_problem_notice, server_internal, server_timeout, validation_failed,
};
use lorebay_messages::{Message, TimeStyle, Value as MessageValue, ceil_minute, message};
use lorebay_problem::{ErrorCode, ExitCodes, InvalidField, PROBLEM_JSON, Problem, ProblemMembers};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use url::Position;

use crate::account_store::AccountChangeError;
use crate::domain::access::AccessError;
use crate::domain::authorization::AuthorizationError;
use crate::domain::caller::{BrowserCallerError, PersonCallerError};
use crate::domain::client_document::AppRefusal;
use crate::domain::device_sign_in::DeviceError;
use crate::domain::email_change::EmailChangeError;
use crate::domain::password_change::PasswordChangeError;
use crate::domain::person_sign_in::LoginError;
use crate::domain::session::SessionError;
use crate::{AuthState, InboundError, messages};

/// Problem response rendered by the converted auth routes and caller extractor.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuthProblem {
    inner: Box<AuthProblemInner>,
}

impl AuthProblem {
    pub(crate) fn only_browser() -> Self {
        Problem::builder()
            .code(SIGN_OUT_ONLY_BROWSER)
            .detail(message!(messages, "sign-out-only-browser"))
            .build()
            .into()
    }

    pub fn into_problem(self) -> Problem {
        self.inner.problem
    }

    pub(crate) fn problem(&self) -> &Problem {
        &self.inner.problem
    }

    pub(crate) fn with_departure(mut self, sentence: &str) -> Self {
        if !sentence.is_empty()
            && self.inner.problem.detail != sentence
            && !self.inner.problem.detail.english().starts_with(sentence)
        {
            self.inner.notice = Some(sentence.to_owned());
        }
        self
    }

    pub(crate) fn already_used() -> Self {
        Problem::builder()
            .code(SIGN_IN_ALREADY_USED)
            .detail(message!(messages, "sign-in-already-used"))
            .build()
            .into()
    }

    pub(crate) fn unauthorized() -> Self {
        Problem::builder()
            .code(AUTH_UNAUTHORIZED)
            .detail(message!(messages, "auth-auth-unauthorized"))
            .build()
            .into()
    }

    pub(crate) fn too_many_sign_ins(limit: u32, namespace: &str) -> Self {
        Problem::builder()
            .code(AGENT_SIGN_IN_TOO_MANY)
            .detail(too_many_sign_ins_message(limit, namespace))
            .build()
            .into()
    }

    pub(crate) fn too_many_connects(limit: u32, retry_after: Duration, retry_at: ApiTime) -> Self {
        let formatted_retry_at = retry_at.0.to_rfc3339_opts(SecondsFormat::Millis, true);
        Problem::builder()
            .code(AGENT_SIGN_IN_TOO_MANY_CONNECTS)
            .detail(message!(
                messages,
                "agent-sign-in-too-many-connects",
                limit = MessageValue::Count(i64::from(limit)),
                retry_at = retry_clock(retry_at)
            ))
            .retry_after(Some(retry_after))
            .retry_at(Some(formatted_retry_at.into_boxed_str()))
            .build()
            .into()
    }

    fn app_refused(refusal: AppRefusal, host: Option<&str>) -> Self {
        let mut members = Map::from_iter([("cause".to_owned(), Value::from(refusal.cause()))]);
        if let Some(host) = host {
            members.insert("host".to_owned(), Value::from(host));
        }
        match ProblemMembers::try_from(members) {
            Ok(members) => Problem::builder()
                .code(SIGN_IN_APP_REFUSED)
                .detail(refusal.message(host))
                .members(members)
                .build()
                .into(),
            Err(error) => internal_problem(&error, "could not describe an app refusal").into(),
        }
    }

    fn too_many_app_checks(retry_after: Duration, retry_at: ApiTime) -> Self {
        let formatted_retry_at = retry_at.0.to_rfc3339_opts(SecondsFormat::Millis, true);
        Problem::builder()
            .code(SIGN_IN_TOO_MANY_APP_CHECKS)
            .detail(message!(
                messages,
                "sign-in-too-many-app-checks",
                retry_at = retry_clock(retry_at)
            ))
            .retry_after(Some(retry_after))
            .retry_at(Some(formatted_retry_at.into_boxed_str()))
            .build()
            .into()
    }

    pub(crate) fn browser_only(state: &AuthState) -> Self {
        let host = &state.bases.web[Position::BeforeHost..Position::AfterPort];
        Problem::builder()
            .code(CALLER_BROWSER_ONLY)
            .detail(lorebay_http::browser_only_detail(host))
            .build()
            .into()
    }

    pub(crate) fn sign_in_failed() -> Self {
        Problem::builder()
            .code(SIGN_IN_FAILED)
            .detail(message!(messages, "sign-in-failed"))
            .build()
            .into()
    }

    pub(crate) fn locked(retry_after: Duration, retry_at: ApiTime) -> Self {
        let formatted_retry_at = retry_at.0.to_rfc3339_opts(SecondsFormat::Millis, true);
        Problem::builder()
            .code(SIGN_IN_LOCKED)
            .detail(message!(
                messages,
                "sign-in-locked",
                retry_at = stamp(retry_at)
            ))
            .retry_after(Some(retry_after))
            .retry_at(Some(formatted_retry_at.into_boxed_str()))
            .build()
            .into()
    }

    pub(crate) fn slug_taken(detail: impl Into<Message>, suggestion: String) -> Self {
        #[expect(
            clippy::disallowed_methods,
            reason = "the suggestion is a name, not a sentence"
        )]
        let suggestion = Message::verbatim(suggestion);
        Problem::builder()
            .code(TENANT_SLUG_TAKEN)
            .detail(detail)
            .suggestion(Some(suggestion))
            .build()
            .into()
    }
}

impl From<Problem> for AuthProblem {
    fn from(problem: Problem) -> Self {
        Self::builder()
            .inner(AuthProblemInner::builder().problem(problem).build())
            .build()
    }
}

pub(crate) const BOT_CHECK_FAILED: ErrorCode = ErrorCode {
    code: "bot_check.failed",
    status: 422,
    title: "Security check failed",
    exit_code: 2,
};

pub(crate) fn bot_check_failed() -> AuthProblem {
    Problem::builder()
        .code(BOT_CHECK_FAILED)
        .detail(message!(messages, "bot-check-failed"))
        .build()
        .into()
}

impl From<AccessError> for AuthProblem {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AgentSponsorDeparted(sentence) => {
                CallerError::AgentSponsorDeparted(agent_only(sentence)).into()
            }
            AccessError::AgentEnded { reason, sentence } => CallerError::AgentSignInEnded {
                reason,
                sentence: agent_only(sentence),
            }
            .into(),
            AccessError::AccountDeleted => account_deleted().into(),
            AccessError::AccountStopped => account_stopped().into(),
            AccessError::Tenant(error) => error.into(),
            AccessError::Unauthorized => Self::unauthorized(),
            error => internal_problem(&error, "caller verification failed").into(),
        }
    }
}

impl From<BrowserCallerError> for AuthProblem {
    fn from(error: BrowserCallerError) -> Self {
        Problem::builder()
            .code(CALLER_BROWSER_ONLY)
            .detail(browser_only_detail(&error.host))
            .build()
            .into()
    }
}

impl From<PersonCallerError> for AuthProblem {
    fn from(error: PersonCallerError) -> Self {
        match error {
            PersonCallerError::PersonRequired => person_only_problem().into(),
        }
    }
}

impl From<EmailChangeError> for AuthProblem {
    fn from(error: EmailChangeError) -> Self {
        match error {
            EmailChangeError::AccountDeleted => account_deleted().into(),
            EmailChangeError::AccountStopped => account_stopped().into(),
            EmailChangeError::Caller(error) => error.into(),
            EmailChangeError::Idempotency(error) => idempotency_problem(error),
            EmailChangeError::Locked {
                retry_after,
                retry_at,
            } => AuthProblem::locked(retry_after, retry_at),
            EmailChangeError::NotFound => not_found_problem().into(),
            EmailChangeError::Store(error) => {
                account_change_problem(error, "email_change", "email change")
            }
            EmailChangeError::Unavailable(error) => {
                internal_problem(error.as_ref(), "email change").into()
            }
        }
    }
}

impl From<PasswordChangeError> for AuthProblem {
    fn from(error: PasswordChangeError) -> Self {
        match error {
            PasswordChangeError::AccountDeleted => account_deleted().into(),
            PasswordChangeError::AccountStopped => account_stopped().into(),
            PasswordChangeError::Caller(error) => error.into(),
            PasswordChangeError::Idempotency(error) => idempotency_problem(error),
            error @ PasswordChangeError::LinkEnded => Problem::builder()
                .code(SETUP_LINK_ENDED)
                .detail(error.message())
                .build()
                .into(),
            PasswordChangeError::NotFound => not_found_problem().into(),
            PasswordChangeError::Store(AccountChangeError::PasswordRule { sentence }) => {
                field_problem("password", "invalid", sentence).into()
            }
            PasswordChangeError::Store(error @ AccountChangeError::PasswordUnchanged) => {
                Problem::builder()
                    .code(PASSWORD_UNCHANGED)
                    .detail(error.message())
                    .build()
                    .into()
            }
            PasswordChangeError::Store(error) => {
                account_change_problem(error, "recovery", "password change")
            }
            PasswordChangeError::Unavailable(error) => {
                internal_problem(error.as_ref(), "password change").into()
            }
            error @ PasswordChangeError::Unproven => Problem::builder()
                .code(SESSION_FRESH_SIGN_IN_REQUIRED)
                .detail(error.message())
                .build()
                .into(),
        }
    }
}

fn account_change_problem(
    error: AccountChangeError,
    feature: &str,
    operation: &'static str,
) -> AuthProblem {
    match error {
        AccountChangeError::AccountDeleted => account_deleted().into(),
        AccountChangeError::AccountStopped => account_stopped().into(),
        AccountChangeError::EmailUnavailable => Problem::builder()
            .code(PROFILE_EMAIL_UNAVAILABLE)
            .detail(error.message())
            .build()
            .into(),
        AccountChangeError::KeyExpired { kept } => {
            idempotency_problem(IdempotencyError::KeyExpired(kept))
        }
        AccountChangeError::KeyReused => idempotency_problem(IdempotencyError::KeyReused),
        AccountChangeError::Limited {
            retry_after,
            retry_at,
        } => AuthProblem::locked(retry_after, retry_at),
        AccountChangeError::NotFound => not_found_problem().into(),
        AccountChangeError::PasswordRule { .. }
        | AccountChangeError::PasswordUnchanged
        | AccountChangeError::PlatformFailure => {
            internal_problem(&AccountChangeError::PlatformFailure, operation).into()
        }
        AccountChangeError::ProviderSignInRequired => Problem::builder()
            .code(SESSION_PROVIDER_SIGN_IN_REQUIRED)
            .detail(error.message())
            .build()
            .into(),
        AccountChangeError::Unsettled => idempotency_problem(IdempotencyError::InProgress),
        AccountChangeError::Unsupported => feature_unsupported(feature).into(),
    }
}

impl From<InboundError> for AuthProblem {
    fn from(error: InboundError) -> Self {
        match error {
            InboundError::AccountDeleted => account_deleted(),
            InboundError::AccountStopped => account_stopped(),
            InboundError::EmailUnavailable => Problem::builder()
                .code(PROFILE_EMAIL_UNAVAILABLE)
                .detail(error.message())
                .build(),
            InboundError::Internal(error) => {
                internal_problem(error.as_ref(), "inbound account operation")
            }
            InboundError::NotFound => not_found_problem(),
            InboundError::ProviderEmailUnverified => sign_up_provider_email_unverified(),
            InboundError::SignUpNotAllowed => sign_up_not_allowed(),
        }
        .into()
    }
}

impl From<LoginError> for AuthProblem {
    fn from(error: LoginError) -> Self {
        match error {
            LoginError::AgentSponsorDeparted(sentence) => {
                CallerError::AgentSponsorDeparted(agent_only(sentence)).into()
            }
            LoginError::AgentSignInEnded { reason, sentence } => CallerError::AgentSignInEnded {
                reason,
                sentence: agent_only(sentence),
            }
            .into(),
            LoginError::Idempotency(error) => idempotency_problem(error),
            LoginError::AccountDeleted => account_deleted().into(),
            LoginError::AccountStopped => account_stopped().into(),
            LoginError::CliSignInEnded {
                device,
                reason,
                host,
                idle,
            } => CallerError::CliSignInEnded {
                device,
                reason,
                host,
                idle,
            }
            .into(),
            LoginError::InvalidTarget => {
                field_problem("resource", "invalid_target", invalid_target_message()).into()
            }
            LoginError::SessionEnded => CallerError::SessionEnded.into(),
            LoginError::Tenant(error) => error.into(),
            LoginError::Unauthorized => Self::unauthorized(),
            error => internal_problem(&error, "sign-in operation failed").into(),
        }
    }
}

impl From<DeviceError> for AuthProblem {
    fn from(error: DeviceError) -> Self {
        match error {
            DeviceError::Idempotency(error) => idempotency_problem(error),
            DeviceError::AccountDeleted => account_deleted().into(),
            DeviceError::AccountStopped => account_stopped().into(),
            DeviceError::Caller(error) => error.into(),
            DeviceError::Tenant(error) => error.into(),
            DeviceError::Login(error) => error.into(),
            DeviceError::InvalidTarget => {
                field_problem("resource", "invalid_target", invalid_target_message()).into()
            }
            DeviceError::AlreadyUsed => Self::already_used(),
            DeviceError::InvalidUserCode | DeviceError::NamespaceNotFound => {
                not_found_problem().into()
            }
            error @ DeviceError::NamespaceRequired => {
                field_problem("namespace", "required", error.message()).into()
            }
            error @ DeviceError::NamespaceUnexpected => {
                field_problem("namespace", "unexpected", error.message()).into()
            }
            DeviceError::Unauthorized => Self::unauthorized(),
            error => internal_problem(&error, "device verification operation failed").into(),
        }
    }
}

impl From<AuthorizationError> for AuthProblem {
    fn from(error: AuthorizationError) -> Self {
        match error {
            AuthorizationError::AccountDeleted => account_deleted().into(),
            AuthorizationError::AccountStopped => account_stopped().into(),
            AuthorizationError::AppRefused { refusal, host } => {
                Self::app_refused(refusal, host.as_deref())
            }
            AuthorizationError::TooManyAppChecks {
                retry_after,
                retry_at,
            } => Self::too_many_app_checks(retry_after, retry_at),
            AuthorizationError::Tenant(error) => error.into(),
            AuthorizationError::Unauthorized => Self::unauthorized(),
            AuthorizationError::Caller(error) => error.into(),
            AuthorizationError::AgentNameTooLong(_) => {
                field_problem("agent_name", "too_long", error.message()).into()
            }
            AuthorizationError::Idempotency(error) => idempotency_problem(error),
            AuthorizationError::InvalidParameter(field) => {
                field_problem(field, "invalid", error.message()).into()
            }
            AuthorizationError::NotFound => not_found_problem().into(),
            AuthorizationError::WrongAccount(_) => Problem::builder()
                .code(SIGN_IN_WRONG_ACCOUNT)
                .detail(error.message())
                .build()
                .into(),
            AuthorizationError::PostsFixed => {
                field_problem("posts", "fixed", error.message()).into()
            }
            AuthorizationError::PostsRequired => {
                field_problem("posts", "required", error.message()).into()
            }
            AuthorizationError::InvalidTarget => {
                field_problem("resource", "invalid_target", invalid_target_message()).into()
            }
            AuthorizationError::TooManyConnects {
                limit,
                retry_after,
                retry_at,
            } => Self::too_many_connects(limit, retry_after, retry_at),
            AuthorizationError::TooManySignIns { limit, namespace } => {
                Self::too_many_sign_ins(limit, &namespace)
            }
            error => internal_problem(&error, "authorization operation failed").into(),
        }
    }
}

impl From<TenantError> for AuthProblem {
    fn from(error: TenantError) -> Self {
        tenant_problem_inner(error, "tenant check failed").into()
    }
}

impl From<CallerError> for AuthProblem {
    fn from(error: CallerError) -> Self {
        error.problem().into()
    }
}

impl From<SessionError> for AuthProblem {
    fn from(error: SessionError) -> Self {
        match error {
            SessionError::AccountDeleted => account_deleted().into(),
            SessionError::AccountStopped => account_stopped().into(),
            SessionError::Caller(error) => error.into(),
            SessionError::Idempotency(error) => idempotency_problem(error),
            SessionError::Inbound(error) => error.into(),
            SessionError::NotFound => not_found_problem().into(),
            SessionError::OnlyBrowser => Self::only_browser(),
            SessionError::Failed => Self::sign_in_failed(),
            SessionError::EmailUnconfirmed => Problem::builder()
                .code(SIGN_IN_EMAIL_UNCONFIRMED)
                .detail(message!(messages, "sign-in-email-unconfirmed"))
                .build()
                .into(),
            SessionError::Locked {
                retry_after,
                retry_at,
            } => Self::locked(retry_after, retry_at),
            SessionError::Database(error) => {
                internal_problem(&error, "session operation failed").into()
            }
            SessionError::Internal(error) => {
                internal_problem(error.as_ref(), "session operation failed").into()
            }
        }
    }
}

impl IntoResponse for AuthProblem {
    fn into_response(self) -> Response {
        let AuthProblemInner { problem, notice } = *self.inner;
        let status =
            StatusCode::from_u16(problem.code.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let delay = problem.retry_after;
        let document = if let Some(sentence) = notice.as_deref() {
            let mut rendered = problem.clone();
            prepend_problem_notice(&mut rendered, &agent_only(sentence));
            rendered.document(ExitCodes::Include)
        } else {
            problem.document(ExitCodes::Include)
        };
        let mut response = (
            status,
            [(header::CONTENT_TYPE, PROBLEM_JSON)],
            Json(document),
        )
            .into_response();
        if let Some(delay) = delay {
            let seconds = delay.as_nanos().div_ceil(SECOND.as_nanos()).max(1);
            if let Ok(value) = seconds.to_string().parse() {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
        }
        if status == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response.extensions_mut().insert(Box::new(problem));
        if let Some(sentence) = notice {
            response
                .extensions_mut()
                .insert(ProblemNotice(agent_only(sentence)));
        }
        response
    }
}

pub(crate) fn invalid_field(
    field: impl Into<String>,
    code: impl Into<String>,
    detail: impl Into<Message>,
) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code(code)
        .detail(detail)
        .build()
}

pub(crate) fn field_problem(
    field: impl Into<String>,
    code: impl Into<String>,
    detail: impl Into<Message>,
) -> Problem {
    validation_failed(vec![
        InvalidField::builder()
            .field(field)
            .code(code)
            .detail(detail)
            .build(),
    ])
}

pub(crate) fn require_non_empty(field: &str, value: &str) -> Result<(), AuthProblem> {
    if value.is_empty() {
        return Err(field_problem(field, "required", empty_field_message()).into());
    }
    Ok(())
}

pub(crate) async fn read_json<T: DeserializeOwned>(
    request: Request,
    state: &AuthState,
) -> Result<T, AuthProblem> {
    ApiJson::<T>::from_request(request, state)
        .await
        .map(|ApiJson(value)| value)
        .map_err(Into::into)
}

pub(crate) fn not_found_problem() -> Problem {
    Problem::builder()
        .code(NOT_FOUND_GENERIC)
        .detail(message!(messages, "auth-not-found-generic"))
        .build()
}

pub(crate) fn api_time(millis: i64) -> Option<ApiTime> {
    let time = DateTime::from_timestamp_millis(millis)
        .filter(|time| (0..=9999).contains(&time.year()))
        .map(ApiTime);
    if time.is_none() {
        tracing::error!(millis, "stored time is out of range");
    }
    time
}

pub(crate) fn not_found() -> ProblemResponse {
    not_found_problem().into()
}

pub(crate) fn tenant_problem(error: TenantError) -> ProblemResponse {
    tenant_problem_inner(error, "namespace lookup").into()
}

pub(crate) fn person_only() -> ProblemResponse {
    person_only_problem().into()
}

pub(crate) fn person_problem(error: PersonError) -> ProblemResponse {
    match error {
        PersonError::Access(error) => error
            .problem()
            .map_or_else(|| internal(&error, "people write"), Into::into),
        PersonError::Caller(CallerError::PersonRequired) => person_only(),
        PersonError::Caller(CallerError::Refused(refusal)) => refused(refusal),
        PersonError::Tenant(TenantError::NotFound) => not_found(),
        PersonError::InvalidCursor => invalid_cursor(),
        PersonError::InvalidFilter { field, detail } => {
            field_problem(field, "invalid", detail).into()
        }
        PersonError::InvalidName => field_problem("name", "invalid", error.message()).into(),
        PersonError::NameTooLong(over) => {
            field_problem("name", "invalid", name_too_long_message(over)).into()
        }
        PersonError::InvalidPageSize(error) => invalid_limit(error.largest),
        PersonError::UsernameTaken => Problem::builder()
            .code(PERSON_USERNAME_TAKEN)
            .detail(error.message())
            .build()
            .into(),
        error => internal(&error, "people list"),
    }
}

pub(crate) fn internal_problem(
    error: &(dyn StdError + 'static),
    operation: &'static str,
) -> Problem {
    if is_database_timeout(error) {
        tracing::warn!(%error, "{operation} timed out");
        server_timeout()
    } else {
        tracing::error!(%error, "{operation} failed");
        server_internal()
    }
}

pub(crate) fn internal(
    error: &(dyn StdError + 'static),
    operation: &'static str,
) -> ProblemResponse {
    internal_problem(error, operation).into()
}

pub(crate) fn refused(refusal: Refusal) -> ProblemResponse {
    refused_problem(refusal).into()
}

pub(crate) fn sign_up_not_allowed() -> Problem {
    Problem::builder()
        .code(SIGN_UP_NOT_ALLOWED)
        .detail(sign_up_not_allowed_message())
        .build()
}

pub(crate) fn sign_up_provider_email_unverified() -> Problem {
    Problem::builder()
        .code(SIGN_UP_PROVIDER_EMAIL_UNVERIFIED)
        .detail(sign_up_provider_email_unverified_message())
        .build()
}

pub(crate) fn idempotency_problem(error: IdempotencyError) -> AuthProblem {
    let detail = error.message();
    let code = match error {
        IdempotencyError::InProgress => IDEMPOTENCY_IN_PROGRESS,
        IdempotencyError::KeyExpired(_) => IDEMPOTENCY_KEY_EXPIRED,
        IdempotencyError::KeyReused => IDEMPOTENCY_KEY_REUSED,
        IdempotencyError::NotRecorded => IDEMPOTENCY_NOT_RECORDED,
        error => return internal_problem(&error, "idempotency check failed").into(),
    };
    Problem::builder().code(code).detail(detail).build().into()
}

pub(crate) fn too_many_sign_ins_message(limit: u32, namespace: &str) -> Message {
    message!(
        messages,
        "agent-sign-in-too-many",
        limit = MessageValue::Count(i64::from(limit)),
        namespace = MessageValue::Text(namespace.to_owned())
    )
}

pub(crate) fn too_many_sign_ins_sentence(limit: u32, namespace: &str) -> String {
    too_many_sign_ins_message(limit, namespace).english()
}

pub(crate) fn ambiguous_name_message(name: &str) -> Message {
    message!(
        messages,
        "auth-validation-failed-ambiguous-name",
        name = MessageValue::Text(name.to_owned())
    )
}

pub(crate) fn confirm_removal_message() -> Message {
    message!(messages, "auth-validation-failed-confirm-removal")
}

/// A sentence only an agent reads, which stays English.
pub(crate) fn agent_only(sentence: impl Into<String>) -> Message {
    #[expect(
        clippy::disallowed_methods,
        reason = "agent-only refusal stays English"
    )]
    Message::verbatim(sentence.into())
}

/// Words the sponsor-only disconnect refusal, keeping a host override as written.
pub(crate) fn sponsor_only_disconnect(words: &ServerWords, input: &ServerWordsInput) -> Message {
    match words.override_words(ServerWordPlace::SponsorOnlyAgentControl, input) {
        Some(text) =>
        {
            #[expect(
                clippy::disallowed_methods,
                reason = "host override of SponsorOnlyAgentControl stays as configured"
            )]
            Message::verbatim(text)
        }
        None => message!(
            messages,
            "auth-sponsor-only-agent-disconnect",
            sponsor = MessageValue::Text(input.sponsor.clone()),
            agent = MessageValue::Text(input.agent.clone()),
        ),
    }
}

/// Words the generic sponsor-only disconnect refusal, keeping a host override as written.
pub(crate) fn sponsor_only_disconnect_generic(
    words: &ServerWords,
    input: &ServerWordsInput,
) -> Message {
    match words.override_words(ServerWordPlace::SponsorOnlyAgentControl, input) {
        Some(text) =>
        {
            #[expect(
                clippy::disallowed_methods,
                reason = "host override of SponsorOnlyAgentControl stays as configured"
            )]
            Message::verbatim(text)
        }
        None => message!(messages, "auth-sponsor-only-agent-disconnect-generic"),
    }
}

pub(crate) fn email_unavailable_message() -> Message {
    message!(messages, "profile-email-unavailable")
}

pub(crate) fn empty_field_message() -> Message {
    message!(messages, "auth-validation-failed-empty")
}

pub(crate) fn field_not_accepted_message(field: &str) -> Message {
    message!(
        messages,
        "auth-validation-failed-field-not-accepted",
        field = MessageValue::Text(field.to_owned())
    )
}

pub(crate) fn person_name_message() -> Message {
    message!(messages, "auth-validation-failed-person-name")
}

pub(crate) fn name_too_long_message(over: OverLimit) -> Message {
    message!(
        messages,
        "auth-validation-failed-name-length",
        actual = MessageValue::Count(i64::try_from(over.actual).unwrap_or(i64::MAX)),
        max = MessageValue::Count(i64::try_from(over.limit).unwrap_or(i64::MAX))
    )
}

pub(crate) fn name_or_role_message() -> Message {
    message!(messages, "auth-validation-failed-name-or-role")
}

pub(crate) fn one_value_message(field: &str) -> Message {
    message!(
        messages,
        "auth-validation-failed-one-value",
        field = MessageValue::Text(field.to_owned())
    )
}

pub(crate) fn org_role_field_message() -> Message {
    message!(messages, "auth-validation-failed-org-role")
}

pub(crate) fn personal_namespace_role_message() -> Message {
    message!(messages, "auth-validation-failed-personal-namespace-role")
}

pub(crate) fn setup_links_not_offered_message(org: &str) -> Message {
    message!(
        messages,
        "setup-link-not-offered",
        org = MessageValue::Text(org.to_owned())
    )
}

pub(crate) fn setup_links_only_message() -> Message {
    message!(messages, "auth-validation-failed-setup-links-only")
}

pub(crate) fn sign_up_not_allowed_message() -> Message {
    message!(messages, "sign-up-not-allowed")
}

pub(crate) fn sign_up_provider_email_unverified_message() -> Message {
    message!(messages, "sign-up-provider-email-unverified")
}

pub(crate) fn string_field_message() -> Message {
    message!(messages, "auth-validation-failed-string")
}

pub(crate) fn time_zone_message() -> Message {
    message!(messages, "auth-validation-failed-time-zone")
}

fn invalid_target_message() -> Message {
    message!(messages, "auth-validation-failed-resource")
}

fn stamp(at: ApiTime) -> MessageValue {
    MessageValue::Time {
        at: at.0,
        zone: None,
        style: TimeStyle::Stamp,
    }
}

fn retry_clock(at: ApiTime) -> MessageValue {
    MessageValue::Time {
        at: ceil_minute(at.0),
        zone: None,
        style: TimeStyle::Clock,
    }
}

pub(crate) const ACCESS_ROLE_NOT_ALLOWED: ErrorCode = ErrorCode {
    code: "access.role_not_allowed",
    status: 403,
    title: "Role not allowed",
    exit_code: 1,
};

const AGENT_SIGN_IN_TOO_MANY: ErrorCode = ErrorCode {
    code: "agent_sign_in.too_many",
    status: 402,
    title: "Too many connected tools",
    exit_code: 1,
};

const AGENT_SIGN_IN_TOO_MANY_CONNECTS: ErrorCode = ErrorCode {
    code: "agent_sign_in.too_many_connects",
    status: 429,
    title: "Too many tool connection starts",
    exit_code: 1,
};

pub(crate) const PERSON_SETUP_LINK_CHANGED: ErrorCode = ErrorCode {
    code: "person.setup_link_changed",
    status: 409,
    title: "Setup link changed",
    exit_code: 1,
};
pub(crate) const PERSON_USERS_FILE: ErrorCode = ErrorCode {
    code: "person.users_file",
    status: 409,
    title: "Users file",
    exit_code: 1,
};
pub(crate) const TENANT_PERSONAL_NAMESPACE: ErrorCode = ErrorCode {
    code: "tenant.personal_namespace",
    status: 409,
    title: "A person's own org",
    exit_code: 1,
};
pub(crate) const PERSON_USERNAME_REQUIRED: ErrorCode = ErrorCode {
    code: "person.username_required",
    status: 422,
    title: "Username required",
    exit_code: 2,
};
const PERSON_USERNAME_TAKEN: ErrorCode = ErrorCode {
    code: "person.username_taken",
    status: 409,
    title: "Username taken",
    exit_code: 1,
};
pub(crate) const ACCOUNT_CONFIRM_MISMATCH: ErrorCode = ErrorCode {
    code: "account.confirm_mismatch",
    status: 422,
    title: "Confirmation mismatch",
    exit_code: 2,
};
pub(crate) const PASSWORD_UNCHANGED: ErrorCode = ErrorCode {
    code: "password.unchanged",
    status: 422,
    title: "Password unchanged",
    exit_code: 2,
};
pub(crate) const PROFILE_EMAIL_UNAVAILABLE: ErrorCode = ErrorCode {
    code: "profile.email_unavailable",
    status: 409,
    title: "Email unavailable",
    exit_code: 1,
};
pub(crate) const SIGN_OUT_ONLY_BROWSER: ErrorCode = ErrorCode {
    code: "sign_out.only_browser",
    status: 409,
    title: "Only browser signed in",
    exit_code: 1,
};

pub(crate) const PROFILE_USERNAME_FIXED: ErrorCode = ErrorCode {
    code: "profile.username_fixed",
    status: 409,
    title: "Username fixed",
    exit_code: 1,
};
pub(crate) const SESSION_PROVIDER_SIGN_IN_REQUIRED: ErrorCode = ErrorCode {
    code: "session.provider_sign_in_required",
    status: 403,
    title: "Provider sign-in required",
    exit_code: 1,
};
const SECOND: Duration = Duration::from_secs(1);
pub(crate) const SETUP_LINK_ADMIN_ONLY: ErrorCode = ErrorCode {
    code: "setup_link.admin_only",
    status: 403,
    title: "Server admins only",
    exit_code: 1,
};
pub(crate) const SETUP_LINK_ENDED: ErrorCode = ErrorCode {
    code: "setup_link.ended",
    status: 409,
    title: "Setup link ended",
    exit_code: 1,
};
pub(crate) const SETUP_LINK_PERSON_ONLY: ErrorCode = ErrorCode {
    code: "setup_link.person_only",
    status: 403,
    title: "Person required",
    exit_code: 1,
};
const SIGN_IN_ALREADY_USED: ErrorCode = ErrorCode {
    code: "sign_in.already_used",
    status: 409,
    title: "Already used",
    exit_code: 1,
};
const SIGN_IN_APP_REFUSED: ErrorCode = ErrorCode {
    code: "sign_in.app_refused",
    status: 422,
    title: "App can't connect",
    exit_code: 2,
};
const SIGN_IN_EMAIL_UNCONFIRMED: ErrorCode = ErrorCode {
    code: "sign_in.email_unconfirmed",
    status: 403,
    title: "Email unconfirmed",
    exit_code: 1,
};
const SIGN_IN_FAILED: ErrorCode = ErrorCode {
    code: "sign_in.failed",
    status: 401,
    title: "Sign-in failed",
    exit_code: 3,
};
const SIGN_IN_LOCKED: ErrorCode = ErrorCode {
    code: "sign_in.locked",
    status: 429,
    title: "Too many tries",
    exit_code: 1,
};
const SIGN_IN_TOO_MANY_APP_CHECKS: ErrorCode = ErrorCode {
    code: "sign_in.too_many_app_checks",
    status: 429,
    title: "Too many app checks",
    exit_code: 1,
};
const SIGN_IN_WRONG_ACCOUNT: ErrorCode = ErrorCode {
    code: "sign_in.wrong_account",
    status: 403,
    title: "Wrong account",
    exit_code: 1,
};
pub(crate) const SIGN_UP_NOT_ALLOWED: ErrorCode = ErrorCode {
    code: "sign_up.not_allowed",
    status: 403,
    title: "Sign-up not allowed",
    exit_code: 1,
};
pub(crate) const SIGN_UP_PROVIDER_EMAIL_UNVERIFIED: ErrorCode = ErrorCode {
    code: "sign_up.provider_email_unverified",
    status: 403,
    title: "Provider email unverified",
    exit_code: 1,
};
pub(crate) const SPACE_SLUG_TAKEN: ErrorCode = ErrorCode {
    code: "space.slug_taken",
    status: 409,
    title: "Slug taken",
    exit_code: 1,
};
pub(crate) const TASK_CLAIM_LAPSED: ErrorCode = ErrorCode {
    code: "task.claim_lapsed",
    status: 409,
    title: "Claim lapsed",
    exit_code: 1,
};
pub(crate) const TASK_HELD: ErrorCode = ErrorCode {
    code: "task.held",
    status: 409,
    title: "Task held",
    exit_code: 1,
};
pub(crate) const TASK_NOT_HOLDER: ErrorCode = ErrorCode {
    code: "task.not_holder",
    status: 409,
    title: "Not the holder",
    exit_code: 1,
};
pub(crate) const TASK_FAILED: ErrorCode = ErrorCode {
    code: "task.failed",
    status: 409,
    title: "Task failed",
    exit_code: 1,
};
pub(crate) const TASK_CANCELED: ErrorCode = ErrorCode {
    code: "task.canceled",
    status: 409,
    title: "Task canceled",
    exit_code: 1,
};
pub(crate) const TASK_STATE_INVALID: ErrorCode = ErrorCode {
    code: "task.state_invalid",
    status: 409,
    title: "Wrong task state",
    exit_code: 1,
};
pub(crate) const TENANT_SLUG_LIMIT: ErrorCode = ErrorCode {
    code: "tenant.slug_limit",
    status: 409,
    title: "Slug limit",
    exit_code: 1,
};
pub(crate) const TENANT_SLUG_TAKEN: ErrorCode = ErrorCode {
    code: "tenant.slug_taken",
    status: 409,
    title: "Slug taken",
    exit_code: 1,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AuthProblemInner {
    problem: Problem,
    #[builder(default = None)]
    notice: Option<String>,
}

pub(crate) fn account_deleted() -> Problem {
    CallerError::AccountDeleted.problem()
}

pub(crate) fn account_stopped() -> Problem {
    CallerError::AccountStopped.problem()
}

fn person_only_problem() -> Problem {
    CallerError::PersonRequired.problem()
}

fn tenant_problem_inner(error: TenantError, operation: &'static str) -> Problem {
    match error {
        TenantError::NotFound => not_found_problem(),
        TenantError::Caller(error) => error.problem(),
        error => internal_problem(&error, operation),
    }
}

fn refused_problem(refusal: Refusal) -> Problem {
    CallerError::Refused(refusal).problem()
}

impl From<ProblemResponse> for AuthProblem {
    fn from(response: ProblemResponse) -> Self {
        response.into_problem().into()
    }
}

impl From<lorebay_http::IdempotencyError> for AuthProblem {
    fn from(error: lorebay_http::IdempotencyError) -> Self {
        idempotency_problem(error)
    }
}
impl From<anyhow::Error> for AuthProblem {
    fn from(error: anyhow::Error) -> Self {
        internal_problem(error.as_ref(), "write operation").into()
    }
}
