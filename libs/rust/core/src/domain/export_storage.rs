use std::collections::HashSet;
use std::sync::Arc;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    ErasureCause, KeyRange, Location, LocationOwner, ObjectKind, PurgeClass, PurgeFunction,
    PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError, record_bytes_many,
};
use sea_orm::{DatabaseTransaction, DbErr};
use serde_json::Value;

use super::agent_file_stores::object_location;
use super::request_decide::database_now;
use crate::repository::ExportRepository;
use crate::{Write, WriteOperation, operation::object_refs};

const PURGE_LIMIT: u64 = 1000;
const EXPIRY_BATCH: u64 = 100;

struct ExportLocations;
struct ExportPurge(ScopeKind);

/// Protects export objects still named in the export table.
pub fn export_location_owners() -> Vec<Arc<dyn LocationOwner>> {
    vec![Arc::new(ExportLocations)]
}

/// Drops exports and queues their bytes after space or tenant deletion.
pub fn export_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    vec![
        Arc::new(ExportPurge(ScopeKind::Tenant)),
        Arc::new(ExportPurge(ScopeKind::Space)),
    ]
}

impl LocationOwner for ExportLocations {
    fn names<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        locations: &'a [String],
    ) -> BoxFuture<'a, Result<HashSet<String>, StorageError>> {
        async move {
            let keys = ExportRepository::builder()
                .connection(tx)
                .build()
                .referenced_locations(locations)
                .await
                .map_err(storage_db)?;
            Ok(keys.into_iter().collect())
        }
        .boxed()
    }
}

impl PurgeFunction for ExportPurge {
    fn name(&self) -> &'static str {
        "core.exports"
    }

    fn scope_kind(&self) -> ScopeKind {
        self.0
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
        async { Ok(Vec::new()) }.boxed()
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async { Ok(()) }.boxed()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        async move {
            let repo = ExportRepository::builder().connection(tx).build();
            let after = request
                .from
                .map(str::parse)
                .transpose()
                .map_err(|_| StorageError::Corrupt)?;
            let rows = repo
                .by_scope(request.scope.kind, request.scope.id, after, PURGE_LIMIT)
                .await
                .map_err(storage_db)?;
            let ids = rows.iter().map(|row| row.id).collect::<Vec<_>>();
            if !ids.is_empty()
                && repo
                    .delete_contents_batch(&ids, PURGE_LIMIT)
                    .await
                    .map_err(storage_db)?
            {
                return Ok(PurgeStep {
                    done: false,
                    last_key: request.from.map(str::to_owned),
                });
            }
            let now = database_now(tx).await.map_err(storage_db)?;
            let locations = rows
                .iter()
                .filter_map(|row| row.storage_key.as_deref())
                .map(location)
                .collect::<Result<Vec<_>, _>>()?;
            record_bytes_many(tx, &locations, request.class, now.into(), now.into()).await?;
            repo.delete_ids(ids).await.map_err(storage_db)?;
            Ok(PurgeStep {
                done: rows.len() < PURGE_LIMIT as usize,
                last_key: rows.last().map(|row| row.id.to_string()),
            })
        }
        .boxed()
    }
}

pub(super) async fn lapse_exports(write: &mut Write<'_>) -> anyhow::Result<bool> {
    write.begin_server_operation()?;
    let rows = {
        let tx = write.transaction();
        let now = database_now(tx).await?;
        let repo = ExportRepository::builder().connection(tx).build();
        let rows = repo.expired(now, EXPIRY_BATCH).await?;
        if rows.is_empty() {
            write.finish_without_record();
            return Ok(false);
        }
        let locations = rows
            .iter()
            .map(|row| location(row.storage_key.as_deref().ok_or(StorageError::Corrupt)?))
            .collect::<Result<Vec<_>, _>>()?;
        record_bytes_many(tx, &locations, PurgeClass::Hour, now.into(), now.into()).await?;
        repo.clear_keys(rows.iter().map(|row| row.id)).await?;
        rows
    };
    for row in &rows {
        write.record(
            WriteOperation::DeleteReadyExports,
            &row.tenant_id.to_string(),
            vec![object_refs("export", row.id, row.space_id)],
        );
    }
    Ok(rows.len() == EXPIRY_BATCH as usize)
}

pub(super) fn location(key: &str) -> Result<Location, StorageError> {
    object_location(key, ObjectKind::Exports)
        .map_err(|error| StorageError::Other(error.into()))?
        .ok_or(StorageError::Corrupt)
}

fn storage_db(error: DbErr) -> StorageError {
    StorageError::Other(error.into())
}
