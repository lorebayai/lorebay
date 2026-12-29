use std::collections::HashSet;
use std::slice::from_ref;
use std::sync::Arc;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    ErasureCause, KeyRange, Location, LocationOwner, ObjectKind, PurgeClass, PurgeFunction,
    PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError, covering_tombstones,
    queue_erased_bytes, record_bytes_many,
};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, Func, LockType, Order, Query, SelectStatement};
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, QueryResult};
use serde_json::Value;
use uuid::Uuid;

use super::agent_file_stores::object_location;
use super::request_decide::database_now;
use crate::entity::{export, export_contents as contents};
use crate::repository::ExportRepository;
use crate::{Write, WriteOperation, operation::object_refs};

const CONTENTS_KEY: [contents::Column; 4] = [
    contents::Column::ExportId,
    contents::Column::ScopeKind,
    contents::Column::ScopeId,
    contents::Column::TenantId,
];

struct ExportLocations;
struct ExportPurge(ScopeKind, PurgeTable);

#[derive(Clone, Copy)]
enum PurgeTable {
    Contents,
    Exports,
}

/// Protects export objects still named in the export table.
pub fn export_location_owners() -> Vec<Arc<dyn LocationOwner>> {
    vec![Arc::new(ExportLocations)]
}

/// Drops exports and queues their bytes after space or tenant deletion.
pub fn export_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [ScopeKind::Tenant, ScopeKind::Space]
        .into_iter()
        .flat_map(|scope| {
            [PurgeTable::Contents, PurgeTable::Exports]
                .map(|table| Arc::new(ExportPurge(scope, table)) as Arc<dyn PurgeFunction>)
        })
        .collect()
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
        // The registry completes every contents range before deleting its parents.
        match self.1 {
            PurgeTable::Contents => "core.export_contents",
            PurgeTable::Exports => "core.exports",
        }
    }

    fn scope_kind(&self) -> ScopeKind {
        self.0
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Deletion
    }

    fn split<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        scope: &'a Scope,
        after: Option<&'a str>,
        limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async move {
            let mut query = self.1.range(scope, after, None)?;
            let bounds = tx
                .query_all(query.limit(2).offset(limit - 1))
                .await
                .map_err(storage_db)?;
            if bounds.len() < 2 && after.is_none() {
                return Ok(Vec::new());
            }
            Ok(vec![KeyRange {
                from: after.map(str::to_owned),
                to: bounds
                    .first()
                    .filter(|_| bounds.len() == 2)
                    .map(|row| self.1.encode(row))
                    .transpose()?,
            }])
        }
        .boxed()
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
            let mut query = self.1.range(request.scope, request.from, request.to)?;
            query.limit(request.row_ceiling());
            if matches!(self.1, PurgeTable::Exports)
                && tx.get_database_backend() == DbBackend::Postgres
            {
                query.lock(LockType::Update);
            }
            let rows = tx.query_all(&query).await.map_err(storage_db)?;
            let last_key = rows.last().map(|row| self.1.encode(row)).transpose()?;
            if let Some(last) = last_key.as_deref() {
                self.1.remove(tx, request, &rows, last).await?;
            }
            Ok(PurgeStep {
                done: rows.len() < request.row_ceiling() as usize,
                last_key,
            })
        }
        .boxed()
    }
}

impl PurgeTable {
    fn range(
        self,
        scope: &Scope,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<SelectStatement, StorageError> {
        use contents::Column as C;
        use export::Column as E;
        let mut query = Query::select();
        let column = match scope.kind {
            ScopeKind::Tenant => E::TenantId,
            _ => E::SpaceId,
        };
        let mut parents = Query::select();
        parents
            .column(E::Id)
            .from(export::Entity)
            .and_where(column.eq(scope.id));
        let key = match self {
            Self::Contents => {
                let key = [C::ExportId, C::ScopeKind, C::ScopeId];
                query
                    .columns(CONTENTS_KEY)
                    .from(contents::Entity)
                    .and_where(C::ExportId.in_subquery(parents));
                if scope.kind == ScopeKind::Tenant {
                    query.and_where(C::TenantId.eq(scope.id));
                }
                query.order_by_columns(key.map(|column| (column, Order::Asc)));
                Expr::tuple(key.map(Expr::col))
            }
            Self::Exports => {
                query = parents;
                query.column(E::StorageKey).order_by(E::Id, Order::Asc);
                Expr::col(E::Id)
            }
        };
        if let Some(from) = from {
            query.and_where(key.clone().gt(self.decode(from)?));
        }
        if let Some(to) = to {
            query.and_where(key.lte(self.decode(to)?));
        }
        Ok(query)
    }

    fn decode(self, key: &str) -> Result<Expr, StorageError> {
        let uuid = |value: &str| value.parse::<Uuid>().map_err(|_| StorageError::Corrupt);
        match self {
            Self::Contents => {
                let (export, scope) = key.split_once('/').ok_or(StorageError::Corrupt)?;
                let (kind, id) = scope.split_once('/').ok_or(StorageError::Corrupt)?;
                Ok(Expr::tuple([
                    Expr::val(uuid(export)?),
                    Expr::val(kind),
                    Expr::val(uuid(id)?),
                ]))
            }
            Self::Exports => Ok(Expr::val(uuid(key)?)),
        }
    }

    fn encode(self, row: &QueryResult) -> Result<String, StorageError> {
        let id: Uuid = row.try_get_by_index(0).map_err(storage_db)?;
        Ok(match self {
            Self::Contents => {
                let kind: String = row.try_get_by_index(1).map_err(storage_db)?;
                let scope: Uuid = row.try_get_by_index(2).map_err(storage_db)?;
                format!("{id}/{kind}/{scope}")
            }
            Self::Exports => id.to_string(),
        })
    }

    async fn remove(
        self,
        tx: &DatabaseTransaction,
        request: &PurgeRequest<'_>,
        rows: &[QueryResult],
        last: &str,
    ) -> Result<(), StorageError> {
        let mut delete = Query::delete();
        match self {
            Self::Contents => {
                let keys = self.range(request.scope, request.from, Some(last))?;
                // The full key avoids rescanning an export's index for every deleted row.
                delete
                    .from_table(contents::Entity)
                    .and_where(Expr::tuple(CONTENTS_KEY.map(Expr::col)).in_subquery(keys));
            }
            Self::Exports => {
                let mut ids = Vec::new();
                let mut locations = Vec::new();
                for row in rows {
                    ids.push(row.try_get_by_index::<Uuid>(0).map_err(storage_db)?);
                    if let Some(key) = row
                        .try_get_by_index::<Option<String>>(1)
                        .map_err(storage_db)?
                    {
                        locations.push(location(&key)?);
                    }
                }
                let now = database_now(tx).await.map_err(storage_db)?.fixed_offset();
                queue_erased_bytes(tx, &locations, request.class, now).await?;
                if request.scope.kind == ScopeKind::Space {
                    return detach_deleted_space_exports(tx, ids, request.scope, now).await;
                }
                delete
                    .from_table(export::Entity)
                    .and_where(export::Column::Id.is_in(ids));
            }
        }
        tx.execute(&delete).await.map_err(storage_db)?;
        Ok(())
    }
}

async fn detach_deleted_space_exports(
    tx: &DatabaseTransaction,
    ids: Vec<Uuid>,
    scope: &Scope,
    now: DateTimeWithTimeZone,
) -> Result<(), StorageError> {
    // Detach deleted-space rows so the starter sees why their export was voided until retention.
    let tombstone = covering_tombstones(tx, from_ref(scope))
        .await?
        .into_iter()
        .find(|tombstone| tombstone.cause == ErasureCause::Deletion)
        .ok_or(StorageError::Corrupt)?;
    let update = Query::update()
        .table(export::Entity)
        .value(export::Column::SpaceId, Expr::val(None::<Uuid>))
        .value(export::Column::SpaceDeleted, true)
        .value(export::Column::RunningScope, Expr::val(None::<String>))
        .value(export::Column::StorageKey, Expr::val(None::<String>))
        .value(
            export::Column::RevokedAt,
            Func::coalesce([Expr::col(export::Column::RevokedAt), Expr::val(now)]),
        )
        .value(
            export::Column::RevokedByTombstoneId,
            Func::coalesce([
                Expr::col(export::Column::RevokedByTombstoneId),
                Expr::val(tombstone.id),
            ]),
        )
        .and_where(export::Column::Id.is_in(ids))
        .to_owned();
    tx.execute(&update).await.map_err(storage_db)?;
    Ok(())
}

/// Ends the exports a deleted account's people started: their files are queued for erasure,
/// and the next retention sweep removes their contents index and records.
pub async fn end_exports_started_by(
    tx: &DatabaseTransaction,
    tenants: &[Uuid],
    people: &[Uuid],
) -> Result<(), StorageError> {
    let repo = ExportRepository::builder().connection(tx).build();
    let rows = repo
        .lock_started_by(tenants, people)
        .await
        .map_err(storage_db)?;
    let locations = rows
        .iter()
        .filter_map(|row| row.storage_key.as_deref())
        .map(location)
        .collect::<Result<Vec<_>, _>>()?;
    let now = database_now(tx).await.map_err(storage_db)?.fixed_offset();
    queue_erased_bytes(tx, &locations, PurgeClass::Hour, now).await?;
    repo.end(rows.iter().map(|row| row.id))
        .await
        .map_err(storage_db)
}

pub(super) async fn lapse_exports(write: &mut Write<'_>) -> anyhow::Result<bool> {
    write.begin_server_operation()?;
    let rows = {
        let tx = write.transaction();
        let now = database_now(tx).await?;
        let repo = ExportRepository::builder().connection(tx).build();
        let rows = repo
            .expired(now, write.state().settings().core.export_batch)
            .await?;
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
    Ok(rows.len() == write.state().settings().core.export_batch as usize)
}

pub(super) fn location(key: &str) -> Result<Location, StorageError> {
    object_location(key, ObjectKind::Exports)
        .map_err(|error| StorageError::Other(error.into()))?
        .ok_or(StorageError::Corrupt)
}

fn storage_db(error: DbErr) -> StorageError {
    StorageError::Other(error.into())
}
