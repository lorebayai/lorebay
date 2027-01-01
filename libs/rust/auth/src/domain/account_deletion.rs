use crate::repository::personal_token::PersonalTokenRepository;
use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::slice::from_ref;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use lorebay_core::{
    ACCOUNT_DELETED, ACCOUNT_DELETION_STARTED, AccountCall, ActorChannel, CallerError, EventLog,
    FreshAction, FreshAsk, FreshNeed, LinkKind, OperationWriteRecord, SpaceAccessError,
    TenantError, WriteAsk, WriteOperation, WriteSubject, check_person_goal_departure,
    check_person_goal_departure_read, delete_personal_namespace, end_exports_started_by,
    lock_tenant_for_deletion, lock_tenant_for_person_change, reserve_link_token,
};
use lorebay_http::{Claim, IdempotencyError, KeyedWrite, RecordedOutcome, claim_write};
use lorebay_jobs::JobContext;
use lorebay_storage::{
    Erasure, ErasureCause, ErasureEntryParts, ErasureRecord, PurgeClass, Scope, ScopeKind, erase,
    journal_entry,
};
use lorebay_types::{INDEXED_LINE_CEILING, now_millis, unix_millis};
use sea_orm::{ActiveEnum as _, ConnectionTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde_json::json;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::AccessError;
use super::account::account_scoped_record;
use super::account_change::{
    next_candidate_for, read_personal_slug, stamp_operator_act, write_tenant,
};
use super::device_sign_in::CLI_DEVICE_NAME;
use super::operator::OPERATOR_ACT_METADATA_KEY;
use super::primary_key;
use super::stored::{millis, stored_time};
use super::tenant_deletion::{CliTenantEnding, end_tenant_credentials, erase_person_sign_ins};
use super::write::{PreparedWrite, finish_optional_write, finish_write};
use crate::entity::{account, account_change, account_deletion, hand_off, operator_act};
use crate::fresh_sign_in::{FreshCaller, FreshSignIn, Freshness, freshness};
use crate::previous_email_purge::erasure_parts;
use crate::repository::account::AccountRepository;
use crate::repository::account_change::{AccountChangeKind, AccountChangeRepository};
use crate::repository::account_deletion::AccountDeletionRepository;
use crate::repository::account_email_change::AccountEmailChangeRepository;
use crate::repository::account_identity::AccountIdentityRepository;
use crate::repository::account_password::AccountPasswordRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::repository::account_previous_email::AccountPreviousEmailRepository;
use crate::repository::appearance::AppearanceRepository;
use crate::repository::device::DeviceRepository;
use crate::repository::hand_off::{
    DELETE_ACCOUNT_HAND_OFF_DECISION, HandOffRepository, STEP_UP_HAND_OFF_KIND,
};
use crate::repository::operator_act::{OperatorActRepository, OperatorActState, OperatorCommand};
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;
use crate::repository::session::SessionRepository;
use crate::repository::setup_link::SetupLinkRepository;
use crate::repository::setup_link_confirm::SetupLinkConfirmRepository;
use crate::sign_up_policy::address::normalized_address;
use crate::{AuthState, OutsideIdentity, PeopleSource};

const ACCOUNT_DELETED_REASON: &str = "account_deleted";

#[derive(Debug, Error)]
pub enum AccountDeletionError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error("account not found")]
    NotFound,
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
}

impl From<DbErr> for AccountDeletionError {
    fn from(error: DbErr) -> Self {
        Self::Unavailable(error.into())
    }
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeleteAccountChecked {
    pub(crate) account_id: Uuid,
    pub(crate) session_id: Uuid,
    pub(crate) confirm: String,
    pub(crate) write: KeyedWrite,
}

impl Debug for DeleteAccountChecked {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.debug_struct("DeleteAccountChecked")
            .field("account_id", &self.account_id)
            .field("session_id", &self.session_id)
            .field("confirm", &"<redacted>")
            .field("write", &self.write)
            .finish()
    }
}

#[derive(Debug, Error)]
pub(crate) enum AccountDeletionCheckError {
    #[error(transparent)]
    AccountAccess(#[from] AccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("confirmation mismatch")]
    ConfirmMismatch { expected: String },
    #[error(transparent)]
    GoalDeparture(#[from] SpaceAccessError),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error("account deletion committed but journal append failed: {0}")]
    JournalAfterCommit(anyhow::Error),
    #[error("session ended")]
    SessionEnded,
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
    #[error("users file account")]
    UsersFile,
}

impl From<DbErr> for AccountDeletionCheckError {
    fn from(error: DbErr) -> Self {
        Self::Unavailable(error.into())
    }
}

impl From<AccountDeletionError> for AccountDeletionCheckError {
    fn from(error: AccountDeletionError) -> Self {
        match error {
            AccountDeletionError::Access(error) => Self::GoalDeparture(error),
            AccountDeletionError::NotFound => Self::AccountAccess(AccessError::AccountDeleted),
            AccountDeletionError::Unavailable(error) => Self::Unavailable(error),
        }
    }
}

/// Issues a short-lived step-up hand-off token for a CLI account-deletion request.
pub(crate) async fn give_deletion_hand_off(
    state: &AuthState,
    account_id: Uuid,
    session_id: Uuid,
) -> Result<String, AccountDeletionCheckError> {
    let call = AccountCall {
        account_id,
        operation: WriteOperation::DeleteAccount.into(),
        channel: ActorChannel::Cli,
    };
    allow_delete_policy(state, &call).await?;
    let transaction = state.database.begin_write().await?;
    match write_deletion_hand_off(state, &transaction, account_id, session_id).await {
        Ok(token) => {
            state.database.commit_write(transaction).await?;
            Ok(token)
        }
        Err(error) => {
            let _ = transaction.rollback().await;
            Err(error)
        }
    }
}

async fn write_deletion_hand_off(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    session_id: Uuid,
) -> Result<String, AccountDeletionCheckError> {
    if AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_key_share(account_id)
        .await?
        .is_none()
    {
        return Err(AccountDeletionCheckError::AccountAccess(
            AccessError::AccountDeleted,
        ));
    }
    refuse_inactive_account(transaction, account_id).await?;
    let terminal_name = PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .read_by_id(session_id)
        .await?
        .filter(|row| row.account_id == account_id)
        .and_then(|row| {
            let name = row.device_name.trim();
            (!name.is_empty()
                && name != CLI_DEVICE_NAME
                && name.chars().count() <= INDEXED_LINE_CEILING as usize)
                .then(|| name.to_owned())
        });
    let tries = state.library.settings().core.short_link_tries;
    let token = reserve_link_token(transaction, LinkKind::StepUpHandOff, tries).await?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let created_at = stored_time(now)?;
    let expires_at = stored_time(now + millis(state.settings.step))?;
    let model = hand_off::ActiveModel {
        id: Set(Uuid::now_v7()),
        token: Set(token.clone()),
        tenant_id: Set(None),
        account_id: Set(account_id),
        agent_sign_in_id: Set(None),
        agent_id: Set(None),
        space_id: Set(None),
        join_code: Set(None),
        name: Set(terminal_name),
        kind: Set(STEP_UP_HAND_OFF_KIND.into()),
        decision: Set(DELETE_ACCOUNT_HAND_OFF_DECISION.into()),
        answer: Set(None),
        created_at: Set(created_at),
        expires_at: Set(expires_at),
        taken_at: Set(None),
        updated_at: Set(created_at),
    };
    HandOffRepository::builder()
        .connection(transaction)
        .build()
        .insert(model)
        .await?;
    Ok(token)
}

/// Input to finish a waiting `account_close` operator act and start account deletion.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FinishCloseInput {
    pub act_id: Uuid,
    pub account_id: Uuid,
    pub by_name: String,
    pub reason: String,
}

/// Finishes a waiting `account_close` act and starts account deletion in one write transaction.
/// Locks in order: `account` -> `account_change` -> `operator_act` -> org `space_tenant` rows.
pub async fn finish_account_close(
    state: &AuthState,
    input: FinishCloseInput,
) -> Result<(), anyhow::Error> {
    let tx = state.database.begin_write().await?;
    let outcome = finish_account_close_in(state, &tx, &input).await;
    let record = finish_write(&state.library, tx, outcome, "operator account close finish").await?;
    notify_and_journal(state, true, &record).await
}

async fn finish_account_close_in(
    state: &AuthState,
    tx: &DatabaseTransaction,
    input: &FinishCloseInput,
) -> Result<PreparedWrite<ErasureRecord>, anyhow::Error> {
    check_delete_preview(state, tx, input.account_id).await?;
    let account = AccountRepository::builder()
        .connection(tx)
        .build()
        .lock_for_update(input.account_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("account does not exist"))?;
    let changes = AccountChangeRepository::builder()
        .connection(tx)
        .build()
        .lock_by_account(input.account_id)
        .await?;
    anyhow::ensure!(
        deletion_change(&changes).is_none(),
        "account is already being deleted"
    );
    let now_sys = state.clock.now();
    let now = stored_time(unix_millis(now_sys)?)?;
    let acts = OperatorActRepository::builder().connection(tx).build();
    let row = acts
        .lock_for_update(input.act_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("operator act does not exist"))?;
    check_close_act_ready(
        &row,
        &account,
        input.account_id,
        now_sys,
        state.settings.operator_wait,
    )?;
    check_close_deletion_allowed(state, tx, input.account_id, account.namespace_tenant_id).await?;
    mark_act_finished(&acts, row, input, now).await?;
    let (_, started_at, record) = write_deletion_start(
        state,
        tx,
        input.account_id,
        &changes,
        (Some(input.act_id), now),
    )
    .await?;
    Ok(PreparedWrite::records(
        record,
        vec![deletion_started_record(
            input.account_id,
            Some(input.act_id),
            Some(started_at.to_utc()),
        )],
    ))
}

async fn check_delete_preview(
    state: &AuthState,
    tx: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<(), anyhow::Error> {
    let preview_ask = WriteAsk {
        operation: WriteOperation::DeleteAccount,
        caller: None,
        space_id: None,
        subject: Some(WriteSubject::Account(account_id)),
    };
    let preview = state.library.preview_entitlements(tx, &preview_ask).await?;
    if let Some(refusal) = preview.refusal {
        anyhow::bail!("account deletion refused by host preview: {}", refusal.code);
    }
    Ok(())
}

async fn check_close_deletion_allowed(
    state: &AuthState,
    tx: &DatabaseTransaction,
    account_id: Uuid,
    namespace_tenant_id: Uuid,
) -> Result<(), anyhow::Error> {
    if state.people_source == PeopleSource::UsersFile {
        anyhow::bail!("users-file accounts cannot be deleted by the server");
    }
    state
        .library
        .allow_account_write(tx, account_id, WriteOperation::DeleteAccount)
        .await?
        .map_err(anyhow::Error::from)?;
    check_account_goal_departures(state, tx, account_id, namespace_tenant_id)
        .await
        .map_err(anyhow::Error::from)
}

async fn mark_act_finished(
    acts: &OperatorActRepository<'_, DatabaseTransaction>,
    row: operator_act::Model,
    input: &FinishCloseInput,
    now: DateTime<FixedOffset>,
) -> Result<(), anyhow::Error> {
    let mut active = row.into_active_model();
    active.state = Set(OperatorActState::Finished.to_value());
    active.decided_by_name = Set(Some(input.by_name.clone()));
    active.decided_reason = Set(Some(input.reason.clone()));
    active.decided_at = Set(Some(now));
    active.updated_at = Set(now);
    acts.update(active).await?;
    Ok(())
}

fn check_close_act_ready(
    row: &operator_act::Model,
    account: &account::Model,
    account_id: Uuid,
    now_sys: SystemTime,
    wait: Duration,
) -> Result<(), anyhow::Error> {
    anyhow::ensure!(
        row.account_id == Some(account_id),
        "operator act belongs to a different account"
    );
    anyhow::ensure!(
        row.command == OperatorCommand::AccountClose.to_value(),
        "operator act is not an account close"
    );
    anyhow::ensure!(
        row.state == OperatorActState::Waiting.to_value(),
        "operator act is not waiting"
    );
    let wait_started = row
        .wait_started_at
        .ok_or_else(|| anyhow::anyhow!("close notice was not mailed; cannot finish"))?;
    let ready_at = wait_started.to_utc() + TimeDelta::from_std(wait)?;
    let now_utc = DateTime::<Utc>::from(now_sys);
    anyhow::ensure!(
        now_utc >= ready_at,
        "operator wait period has not elapsed yet"
    );
    anyhow::ensure!(
        row.used_at.is_none(),
        "account was signed in or used after the close started"
    );
    anyhow::ensure!(
        account.email_verified_at.is_some()
            && account.email_key.is_some()
            && account.email_key == row.email_key,
        "account verified address changed after the close started"
    );
    Ok(())
}

/// Starts a checked web-session account deletion: policy once before locks,
/// then key -> account -> host rule -> users file -> confirm -> session/freshness -> changes -> tenants.
pub(crate) async fn delete_account_checked(
    state: &AuthState,
    input: DeleteAccountChecked,
) -> Result<DateTime<FixedOffset>, AccountDeletionCheckError> {
    let call = AccountCall {
        account_id: input.account_id,
        operation: WriteOperation::DeleteAccount.into(),
        channel: ActorChannel::Web,
    };
    allow_delete_policy(state, &call).await?;
    let transaction = state.database.begin_write().await?;
    let result = start_checked_deletion(state, &transaction, &input).await;
    let (started_at, record) = finish_write(
        &state.library,
        transaction,
        result,
        "account deletion start",
    )
    .await?;
    notify_and_journal(state, true, &record)
        .await
        .map_err(AccountDeletionCheckError::JournalAfterCommit)?;
    Ok(started_at)
}

async fn notify_and_journal(
    state: &AuthState,
    started: bool,
    record: &ErasureRecord,
) -> Result<()> {
    if started {
        state.identity.account_changes.notify_one();
    }
    let limit = state.settings.storage_timeout;
    journal_entry(&state.database, state.blobs.as_ref(), limit, record)
        .await
        .map_err(anyhow::Error::from)
}

async fn allow_delete_policy(
    state: &AuthState,
    call: &AccountCall,
) -> Result<(), AccountDeletionCheckError> {
    let allowed = state
        .library
        .run_server_read(async |handle| {
            state
                .library
                .allow_account_call(handle.transaction(), call)
                .await
        })
        .await?;
    allowed.map_err(AccountDeletionCheckError::Caller)
}

async fn start_checked_deletion(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &DeleteAccountChecked,
) -> Result<PreparedWrite<(DateTime<FixedOffset>, ErasureRecord)>, AccountDeletionCheckError> {
    let claim = claim_write(transaction, &input.write).await?;
    let Some(account) = AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_update(input.account_id)
        .await?
    else {
        return Err(AccountDeletionCheckError::AccountAccess(
            AccessError::AccountDeleted,
        ));
    };
    refuse_inactive_account(transaction, input.account_id).await?;
    let Claim::Fresh(run) = claim else {
        return Err(AccountDeletionCheckError::AccountAccess(
            AccessError::AccountDeleted,
        ));
    };
    state
        .library
        .allow_account_write(transaction, input.account_id, WriteOperation::DeleteAccount)
        .await?
        .map_err(AccountDeletionCheckError::Caller)?;
    if state.people_source == PeopleSource::UsersFile {
        return Err(AccountDeletionCheckError::UsersFile);
    }
    verify_confirm(transaction, &account, &input.confirm).await?;
    check_live_session_and_freshness(state, transaction, input).await?;
    let changes = AccountChangeRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_account(input.account_id)
        .await?;
    if deletion_change(&changes).is_some() {
        return Err(AccountDeletionCheckError::AccountAccess(
            AccessError::AccountDeleted,
        ));
    }
    check_account_goal_departures(
        state,
        transaction,
        input.account_id,
        account.namespace_tenant_id,
    )
    .await?;
    let now = stored_time(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)?;
    let (change_id, started_at, record) =
        write_deletion_start(state, transaction, input.account_id, &changes, (None, now)).await?;
    let receipt = RecordedOutcome::builder()
        .status(200_u16)
        .result_ids(vec![change_id])
        .build();
    run.record(transaction, &receipt).await?;
    Ok(PreparedWrite::records(
        (started_at, record),
        vec![deletion_started_record(input.account_id, None, None)],
    ))
}

async fn write_deletion_start(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    changes: &[account_change::Model],
    (operator_act_id, now): (Option<Uuid>, DateTime<FixedOffset>),
) -> Result<(Uuid, DateTime<FixedOffset>, ErasureRecord), AccountDeletionError> {
    let change_id = primary_key();
    let started_at = record_deletion_start(
        transaction,
        account_id,
        (change_id, operator_act_id),
        changes,
        now,
    )
    .await?;
    let record =
        erase_deletion_entry(state, transaction, account_id, (change_id, operator_act_id)).await?;
    Ok((change_id, started_at, record))
}

async fn erase_deletion_entry(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    (change_id, operator_act_id): (Uuid, Option<Uuid>),
) -> Result<ErasureRecord, AccountDeletionError> {
    erase(
        transaction,
        &state.erasure,
        &[],
        ErasureEntryParts::Replay {
            id: change_id,
            parts: &erasure_parts(account_id, change_id, operator_act_id),
        },
    )
    .await
    .map_err(|error| AccountDeletionError::Unavailable(error.into()))
}

async fn verify_confirm(
    transaction: &DatabaseTransaction,
    account: &account::Model,
    raw: &str,
) -> Result<(), AccountDeletionCheckError> {
    if let Some(email) = account.email.as_deref() {
        let expected = normalized_address(email)
            .ok_or_else(|| anyhow::anyhow!("stored account email failed normalization"))?;
        let given = normalized_address(raw);
        if given.as_deref() != Some(expected.as_str()) {
            return Err(AccountDeletionCheckError::ConfirmMismatch {
                expected: email.to_owned(),
            });
        }
        return Ok(());
    }
    let slug = read_personal_slug(transaction, account.namespace_tenant_id).await?;
    if raw.trim() != slug {
        return Err(AccountDeletionCheckError::ConfirmMismatch { expected: slug });
    }
    Ok(())
}

async fn check_live_session_and_freshness(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &DeleteAccountChecked,
) -> Result<(), AccountDeletionCheckError> {
    // Check session liveness under the account lock without prelocking every browser session.
    let session = SessionRepository::builder()
        .connection(transaction)
        .build()
        .by_id(input.session_id)
        .await?;
    if !session.is_some_and(|row| row.account_id == input.account_id && row.ended_at.is_none()) {
        return Err(AccountDeletionCheckError::SessionEnded);
    }
    let caller = FreshCaller {
        account_id: input.account_id,
        sign_in: FreshSignIn::Browser(input.session_id),
    };
    let ask = FreshAsk {
        need: FreshNeed::Write(&input.write),
        action: FreshAction {
            operation: "delete_account",
            step: "step.delete_account",
            target: "",
        },
    };
    match freshness(state.fresh_parts(), transaction, &caller, ask, false).await? {
        Freshness::Fresh => Ok(()),
        Freshness::Stale(error) => Err(AccountDeletionCheckError::Caller(error)),
    }
}

/// Starts deleting an account, ending its sessions and setup links and refusing its sign-ins at once.
/// After a journal failure, retry while the local account row exists to confirm its entry.
pub async fn delete_account(
    state: &AuthState,
    account_id: Uuid,
) -> Result<(), AccountDeletionError> {
    let transaction = state.database.begin_write().await?;
    let result = start_deletion(state, &transaction, account_id).await;
    let (started, record) = finish_write(
        &state.library,
        transaction,
        result,
        "account deletion start",
    )
    .await?;
    notify_and_journal(state, started, &record)
        .await
        .map_err(AccountDeletionError::Unavailable)
}

pub(crate) async fn replay_deletion_start(
    transaction: &DatabaseTransaction,
    events: &EventLog,
    account_id: Uuid,
    (change_id, operator_act_id): (Uuid, Option<Uuid>),
) -> Result<()> {
    if AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_update(account_id)
        .await?
        .is_none()
    {
        return Ok(());
    }
    let changes = AccountChangeRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_account(account_id)
        .await?;
    if deletion_change(&changes).is_some() {
        return Ok(());
    }
    let now = stored_time(now_millis().map_err(anyhow::Error::from)?)?;
    record_deletion_start(
        transaction,
        account_id,
        (change_id, operator_act_id),
        &changes,
        now,
    )
    .await?;
    events
        .append_write_events(
            transaction,
            &[deletion_started_record(
                account_id,
                operator_act_id,
                Some(now.to_utc()),
            )],
        )
        .await?;
    Ok(())
}

/// Rechecks account deletion for an already authenticated live stream.
pub async fn account_is_live(state: &AuthState, account_id: Uuid) -> Result<bool> {
    state
        .library
        .run_server_read(async |handle| account_is_live_in(handle.transaction(), account_id).await)
        .await
}

pub(crate) async fn account_is_live_in(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<bool> {
    let account = AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_id(account_id)
        .await?;
    if account.is_none() {
        return Ok(false);
    }
    match refuse_inactive_account(transaction, account_id).await {
        Ok(()) => Ok(true),
        Err(AccessError::AccountDeleted | AccessError::AccountStopped) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub(crate) async fn refuse_inactive_account<C: ConnectionTrait>(
    connection: &C,
    account_id: Uuid,
) -> Result<(), AccessError> {
    refuse_deleted_account(connection, account_id).await?;
    if AccountRepository::builder()
        .connection(connection)
        .build()
        .by_id(account_id)
        .await?
        .is_some_and(|account| account.stopped_at.is_some())
    {
        return Err(AccessError::AccountStopped);
    }
    Ok(())
}

pub(crate) async fn refuse_deleted_account<C: ConnectionTrait>(
    connection: &C,
    account_id: Uuid,
) -> Result<(), AccessError> {
    if AccountChangeRepository::builder()
        .connection(connection)
        .build()
        .deletion_by_account(account_id)
        .await?
        .is_some()
    {
        return Err(AccessError::AccountDeleted);
    }
    Ok(())
}

pub(crate) async fn refuse_deleted_identity<C: ConnectionTrait>(
    connection: &C,
    issuer: &str,
    subject: &str,
) -> Result<(), AccessError> {
    // The pair marker outlives the local account while outside identity deletion is pending.
    if AccountDeletionRepository::builder()
        .connection(connection)
        .build()
        .has_pair(issuer, subject)
        .await?
    {
        return Err(AccessError::AccountDeleted);
    }
    Ok(())
}

pub(super) async fn run_deletion_step(
    context: &JobContext,
    state: &AuthState,
    change: account_change::Model,
) -> Result<bool> {
    let Some(account) = AccountRepository::builder()
        .connection(state.database.connection())
        .build()
        .by_id(change.account_id)
        .await?
    else {
        return context
            .step(finish_deleted_account_store(state, &change))
            .await;
    };
    if change.finished_tenant_id == Some(account.namespace_tenant_id) {
        context
            .step(finalize_account_deletion(state, &change, account.id))
            .await?;
        return Ok(false);
    }
    if let Some(link) = next_candidate_for(
        state.database.connection(),
        &change,
        Some(account.namespace_tenant_id),
    )
    .await?
    {
        context
            .step(write_tenant(
                state,
                &change,
                &link,
                AccountChangeKind::Deletion,
            ))
            .await?;
        return Ok(false);
    }
    let Some(record) = context
        .step(write_personal_deletion(
            state,
            &change,
            account.namespace_tenant_id,
        ))
        .await?
    else {
        return Ok(false);
    };
    let limit = state.settings.storage_timeout;
    journal_entry(&state.database, state.blobs.as_ref(), limit, &record).await?;
    context
        .step(save_personal_progress(
            state,
            change.id,
            change.revision,
            account.namespace_tenant_id,
        ))
        .await?;
    Ok(false)
}

async fn start_deletion(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<PreparedWrite<(bool, ErasureRecord)>, AccountDeletionError> {
    // Blocks concurrent KEY SHARE credential writes from issuing new credentials after deletion starts.
    let Some(account) = AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_update(account_id)
        .await?
    else {
        return Err(AccountDeletionError::NotFound);
    };
    let changes = AccountChangeRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_account(account_id)
        .await?;
    let (change_id, records, record) = if let Some(change) = deletion_change(&changes) {
        let record = erase_deletion_entry(
            state,
            transaction,
            account_id,
            (change.id, change.operator_act_id),
        )
        .await?;
        (change.id, Vec::new(), record)
    } else {
        check_account_goal_departures(state, transaction, account_id, account.namespace_tenant_id)
            .await?;
        let now = stored_time(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)?;
        let (change_id, _, record) =
            write_deletion_start(state, transaction, account_id, &changes, (None, now)).await?;
        (
            change_id,
            vec![deletion_started_record(account_id, None, None)],
            record,
        )
    };
    let _ = change_id;
    Ok(PreparedWrite::records(
        (!records.is_empty(), record),
        records,
    ))
}

fn deletion_change(changes: &[account_change::Model]) -> Option<&account_change::Model> {
    changes
        .iter()
        .find(|change| change.kind == AccountChangeKind::Deletion.to_value())
}

fn deletion_started_record(
    account_id: Uuid,
    operator_act_id: Option<Uuid>,
    occurred_at: Option<chrono::DateTime<chrono::Utc>>,
) -> OperationWriteRecord {
    let mut record = account_scoped_record(
        WriteOperation::DeleteAccount,
        account_id,
        "account",
        account_id,
    );
    record.event_kind = Some(ACCOUNT_DELETION_STARTED);
    record.occurred_at = occurred_at;
    if let Some(act_id) = operator_act_id {
        record
            .metadata
            .insert(OPERATOR_ACT_METADATA_KEY.into(), json!(act_id));
    }
    record
}

pub(crate) async fn check_account_goal_departures_read(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    live: &[(Uuid, Uuid)],
) -> Result<(), AccountDeletionError> {
    for &(tenant_id, person_id) in live {
        check_person_goal_departure_read(
            &state.library,
            transaction,
            &tenant_id.to_string(),
            &person_id.to_string(),
        )
        .await?;
    }
    Ok(())
}

async fn check_account_goal_departures(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account: Uuid,
    personal: Uuid,
) -> Result<(), AccountDeletionError> {
    let mut links = AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .by_account(account)
        .await?;
    links.retain(|link| link.tenant_id != personal);
    links.sort_by_key(|link| link.tenant_id);
    let mut live = Vec::new();
    for link in links {
        match lock_tenant_for_person_change(transaction, &link.tenant_id.to_string()).await {
            Ok(_) => live.push(link),
            Err(TenantError::NotFound) => {}
            Err(error) => return Err(SpaceAccessError::from(error).into()),
        }
    }
    for link in live {
        check_person_goal_departure(
            &state.library,
            transaction,
            &link.tenant_id.to_string(),
            &link.person_id.to_string(),
        )
        .await?;
    }
    Ok(())
}

async fn record_deletion_start(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    (change_id, operator_act_id): (Uuid, Option<Uuid>),
    changes: &[account_change::Model],
    now: DateTime<FixedOffset>,
) -> Result<DateTime<FixedOffset>, AccountDeletionError> {
    super::account_link::end_in(
        transaction,
        account_id,
        &[
            super::account_link::RECOVERY,
            super::account_link::SIGN_UP,
            super::account_link::EMAIL_CHANGE,
        ],
    )
    .await?;
    let change_repo = AccountChangeRepository::builder()
        .connection(transaction)
        .build();
    change_repo
        .insert(
            account_change::Model {
                id: change_id,
                account_id,
                kind: AccountChangeKind::Deletion.to_value(),
                revision: 1,
                finished_tenant_id: None,
                operator_act_id,
                release_slug: None,
                created_at: now,
                updated_at: now,
            }
            .into_active_model(),
        )
        .await?;
    clear_open_account_credentials(transaction, account_id, now).await?;
    copy_and_delete_identities(transaction, change_id, account_id, now).await?;
    for profile in changes
        .iter()
        .filter(|change| change.kind == AccountChangeKind::Profile.to_value())
    {
        change_repo.delete_by_id(profile.id).await?;
    }
    SessionRepository::builder()
        .connection(transaction)
        .build()
        .end_open_for_account(account_id, now, ACCOUNT_DELETED_REASON)
        .await?;
    Ok(now)
}

async fn clear_open_account_credentials(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    now: DateTime<FixedOffset>,
) -> Result<(), DbErr> {
    SetupLinkRepository::builder()
        .connection(transaction)
        .build()
        .end_for_account(account_id, now)
        .await?;
    HandOffRepository::builder()
        .connection(transaction)
        .build()
        .take_open_for_account(account_id, DELETE_ACCOUNT_HAND_OFF_DECISION, now)
        .await?;
    AccountPasswordRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_account(account_id)
        .await?;
    AccountEmailChangeRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_account(account_id)
        .await
}

async fn copy_and_delete_identities(
    transaction: &DatabaseTransaction,
    change_id: Uuid,
    account_id: Uuid,
    now: DateTime<FixedOffset>,
) -> Result<(), DbErr> {
    let identities = AccountIdentityRepository::builder()
        .connection(transaction)
        .build();
    let pairs: Vec<_> = identities
        .by_account(account_id)
        .await?
        .into_iter()
        .map(|row| {
            account_deletion::Model {
                account_change_id: change_id,
                issuer: row.issuer,
                subject: row.subject,
                created_at: now,
            }
            .into_active_model()
        })
        .collect();
    AccountDeletionRepository::builder()
        .connection(transaction)
        .build()
        .insert_many(pairs)
        .await?;
    identities.delete_by_account(account_id).await
}

async fn write_personal_deletion(
    state: &AuthState,
    change: &account_change::Model,
    personal_tenant_id: Uuid,
) -> Result<Option<ErasureRecord>> {
    let transaction = state.database.begin_write().await?;
    let result = prepare_personal_deletion(state, &transaction, change, personal_tenant_id).await;
    finish_optional_write(
        &state.library,
        transaction,
        result,
        "personal namespace deletion",
    )
    .await
}

async fn prepare_personal_deletion(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    change: &account_change::Model,
    personal_tenant_id: Uuid,
) -> Result<Option<PreparedWrite<ErasureRecord>>> {
    if AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_key_share(change.account_id)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let personal_id = personal_tenant_id.to_string();
    match lock_tenant_for_deletion(transaction, &personal_id).await {
        Ok(_) => {}
        Err(TenantError::NotFound) => {}
        Err(error) => return Err(error.into()),
    }
    let Some(locked) = AccountChangeRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_update(change.id)
        .await?
    else {
        return Ok(None);
    };
    if locked.revision != change.revision
        || locked.finished_tenant_id != change.finished_tenant_id
        || locked.kind != AccountChangeKind::Deletion.to_value()
    {
        return Ok(None);
    }
    let outcome = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            end_tenant_credentials(
                &state.library,
                transaction,
                (personal_tenant_id, None),
                CliTenantEnding::Erase,
                super::tenant_deletion::AgentTenantEnding::Purge,
            )
            .await?;
            delete_personal_namespace(write, &personal_id, &state.erasure)
                .await
                .map_err(anyhow::Error::from)
        })
        .await?;
    let mut prepared = PreparedWrite::from(outcome);
    if let Some(act_id) = change.operator_act_id {
        stamp_operator_act(&mut prepared.records, act_id);
    }
    Ok(Some(prepared))
}

async fn save_personal_progress(
    state: &AuthState,
    change_id: Uuid,
    revision: i64,
    personal_tenant_id: Uuid,
) -> Result<()> {
    let transaction = state.database.begin_write().await?;
    let result = async {
        let changes = AccountChangeRepository::builder()
            .connection(&transaction)
            .build();
        let Some(locked) = changes.lock_for_update(change_id).await? else {
            return Ok::<_, anyhow::Error>(None);
        };
        if locked.revision != revision {
            return Ok(None);
        }
        let now = stored_time(now_millis()?)?;
        let updated = changes
            .save_progress(change_id, revision, personal_tenant_id, now)
            .await?;
        Ok((updated > 0).then(|| PreparedWrite::empty(())))
    }
    .await;
    finish_optional_write(
        &state.library,
        transaction,
        result,
        "personal deletion progress",
    )
    .await?;
    Ok(())
}

async fn finalize_account_deletion(
    state: &AuthState,
    change: &account_change::Model,
    account_id: Uuid,
) -> Result<()> {
    let transaction = state.database.begin_write().await?;
    let result = prepare_final_deletion(state, &transaction, change, account_id).await;
    let Some(record) = finish_optional_write(
        &state.library,
        transaction,
        result,
        "account deletion final write",
    )
    .await?
    else {
        return Ok(());
    };
    let limit = state.settings.storage_timeout;
    journal_entry(&state.database, state.blobs.as_ref(), limit, &record).await?;
    Ok(())
}

async fn prepare_final_deletion(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    change: &account_change::Model,
    account_id: Uuid,
) -> Result<Option<PreparedWrite<ErasureRecord>>> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    if accounts.lock_for_update(account_id).await?.is_none() {
        return Ok(None);
    }
    let Some(locked) = AccountChangeRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_update(change.id)
        .await?
    else {
        return Ok(None);
    };
    if locked.revision != change.revision
        || locked.finished_tenant_id != change.finished_tenant_id
        || locked.kind != AccountChangeKind::Deletion.to_value()
    {
        return Ok(None);
    }
    delete_account_rows(transaction, &accounts, account_id).await?;
    let erasure = Erasure::builder()
        .scope(
            Scope::builder()
                .kind(ScopeKind::Account)
                .id(account_id)
                .build(),
        )
        .tenant_id(None)
        .space_id(None)
        .cause(ErasureCause::Deletion)
        .class(PurgeClass::Hour)
        .build();
    let record = erase(
        transaction,
        &state.erasure,
        from_ref(&erasure),
        &erasure_parts(account_id, change.id, change.operator_act_id),
    )
    .await?;
    let mut op_record = account_scoped_record(
        WriteOperation::DeleteAccount,
        account_id,
        "account",
        account_id,
    );
    op_record.event_kind = Some(ACCOUNT_DELETED);
    if let Some(act_id) = change.operator_act_id {
        op_record
            .metadata
            .insert(OPERATOR_ACT_METADATA_KEY.into(), json!(act_id));
    }
    Ok(Some(PreparedWrite::records(record, vec![op_record])))
}

pub(super) async fn delete_account_rows(
    transaction: &DatabaseTransaction,
    accounts: &AccountRepository<'_, DatabaseTransaction>,
    account_id: Uuid,
) -> Result<()> {
    let sessions = SessionRepository::builder().connection(transaction).build();
    let session_ids = sessions.ids_by_account(account_id).await?;
    let person_sign_ins = PersonSignInRepository::builder()
        .connection(transaction)
        .build();
    let person_sign_in_ids = person_sign_ins
        .lock_by_account_for_update(account_id)
        .await?;
    let history = RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build();
    history.delete_by_sessions(&session_ids).await?;
    sessions.delete_by_account(account_id).await?;
    erase_person_sign_ins(transaction, &person_sign_in_ids).await?;
    delete_personal_tokens(transaction, account_id).await?;
    DeviceRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_account(account_id)
        .await?;
    end_account_exports(transaction, account_id).await?;
    AccountPreviousEmailRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_account(account_id)
        .await?;
    SetupLinkConfirmRepository {
        connection: transaction,
    }
    .delete_by_account(account_id)
    .await?;
    SetupLinkRepository {
        connection: transaction,
    }
    .delete_for_account(account_id)
    .await?;
    AppearanceRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_account(account_id)
        .await?;
    super::account_link::end_in(
        transaction,
        account_id,
        &[
            super::account_link::RECOVERY,
            super::account_link::SIGN_UP,
            super::account_link::EMAIL_CHANGE,
        ],
    )
    .await?;
    HandOffRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_account(account_id)
        .await?;
    accounts.delete(account_id).await?;
    Ok(())
}

async fn delete_personal_tokens(transaction: &DatabaseTransaction, account_id: Uuid) -> Result<()> {
    let repo = PersonalTokenRepository::builder()
        .connection(transaction)
        .build();
    let ids = repo
        .lock_account(account_id)
        .await?
        .into_iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    repo.delete_ids(&ids).await?;
    Ok(())
}

// Reads the account's people in every org, left ones too, before dropping the links that name them.
async fn end_account_exports(transaction: &DatabaseTransaction, account_id: Uuid) -> Result<()> {
    let links = AccountPersonRepository::builder()
        .connection(transaction)
        .build();
    let people = links.by_account(account_id).await?;
    let tenants = people.iter().map(|link| link.tenant_id).collect::<Vec<_>>();
    let persons = people.iter().map(|link| link.person_id).collect::<Vec<_>>();
    end_exports_started_by(transaction, &tenants, &persons).await?;
    links.delete_by_account(account_id).await?;
    Ok(())
}

async fn finish_deleted_account_store(
    state: &AuthState,
    change: &account_change::Model,
) -> Result<bool> {
    let pairs = AccountDeletionRepository::builder()
        .connection(state.database.connection())
        .build()
        .by_change(change.id)
        .await?;
    for pair in pairs {
        let identity = OutsideIdentity::builder()
            .issuer(pair.issuer)
            .subject(pair.subject)
            .build();
        state.identity.account_store.delete(None, &identity).await?;
    }
    let transaction = state.database.begin_write().await?;
    let result = async {
        let changes = AccountChangeRepository::builder()
            .connection(&transaction)
            .build();
        let Some(locked) = changes.lock_for_update(change.id).await? else {
            return Ok::<_, anyhow::Error>(None);
        };
        if locked.revision != change.revision {
            return Ok(None);
        }
        AccountDeletionRepository::builder()
            .connection(&transaction)
            .build()
            .delete_by_change(change.id)
            .await?;
        let rows = changes
            .delete_if_revision(change.id, change.revision)
            .await?;
        Ok((rows > 0).then(|| PreparedWrite::empty(true)))
    }
    .await;
    Ok(finish_optional_write(
        &state.library,
        transaction,
        result,
        "account deletion store cleanup",
    )
    .await?
    .unwrap_or(false))
}
