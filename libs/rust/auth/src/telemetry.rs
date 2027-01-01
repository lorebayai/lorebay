use std::sync::OnceLock;

use lorebay_core::CallerError;
use lorebay_http::{AUTH_UNAUTHORIZED, RequestId};
use lorebay_types::{
    CALLER_ACCOUNT_DELETED_CODE, CALLER_ACCOUNT_STOPPED_CODE, CLI_SIGN_IN_ENDED_CODE,
    SESSION_ENDED_CODE, SESSION_FRESH_SIGN_IN_REQUIRED_CODE,
};
use opentelemetry::metrics::Counter;
use opentelemetry::{KeyValue, global};
use tracing::warn;

use crate::domain::step_up::STEP_UP_PASSWORD_MISMATCH;
use crate::oauth::OAuthError;
use crate::problem::{
    AuthProblem, BOT_CHECK_FAILED, SESSION_PROVIDER_SIGN_IN_REQUIRED, SIGN_IN_ALREADY_USED,
    SIGN_IN_APP_REFUSED, SIGN_IN_EMAIL_UNCONFIRMED, SIGN_IN_FAILED, SIGN_IN_LOCKED,
    SIGN_IN_TOO_MANY_APP_CHECKS, SIGN_IN_WRONG_ACCOUNT, SIGN_OUT_ONLY_BROWSER,
};

const AUTH_UNAUTHORIZED_CODE: &str = AUTH_UNAUTHORIZED.code;
const BOT_CHECK_FAILED_CODE: &str = BOT_CHECK_FAILED.code;
const SESSION_PROVIDER_SIGN_IN_REQUIRED_CODE: &str = SESSION_PROVIDER_SIGN_IN_REQUIRED.code;
const SIGN_IN_ALREADY_USED_CODE: &str = SIGN_IN_ALREADY_USED.code;
const SIGN_IN_APP_REFUSED_CODE: &str = SIGN_IN_APP_REFUSED.code;
const SIGN_IN_EMAIL_UNCONFIRMED_CODE: &str = SIGN_IN_EMAIL_UNCONFIRMED.code;
const SIGN_IN_FAILED_CODE: &str = SIGN_IN_FAILED.code;
const SIGN_IN_LOCKED_CODE: &str = SIGN_IN_LOCKED.code;
const SIGN_IN_TOO_MANY_APP_CHECKS_CODE: &str = SIGN_IN_TOO_MANY_APP_CHECKS.code;
const SIGN_IN_WRONG_ACCOUNT_CODE: &str = SIGN_IN_WRONG_ACCOUNT.code;
const SIGN_OUT_ONLY_BROWSER_CODE: &str = SIGN_OUT_ONLY_BROWSER.code;
const STEP_UP_PASSWORD_MISMATCH_CODE: &str = STEP_UP_PASSWORD_MISMATCH.code;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AuthFlow {
    BotCheck,
    CallerAuth,
    DeviceCode,
    OAuthToken,
    SessionEnd,
    SignIn,
    StepUp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AuthOutcome {
    Denied,
    Expired,
    InvalidCredentials,
    Ok,
    RateLimited,
}

impl AuthFlow {
    fn as_str(self) -> &'static str {
        match self {
            Self::BotCheck => "bot_check",
            Self::CallerAuth => "caller_auth",
            Self::DeviceCode => "device_code",
            Self::OAuthToken => "oauth_token",
            Self::SessionEnd => "session_end",
            Self::SignIn => "sign_in",
            Self::StepUp => "step_up",
        }
    }

    fn warns_on_refusal(self) -> bool {
        matches!(
            self,
            Self::SignIn | Self::OAuthToken | Self::DeviceCode | Self::StepUp
        )
    }
}

impl AuthOutcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::Denied => "denied",
            Self::Expired => "expired",
            Self::InvalidCredentials => "invalid_credentials",
            Self::Ok => "ok",
            Self::RateLimited => "rate_limited",
        }
    }
}

pub(crate) fn record(flow: AuthFlow, outcome: AuthOutcome, request_id: Option<&RequestId>) {
    let flow_label = flow.as_str();
    let outcome_label = outcome.as_str();
    auth_events().add(
        1,
        &[
            KeyValue::new("flow", flow_label),
            KeyValue::new("outcome", outcome_label),
        ],
    );
    if flow.warns_on_refusal()
        && matches!(
            outcome,
            AuthOutcome::InvalidCredentials | AuthOutcome::RateLimited
        )
    {
        warn!(
            http_request_id = request_id.map(RequestId::as_str),
            flow = flow_label,
            outcome = outcome_label,
            "auth refused"
        );
    }
}

pub(crate) fn record_problem_result<T>(
    flow: AuthFlow,
    result: &Result<T, AuthProblem>,
    request_id: Option<&RequestId>,
) {
    match result {
        Ok(_) => record(flow, AuthOutcome::Ok, request_id),
        Err(problem) => {
            if let Some(outcome) = problem_outcome(problem.problem().code.code) {
                record(flow, outcome, request_id);
            }
        }
    }
}

pub(crate) fn record_oauth_result<T>(
    flow: AuthFlow,
    result: &Result<T, OAuthError>,
    request_id: Option<&RequestId>,
) {
    match result {
        Ok(_) => record(flow, AuthOutcome::Ok, request_id),
        Err(error) => {
            if let Some(outcome) = oauth_outcome(error) {
                record(flow, outcome, request_id);
            }
        }
    }
}

pub(crate) fn problem_outcome(code: &str) -> Option<AuthOutcome> {
    if code.starts_with("access.") {
        return Some(AuthOutcome::Denied);
    }
    match code {
        SIGN_IN_FAILED_CODE | STEP_UP_PASSWORD_MISMATCH_CODE | AUTH_UNAUTHORIZED_CODE => {
            Some(AuthOutcome::InvalidCredentials)
        }
        SIGN_IN_LOCKED_CODE | SIGN_IN_TOO_MANY_APP_CHECKS_CODE => Some(AuthOutcome::RateLimited),
        SIGN_IN_APP_REFUSED_CODE
        | SIGN_IN_WRONG_ACCOUNT_CODE
        | SIGN_IN_EMAIL_UNCONFIRMED_CODE
        | CALLER_ACCOUNT_STOPPED_CODE
        | CALLER_ACCOUNT_DELETED_CODE
        | BOT_CHECK_FAILED_CODE
        | SIGN_OUT_ONLY_BROWSER_CODE
        | SESSION_PROVIDER_SIGN_IN_REQUIRED_CODE => Some(AuthOutcome::Denied),
        SIGN_IN_ALREADY_USED_CODE
        | SESSION_ENDED_CODE
        | SESSION_FRESH_SIGN_IN_REQUIRED_CODE
        | CLI_SIGN_IN_ENDED_CODE
        | "agent_sign_in.ended" => Some(AuthOutcome::Expired),
        _ => None,
    }
}

pub(crate) fn oauth_outcome(error: &OAuthError) -> Option<AuthOutcome> {
    match error {
        OAuthError::InvalidGrant | OAuthError::InvalidClient(_) => {
            Some(AuthOutcome::InvalidCredentials)
        }
        OAuthError::DeviceRateLimited(_) | OAuthError::Device("slow_down", _) => {
            Some(AuthOutcome::RateLimited)
        }
        OAuthError::AccountStopped
        | OAuthError::AccountDeleted
        | OAuthError::TooManySignIns(_)
        | OAuthError::WrongVendor(_)
        | OAuthError::Device("access_denied" | "unauthorized_client", _) => {
            Some(AuthOutcome::Denied)
        }
        OAuthError::Device("expired_token", _) => Some(AuthOutcome::Expired),
        OAuthError::Device(..)
        | OAuthError::Internal
        | OAuthError::InvalidClientMetadata
        | OAuthError::InvalidDeviceRequest(_)
        | OAuthError::InvalidRedirectUri
        | OAuthError::InvalidRequest(_)
        | OAuthError::InvalidTarget
        | OAuthError::InvalidTokenRequest(_)
        | OAuthError::MethodNotAllowed
        | OAuthError::NotFound
        | OAuthError::RateLimited(_)
        | OAuthError::RefusedRateLimited(_)
        | OAuthError::Timeout
        | OAuthError::UnsupportedGrantType => None,
    }
}

pub(crate) fn caller_error_outcome(error: &CallerError) -> Option<AuthOutcome> {
    match error {
        CallerError::SessionEnded
        | CallerError::CliSignInEnded { .. }
        | CallerError::AgentSignInEnded { .. }
        | CallerError::AgentSponsorDeparted(_)
        | CallerError::TokenExpired { .. } => Some(AuthOutcome::Expired),
        CallerError::AccountStopped
        | CallerError::AccountDeleted
        | CallerError::PersonRequired
        | CallerError::AgentRequired
        | CallerError::AgentDisconnected(_)
        | CallerError::AgentNoSpace(_)
        | CallerError::TokenRevoked { .. }
        | CallerError::TokenStopped { .. }
        | CallerError::TokenHeld { .. }
        | CallerError::TokenWaiting { .. }
        | CallerError::Refused(_) => Some(AuthOutcome::Denied),
        CallerError::InvalidCallerHeader { .. }
        | CallerError::InvalidSession
        | CallerError::AgentNotFound
        | CallerError::OtherNamespace { .. }
        | CallerError::TokensOff
        | CallerError::AgentNotNamed
        | CallerError::FreshSignInRequired { .. }
        | CallerError::CliConfirmationReplaced { .. }
        | CallerError::SecondStepRequired
        | CallerError::AgentTooManyWrites { .. } => None,
        _ => None,
    }
}

fn auth_events() -> &'static Counter<u64> {
    static EVENTS: OnceLock<Counter<u64>> = OnceLock::new();
    EVENTS.get_or_init(|| {
        global::meter("lorebay-auth")
            .u64_counter("lorebay.auth.events")
            .with_unit("{event}")
            .build()
    })
}
