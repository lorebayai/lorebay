use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_storage::{
    ErasureCause, ErasureParts, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind,
    StorageError,
};
use sea_orm::{DatabaseTransaction, DbErr};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::repository::account_previous_email::AccountPreviousEmailRepository;

/// Registers address purging and account-deletion journal replay before restoring a backup.
pub fn account_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    vec![Arc::new(PreviousEmailPurge)]
}

const NAME: &str = "auth.previous_email";
const MAX_PURGE_ROWS: u64 = 1_000;

pub(crate) fn erasure_parts(account: Uuid) -> ErasureParts {
    ErasureParts::from([(NAME.into(), json!(account))])
}

struct PreviousEmailPurge;

impl PurgeFunction for PreviousEmailPurge {
    fn name(&self) -> &'static str {
        NAME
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
            let account =
                serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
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
