use std::net::IpAddr;
use std::time::Duration;

use axum::http::Method;
use chrono::{DateTime, Utc};
use lorebay_core::{
    CallerError, CreateStepUpInput, FreshAction, FreshAsk, FreshNeed, PersonRequestError,
    SpaceAccessError, StepUp, StepUpTarget, TenantError, check_step_up_target,
    create_step_up_with_check as create_core_step_up_with_check, read_person_request_in_namespace,
    read_step_up_by_id, validate_proposal_hash,
};
use lorebay_database::begin_read;
use lorebay_http::{
    ApiTime, Claim, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite,
    RecordedOutcome, RequestDigest, RouteCall, claim_write, find_outcome,
};
use lorebay_messages::{Message, message};
use lorebay_problem::ErrorCode;
use lorebay_types::{LimiterKey, Secret, unix_millis};
use sea_orm::{DatabaseTransaction, DbErr};
use serde_json::json;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::AccessError;
use super::account_change::read_personal_slug;
use super::account_deletion::refuse_inactive_account;
use super::caller::VerifiedCaller;
use super::person_sign_in::{
    PasswordAge, PasswordAttemptError, check_password_attempt, holds_passwords,
};
use super::session::{SessionError, require_same_password, retry_at, session_is_live};
use super::stored::{millis, stored_time};
use super::write::{PreparedWrite, finish_write};
use crate::caller::SignedInAccount;
use crate::fresh_sign_in::{FreshCaller, Freshness, freshness};
use crate::inbound::InboundError;
use crate::problem::{
    AuthProblem, account_deleted, account_stopped, field_problem, idempotency_problem,
    internal_problem, not_found_problem,
};
use crate::rate_limit::{RateLimitError, reset_rate_limit};
use crate::repository::account::AccountRepository;
use crate::repository::session::SessionRepository;
use crate::{AuthState, messages};

const STEP_UP_ROUTE: &str = "/v1/namespaces/{namespace}/step-ups";

pub(crate) const STEP_UP_PASSWORD_MISMATCH: ErrorCode = ErrorCode {
    code: "step_up.password_mismatch",
    status: 422,
    title: "Password mismatch",
    exit_code: 2,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct StepUpInput {
    pub address: IpAddr,
    pub tenant_id: Uuid,
    pub request: Option<String>,
    pub goal: Option<String>,
    pub space: Option<String>,
    pub decision: String,
    pub proposal: Option<String>,
    pub hash: Option<String>,
    #[builder(default = None)]
    pub version: Option<i64>,
    #[builder(default = None)]
    pub edit_hash: Option<String>,
    pub password: Option<Secret<String>>,
    pub key: Option<IdempotencyKey>,
}

#[derive(Debug, Error)]
pub(crate) enum StepUpError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", self.message().english())]
    AccountStopped,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Inbound(#[from] InboundError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Too many tries")]
    Locked {
        retry_after: Duration,
        retry_at: ApiTime,
    },
    #[error("{}", self.message().english())]
    MissingKey,
    #[error("{}", self.message().english())]
    MissingPassword,
    #[error("Not found")]
    NotFound,
    #[error("{}", self.message().english())]
    PasswordMismatch,
    #[error(transparent)]
    Request(#[from] PersonRequestError),
}

impl StepUpError {
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::AccountStopped => CallerError::AccountStopped.message(),
            Self::Caller(error) => error.message(),
            Self::Idempotency(error) => error.message(),
            Self::Inbound(error) => error.message(),
            Self::MissingKey => message!(messages, "auth-validation-failed-idempotency-key"),
            Self::MissingPassword => message!(messages, "auth-validation-failed-password-required"),
            Self::PasswordMismatch => message!(messages, "step-up-password-mismatch"),
            Self::Request(error) => error.message(),
            Self::AccountDeleted
            | Self::Database(_)
            | Self::Internal(_)
            | Self::Locked { .. }
            | Self::NotFound => Message::default(),
        }
    }
}

impl From<SessionError> for StepUpError {
    fn from(error: SessionError) -> Self {
        match error {
            SessionError::AccountDeleted => Self::AccountDeleted,
            SessionError::AccountStopped => Self::AccountStopped,
            SessionError::Caller(error) => Self::Caller(error),
            SessionError::Database(error) => Self::Database(error),
            SessionError::Failed | SessionError::EmailUnconfirmed => Self::PasswordMismatch,
            SessionError::Idempotency(error) => Self::Idempotency(error),
            SessionError::Inbound(error) => Self::Inbound(error),
            SessionError::Internal(error) => Self::Internal(error),
            SessionError::Locked {
                retry_after,
                retry_at,
            } => Self::Locked {
                retry_after,
                retry_at,
            },
            SessionError::NotFound | SessionError::OnlyBrowser => Self::NotFound,
        }
    }
}

impl From<AccessError> for StepUpError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::AccountStopped => Self::AccountStopped,
            other => Self::Internal(other.into()),
        }
    }
}

impl From<StepUpError> for AuthProblem {
    fn from(error: StepUpError) -> Self {
        match error {
            StepUpError::AccountDeleted => account_deleted().into(),
            StepUpError::AccountStopped => account_stopped().into(),
            StepUpError::Caller(error) => error.into(),
            StepUpError::Idempotency(error) => idempotency_problem(error),
            StepUpError::Inbound(error) => error.into(),
            StepUpError::Locked {
                retry_after,
                retry_at,
            } => Self::locked(retry_after, retry_at),
            StepUpError::MissingKey => {
                field_problem("Idempotency-Key", "required", error.message()).into()
            }
            StepUpError::MissingPassword => {
                field_problem("password", "required", error.message()).into()
            }
            StepUpError::NotFound => not_found_problem().into(),
            StepUpError::PasswordMismatch => lorebay_problem::Problem::builder()
                .code(STEP_UP_PASSWORD_MISMATCH)
                .detail(error.message())
                .build()
                .into(),
            StepUpError::Request(error) => request_problem(error),
            StepUpError::Database(error) => internal_problem(&error, "step-up creation").into(),
            StepUpError::Internal(error) => {
                internal_problem(error.as_ref(), "step-up creation").into()
            }
        }
    }
}

fn request_problem(error: PersonRequestError) -> AuthProblem {
    match error {
        PersonRequestError::NotFound => not_found_problem().into(),
        PersonRequestError::AmbiguousKey => {
            field_problem("request", "ambiguous", error.message()).into()
        }
        PersonRequestError::InvalidProposal => {
            field_problem("proposal", "invalid", error.message()).into()
        }
        PersonRequestError::InvalidHash => field_problem("hash", "invalid", error.message()).into(),
        PersonRequestError::Validation { field, detail } => {
            field_problem(field, "invalid", detail).into()
        }
        PersonRequestError::BrowserOnly => lorebay_problem::Problem::builder()
            .code(lorebay_http::CALLER_BROWSER_ONLY)
            .detail(error.message())
            .build()
            .into(),
        PersonRequestError::Caller(error) => error.into(),
        PersonRequestError::Access(SpaceAccessError::NotFound) => not_found_problem().into(),
        PersonRequestError::Access(SpaceAccessError::Tenant(TenantError::NotFound)) => {
            not_found_problem().into()
        }
        PersonRequestError::Access(error) => error
            .problem()
            .map_or_else(|| internal_problem(&error, "step-up").into(), Into::into),
        PersonRequestError::ProposalChanged { .. }
        | PersonRequestError::GoalVersionChanged { .. } => error
            .problem()
            .map_or_else(|| internal_problem(&error, "step-up").into(), Into::into),
        other => internal_problem(&other, "step-up creation").into(),
    }
}

#[derive(Clone, Copy)]
struct CheckedPassword {
    id: Uuid,
    age: Option<PasswordAge>,
    verified_at: DateTime<Utc>,
}

#[derive(Clone, Copy)]
enum Proof<'a> {
    FreshSignIn(&'a KeyedWrite),
    LinkOrFreshSignIn(&'a KeyedWrite),
    LinkSignIn,
    Password(CheckedPassword),
    Session,
}

enum StepUpResult {
    Created(StepUp),
    Replay(Uuid),
}

enum PreparedStepUpCall {
    Proceed {
        request_id: Uuid,
        keyed: Option<KeyedWrite>,
    },
    Replay(StepUp),
}

pub(crate) async fn create_step_up(
    state: &AuthState,
    account: SignedInAccount,
    caller: &VerifiedCaller,
    input: StepUpInput,
) -> Result<StepUp, StepUpError> {
    validate_fields(&input)?;
    let lib_caller = caller.library_caller();
    let (request_id, keyed) =
        match prepare_step_up_call(state, account.account_id, &lib_caller, &input).await? {
            PreparedStepUpCall::Proceed { request_id, keyed } => (request_id, keyed),
            PreparedStepUpCall::Replay(step_up) => return Ok(step_up),
        };
    let password_check = match input.password.as_ref() {
        Some(password) => {
            Some(verify_password(state, account.account_id, input.address, password).await?)
        }
        None => None,
    };
    let proof = match password_check.as_ref() {
        Some((_, id, age)) => Proof::Password(CheckedPassword {
            id: *id,
            age: *age,
            verified_at: DateTime::from(state.clock.now()),
        }),
        None => passwordless_proof(state, account.account_id, keyed.as_ref()).await?,
    };
    let transaction = state.database.begin_write().await?;
    let outcome = write_step_up_in(
        state,
        &transaction,
        (account, &lib_caller, request_id),
        (&input, keyed.as_ref(), proof),
    )
    .await;
    let prepared = prepare_step_up_write(outcome);
    let settled = finish_write(&state.library, transaction, prepared, "step-up creation").await?;
    if let Some((address_key, _, _)) = password_check {
        reset_rate_limit(state.identity.rate_limits.as_ref(), &address_key)
            .await
            .map_err(|_| StepUpError::Internal(anyhow::anyhow!("rate limit reset failed")))?;
    }
    match settled {
        StepUpResult::Created(step_up) => Ok(step_up),
        StepUpResult::Replay(id) => read_step_up_by_id(&state.library, &lib_caller, id)
            .await?
            .ok_or(StepUpError::NotFound),
    }
}

async fn prepare_step_up_call(
    state: &AuthState,
    account_id: Uuid,
    lib_caller: &lorebay_core::Caller,
    input: &StepUpInput,
) -> Result<PreparedStepUpCall, StepUpError> {
    let resolved = if let Some(request) = input.request.as_deref() {
        Some(read_person_request_in_namespace(&state.library, lib_caller, request).await?)
    } else {
        None
    };
    let (request_id, eligible) = if let Some(request) = &resolved {
        (
            Uuid::parse_str(&request.details.id).map_err(anyhow::Error::from)?,
            true,
        )
    } else {
        lorebay_core::read_goal_step_up_target(
            &state.library,
            lib_caller,
            input.space.as_deref().ok_or(StepUpError::NotFound)?,
            input.goal.as_deref().ok_or(StepUpError::NotFound)?,
        )
        .await?
    };
    let target = step_up_target(input)?;
    let keyed = input
        .key
        .map(|key| keyed_step_up(state, account_id, (input, request_id, target), key))
        .transpose()?;
    if let Some(keyed) = keyed.as_ref()
        && let Some(outcome) = find_outcome(state.database.connection(), keyed).await?
    {
        let step_up =
            read_step_up_by_id(&state.library, lib_caller, recorded_step_up_id(&outcome)?)
                .await?
                .ok_or(StepUpError::NotFound)?;
        return Ok(PreparedStepUpCall::Replay(step_up));
    }
    if !eligible {
        return Err(StepUpError::NotFound);
    }
    if let Some(resolved) = &resolved {
        check_step_up_target(state.library.settings(), resolved, target)?;
    }
    Ok(PreparedStepUpCall::Proceed { request_id, keyed })
}

fn prepare_step_up_write(
    outcome: Result<PreparedWrite<StepUpResult>, StepUpWriteExit>,
) -> Result<PreparedWrite<StepUpResult>, StepUpError> {
    match outcome {
        Ok(prepared) => Ok(prepared),
        Err(StepUpWriteExit::Replay(id)) => Ok(PreparedWrite::empty(StepUpResult::Replay(id))),
        Err(StepUpWriteExit::Error(error)) => Err(error),
    }
}

enum StepUpWriteExit {
    Error(StepUpError),
    Replay(Uuid),
}

impl From<DbErr> for StepUpWriteExit {
    fn from(error: DbErr) -> Self {
        Self::Error(error.into())
    }
}

impl From<IdempotencyError> for StepUpWriteExit {
    fn from(error: IdempotencyError) -> Self {
        Self::Error(error.into())
    }
}

impl From<PersonRequestError> for StepUpWriteExit {
    fn from(error: PersonRequestError) -> Self {
        Self::Error(error.into())
    }
}

impl From<anyhow::Error> for StepUpWriteExit {
    fn from(error: anyhow::Error) -> Self {
        Self::Error(error.into())
    }
}

impl From<StepUpError> for StepUpWriteExit {
    fn from(error: StepUpError) -> Self {
        Self::Error(error)
    }
}

async fn write_step_up_in(
    state: &AuthState,
    transaction: &sea_orm::DatabaseTransaction,
    (account, lib_caller, request_id): (SignedInAccount, &lorebay_core::Caller, Uuid),
    (input, keyed, proof): (&StepUpInput, Option<&KeyedWrite>, Proof<'_>),
) -> Result<PreparedWrite<StepUpResult>, StepUpWriteExit> {
    let run = claim_step_up_write(transaction, keyed).await?;
    hold_proof(state, transaction, account.account_id, proof).await?;
    let write_outcome = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            create_core_step_up_with_check(
                write,
                lib_caller,
                CreateStepUpInput::builder()
                    .request_id(input.request.as_ref().map(|_| request_id))
                    .goal_id(input.goal.as_ref().map(|_| request_id))
                    .target(step_up_target(input)?)
                    .build(),
                async |tx| check_proof(state, tx, &account, proof, &input.decision).await,
            )
            .await
        })
        .await?;
    match proof {
        Proof::LinkSignIn => {
            let link_token = &write_outcome.value.link_token;
            consume_request_link(state, transaction, account.session_id, link_token).await?;
        }
        Proof::LinkOrFreshSignIn(keyed) => {
            let link_token = &write_outcome.value.link_token;
            if !try_clear_request_link(state, transaction, account.session_id, link_token).await? {
                require_fresh_sign_in(
                    state,
                    transaction,
                    &FreshCaller::from(&account),
                    keyed,
                    &input.decision,
                )
                .await?;
            }
        }
        Proof::FreshSignIn(_) | Proof::Password(_) | Proof::Session => {}
    }
    if let Some(run) = run {
        let id = Uuid::parse_str(&write_outcome.value.step_up.id).map_err(anyhow::Error::from)?;
        let outcome = RecordedOutcome::builder()
            .status(201_u16)
            .result_ids(vec![id])
            .build();
        run.record(transaction, &outcome).await?;
    }
    let step_up = write_outcome.value.step_up.clone();
    Ok(PreparedWrite::from(write_outcome).with_value(StepUpResult::Created(step_up)))
}

/// Takes the lock a proof needs before Core's write locks the tenant.
async fn hold_proof(
    state: &AuthState,
    transaction: &sea_orm::DatabaseTransaction,
    account_id: Uuid,
    proof: Proof<'_>,
) -> Result<(), StepUpError> {
    if let Proof::Password(checked) = proof
        && holds_passwords(state)
    {
        return require_same_password(state, transaction, checked.id, checked.age)
            .await
            .map_err(StepUpError::from);
    }
    AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_key_share(account_id)
        .await?;
    Ok(())
}

async fn check_proof(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account: &SignedInAccount,
    proof: Proof<'_>,
    decision: &str,
) -> Result<(), StepUpError> {
    let caller = FreshCaller::from(account);
    match proof {
        Proof::FreshSignIn(keyed) => {
            require_fresh_sign_in(state, transaction, &caller, keyed, decision).await
        }
        Proof::Session => {
            if caller
                .browser_session_is_fresh(state.fresh_parts(), transaction, true)
                .await?
            {
                Ok(())
            } else {
                Err(StepUpError::MissingPassword)
            }
        }
        Proof::LinkSignIn | Proof::LinkOrFreshSignIn(_) | Proof::Password(_) => {
            let Some(row) = caller.browser_session(transaction, true).await? else {
                return Err(StepUpError::Caller(CallerError::SessionEnded));
            };
            let now = DateTime::<Utc>::from(state.clock.now());
            if !session_is_live(&row, now.timestamp_millis(), state.settings.browser_idle)? {
                return Err(StepUpError::Caller(CallerError::SessionEnded));
            }
            if let Proof::Password(checked) = proof {
                SessionRepository::builder()
                    .connection(transaction)
                    .build()
                    .record_password_proof(row.id, checked.verified_at.fixed_offset())
                    .await?;
            }
            Ok(())
        }
    }
}

async fn require_fresh_sign_in(
    state: &AuthState,
    transaction: &sea_orm::DatabaseTransaction,
    caller: &FreshCaller,
    keyed: &KeyedWrite,
    decision: &str,
) -> Result<(), StepUpError> {
    let ask = FreshAsk {
        need: FreshNeed::Write(keyed),
        action: FreshAction {
            operation: "create_step_up",
            step: if decision == "confirm" {
                "step.confirm_goal_achieved"
            } else {
                "step.approve_rule_change"
            },
            target: "",
        },
    };
    match freshness(state.fresh_parts(), transaction, caller, ask, true).await? {
        Freshness::Fresh => Ok(()),
        Freshness::Stale(error) => Err(StepUpError::Caller(error)),
    }
}

async fn claim_step_up_write(
    transaction: &sea_orm::DatabaseTransaction,
    keyed: Option<&KeyedWrite>,
) -> Result<Option<lorebay_http::FreshRun>, StepUpWriteExit> {
    let Some(keyed) = keyed else {
        return Ok(None);
    };
    match claim_write(transaction, keyed).await? {
        Claim::Fresh(run) => Ok(Some(run)),
        Claim::Recorded(outcome) => Err(StepUpWriteExit::Replay(recorded_step_up_id(&outcome)?)),
    }
}

fn recorded_step_up_id(outcome: &RecordedOutcome) -> Result<Uuid, StepUpError> {
    outcome
        .result_ids
        .first()
        .copied()
        .ok_or_else(|| StepUpError::Internal(anyhow::anyhow!("Recorded step-up has no ID")))
}

async fn try_clear_request_link(
    state: &AuthState,
    transaction: &sea_orm::DatabaseTransaction,
    session_id: Uuid,
    link_token: &str,
) -> Result<bool, StepUpError> {
    let now_ms = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let cutoff = stored_time(now_ms - millis(state.settings.step))?;
    Ok(SessionRepository::builder()
        .connection(transaction)
        .build()
        .clear_request_link(session_id, link_token, cutoff)
        .await?)
}

async fn consume_request_link(
    state: &AuthState,
    transaction: &sea_orm::DatabaseTransaction,
    session_id: Uuid,
    link_token: &str,
) -> Result<(), StepUpWriteExit> {
    if !try_clear_request_link(state, transaction, session_id, link_token).await? {
        return Err(StepUpWriteExit::Error(StepUpError::MissingPassword));
    }
    Ok(())
}

fn validate_fields(input: &StepUpInput) -> Result<(), StepUpError> {
    step_up_target(input).map(|_| ())
}

fn step_up_target(input: &StepUpInput) -> Result<StepUpTarget<'_>, StepUpError> {
    if let Some(version) = input.version {
        return goal_change_target(input, version);
    }
    if input.edit_hash.is_some() {
        return Err(PersonRequestError::Validation {
            field: "edit_hash",
            detail: message!(messages, "auth-validation-failed-step-up-goal-field"),
        }
        .into());
    }
    match input.decision.as_str() {
        "confirm" => {
            for (field, value) in [("proposal", &input.proposal), ("hash", &input.hash)] {
                if value.is_some() {
                    return Err(PersonRequestError::Validation {
                        field,
                        detail: message!(messages, "auth-validation-failed-step-up-goal-field"),
                    }
                    .into());
                }
            }
            return Ok(StepUpTarget::Goal);
        }
        lorebay_core::STEP_UP_APPROVE_DECISION => {}
        _ => {
            return Err(PersonRequestError::Validation {
                field: "decision",
                detail: message!(messages, "auth-validation-failed-step-up-decision"),
            }
            .into());
        }
    }
    if input.proposal.is_none() && input.hash.is_none() {
        return Ok(StepUpTarget::Approval);
    }
    let proposal = input
        .proposal
        .as_deref()
        .ok_or(PersonRequestError::InvalidProposal)?;
    let proposal = Uuid::parse_str(proposal).map_err(|_| PersonRequestError::InvalidProposal)?;
    let hash = input
        .hash
        .as_deref()
        .ok_or(PersonRequestError::InvalidHash)?;
    validate_proposal_hash(hash)?;
    Ok(StepUpTarget::Proposal { proposal, hash })
}

async fn passwordless_proof<'a>(
    state: &AuthState,
    account_id: Uuid,
    keyed: Option<&'a KeyedWrite>,
) -> Result<Proof<'a>, StepUpError> {
    // Read outside the write transaction: a hosted account store asks its platform.
    let ways = state
        .identity
        .account_store
        .ways_to_sign_in(&account_id.to_string())
        .await
        .map_err(anyhow::Error::from)?;
    if ways.password.is_some() {
        return Ok(if state.settings.fresh_sign_in_for.is_zero() {
            Proof::LinkSignIn
        } else {
            Proof::Session
        });
    }
    let proof = if state.settings.fresh_sign_in_for.is_zero() {
        Proof::LinkOrFreshSignIn
    } else {
        Proof::FreshSignIn
    };
    keyed.map(proof).ok_or(StepUpError::MissingKey)
}

async fn verify_password(
    state: &AuthState,
    account_id: Uuid,
    address: IpAddr,
    password: &Secret<String>,
) -> Result<(LimiterKey, Uuid, Option<super::person_sign_in::PasswordAge>), StepUpError> {
    let read_tx = begin_read(state.database.connection()).await?;
    let account_row = AccountRepository::builder()
        .connection(&read_tx)
        .build()
        .by_id(account_id)
        .await?
        .ok_or(StepUpError::NotFound)?;
    refuse_inactive_account(&read_tx, account_row.id)
        .await
        .map_err(StepUpError::from)?;
    let username = read_personal_slug(&read_tx, account_row.namespace_tenant_id).await?;
    read_tx.commit().await?;

    let (address_key, checked_id, age) =
        check_password_attempt(state, address, &username, password)
            .await
            .map_err(|error| map_step_up_attempt_error(state, error))?;
    if checked_id != account_id {
        return Err(StepUpError::PasswordMismatch);
    }
    Ok((address_key, checked_id, age))
}

fn map_step_up_attempt_error(state: &AuthState, error: PasswordAttemptError) -> StepUpError {
    match error {
        PasswordAttemptError::CheckedRateLimit(error) => match error {
            RateLimitError::Exceeded { retry_after } => {
                match retry_at(state.clock.as_ref(), retry_after) {
                    Ok(retry_at) => StepUpError::Locked {
                        retry_after,
                        retry_at,
                    },
                    Err(error) => StepUpError::Internal(error),
                }
            }
            RateLimitError::Unavailable(error) => StepUpError::Internal(error),
        },
        PasswordAttemptError::HitRateLimit(error) => match error {
            RateLimitError::Unavailable(error) => StepUpError::Internal(error),
            RateLimitError::Exceeded { .. } => {
                StepUpError::Internal(anyhow::anyhow!("rate limit check failed"))
            }
        },
        PasswordAttemptError::Internal(error) => error
            .downcast::<InboundError>()
            .map_or_else(StepUpError::Internal, StepUpError::Inbound),
        PasswordAttemptError::WrongCredentials => StepUpError::PasswordMismatch,
    }
}

fn keyed_step_up(
    state: &AuthState,
    account_id: Uuid,
    (input, request_id, target): (&StepUpInput, Uuid, StepUpTarget<'_>),
    key: IdempotencyKey,
) -> Result<KeyedWrite, StepUpError> {
    let object_ids = match target {
        StepUpTarget::Approval | StepUpTarget::Goal | StepUpTarget::GoalChange { .. } => {
            vec![request_id]
        }
        StepUpTarget::Proposal { proposal, .. } => vec![request_id, proposal],
    };
    let call = RouteCall::builder()
        .method(Method::POST.as_str())
        .route(STEP_UP_ROUTE)
        .tenant_id(Some(input.tenant_id))
        .object_ids(object_ids)
        .build();
    // Without a password the body holds no secret, so the key binds the version read.
    let digest = if input.password.is_none()
        || matches!(
            target,
            StepUpTarget::Approval | StepUpTarget::Goal | StepUpTarget::GoalChange { .. }
        ) {
        let mut body = json!({"decision": &input.decision, "hash": &input.hash});
        if input.goal.is_some() {
            body["goal"] = json!(true);
        }
        if let StepUpTarget::GoalChange { version, edit_hash } = target {
            body["edit_hash"] = json!(edit_hash);
            body["version"] = json!(version);
        }
        RequestDigest::of(&call, &body)
    } else {
        RequestDigest::route_only(&call)
    }
    .map_err(anyhow::Error::from)?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(account_id))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(state.clock.now())
        .build())
}

fn goal_change_target(input: &StepUpInput, version: i64) -> Result<StepUpTarget<'_>, StepUpError> {
    if input.decision != "approve"
        || input.proposal.is_some()
        || input.hash.is_some()
        || version < 1
    {
        return Err(PersonRequestError::Validation {
            field: "version",
            detail: message!(messages, "auth-validation-failed-step-up-goal-field"),
        }
        .into());
    }
    if let Some(hash) = &input.edit_hash {
        validate_proposal_hash(hash).map_err(|error| PersonRequestError::Validation {
            field: "edit_hash",
            detail: error.message(),
        })?;
    }
    Ok(StepUpTarget::GoalChange {
        version,
        edit_hash: input.edit_hash.as_deref(),
    })
}
