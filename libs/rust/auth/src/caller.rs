use std::sync::PoisonError;

use anyhow::Error;
use axum::extract::{FromRef, FromRequestParts, MatchedPath};
use axum::http::{HeaderMap, Method, header, request::Parts};
use lorebay_core::{Caller, CallerError, DeliveryCaller, TenantError, validate_agent_session_key};
use lorebay_http::{TargetNamespace, mark_target_namespace};
use lorebay_types::Secret;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::AuthState;
use crate::caller_resolver::{
    CallerAccess, WEB_API_SURFACE, authenticate, verify_cli_step_bearer, verify_web_api_bearer,
};
use crate::domain::caller::{PersonCallerError, VerifiedCaller};
use crate::problem::{AuthProblem, internal_problem};
use crate::telemetry::{AuthFlow, AuthOutcome, caller_error_outcome, record};
use crate::token_verifier::{
    AGENT_SIGN_IN_METHOD, CLI_SIGN_IN_METHOD, PERSONAL_TOKEN_METHOD, Verified,
};

/// Request header naming the agent, among its sign-in's, that a Web API call acts as.
pub const AGENT_HEADER: &str = "Lorebay-Agent";
/// Request header naming the Session, at most 256 bytes, that a Web API call comes from.
pub const SESSION_HEADER: &str = "Lorebay-Session";

/// An authenticated person's account, in no tenant.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonAccount {
    pub account_id: Uuid,
    pub session_id: Uuid,
    pub cli_tenant_id: Option<String>,
}

impl<S> FromRequestParts<S> for PersonAccount
where
    AuthState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AuthProblem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let state = AuthState::from_ref(state);
        let result = extract_person_account(&state, parts).await;
        finish_caller_auth(parts, result)
    }
}

pub(crate) struct CliStepAccount(pub(crate) PersonAccount);

impl<S> FromRequestParts<S> for CliStepAccount
where
    AuthState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AuthProblem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let state = AuthState::from_ref(state);
        let result = extract_cli_step_account(&state, parts).await;
        finish_caller_auth(parts, result)
    }
}

/// A browser session's account, on the Internal listener, in no tenant.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SignedInAccount {
    pub(crate) account_id: Uuid,
    pub(crate) session_id: Uuid,
}

impl SignedInAccount {
    pub(crate) fn from_verified(
        state: &AuthState,
        parts: &mut Parts,
        account_id: Uuid,
        session_id: Uuid,
        method: &str,
    ) -> Result<Self, AuthProblem> {
        let result = Self::check_verified(state, account_id, session_id, method);
        finish_caller_auth(parts, result)
    }

    fn check_verified(
        state: &AuthState,
        account_id: Uuid,
        session_id: Uuid,
        method: &str,
    ) -> Result<Self, ExtractOutcome> {
        if matches!(
            method,
            AGENT_SIGN_IN_METHOD | CLI_SIGN_IN_METHOD | PERSONAL_TOKEN_METHOD
        ) {
            return Err(ExtractOutcome {
                outcome: Some(AuthOutcome::Denied),
                problem: AuthProblem::browser_only(state),
            });
        }
        Ok(Self::builder()
            .account_id(account_id)
            .session_id(session_id)
            .build())
    }
}

impl<S> FromRequestParts<S> for SignedInAccount
where
    AuthState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AuthProblem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let state = AuthState::from_ref(state);
        let result = async {
            let (account_id, session_id, method, _) = verify_account(&state, parts).await?;
            Self::check_verified(&state, account_id, session_id, &method)
        }
        .await;
        finish_caller_auth(parts, result)
    }
}

impl<S> FromRequestParts<S> for VerifiedCaller
where
    AuthState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AuthProblem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        mark_target_namespace(parts).await;
        let state = AuthState::from_ref(state);
        let result = extract_verified_caller(&state, parts).await;
        finish_caller_auth(parts, result)
    }
}

/// The token of an `Authorization: Bearer` header.
pub fn bearer(headers: &HeaderMap) -> Option<Secret<String>> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .split_once(' ')
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
        .map(|(_, value)| Secret::from(value.to_owned()))
}

/// Whether a route taking a [`VerifiedCaller`] reads [`AGENT_HEADER`] and [`SESSION_HEADER`],
/// by its route template.
pub fn reads_agent_headers(method: &Method, route: &str) -> bool {
    !skips_agent_checks(route)
        && ![
            "/session-start",
            "/join",
            "/agents/{agent}/arrivals",
            "/sign-ins/current/renewal-token",
            "/sign-ins/current/claim-renewals",
            "/inbox/mark-read",
        ]
        .iter()
        .any(|suffix| route.ends_with(suffix))
        // Deciding a tool's sign-in or creating a step-up requires no agent headers.
        && !(*method == Method::POST
            && (route.ends_with("/namespaces/{namespace}/sign-ins")
                || route.ends_with("/namespaces/{namespace}/step-ups")))
}

// `ok` and `decline` refuse every agent, whatever its namespace.
fn skips_agent_checks(route: &str) -> bool {
    !route.contains("/namespaces/") || route.ends_with("/ok") || route.ends_with("/decline")
}

/// The agent and Session an agent's call names, each optional.
pub(crate) fn agent_headers(
    headers: &HeaderMap,
) -> Result<(Option<&str>, Option<&str>), CallerError> {
    let agent = single_header(headers, AGENT_HEADER)?;
    let session = single_header(headers, SESSION_HEADER)?;
    // The replaced error names the `session_id` field, which these callers never send.
    validate_agent_session_key(session).map_err(|_| CallerError::InvalidCallerHeader {
        header: SESSION_HEADER,
        too_long: true,
    })?;
    Ok((agent, session))
}

fn single_header<'a>(
    headers: &'a HeaderMap,
    header: &'static str,
) -> Result<Option<&'a str>, CallerError> {
    let mut values = headers.get_all(header).iter();
    let Some(first) = values.next() else {
        return Ok(None);
    };
    first
        .to_str()
        .ok()
        .filter(|value| values.next().is_none() && !value.trim().is_empty())
        .map(Some)
        .ok_or(CallerError::InvalidCallerHeader {
            header,
            too_long: false,
        })
}

#[derive(Clone, Copy)]
struct CallerAuthRecorded;

struct ExtractOutcome {
    outcome: Option<AuthOutcome>,
    problem: AuthProblem,
}

impl From<AuthProblem> for ExtractOutcome {
    fn from(problem: AuthProblem) -> Self {
        Self {
            outcome: None,
            problem,
        }
    }
}

impl From<TenantError> for ExtractOutcome {
    fn from(error: TenantError) -> Self {
        let outcome = match &error {
            TenantError::Caller(caller_error) => caller_error_outcome(caller_error),
            _ => None,
        };
        Self {
            outcome,
            problem: error.into(),
        }
    }
}

impl From<CallerError> for ExtractOutcome {
    fn from(error: CallerError) -> Self {
        Self {
            outcome: caller_error_outcome(&error),
            problem: error.into(),
        }
    }
}

pub(crate) async fn verified_account(
    state: &AuthState,
    parts: &mut Parts,
) -> Result<(Uuid, Uuid, String, Option<String>), AuthProblem> {
    match verify_account(state, parts).await {
        Ok(account) => Ok(account),
        Err(error) => finish_caller_auth(parts, Err(error)),
    }
}

async fn extract_person_account(
    state: &AuthState,
    parts: &Parts,
) -> Result<PersonAccount, ExtractOutcome> {
    let verified = verify_web_api_bearer(state, &parts.headers, &parts.extensions)
        .await
        .map_err(verification_problem)?
        .ok_or_else(|| unauthorized_outcome(&parts.headers))?;
    if let Some(token) = &verified.token
        && parts.method != Method::GET
    {
        return Err(CallerError::Refused(token.control()).into());
    }
    let (account_id, session_id) = account_ids(&verified)?;
    let (method, tenant) = (verified.method, verified.tenant);
    if method == AGENT_SIGN_IN_METHOD {
        return Err(ExtractOutcome {
            outcome: Some(AuthOutcome::Denied),
            problem: PersonCallerError::PersonRequired.into(),
        });
    }
    let cli_tenant_id = if matches!(method.as_str(), CLI_SIGN_IN_METHOD | PERSONAL_TOKEN_METHOD) {
        Some(tenant.ok_or_else(invalid_credentials_outcome)?)
    } else {
        None
    };
    Ok(PersonAccount::builder()
        .account_id(account_id)
        .session_id(session_id)
        .cli_tenant_id(cli_tenant_id)
        .build())
}

async fn extract_cli_step_account(
    state: &AuthState,
    parts: &Parts,
) -> Result<CliStepAccount, ExtractOutcome> {
    let verified = verify_cli_step_bearer(state, &parts.headers, &parts.extensions)
        .await
        .map_err(verification_problem)?
        .ok_or_else(|| unauthorized_outcome(&parts.headers))?;
    let (account_id, session_id) = account_ids(&verified)?;
    let tenant = verified.tenant.ok_or_else(invalid_credentials_outcome)?;
    Ok(CliStepAccount(
        PersonAccount::builder()
            .account_id(account_id)
            .session_id(session_id)
            .cli_tenant_id(Some(tenant))
            .build(),
    ))
}

async fn extract_verified_caller(
    state: &AuthState,
    parts: &Parts,
) -> Result<VerifiedCaller, ExtractOutcome> {
    let access = CallerAccess::builder()
        .token_verifier(state.token_verifier.as_ref())
        .account_store(state.account_store())
        .bases(&state.bases)
        .org_tenant(&state.org_tenant)
        .connection(state.database.connection())
        .clock(state.clock.as_ref())
        .agent_timers(&state.agent_timers)
        .server_words(&state.library.settings().server_words)
        .build();
    let caller =
        match authenticate(&access, &parts.headers, &parts.extensions, WEB_API_SURFACE).await {
            Ok(Some(caller)) => {
                if let VerifiedCaller::Agent(agent) = &caller
                    && let (Ok(tenant_id), Ok(sign_in_id)) = (
                        Uuid::parse_str(&agent.tenant_id),
                        Uuid::parse_str(&agent.agent_sign_in_id),
                    )
                {
                    lorebay_http::record_write_actor(
                        tenant_id,
                        sign_in_id,
                        agent
                            .agent
                            .as_ref()
                            .and_then(|item| Uuid::parse_str(&item.id).ok()),
                        agent.vendor_code.clone(),
                    );
                }
                agent_namespace_boundary(state, parts, caller).await?
            }
            Ok(None) => return Err(unauthorized_outcome(&parts.headers)),
            Err(error) => return Err(verification_problem(error)),
        };
    if matches!(caller, VerifiedCaller::Agent(_))
        && let Some(slot) = parts.extensions.get::<DeliveryCaller>()
    {
        *slot.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(caller.library_caller());
    }
    Ok(caller)
}

async fn verify_account(
    state: &AuthState,
    parts: &Parts,
) -> Result<(Uuid, Uuid, String, Option<String>), ExtractOutcome> {
    let verified = verify_web_api_bearer(state, &parts.headers, &parts.extensions)
        .await
        .map_err(verification_problem)?
        .ok_or_else(|| unauthorized_outcome(&parts.headers))?;
    let (account_id, session_id) = account_ids(&verified)?;
    Ok((account_id, session_id, verified.method, verified.tenant))
}

fn account_ids(verified: &Verified) -> Result<(Uuid, Uuid), ExtractOutcome> {
    let account_id =
        Uuid::parse_str(&verified.account).map_err(|_| invalid_credentials_outcome())?;
    let session_id =
        Uuid::parse_str(&verified.session).map_err(|_| invalid_credentials_outcome())?;
    Ok((account_id, session_id))
}

fn unauthorized_outcome(headers: &HeaderMap) -> ExtractOutcome {
    ExtractOutcome {
        outcome: bearer(headers)
            .is_some()
            .then_some(AuthOutcome::InvalidCredentials),
        problem: AuthProblem::unauthorized(),
    }
}

fn invalid_credentials_outcome() -> ExtractOutcome {
    ExtractOutcome {
        outcome: Some(AuthOutcome::InvalidCredentials),
        problem: AuthProblem::unauthorized(),
    }
}

fn verification_problem(error: Error) -> ExtractOutcome {
    match error.downcast::<TenantError>() {
        Ok(error) => error.into(),
        Err(error) => match error.downcast::<CallerError>() {
            Ok(error) => error.into(),
            Err(error) => AuthProblem::from(internal_problem(
                error.as_ref(),
                "caller verification failed",
            ))
            .into(),
        },
    }
}

fn finish_caller_auth<T>(
    parts: &mut Parts,
    result: Result<T, ExtractOutcome>,
) -> Result<T, AuthProblem> {
    let recorded = parts.extensions.get::<CallerAuthRecorded>().is_some();
    match result {
        Ok(value) => {
            if !recorded {
                parts.extensions.insert(CallerAuthRecorded);
                record(AuthFlow::CallerAuth, AuthOutcome::Ok, None);
            }
            Ok(value)
        }
        Err(error) => {
            if !recorded {
                parts.extensions.insert(CallerAuthRecorded);
                if let Some(outcome) = error.outcome {
                    record(AuthFlow::CallerAuth, outcome, None);
                }
            }
            Err(error.problem)
        }
    }
}

async fn agent_namespace_boundary(
    state: &AuthState,
    parts: &Parts,
    caller: VerifiedCaller,
) -> Result<VerifiedCaller, ExtractOutcome> {
    let VerifiedCaller::Agent(mut connection) = caller else {
        return Ok(caller);
    };
    let Some(route) = parts.extensions.get::<MatchedPath>() else {
        return Ok(VerifiedCaller::Agent(connection));
    };
    let route = route.as_str();
    if skips_agent_checks(route) {
        return Ok(VerifiedCaller::Agent(connection));
    }
    let slug = &parts
        .extensions
        .get::<TargetNamespace>()
        .ok_or(TenantError::NotFound)?
        .0;
    lorebay_core::resolve_caller_namespace(
        &state.library,
        &VerifiedCaller::Agent(connection.clone()).library_caller(),
        slug,
    )
    .await?;
    if !reads_agent_headers(&parts.method, route) {
        return Ok(VerifiedCaller::Agent(connection));
    }
    let (agent, session) = agent_headers(&parts.headers)?;
    let selected = state
        .library
        .select_agent(
            &VerifiedCaller::Agent(connection.clone()).library_caller(),
            agent,
            session,
        )
        .await
        .map_err(verification_problem)?;
    lorebay_http::record_write_agent(
        selected
            .agent
            .as_ref()
            .and_then(|item| Uuid::parse_str(&item.id).ok()),
    );
    selected.agent()?;
    connection.agent = selected.agent.clone();
    connection.session = selected.agent_session_key.clone();
    lorebay_core::record_agent_call(&state.library, &selected)
        .await
        .map_err(|error| AuthProblem::from(internal_problem(error.as_ref(), "agent activity")))?;
    if !route.ends_with("/requests/{request}/withdraw") {
        require_agent_work_space(state, &selected).await?;
    }
    Ok(VerifiedCaller::Agent(connection))
}

async fn require_agent_work_space(
    state: &AuthState,
    caller: &Caller,
) -> Result<(), ExtractOutcome> {
    if let Some(notice) = lorebay_core::read_departure_notice(&state.library, caller)
        .await
        .map_err(|error| AuthProblem::from(internal_problem(error.as_ref(), "departure notice")))?
    {
        return Err(notice.into_refusal().into());
    }
    lorebay_core::require_agent_space(&state.library, caller, lorebay_core::CallTarget::None)
        .await
        .map_err(|error| {
            AuthProblem::from(internal_problem(error.as_ref(), "agent space access"))
        })??;
    Ok(())
}
