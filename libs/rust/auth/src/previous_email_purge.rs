use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_core::EventLog;
use lorebay_storage::{
    ErasureCause, ErasureParts, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind,
    StorageError,
};
use sea_orm::{DatabaseTransaction, DbErr};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::domain::account_deletion::replay_deletion_start;
use crate::domain::primary_key;
use crate::repository::account_previous_email::AccountPreviousEmailRepository;

/// Registers address purging and account-deletion journal replay before restoring a backup.
pub fn account_purge_functions(events: EventLog) -> Vec<Arc<dyn PurgeFunction>> {
    vec![
        Arc::new(AccountReplay::PreviousEmail(events.clone())),
        Arc::new(AccountReplay::DeletionStart(events)),
    ]
}

const PREVIOUS_EMAIL: &str = "auth.previous_email";
// A distinct part makes older readers reject new account deletions transactionally.
const DELETION_START: &str = "auth.account_deletion";
const MAX_PURGE_ROWS: u64 = 1_000;

pub(crate) fn deletion_start_parts(account: Uuid, change: Uuid) -> ErasureParts {
    ErasureParts::from([(DELETION_START.into(), json!((account, change)))])
}

pub(crate) fn erasure_parts(account: Uuid, change: Uuid) -> ErasureParts {
    let mut parts = deletion_start_parts(account, change);
    parts.insert(PREVIOUS_EMAIL.into(), json!(account));
    parts
}

enum AccountReplay {
    DeletionStart(EventLog),
    PreviousEmail(EventLog),
}

impl PurgeFunction for AccountReplay {
    fn name(&self) -> &'static str {
        match self {
            Self::DeletionStart(_) => DELETION_START,
            Self::PreviousEmail(_) => PREVIOUS_EMAIL,
        }
    }
    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Account
    }
    fn cause(&self) -> ErasureCause {
        ErasureCause::Deletion
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        Box::pin(async move {
            if matches!(self, Self::DeletionStart(_)) {
                return Ok(PurgeStep {
                    done: true,
                    last_key: None,
                });
            }
            let after = request
                .from
                .map(str::parse)
                .transpose()
                .map_err(|_| StorageError::Corrupt)?;
            let rows = AccountPreviousEmailRepository::builder()
                .connection(tx)
                .build();
            let page = rows
                .account_page(request.scope.id, after, MAX_PURGE_ROWS)
                .await
                .map_err(database_error)?;
            let last_key = page.last().map(|row| row.event_id.to_string());
            let done = (page.len() as u64) < MAX_PURGE_ROWS;
            rows.delete_ids(page.into_iter().map(|row| row.event_id))
                .await
                .map_err(database_error)?;
            Ok(PurgeStep { done, last_key })
        })
    }

    fn replay<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        Box::pin(async move {
            let (events, account, change) = match self {
                Self::DeletionStart(events) => {
                    let (account, change) =
                        serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
                    (events, account, change)
                }
                Self::PreviousEmail(events) => {
                    let account =
                        serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
                    (events, account, primary_key())
                }
            };
            replay_deletion_start(tx, events, account, change)
                .await
                .map_err(StorageError::Other)?;
            if matches!(self, Self::DeletionStart(_)) {
                return Ok(());
            }
            AccountPreviousEmailRepository::builder()
                .connection(tx)
                .build()
                .delete_by_account(account)
                .await
                .map_err(database_error)
        })
    }
}

fn database_error(error: DbErr) -> StorageError {
    StorageError::Other(error.into())
}
