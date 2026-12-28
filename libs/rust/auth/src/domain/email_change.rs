use std::time::{Duration, SystemTime};

use chrono::{DateTime, FixedOffset};
use lorebay_core::{AccountCall, CallerError, WriteOperation};
use lorebay_http::{
    ApiTime, Claim, IdempotencyError, IdempotencyKey, KeyedWrite, RecordedOutcome, claim_write,
    find_outcome,
};
use lorebay_types::{Secret, unix_millis};
use sea_orm::ActiveValue::{Set, Unchanged};
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account::account_scoped_record;
use super::primary_key;
use super::profile::{ProfileError, lock_profile_account};
use super::stored::stored_time;
use super::write::{PreparedWrite, finish_write, rollback};
use crate::AuthState;
use crate::account_store::{AccountChangeError, EmailChange, EmailChangeReason};
use crate::entity::{account, account_email_change};
use crate::repository::account::AccountRepository;
use crate::repository::account_email_change::AccountEmailChangeRepository;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct EmailChangeInput {
    pub account_id: Uuid,
    pub session_id: Option<Uuid>,
    pub credential: Option<Secret<String>>,
    pub address: String,
    pub key: IdempotencyKey,
    pub keyed: Option<KeyedWrite>,
    pub call: AccountCall,
}

/// The one change an account store can have in flight for an account.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct HostedClaim {
    pub id: Uuid,
    pub expires_at: DateTime<FixedOffset>,
}

#[derive(Debug, Error)]
pub(crate) enum EmailChangeError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", CallerError::AccountStopped)]
    AccountStopped,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error("email change rate limit exceeded")]
    Locked {
        retry_after: Duration,
        retry_at: ApiTime,
    },
    #[error("account not found")]
    NotFound,
    #[error(transparent)]
    Store(AccountChangeError),
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
}

impl From<DbErr> for EmailChangeError {
    fn from(error: DbErr) -> Self {
        Self::Unavailable(error.into())
    }
}

impl From<ProfileError> for EmailChangeError {
    fn from(error: ProfileError) -> Self {
        match error {
            ProfileError::AccountDeleted => Self::AccountDeleted,
            ProfileError::AccountStopped => Self::AccountStopped,
            ProfileError::Caller(error) => Self::Caller(error),
            ProfileError::Idempotency(error) => Self::Idempotency(error),
            ProfileError::NotFound => Self::NotFound,
            other => Self::Unavailable(other.into()),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ActiveClaim {
    claim_id: Uuid,
    started_at: DateTime<FixedOffset>,
}

enum SettledWrite<T> {
    Committed(T),
    Replayed(Option<Uuid>),
}

enum WriteDecision<T> {
    ClaimLost,
    Commit(PreparedWrite<T>),
    Replayed(Option<Uuid>),
}

pub(crate) async fn request_email_change(
    state: &AuthState,
    input: EmailChangeInput,
) -> Result<Option<Uuid>, EmailChangeError> {
    if state.identity.database_accounts.is_some() {
        return super::local_email_change::request(state, &input).await;
    }
    let claim = match acquire_email_change(state, &input).await? {
        SettledWrite::Committed(claim) => claim,
        SettledWrite::Replayed(pending_id) => return Ok(pending_id),
    };
    let task_state = state.clone();
    let store_timeout = state.settings.quick_request_timeout;
    // Spawn so a dropped HTTP request does not cancel an in-flight store call or its claim cleanup.
    let task = tokio::spawn(async move {
        let account = input.account_id.to_string();
        let session = input.session_id.map(|id| id.to_string());
        let call = task_state.identity.account_store.change_email(
            input.credential.as_ref(),
            &account,
            &input.address,
            session.as_deref(),
            input.key,
            EmailChangeReason::Profile,
        );
        let outcome = match timeout(store_timeout, call).await {
            Ok(result) => result,
            Err(_) => Err(AccountChangeError::Unsettled),
        };
        match outcome {
            Ok(email_change) => finish_success(&task_state, &input, claim, email_change).await,
            Err(error) => finish_failure(&task_state, &input, claim, error).await,
        }
    });
    match task.await {
        Ok(result) => result,
        Err(_) => Err(EmailChangeError::Idempotency(IdempotencyError::InProgress)),
    }
}

pub(crate) async fn set_claim(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    claim: Option<HostedClaim>,
) -> Result<(), DbErr> {
    AccountRepository::builder()
        .connection(transaction)
        .build()
        .update(account::ActiveModel {
            id: Unchanged(account_id),
            hosted_change_claim_id: Set(claim.map(|claim| claim.id)),
            hosted_change_claim_expires_at: Set(claim.map(|claim| claim.expires_at)),
            ..Default::default()
        })
        .await?;
    Ok(())
}

/// Whether an email or a password change is in flight at the account store.
pub(crate) fn has_change_in_flight(account: &account::Model, now: DateTime<FixedOffset>) -> bool {
    account
        .hosted_change_claim_expires_at
        .is_some_and(|expires_at| expires_at > now)
}

pub(crate) fn has_live_claim(
    account: &account::Model,
    claim_id: Uuid,
    now: SystemTime,
) -> anyhow::Result<bool> {
    let now = stored_time(unix_millis(now)?)?;
    Ok(account.hosted_change_claim_id == Some(claim_id)
        && account
            .hosted_change_claim_expires_at
            .is_some_and(|expires_at| expires_at > now))
}

pub(super) async fn store_pending_change(
    transaction: &DatabaseTransaction,
    input: &EmailChangeInput,
    (started_at, lifetime): (DateTime<FixedOffset>, Duration),
    addresses: &[String],
) -> Result<Uuid, EmailChangeError> {
    let pending_id = primary_key();
    let expires_at = started_at + lifetime;
    let addresses = serde_json::to_value(addresses).map_err(anyhow::Error::from)?;
    AccountEmailChangeRepository::builder()
        .connection(transaction)
        .build()
        .replace(account_email_change::Model {
            id: pending_id,
            account_id: input.account_id,
            new_address: input.address.clone(),
            addresses,
            started_at,
            expires_at,
        })
        .await?;
    Ok(pending_id)
}

async fn acquire_email_change(
    state: &AuthState,
    input: &EmailChangeInput,
) -> Result<SettledWrite<ActiveClaim>, EmailChangeError> {
    let transaction = state.database.begin_write().await?;
    let decision = acquire_in_tx(state, &transaction, input).await;
    settle_write(
        state,
        transaction,
        input.keyed.as_ref(),
        "email change acquire",
        decision,
    )
    .await
}

async fn acquire_in_tx(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &EmailChangeInput,
) -> Result<WriteDecision<ActiveClaim>, EmailChangeError> {
    state
        .library
        .allow_account_call(transaction, &input.call)
        .await??;
    let account = lock_profile_account(state, transaction, input.account_id, None).await?;
    if let Some(keyed) = &input.keyed
        && let Some(outcome) = find_outcome(transaction, keyed).await?
    {
        return Ok(WriteDecision::Replayed(pending_id_from_outcome(&outcome)?));
    }
    let now_millis = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let now = stored_time(now_millis)?;
    if has_change_in_flight(&account, now) {
        return Err(EmailChangeError::Idempotency(IdempotencyError::InProgress));
    }
    state
        .library
        .allow_account_write(transaction, input.account_id, WriteOperation::ChangeProfile)
        .await??;
    let claim = HostedClaim::builder()
        .id(primary_key())
        .expires_at(stored_time(
            now_millis + state.settings.change_claim_millis(),
        )?)
        .build();
    set_claim(transaction, input.account_id, Some(claim)).await?;
    Ok(WriteDecision::Commit(PreparedWrite::empty(ActiveClaim {
        claim_id: claim.id,
        started_at: now,
    })))
}

async fn finish_success(
    state: &AuthState,
    input: &EmailChangeInput,
    claim: ActiveClaim,
    email_change: EmailChange,
) -> Result<Option<Uuid>, EmailChangeError> {
    let transaction = state.database.begin_write().await?;
    let decision = finish_success_in_tx(state, &transaction, input, claim, email_change).await;
    match settle_write(
        state,
        transaction,
        input.keyed.as_ref(),
        "email change finish",
        decision,
    )
    .await?
    {
        SettledWrite::Committed(pending_id) | SettledWrite::Replayed(pending_id) => Ok(pending_id),
    }
}

async fn finish_success_in_tx(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &EmailChangeInput,
    claim: ActiveClaim,
    email_change: EmailChange,
) -> Result<WriteDecision<Option<Uuid>>, EmailChangeError> {
    // Claim the idempotency key before locking the account to preserve lock order.
    let run = match &input.keyed {
        Some(keyed) => match claim_write(transaction, keyed).await? {
            Claim::Fresh(run) => Some(run),
            Claim::Recorded(outcome) => {
                return Ok(WriteDecision::Replayed(pending_id_from_outcome(&outcome)?));
            }
        },
        None => None,
    };
    let account = lock_profile_account(state, transaction, input.account_id, None).await?;
    if !has_live_claim(&account, claim.claim_id, state.clock.now())? {
        return Ok(WriteDecision::ClaimLost);
    }
    let already_confirmed = account.email_verified_at.is_some_and(|verified_at| {
        claim.started_at < verified_at || account.email.as_deref() == Some(input.address.as_str())
    });
    let pending_id = if email_change.addresses.is_empty() || already_confirmed {
        None
    } else {
        let timing = (claim.started_at, state.settings.links.email_change);
        Some(store_pending_change(transaction, input, timing, &email_change.addresses).await?)
    };
    if let Some(run) = run {
        run.record(
            transaction,
            &RecordedOutcome {
                status: 200_u16,
                result_ids: pending_id.into_iter().collect(),
                erasure_entry_id: None,
            },
        )
        .await?;
    }
    set_claim(transaction, input.account_id, None).await?;
    let record = account_scoped_record(
        WriteOperation::ChangeProfile,
        input.account_id,
        "account",
        input.account_id,
    );
    Ok(WriteDecision::Commit(PreparedWrite::records(
        pending_id,
        vec![record],
    )))
}

async fn finish_failure(
    state: &AuthState,
    input: &EmailChangeInput,
    claim: ActiveClaim,
    store_error: AccountChangeError,
) -> Result<Option<Uuid>, EmailChangeError> {
    let transaction = state.database.begin_write().await?;
    let decision = async {
        let account = lock_profile_account(state, &transaction, input.account_id, None).await?;
        if !has_live_claim(&account, claim.claim_id, state.clock.now())? {
            return Ok(WriteDecision::ClaimLost);
        }
        set_claim(&transaction, input.account_id, None).await?;
        Ok(WriteDecision::Commit(PreparedWrite::empty(())))
    }
    .await;
    match settle_write(
        state,
        transaction,
        input.keyed.as_ref(),
        "email change clear claim",
        decision,
    )
    .await?
    {
        SettledWrite::Committed(()) => Err(EmailChangeError::Store(store_error)),
        SettledWrite::Replayed(pending_id) => Ok(pending_id),
    }
}

async fn settle_write<T>(
    state: &AuthState,
    transaction: DatabaseTransaction,
    keyed: Option<&KeyedWrite>,
    operation: &str,
    decision: Result<WriteDecision<T>, EmailChangeError>,
) -> Result<SettledWrite<T>, EmailChangeError> {
    match decision {
        Ok(WriteDecision::Commit(prepared)) => {
            finish_write(&state.library, transaction, Ok(prepared), operation)
                .await
                .map(SettledWrite::Committed)
        }
        Ok(WriteDecision::Replayed(pending_id)) => {
            rollback(transaction, operation).await;
            Ok(SettledWrite::Replayed(pending_id))
        }
        Ok(WriteDecision::ClaimLost) => {
            rollback(transaction, operation).await;
            replay_or_in_progress(state, keyed)
                .await
                .map(SettledWrite::Replayed)
        }
        Err(error) => {
            rollback(transaction, operation).await;
            Err(error)
        }
    }
}

async fn replay_or_in_progress(
    state: &AuthState,
    keyed: Option<&KeyedWrite>,
) -> Result<Option<Uuid>, EmailChangeError> {
    if let Some(keyed) = keyed
        && let Some(outcome) = find_outcome(state.database.connection(), keyed).await?
    {
        return pending_id_from_outcome(&outcome);
    }
    Err(EmailChangeError::Idempotency(IdempotencyError::InProgress))
}

fn pending_id_from_outcome(outcome: &RecordedOutcome) -> Result<Option<Uuid>, EmailChangeError> {
    if outcome.status != 200 {
        return Err(
            anyhow::anyhow!("unexpected email change outcome status {}", outcome.status).into(),
        );
    }
    Ok(outcome.result_ids.first().copied())
}
