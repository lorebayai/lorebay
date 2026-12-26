use anyhow::anyhow;
use chrono::{DateTime, Utc};
use lorebay_core::{
    AccountCall, ActorChannel, CallerError, FreshAction, FreshAsk, FreshNeed, WriteOperation,
};
use lorebay_http::{
    Claim, IdempotencyError, KeyedWrite, RecordedOutcome, claim_write, find_outcome,
};
use lorebay_messages::{Message, message};
use lorebay_types::{Secret, unix_millis};
use sea_orm::ActiveValue::{Set, Unchanged};
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account::account_scoped_record;
use super::email_change::{HostedClaim, has_change_in_flight, has_live_claim, set_claim};
use super::primary_key;
use super::profile::{ProfileError, lock_profile_account};
use super::recovery_proof::holds_proof;
use super::session::SessionError;
use super::stored::stored_time;
use super::write::{PreparedWrite, finish_write};
use crate::account_store::{AccountChangeError, EndedCounts, FlowMode, PasswordChangeReason};
use crate::database_accounts::{PasswordError, PasswordSet, PreparedPassword};
use crate::database_accounts::{prepare_password, set_password_in};
use crate::entity::{account, session};
use crate::fresh_sign_in::{FreshCaller, FreshSignIn, Freshness, freshness};
use crate::inbound::sessions::{SessionEndDetail, SessionEndInput};
use crate::inbound::{AccountInbound, SessionsEnd};
use crate::repository::session::SessionRepository;
use crate::{AuthState, messages};

/// A new password set on the authority of a recovery proof.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PasswordRecovery {
    pub account_id: Uuid,
    pub session_id: Uuid,
    pub credential: Option<Secret<String>>,
    pub password: Secret<String>,
    /// Absent is refused as a wrong one is, after the right to change is checked.
    pub reference_hash: Option<String>,
    pub write: KeyedWrite,
    #[builder(default = PasswordChangeReason::Recovery)]
    pub reason: PasswordChangeReason,
}

#[derive(Debug, Error)]
pub(crate) enum PasswordChangeError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", self.message().english())]
    AccountStopped,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error("{}", self.message().english())]
    LinkEnded,
    #[error("account not found")]
    NotFound,
    #[error(transparent)]
    Store(AccountChangeError),
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    Unproven,
}

impl PasswordChangeError {
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::AccountStopped => CallerError::AccountStopped.message(),
            Self::Caller(error) => error.message(),
            Self::Idempotency(error) => error.message(),
            Self::LinkEnded => message!(messages, "setup-link-ended"),
            Self::Store(error) => error.message(),
            Self::Unproven => message!(messages, "auth-session-fresh-sign-in-required-recovery"),
            Self::AccountDeleted | Self::NotFound | Self::Unavailable(_) => Message::default(),
        }
    }
}

impl From<DbErr> for PasswordChangeError {
    fn from(error: DbErr) -> Self {
        Self::Unavailable(error.into())
    }
}

impl From<ProfileError> for PasswordChangeError {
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

enum Acquired {
    Claim(Uuid),
    Replayed(EndedCounts),
}

/// Sets the password where the account store runs recovery, or here where the server does.
pub(crate) async fn recover_password(
    state: &AuthState,
    flow: FlowMode,
    input: PasswordRecovery,
) -> Result<EndedCounts, PasswordChangeError> {
    match flow {
        FlowMode::Hosted => set_through_store(state, input).await,
        FlowMode::Run => set_on_server(state, &input).await,
    }
}

async fn set_on_server(
    state: &AuthState,
    input: &PasswordRecovery,
) -> Result<EndedCounts, PasswordChangeError> {
    let transaction = state.database.begin_write().await?;
    let result = check_before_hashing(state, &transaction, input).await;
    let replayed = finish_write(&state.library, transaction, result, "password check").await?;
    if let Some(ended) = replayed {
        return Ok(ended);
    }
    let prepared = prepare_password(state, Some(input.account_id), input.password.clone())
        .await
        .map_err(password_refusal)?;
    let transaction = state.database.begin_write().await?;
    let result = set_in_write(state, &transaction, input, &prepared).await;
    finish_write(&state.library, transaction, result, "password recovery").await
}

/// Answers a repeat, and refuses a missing proof before the cost of hashing.
async fn check_before_hashing(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
) -> Result<PreparedWrite<Option<EndedCounts>>, PasswordChangeError> {
    let (_, replayed) = authorize_and_replay(state, transaction, input).await?;
    if replayed.is_none() {
        check_authority(state, transaction, input).await?;
    }
    Ok(PreparedWrite::empty(replayed))
}

/// Locks the account and finds what a repeat answers, once the call passes its authorization.
async fn authorize_and_replay(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
) -> Result<(account::Model, Option<EndedCounts>), PasswordChangeError> {
    allow_call(state, transaction, input).await?;
    let account = lock_profile_account(state, transaction, input.account_id, None).await?;
    let replayed = find_outcome(transaction, &input.write)
        .await?
        .map(|outcome| ended_counts(&outcome))
        .transpose()?;
    Ok((account, replayed))
}

async fn set_in_write(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
    prepared: &PreparedPassword,
) -> Result<PreparedWrite<EndedCounts>, PasswordChangeError> {
    // The run is claimed before the account lock to keep the lock order.
    let claim = claim_write(transaction, &input.write).await?;
    allow_call(state, transaction, input).await?;
    lock_profile_account(state, transaction, input.account_id, None).await?;
    let run = match claim {
        Claim::Recorded(outcome) => return Ok(PreparedWrite::empty(ended_counts(&outcome)?)),
        Claim::Fresh(run) => run,
    };
    allow_write(state, transaction, input).await?;
    lock_authority(state, transaction, input).await?;
    if set_password_in(transaction, input.account_id, prepared).await? == PasswordSet::Unchanged {
        return Err(PasswordChangeError::Store(
            AccountChangeError::PasswordUnchanged,
        ));
    }
    let ended = end_other_sign_ins(state, transaction, input).await?;
    if input.reason == PasswordChangeReason::Recovery {
        spend_proof(transaction, input.session_id).await?;
    }
    run.record(transaction, &recorded(ended)).await?;
    Ok(changed(input.account_id, ended))
}

async fn end_other_sign_ins(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
) -> Result<EndedCounts, PasswordChangeError> {
    let reason = if input.reason == PasswordChangeReason::Settings {
        SessionsEnd::PasswordChanged
    } else {
        SessionsEnd::PasswordRecovered
    };
    let end = SessionEndInput {
        account_id: input.account_id,
        except: Some(input.session_id),
        reason,
        call: None,
        cutoff: None,
    };
    let ended = AccountInbound::new(state.clone())
        .prepare_session_end(transaction, end)
        .await
        .map_err(session_refusal)?
        .value;
    Ok(ended_counts_of(&ended))
}

pub(super) fn ended_counts_of(ended: &SessionEndDetail) -> EndedCounts {
    EndedCounts::builder()
        .browsers(ended.live_sessions.len() as u64)
        .cli_sign_ins(ended.cli_sign_in_ids.len() as u64)
        .tokens(0_u64)
        .build()
}

async fn set_through_store(
    state: &AuthState,
    input: PasswordRecovery,
) -> Result<EndedCounts, PasswordChangeError> {
    let transaction = state.database.begin_write().await?;
    let result = acquire(state, &transaction, &input).await;
    let claim = match finish_write(&state.library, transaction, result, "password claim").await? {
        Acquired::Claim(claim) => claim,
        Acquired::Replayed(ended) => return Ok(ended),
    };
    // Spawned so a dropped request does not cancel the store call or leave its claim behind.
    let task = tokio::spawn(call_store(state.clone(), input, claim));
    task.await
        .unwrap_or(Err(IdempotencyError::InProgress.into()))
}

async fn acquire(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
) -> Result<PreparedWrite<Acquired>, PasswordChangeError> {
    let (account, replayed) = authorize_and_replay(state, transaction, input).await?;
    if let Some(ended) = replayed {
        return Ok(PreparedWrite::empty(Acquired::Replayed(ended)));
    }
    let now_millis = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    if has_change_in_flight(&account, stored_time(now_millis)?) {
        return Err(IdempotencyError::InProgress.into());
    }
    allow_write(state, transaction, input).await?;
    lock_authority(state, transaction, input).await?;
    if input.reason == PasswordChangeReason::Recovery {
        hold_proof(transaction, input.session_id, Some(input.write.key.get())).await?;
    }
    let claim = HostedClaim::builder()
        .id(primary_key())
        .expires_at(stored_time(
            now_millis + state.settings.change_claim_millis(),
        )?)
        .build();
    set_claim(transaction, input.account_id, Some(claim)).await?;
    Ok(PreparedWrite::empty(Acquired::Claim(claim.id)))
}

async fn call_store(
    state: AuthState,
    input: PasswordRecovery,
    claim: Uuid,
) -> Result<EndedCounts, PasswordChangeError> {
    let account = input.account_id.to_string();
    let session = input.session_id.to_string();
    let call = state.identity.account_store.set_password(
        input.credential.as_ref(),
        &account,
        input.password.clone(),
        Some(&session),
        input.write.key,
        input.reason,
    );
    let outcome = timeout(state.settings.quick_request_timeout, call)
        .await
        .unwrap_or(Err(AccountChangeError::Unsettled));
    let transaction = state.database.begin_write().await?;
    match outcome {
        Ok(ended) => {
            let result = record_change(&state, &transaction, &input, claim, ended).await;
            finish_write(&state.library, transaction, result, "password change").await
        }
        Err(error) => {
            let result = release(&state, &transaction, &input, claim, &error).await;
            finish_write(
                &state.library,
                transaction,
                result,
                "password claim release",
            )
            .await?
            .ok_or(PasswordChangeError::Store(error))
        }
    }
}

async fn record_change(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
    claim: Uuid,
    ended: EndedCounts,
) -> Result<PreparedWrite<EndedCounts>, PasswordChangeError> {
    let run = match claim_write(transaction, &input.write).await? {
        Claim::Recorded(outcome) => return Ok(PreparedWrite::empty(ended_counts(&outcome)?)),
        Claim::Fresh(run) => run,
    };
    let account = lock_profile_account(state, transaction, input.account_id, None).await?;
    if !has_live_claim(&account, claim, state.clock.now())? {
        return Err(IdempotencyError::InProgress.into());
    }
    if input.reason == PasswordChangeReason::Recovery {
        spend_proof(transaction, input.session_id).await?;
    }
    run.record(transaction, &recorded(ended)).await?;
    set_claim(transaction, input.account_id, None).await?;
    Ok(changed(input.account_id, ended))
}

/// Gives back the claim after a refusal, and the proof unless the store may still apply the change.
async fn release(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
    claim: Uuid,
    error: &AccountChangeError,
) -> Result<PreparedWrite<Option<EndedCounts>>, PasswordChangeError> {
    let account = lock_profile_account(state, transaction, input.account_id, None).await?;
    if !has_live_claim(&account, claim, state.clock.now())? {
        let Some(outcome) = find_outcome(transaction, &input.write).await? else {
            return Err(IdempotencyError::InProgress.into());
        };
        return Ok(PreparedWrite::empty(Some(ended_counts(&outcome)?)));
    }
    if *error != AccountChangeError::Unsettled && input.reason == PasswordChangeReason::Recovery {
        hold_proof(transaction, input.session_id, None).await?;
    }
    set_claim(transaction, input.account_id, None).await?;
    Ok(PreparedWrite::empty(None))
}

async fn check_authority(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
) -> Result<(), PasswordChangeError> {
    if input.reason == PasswordChangeReason::Settings {
        return check_freshness(state, transaction, input, false).await;
    }
    let session = SessionRepository::builder()
        .connection(transaction)
        .build()
        .by_id(input.session_id)
        .await?;
    check_proof(state, session.as_ref(), input)
}

async fn lock_authority(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
) -> Result<(), PasswordChangeError> {
    if input.reason == PasswordChangeReason::Settings {
        return check_freshness(state, transaction, input, true).await;
    }
    lock_proof(state, transaction, input).await
}

async fn check_freshness(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
    lock: bool,
) -> Result<(), PasswordChangeError> {
    let caller = FreshCaller {
        account_id: input.account_id,
        sign_in: FreshSignIn::Browser(input.session_id),
    };
    let ask = FreshAsk {
        need: FreshNeed::Write(&input.write),
        action: FreshAction {
            operation: "change_password",
            label: "changing your password",
            target: "",
        },
    };
    match freshness(state.fresh_parts(), transaction, &caller, ask, lock).await? {
        Freshness::Fresh => Ok(()),
        Freshness::Stale(error) => Err(error.into()),
    }
}

fn check_proof(
    state: &AuthState,
    session: Option<&session::Model>,
    input: &PasswordRecovery,
) -> Result<(), PasswordChangeError> {
    let now = DateTime::<Utc>::from(state.clock.now());
    let key = input.write.key.get();
    if let Some((row, hash)) = session.zip(input.reference_hash.as_deref())
        && holds_proof(row, input.account_id, hash, key, now)
    {
        return Ok(());
    }
    Err(PasswordChangeError::Unproven)
}

// Credential cleanup shares the account lock and takes sessions by ID, so one alone first deadlocks.
async fn lock_proof(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
) -> Result<(), PasswordChangeError> {
    let open = SessionRepository::builder()
        .connection(transaction)
        .build()
        .lock_open_for_account(input.account_id)
        .await?;
    let session = open.iter().find(|row| row.id == input.session_id);
    check_proof(state, session, input)
}

/// Reserves the proof for one key, or frees it.
async fn hold_proof(
    transaction: &DatabaseTransaction,
    session_id: Uuid,
    key: Option<Uuid>,
) -> Result<(), DbErr> {
    let row = session::ActiveModel {
        id: Unchanged(session_id),
        recovery_key: Set(key),
        ..Default::default()
    };
    SessionRepository::builder()
        .connection(transaction)
        .build()
        .update(row)
        .await?;
    Ok(())
}

/// Removes the reference's hash and leaves the deadline, which marks the session as a recovery.
async fn spend_proof(transaction: &DatabaseTransaction, session_id: Uuid) -> Result<(), DbErr> {
    let row = session::ActiveModel {
        id: Unchanged(session_id),
        recovery_hash: Set(None),
        recovery_key: Set(None),
        ..Default::default()
    };
    SessionRepository::builder()
        .connection(transaction)
        .build()
        .update(row)
        .await?;
    Ok(())
}

async fn allow_call(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
) -> Result<(), PasswordChangeError> {
    let call = AccountCall::builder()
        .account_id(input.account_id)
        .operation(WriteOperation::ChangePassword)
        .channel(ActorChannel::Web)
        .build();
    state
        .library
        .allow_account_call(transaction, &call)
        .await??;
    Ok(())
}

async fn allow_write(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &PasswordRecovery,
) -> Result<(), PasswordChangeError> {
    state
        .library
        .allow_account_write(
            transaction,
            input.account_id,
            WriteOperation::ChangePassword,
        )
        .await??;
    Ok(())
}

fn changed(account_id: Uuid, ended: EndedCounts) -> PreparedWrite<EndedCounts> {
    let record = account_scoped_record(
        WriteOperation::ChangePassword,
        account_id,
        "account",
        account_id,
    );
    PreparedWrite::records(ended, vec![record])
}

// A run keeps only IDs, so each count rides in one.
fn recorded(ended: EndedCounts) -> RecordedOutcome {
    let counts = [ended.browsers, ended.cli_sign_ins, ended.tokens];
    RecordedOutcome::builder()
        .status(200_u16)
        .result_ids(counts.map(|count| Uuid::from_u128(count.into())).to_vec())
        .build()
}

fn ended_counts(outcome: &RecordedOutcome) -> Result<EndedCounts, PasswordChangeError> {
    let count = |id: &Uuid| u64::try_from(id.as_u128()).ok();
    match (outcome.status, outcome.result_ids.as_slice()) {
        (200, [browsers, cli_sign_ins, tokens]) => count(browsers)
            .zip(count(cli_sign_ins))
            .zip(count(tokens))
            .map(|((browsers, cli_sign_ins), tokens)| {
                EndedCounts::builder()
                    .browsers(browsers)
                    .cli_sign_ins(cli_sign_ins)
                    .tokens(tokens)
                    .build()
            }),
        _ => None,
    }
    .ok_or_else(|| anyhow!("unexpected password change outcome").into())
}

pub(super) fn password_refusal(error: PasswordError) -> PasswordChangeError {
    match error {
        PasswordError::TooLong | PasswordError::TooShort => {
            PasswordChangeError::Store(AccountChangeError::PasswordRule {
                sentence: error.message(),
            })
        }
        PasswordError::Database(error) => error.into(),
        PasswordError::Internal(error) => error.into(),
    }
}

pub(super) fn session_refusal(error: SessionError) -> PasswordChangeError {
    match error {
        SessionError::AccountDeleted => PasswordChangeError::AccountDeleted,
        SessionError::AccountStopped => PasswordChangeError::AccountStopped,
        SessionError::NotFound => PasswordChangeError::NotFound,
        error => PasswordChangeError::Unavailable(error.into()),
    }
}
