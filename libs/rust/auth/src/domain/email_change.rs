use std::time::{Duration, SystemTime};

use chrono::{DateTime, FixedOffset};
use lorebay_core::{AccountCall, CallerError, WriteOperation};
use lorebay_http::{
    Claim, IdempotencyError, IdempotencyKey, KeyedWrite, RecordedOutcome, claim_write,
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
use super::stored::{DAY_MILLIS, stored_time};
use super::write::{PreparedWrite, finish_write};
use crate::account_store::{AccountChangeError, EmailChange, EmailChangeReason};
use crate::entity::{account, account_email_change};
use crate::repository::account::AccountRepository;
use crate::repository::account_email_change::AccountEmailChangeRepository;
use crate::AuthState;

const CLAIM_TTL_MILLIS: i64 = 30_000;
const PENDING_TTL_MILLIS: i64 = 24 * DAY_MILLIS;
const STORE_TIMEOUT: Duration = Duration::from_secs(10);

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

#[derive(Debug, Error)]
pub(crate) enum EmailChangeError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("That address can't be used. Try another one.")]
    EmailUnavailable,
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error("account not found")]
    NotFound,
    #[error("Sign in with your identity provider before changing this.")]
    ProviderSignInRequired,
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
    #[error("This account store does not offer this change.")]
    Unsupported,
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
            ProfileError::Caller(error) => Self::Caller(error),
            ProfileError::Idempotency(error) => Self::Idempotency(error),
            ProfileError::NotFound => Self::NotFound,
            other => Self::Unavailable(other.into()),
        }
    }
}

impl From<AccountChangeError> for EmailChangeError {
    fn from(error: AccountChangeError) -> Self {
        match error {
            AccountChangeError::AccountDeleted => Self::AccountDeleted,
            AccountChangeError::EmailUnavailable => Self::EmailUnavailable,
            AccountChangeError::KeyExpired => Self::Idempotency(IdempotencyError::KeyExpired),
            AccountChangeError::KeyReused => Self::Idempotency(IdempotencyError::KeyReused),
            AccountChangeError::NotFound => Self::NotFound,
            AccountChangeError::PasswordRule { .. }
            | AccountChangeError::PasswordUnchanged
            | AccountChangeError::PlatformFailure => {
                Self::Unavailable(AccountChangeError::PlatformFailure.into())
            }
            AccountChangeError::ProviderSignInRequired => Self::ProviderSignInRequired,
            AccountChangeError::Unsettled => Self::Idempotency(IdempotencyError::InProgress),
            AccountChangeError::Unsupported => Self::Unsupported,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ActiveClaim {
    claim_id: Uuid,
    started_at: DateTime<FixedOffset>,
    started_at_millis: i64,
}

enum AcquireDecision {
    Claimed(ActiveClaim),
    Replayed(Option<Uuid>),
}

enum FinishSuccessDecision {
    ClaimLost,
    Commit(PreparedWrite<Option<Uuid>>),
    Replayed(Option<Uuid>),
}

enum FinishFailureDecision {
    ClaimLost,
    Cleared,
}

pub(crate) async fn request_email_change(
    state: &AuthState,
    input: EmailChangeInput,
) -> Result<Option<Uuid>, EmailChangeError> {
    let claim = match acquire_email_change(state, &input).await? {
        AcquireDecision::Claimed(claim) => claim,
        AcquireDecision::Replayed(pending_id) => return Ok(pending_id),
    };
    let task_state = state.clone();
    // Spawn so a dropped HTTP request does not cancel an in-flight store call or its claim cleanup.
    let task = tokio::spawn(async move {
        let outcome = call_store(&task_state, &input).await;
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

async fn acquire_email_change(
    state: &AuthState,
    input: &EmailChangeInput,
) -> Result<AcquireDecision, EmailChangeError> {
    let transaction = state.database.begin_write().await?;
    let decision = acquire_in_tx(state, &transaction, input).await;
    match decision {
        Ok(AcquireDecision::Replayed(pending_id)) => {
            rollback(transaction, "email change acquire replay").await;
            Ok(AcquireDecision::Replayed(pending_id))
        }
        Ok(AcquireDecision::Claimed(claim)) => {
            finish_write(
                &state.library,
                transaction,
                Ok(PreparedWrite::empty(AcquireDecision::Claimed(claim))),
                "email change acquire",
            )
            .await
        }
        Err(error) => {
            finish_write(
                &state.library,
                transaction,
                Err::<PreparedWrite<AcquireDecision>, _>(error),
                "email change acquire",
            )
            .await
        }
    }
}

async fn acquire_in_tx(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &EmailChangeInput,
) -> Result<AcquireDecision, EmailChangeError> {
    state
        .library
        .allow_account_call(transaction, &input.call)
        .await??;
    let account = lock_profile_account(state, transaction, input.account_id, None).await?;
    if let Some(keyed) = &input.keyed
        && let Some(outcome) = find_outcome(transaction, keyed).await?
    {
        return Ok(AcquireDecision::Replayed(pending_id_from_outcome(&outcome)?));
    }
    let now_millis = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let now = stored_time(now_millis)?;
    if account
        .hosted_change_claim_expires_at
        .is_some_and(|expires_at| expires_at > now)
    {
        return Err(EmailChangeError::Idempotency(IdempotencyError::InProgress));
    }
    state
        .library
        .allow_account_write(transaction, input.account_id, WriteOperation::ChangeProfile)
        .await??;
    let claim_id = primary_key();
    let claim_expires_at = stored_time(now_millis + CLAIM_TTL_MILLIS)?;
    set_claim(transaction, input.account_id, Some((claim_id, claim_expires_at))).await?;
    Ok(AcquireDecision::Claimed(ActiveClaim {
        claim_id,
        started_at: now,
        started_at_millis: now_millis,
    }))
}

async fn call_store(
    state: &AuthState,
    input: &EmailChangeInput,
) -> Result<EmailChange, AccountChangeError> {
    let account = input.account_id.to_string();
    let session = input.session_id.map(|id| id.to_string());
    let call = state.identity.account_store.change_email(
        input.credential.as_ref(),
        &account,
        &input.address,
        session.as_deref(),
        input.key,
        EmailChangeReason::Profile,
    );
    match timeout(STORE_TIMEOUT, call).await {
        Ok(result) => result,
        Err(_) => Err(AccountChangeError::Unsettled),
    }
}

async fn finish_success(
    state: &AuthState,
    input: &EmailChangeInput,
    claim: ActiveClaim,
    email_change: EmailChange,
) -> Result<Option<Uuid>, EmailChangeError> {
    let transaction = state.database.begin_write().await?;
    let decision = finish_success_in_tx(state, &transaction, input, claim, email_change).await;
    match decision {
        Ok(FinishSuccessDecision::Commit(prepared)) => {
            finish_write(
                &state.library,
                transaction,
                Ok(prepared),
                "email change finish",
            )
            .await
        }
        Ok(FinishSuccessDecision::Replayed(pending_id)) => {
            rollback(transaction, "email change finish replay").await;
            Ok(pending_id)
        }
        Ok(FinishSuccessDecision::ClaimLost) => {
            rollback(transaction, "email change finish claim lost").await;
            replay_or_in_progress(state, input.keyed.as_ref()).await
        }
        Err(error) => {
            finish_write(
                &state.library,
                transaction,
                Err::<PreparedWrite<Option<Uuid>>, _>(error),
                "email change finish",
            )
            .await
        }
    }
}

async fn finish_success_in_tx(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &EmailChangeInput,
    claim: ActiveClaim,
    email_change: EmailChange,
) -> Result<FinishSuccessDecision, EmailChangeError> {
    // Claim the idempotency key before locking the account to preserve lock order.
    let run = match &input.keyed {
        Some(keyed) => match claim_write(transaction, keyed).await? {
            Claim::Fresh(run) => Some(run),
            Claim::Recorded(outcome) => {
                return Ok(FinishSuccessDecision::Replayed(pending_id_from_outcome(
                    &outcome,
                )?));
            }
        },
        None => None,
    };
    let account = lock_profile_account(state, transaction, input.account_id, None).await?;
    if !has_live_claim(&account, claim.claim_id, state.clock.now())? {
        return Ok(FinishSuccessDecision::ClaimLost);
    }
    let started_before_verified = account
        .email_verified_at
        .is_some_and(|verified_at| claim.started_at < verified_at);
    let pending_id = if email_change.addresses.is_empty() || started_before_verified {
        None
    } else {
        Some(store_pending_change(transaction, input, claim, &email_change.addresses).await?)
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
    Ok(FinishSuccessDecision::Commit(PreparedWrite::records(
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
    let decision = finish_failure_in_tx(state, &transaction, input.account_id, claim).await;
    match decision {
        Ok(FinishFailureDecision::Cleared) => {
            finish_write::<_, EmailChangeError>(
                &state.library,
                transaction,
                Ok(PreparedWrite::empty(())),
                "email change clear claim",
            )
            .await?;
            Err(EmailChangeError::from(store_error))
        }
        Ok(FinishFailureDecision::ClaimLost) => {
            rollback(transaction, "email change failure claim lost").await;
            replay_or_in_progress(state, input.keyed.as_ref()).await
        }
        Err(error) => {
            finish_write(
                &state.library,
                transaction,
                Err::<PreparedWrite<()>, _>(error),
                "email change clear claim",
            )
            .await?;
            Err(EmailChangeError::from(store_error))
        }
    }
}

async fn finish_failure_in_tx(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    claim: ActiveClaim,
) -> Result<FinishFailureDecision, EmailChangeError> {
    let account = lock_profile_account(state, transaction, account_id, None).await?;
    if !has_live_claim(&account, claim.claim_id, state.clock.now())? {
        return Ok(FinishFailureDecision::ClaimLost);
    }
    set_claim(transaction, account_id, None).await?;
    Ok(FinishFailureDecision::Cleared)
}

async fn store_pending_change(
    transaction: &DatabaseTransaction,
    input: &EmailChangeInput,
    claim: ActiveClaim,
    addresses: &[String],
) -> Result<Uuid, EmailChangeError> {
    let pending_id = primary_key();
    let expires_at = stored_time(claim.started_at_millis + PENDING_TTL_MILLIS)?;
    let addresses = serde_json::to_value(addresses).map_err(anyhow::Error::from)?;
    AccountEmailChangeRepository::builder()
        .connection(transaction)
        .build()
        .replace(account_email_change::Model {
            id: pending_id,
            account_id: input.account_id,
            new_address: input.address.clone(),
            addresses,
            started_at: claim.started_at,
            expires_at,
        })
        .await?;
    Ok(pending_id)
}

async fn set_claim(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    claim: Option<(Uuid, DateTime<FixedOffset>)>,
) -> Result<(), DbErr> {
    let (id, expires_at) = match claim {
        Some((id, expires_at)) => (Some(id), Some(expires_at)),
        None => (None, None),
    };
    AccountRepository::builder()
        .connection(transaction)
        .build()
        .update(account::ActiveModel {
            id: Unchanged(account_id),
            hosted_change_claim_id: Set(id),
            hosted_change_claim_expires_at: Set(expires_at),
            ..Default::default()
        })
        .await?;
    Ok(())
}

fn has_live_claim(
    account: &account::Model,
    claim_id: Uuid,
    now: SystemTime,
) -> Result<bool, EmailChangeError> {
    let now = stored_time(unix_millis(now).map_err(anyhow::Error::from)?)?;
    Ok(account.hosted_change_claim_id == Some(claim_id)
        && account
            .hosted_change_claim_expires_at
            .is_some_and(|expires_at| expires_at > now))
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
        return Err(anyhow::anyhow!(
            "unexpected email change outcome status {}",
            outcome.status
        )
        .into());
    }
    Ok(outcome.result_ids.first().copied())
}

async fn rollback(transaction: DatabaseTransaction, operation: &str) {
    if let Err(error) = transaction.rollback().await {
        tracing::warn!(%error, operation, "could not roll back email change transaction");
    }
}
