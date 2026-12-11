use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use lorebay_core::{LibraryState, TenantError, WriteOperation, WriteScope, lock_tenant_for_write};
use lorebay_database::Database;
use lorebay_types::{Clock, unix_millis};
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account::scoped_record;
use super::person_sign_in::CLI_INACTIVITY_MILLIS;
use super::tenant_deletion::{end_agent_sign_ins, end_person_sign_ins};
use super::token::REFRESH_REUSE_WINDOW_MILLIS;
use crate::repository::OAuthClientRepository;
use crate::repository::account::AccountRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::device_sign_in_request::DeviceSignInRequestRepository;
use crate::repository::oauth_code::OauthCodeRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::refresh_token_history::{
    ClearSuccessors, ClearableParent, ClearableSuccessor, RefreshTokenHistoryRepository,
};
use crate::repository::session::SessionRepository;

const CLEANUP_BATCH_SIZE: u64 = 100;

#[derive(Debug, Error)]
pub enum CredentialCleanupError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RemovedCredentials {
    pub authorization_codes: u64,
    pub person_sign_ins: u64,
    pub agent_sign_ins: u64,
    pub refresh_token_history: u64,
    pub unused_clients: u64,
    pub device_sign_in_requests: u64,
}

pub async fn remove_expired_credentials(
    database: &Database,
    library: &LibraryState,
    clock: &dyn Clock,
    unused_client_lifetime: Duration,
) -> Result<RemovedCredentials, CredentialCleanupError> {
    let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
    let last_used_before = now.saturating_sub(CLI_INACTIVITY_MILLIS);
    let client_created_before = now.saturating_sub(
        i64::try_from(unused_client_lifetime.as_millis()).map_err(anyhow::Error::from)?,
    );
    let target = CleanupTarget {
        database,
        library,
        now,
    };
    let authorization_codes = remove_tenant_kind(&target, TenantCleanup::Codes).await?;
    let refresh_token_history = remove_refresh_history(&target).await?
        + remove_parent_refresh_history(
            &target,
            ParentHistoryCleanup::PersonSignIns { last_used_before },
        )
        .await?
        + remove_parent_refresh_history(&target, ParentHistoryCleanup::AgentSignIns).await?;
    clear_expired_refresh_successors(&target).await?;
    let person_sign_ins =
        remove_tenant_kind(&target, TenantCleanup::PersonSignIns { last_used_before }).await?;
    let agent_sign_ins = remove_tenant_kind(&target, TenantCleanup::AgentSignIns).await?;
    let device_sign_in_requests = remove_device_requests(&target).await?;
    let unused_clients = remove_unused_clients(&target, client_created_before).await?;
    Ok(RemovedCredentials::builder()
        .authorization_codes(authorization_codes)
        .person_sign_ins(person_sign_ins)
        .agent_sign_ins(agent_sign_ins)
        .device_sign_in_requests(device_sign_in_requests)
        .refresh_token_history(refresh_token_history)
        .unused_clients(unused_clients)
        .build())
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CleanupTarget<'a> {
    database: &'a Database,
    library: &'a LibraryState,
    now: i64,
}

impl fmt::Debug for CleanupTarget<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CleanupTarget")
            .field("now", &self.now)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CleanupMember {
    operation: WriteOperation,
    kind: &'static str,
}

#[derive(Clone, Copy)]
enum TenantCleanup {
    AgentSignIns,
    Codes,
    PersonSignIns { last_used_before: i64 },
}

impl TenantCleanup {
    const fn member(self) -> CleanupMember {
        match self {
            Self::AgentSignIns => CleanupMember {
                operation: WriteOperation::DeleteExpiredSignIns,
                kind: "agent_sign_in",
            },
            Self::Codes => CleanupMember {
                operation: WriteOperation::DeleteExpiredAuthorizationCodes,
                kind: "oauth_code",
            },
            Self::PersonSignIns { .. } => CleanupMember {
                operation: WriteOperation::DeleteExpiredSignIns,
                kind: "person_sign_in",
            },
        }
    }

    async fn page(
        self,
        target: &CleanupTarget<'_>,
        after: Option<Uuid>,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        let connection = target.database.connection();
        match self {
            Self::AgentSignIns => {
                AgentSignInRepository::builder()
                    .connection(connection)
                    .build()
                    .expired_page(target.now, after, CLEANUP_BATCH_SIZE)
                    .await
            }
            Self::Codes => {
                OauthCodeRepository::builder()
                    .connection(connection)
                    .build()
                    .expired_page(target.now, after, CLEANUP_BATCH_SIZE)
                    .await
            }
            Self::PersonSignIns { last_used_before } => {
                PersonSignInRepository::builder()
                    .connection(connection)
                    .build()
                    .expired_page(target.now, last_used_before, after, CLEANUP_BATCH_SIZE)
                    .await
            }
        }
    }

    async fn delete(
        self,
        transaction: &DatabaseTransaction,
        tenant: Uuid,
        ids: &[Uuid],
        now: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        match self {
            Self::AgentSignIns => {
                let locked = AgentSignInRepository::builder()
                    .connection(transaction)
                    .build()
                    .lock_expired_for_update(tenant, ids, now)
                    .await?;
                end_agent_sign_ins(transaction, &locked).await?;
                Ok(locked)
            }
            Self::Codes => {
                OauthCodeRepository::builder()
                    .connection(transaction)
                    .build()
                    .delete_expired_in_tenant(tenant, ids, now)
                    .await
            }
            Self::PersonSignIns { last_used_before } => {
                let locked = PersonSignInRepository::builder()
                    .connection(transaction)
                    .build()
                    .lock_expired_for_update(tenant, ids, now, last_used_before)
                    .await?;
                end_person_sign_ins(transaction, &locked).await?;
                Ok(locked)
            }
        }
    }
}

#[derive(Clone, Copy)]
enum AccountCleanup {
    DeviceRequests,
    RefreshHistory,
}

impl AccountCleanup {
    const fn member(self) -> CleanupMember {
        match self {
            Self::DeviceRequests => CleanupMember {
                operation: WriteOperation::DeleteExpiredDeviceSignInRequests,
                kind: "device_sign_in_request",
            },
            Self::RefreshHistory => CleanupMember {
                operation: WriteOperation::DeleteReplacedRefreshTokens,
                kind: "refresh_token_history",
            },
        }
    }

    async fn delete(
        self,
        transaction: &DatabaseTransaction,
        account: Uuid,
        ids: &[Uuid],
        now: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        match self {
            Self::DeviceRequests => {
                DeviceSignInRequestRepository::builder()
                    .connection(transaction)
                    .build()
                    .delete_expired_scoped(Some(account), ids, now)
                    .await
            }
            Self::RefreshHistory => {
                RefreshTokenHistoryRepository::builder()
                    .connection(transaction)
                    .build()
                    .delete_expired_by_ids(ids, now)
                    .await
            }
        }
    }
}

#[derive(Clone, Copy)]
enum ParentHistoryCleanup {
    AgentSignIns,
    PersonSignIns { last_used_before: i64 },
}

impl ParentHistoryCleanup {
    const fn member(self) -> CleanupMember {
        CleanupMember {
            operation: WriteOperation::DeleteReplacedRefreshTokens,
            kind: "refresh_token_history",
        }
    }

    async fn page(
        self,
        target: &CleanupTarget<'_>,
        after: Option<Uuid>,
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, DbErr> {
        let repo = RefreshTokenHistoryRepository::builder()
            .connection(target.database.connection())
            .build();
        match self {
            Self::AgentSignIns => {
                repo.agent_history_page(target.now, after, CLEANUP_BATCH_SIZE)
                    .await
            }
            Self::PersonSignIns { last_used_before } => {
                repo.person_history_page(target.now, last_used_before, after, CLEANUP_BATCH_SIZE)
                    .await
            }
        }
    }

    async fn lock_parents(
        self,
        transaction: &DatabaseTransaction,
        parent_ids: &[Uuid],
        now: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        match self {
            Self::AgentSignIns => {
                AgentSignInRepository::builder()
                    .connection(transaction)
                    .build()
                    .lock_expired_for_no_key_update(parent_ids, now)
                    .await
            }
            Self::PersonSignIns { last_used_before } => {
                PersonSignInRepository::builder()
                    .connection(transaction)
                    .build()
                    .lock_expired_for_no_key_update(parent_ids, now, last_used_before)
                    .await
            }
        }
    }

    async fn delete(
        self,
        transaction: &DatabaseTransaction,
        ids: &[Uuid],
        parent_ids: &[Uuid],
    ) -> Result<Vec<Uuid>, DbErr> {
        let repo = RefreshTokenHistoryRepository::builder()
            .connection(transaction)
            .build();
        match self {
            Self::AgentSignIns => repo.delete_for_agent_sign_ins(ids, parent_ids).await,
            Self::PersonSignIns { .. } => repo.delete_for_person_sign_ins(ids, parent_ids).await,
        }
    }
}

#[derive(Clone, Copy)]
enum ServerCleanup {
    DeviceRequests,
    UnusedClients { created_before: i64 },
}

impl ServerCleanup {
    const fn member(self) -> CleanupMember {
        match self {
            Self::DeviceRequests => CleanupMember {
                operation: WriteOperation::DeleteExpiredDeviceSignInRequests,
                kind: "device_sign_in_request",
            },
            Self::UnusedClients { .. } => CleanupMember {
                operation: WriteOperation::DeleteUnusedClients,
                kind: "oauth_client",
            },
        }
    }

    async fn delete(
        self,
        transaction: &DatabaseTransaction,
        ids: &[Uuid],
        now: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        match self {
            Self::DeviceRequests => {
                DeviceSignInRequestRepository::builder()
                    .connection(transaction)
                    .build()
                    .delete_expired_scoped(None, ids, now)
                    .await
            }
            Self::UnusedClients { created_before } => {
                OAuthClientRepository::new(transaction)
                    .delete_unused_in(ids, created_before)
                    .await
            }
        }
    }
}

async fn remove_tenant_kind(
    target: &CleanupTarget<'_>,
    cleanup: TenantCleanup,
) -> Result<u64, CredentialCleanupError> {
    let mut removed = 0;
    let mut after = None;
    loop {
        let page = cleanup.page(target, after).await?;
        let full = is_full_page(page.len());
        after = page.last().map(|(id, _)| *id);
        let groups = group_by_owner(page);
        if !groups.is_empty() {
            removed += run_tenant_groups(target, cleanup, groups).await?;
        }
        if !full {
            break;
        }
    }
    Ok(removed)
}

async fn remove_device_requests(target: &CleanupTarget<'_>) -> Result<u64, CredentialCleanupError> {
    let mut removed = 0;
    let mut after = None;
    loop {
        let page = DeviceSignInRequestRepository::builder()
            .connection(target.database.connection())
            .build()
            .expired_page(target.now, after, CLEANUP_BATCH_SIZE)
            .await?;
        let full = is_full_page(page.len());
        after = page.last().map(|(id, _)| *id);
        let (owned, unowned) = split_device_page(page);
        if !owned.is_empty() {
            removed += run_account_groups(target, AccountCleanup::DeviceRequests, owned).await?;
        }
        if !unowned.is_empty() {
            removed += run_server_batch(target, ServerCleanup::DeviceRequests, unowned).await?;
        }
        if !full {
            break;
        }
    }
    Ok(removed)
}

async fn remove_refresh_history(target: &CleanupTarget<'_>) -> Result<u64, CredentialCleanupError> {
    let mut removed = 0;
    let mut after = None;
    loop {
        let page = RefreshTokenHistoryRepository::builder()
            .connection(target.database.connection())
            .build()
            .expired_page(target.now, after, CLEANUP_BATCH_SIZE)
            .await?;
        let full = is_full_page(page.len());
        after = page.last().map(|(id, _)| *id);
        let groups = group_by_owner(page);
        if !groups.is_empty() {
            removed += run_account_groups(target, AccountCleanup::RefreshHistory, groups).await?;
        }
        if !full {
            break;
        }
    }
    Ok(removed)
}

#[derive(Default)]
struct SuccessorAccountBatch {
    history_ids: Vec<Uuid>,
    agent_ids: Vec<Uuid>,
    person_ids: Vec<Uuid>,
    session_ids: Vec<Uuid>,
}

async fn clear_expired_refresh_successors(
    target: &CleanupTarget<'_>,
) -> Result<(), CredentialCleanupError> {
    let cutoff = target.now.saturating_sub(REFRESH_REUSE_WINDOW_MILLIS);
    loop {
        let page = RefreshTokenHistoryRepository::builder()
            .connection(target.database.connection())
            .build()
            .clearable_successor_page(cutoff, CLEANUP_BATCH_SIZE)
            .await?;
        if page.is_empty() {
            break;
        }
        let full = is_full_page(page.len());
        let cleared = clear_successor_account_batches(target, group_clearable_successors(page), cutoff).await?;
        if !full || cleared == 0 {
            break;
        }
    }
    Ok(())
}

fn group_clearable_successors(
    rows: Vec<ClearableSuccessor>,
) -> BTreeMap<Uuid, SuccessorAccountBatch> {
    let mut groups: BTreeMap<Uuid, SuccessorAccountBatch> = BTreeMap::new();
    for row in rows {
        let batch = groups.entry(row.account_id).or_default();
        batch.history_ids.push(row.history_id);
        match row.parent {
            ClearableParent::AgentSignIn(id) => batch.agent_ids.push(id),
            ClearableParent::PersonSignIn(id) => batch.person_ids.push(id),
            ClearableParent::Session(id) => batch.session_ids.push(id),
        }
    }
    groups
}

async fn clear_successor_account_batches(
    target: &CleanupTarget<'_>,
    groups: BTreeMap<Uuid, SuccessorAccountBatch>,
    cutoff: i64,
) -> Result<u64, CredentialCleanupError> {
    let mut cleared = 0_u64;
    for (account, batch) in groups {
        let transaction = target.database.begin_write().await?;
        match AccountRepository::builder()
            .connection(&transaction)
            .build()
            .lock_key_share(account)
            .await
        {
            Ok(Some(_)) => {}
            Ok(None) => {
                rollback_cleanup(transaction).await;
                continue;
            }
            Err(error) => {
                rollback_cleanup(transaction).await;
                return Err(error.into());
            }
        }
        match clear_batch_in_account(&transaction, &batch, cutoff).await {
            Ok(count) => {
                target.database.commit_write(transaction).await?;
                cleared = cleared.saturating_add(count);
            }
            Err(error) => {
                rollback_cleanup(transaction).await;
                return Err(error.into());
            }
        }
    }
    Ok(cleared)
}

async fn clear_batch_in_account(
    transaction: &DatabaseTransaction,
    batch: &SuccessorAccountBatch,
    cutoff: i64,
) -> Result<u64, DbErr> {
    let agent_ids = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_no_key_update_in(&batch.agent_ids)
        .await?;
    let person_ids = PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_no_key_update_in(&batch.person_ids)
        .await?;
    let session_ids = SessionRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_no_key_update_in(&batch.session_ids)
        .await?;
    RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .clear_successors_for_parents(ClearSuccessors {
            ids: &batch.history_ids,
            agent_ids: &agent_ids,
            person_ids: &person_ids,
            session_ids: &session_ids,
            cutoff,
        })
        .await
}

async fn remove_parent_refresh_history(
    target: &CleanupTarget<'_>,
    cleanup: ParentHistoryCleanup,
) -> Result<u64, CredentialCleanupError> {
    let mut removed = 0;
    let mut after = None;
    loop {
        let page = cleanup.page(target, after).await?;
        let full = is_full_page(page.len());
        after = page.last().map(|(id, _, _)| *id);
        let groups = group_parent_history_by_account(page);
        if !groups.is_empty() {
            removed += run_parent_history_groups(target, cleanup, groups).await?;
        }
        if !full {
            break;
        }
    }
    Ok(removed)
}

fn group_parent_history_by_account(
    rows: Vec<(Uuid, Uuid, Uuid)>,
) -> BTreeMap<Uuid, (Vec<Uuid>, Vec<Uuid>)> {
    let mut groups: BTreeMap<Uuid, (Vec<Uuid>, Vec<Uuid>)> = BTreeMap::new();
    for (history_id, account_id, parent_id) in rows {
        let entry = groups.entry(account_id).or_default();
        entry.0.push(history_id);
        entry.1.push(parent_id);
    }
    groups
}

async fn run_parent_history_groups(
    target: &CleanupTarget<'_>,
    cleanup: ParentHistoryCleanup,
    groups: BTreeMap<Uuid, (Vec<Uuid>, Vec<Uuid>)>,
) -> Result<u64, CredentialCleanupError> {
    let mut removed = 0;
    for (account, (history_ids, parent_ids)) in groups {
        let transaction = target.database.begin_write().await?;
        match AccountRepository::builder()
            .connection(&transaction)
            .build()
            .lock_key_share(account)
            .await
        {
            Ok(Some(_)) => {}
            Ok(None) => {
                rollback_cleanup(transaction).await;
                continue;
            }
            Err(error) => {
                rollback_cleanup(transaction).await;
                return Err(error.into());
            }
        }
        let locked_parents = match cleanup
            .lock_parents(&transaction, &parent_ids, target.now)
            .await
        {
            Ok(parents) => parents,
            Err(error) => {
                rollback_cleanup(transaction).await;
                return Err(error.into());
            }
        };
        let deleted = match cleanup
            .delete(&transaction, &history_ids, &locked_parents)
            .await
        {
            Ok(deleted) => deleted,
            Err(error) => {
                rollback_cleanup(transaction).await;
                return Err(error.into());
            }
        };
        removed += finish_cleanup(
            target.library,
            transaction,
            cleanup.member(),
            WriteScope::Account(account.to_string()),
            deleted,
        )
        .await?;
    }
    Ok(removed)
}

async fn remove_unused_clients(
    target: &CleanupTarget<'_>,
    created_before: i64,
) -> Result<u64, CredentialCleanupError> {
    let mut removed = 0;
    let mut after = None;
    loop {
        let page = OAuthClientRepository::new(target.database.connection())
            .unused_page(created_before, after, CLEANUP_BATCH_SIZE)
            .await?;
        let full = is_full_page(page.len());
        after = page.last().copied();
        if !page.is_empty() {
            removed += run_server_batch(
                target,
                ServerCleanup::UnusedClients { created_before },
                page,
            )
            .await?;
        }
        if !full {
            break;
        }
    }
    Ok(removed)
}

fn is_full_page(len: usize) -> bool {
    u64::try_from(len).unwrap_or(u64::MAX) == CLEANUP_BATCH_SIZE
}

fn group_by_owner(rows: Vec<(Uuid, Uuid)>) -> BTreeMap<Uuid, Vec<Uuid>> {
    let mut groups = BTreeMap::<Uuid, Vec<Uuid>>::new();
    for (id, owner) in rows {
        groups.entry(owner).or_default().push(id);
    }
    groups
}

fn split_device_page(rows: Vec<(Uuid, Option<Uuid>)>) -> (BTreeMap<Uuid, Vec<Uuid>>, Vec<Uuid>) {
    let mut owned = BTreeMap::<Uuid, Vec<Uuid>>::new();
    let mut unowned = Vec::new();
    for (id, account) in rows {
        match account {
            Some(account) => owned.entry(account).or_default().push(id),
            None => unowned.push(id),
        }
    }
    (owned, unowned)
}

async fn run_tenant_groups(
    target: &CleanupTarget<'_>,
    cleanup: TenantCleanup,
    groups: BTreeMap<Uuid, Vec<Uuid>>,
) -> Result<u64, CredentialCleanupError> {
    let mut removed = 0;
    for (tenant, ids) in groups {
        let transaction = target.database.begin_write().await?;
        match lock_tenant_for_write(&transaction, &tenant.to_string()).await {
            Ok(()) => {}
            Err(TenantError::NotFound) => {
                rollback_cleanup(transaction).await;
                continue;
            }
            Err(error) => {
                rollback_cleanup(transaction).await;
                return Err(map_tenant_error(error));
            }
        }
        let deleted = match cleanup.delete(&transaction, tenant, &ids, target.now).await {
            Ok(deleted) => deleted,
            Err(error) => {
                rollback_cleanup(transaction).await;
                return Err(error.into());
            }
        };
        removed += finish_cleanup(
            target.library,
            transaction,
            cleanup.member(),
            WriteScope::Tenant(tenant.to_string()),
            deleted,
        )
        .await?;
    }
    Ok(removed)
}

async fn run_account_groups(
    target: &CleanupTarget<'_>,
    cleanup: AccountCleanup,
    groups: BTreeMap<Uuid, Vec<Uuid>>,
) -> Result<u64, CredentialCleanupError> {
    let mut removed = 0;
    for (account, ids) in groups {
        let transaction = target.database.begin_write().await?;
        match AccountRepository::builder()
            .connection(&transaction)
            .build()
            .lock_key_share(account)
            .await
        {
            Ok(Some(_)) => {}
            Ok(None) => {
                rollback_cleanup(transaction).await;
                continue;
            }
            Err(error) => {
                rollback_cleanup(transaction).await;
                return Err(error.into());
            }
        }
        let deleted = match cleanup
            .delete(&transaction, account, &ids, target.now)
            .await
        {
            Ok(deleted) => deleted,
            Err(error) => {
                rollback_cleanup(transaction).await;
                return Err(error.into());
            }
        };
        removed += finish_cleanup(
            target.library,
            transaction,
            cleanup.member(),
            WriteScope::Account(account.to_string()),
            deleted,
        )
        .await?;
    }
    Ok(removed)
}

async fn run_server_batch(
    target: &CleanupTarget<'_>,
    cleanup: ServerCleanup,
    ids: Vec<Uuid>,
) -> Result<u64, CredentialCleanupError> {
    let transaction = target.database.begin_write().await?;
    let deleted = match cleanup.delete(&transaction, &ids, target.now).await {
        Ok(deleted) => deleted,
        Err(error) => {
            rollback_cleanup(transaction).await;
            return Err(error.into());
        }
    };
    finish_cleanup(
        target.library,
        transaction,
        cleanup.member(),
        WriteScope::Server,
        deleted,
    )
    .await
}

async fn finish_cleanup(
    library: &LibraryState,
    transaction: DatabaseTransaction,
    member: CleanupMember,
    scope: WriteScope,
    deleted: Vec<Uuid>,
) -> Result<u64, CredentialCleanupError> {
    if deleted.is_empty() {
        rollback_cleanup(transaction).await;
        return Ok(0);
    }
    let count = u64::try_from(deleted.len()).map_err(anyhow::Error::from)?;
    let records: Vec<_> = deleted
        .into_iter()
        .map(|id| scoped_record(member.operation, scope.clone(), member.kind, id))
        .collect();
    library.finish_write(transaction, &records).await?;
    Ok(count)
}

async fn rollback_cleanup(transaction: DatabaseTransaction) {
    if let Err(error) = transaction.rollback().await {
        tracing::warn!(%error, "could not roll back credential cleanup transaction");
    }
}

fn map_tenant_error(error: TenantError) -> CredentialCleanupError {
    match error {
        TenantError::Database(error) => CredentialCleanupError::Database(error),
        other => CredentialCleanupError::Internal(other.into()),
    }
}
