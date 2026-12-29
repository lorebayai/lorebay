use std::sync::Arc;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::sea_query::{DynIden, Expr, ExprTrait, IntoIden, Order, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, EntityTrait, QuerySelect};
use serde_json::Value;
use uuid::Uuid;

use crate::domain::tenants::lock_live_job_tenant;
use crate::entity::{space, space_pin as pin, space_pin_lock as lock, space_tenant as tenant};
use crate::repository::{AgentFileVersionRepository, PinLockRepository, PinRepository};

/// Registers pin and pin-lock purges for deletion and erasure.
pub fn pin_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [ErasureCause::Deletion, ErasureCause::Erasure]
        .into_iter()
        .flat_map(|cause| {
            use ScopeKind::{File, Record, Space, Tenant, Version};
            [Tenant, Space, Record, File, Version]
                .map(|kind| (Table::Pins, kind))
                .into_iter()
                .chain([Tenant, Space].map(|kind| (Table::Locks, kind)))
                .map(move |(table, kind)| {
                    Arc::new(PinPurge { table, kind, cause }) as Arc<dyn PurgeFunction>
                })
        })
        .collect()
}

pub(in crate::domain) async fn purge_file_version_pins(
    tx: &DatabaseTransaction,
    id: Uuid,
    step_rows: u64,
) -> Result<bool, StorageError> {
    let Some(version) = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .by_id(id, false)
        .await
        .map_err(anyhow::Error::from)?
    else {
        return Ok(true);
    };
    let tenant = version.tenant_id;
    let space = version.space_id;
    let live_tenant = lock_live_job_tenant(tx, tenant)
        .await
        .map_err(anyhow::Error::from)?;
    let locks = PinLockRepository(tx);
    if !live_tenant || locks.scope_gone(tenant, space).await? {
        locks
            .lock_existing(tenant, space)
            .await
            .map_err(anyhow::Error::from)?;
    } else {
        // Taking a new lock also waits for a concurrent first pin write.
        locks
            .lock(tenant, space)
            .await
            .map_err(anyhow::Error::from)?;
    }
    let pins = PinRepository(tx);
    let ids = pins
        .ids_at_version((tenant, space), version.id, step_rows + 1)
        .await
        .map_err(anyhow::Error::from)?;
    let processed = pins
        .purge_matching((tenant, space), &ids[..ids.len().min(step_rows as usize)])
        .await
        .map_err(anyhow::Error::from)?;
    Ok(processed == ids.len())
}

#[derive(Clone, Copy)]
enum Table {
    Locks,
    Pins,
}

struct PinPurge {
    table: Table,
    kind: ScopeKind,
    cause: ErasureCause,
}

impl PurgeFunction for PinPurge {
    fn name(&self) -> &'static str {
        match self.table {
            // The registry waits for all pin ranges before removing their locks.
            Table::Locks => "core.pins_lock",
            Table::Pins => "core.pins",
        }
    }

    fn scope_kind(&self) -> ScopeKind {
        self.kind
    }

    fn cause(&self) -> ErasureCause {
        self.cause
    }

    fn split<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        scope: &'a Scope,
        after: Option<&'a str>,
        limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async move {
            if matches!(self.table, Table::Locks) && after.is_none() {
                wait_for_pin_lock_inserts(tx, scope).await?;
            }
            if limit == 0 {
                return Err(StorageError::Corrupt);
            }
            let rows = self.ranged(tx, scope, (after, None), limit + 1).await?;
            if rows.is_empty() || (after.is_none() && rows.len() as u64 <= limit) {
                return Ok(Vec::new());
            }
            Ok(vec![KeyRange {
                from: after.map(str::to_owned),
                to: rows
                    .get(limit as usize)
                    .map(|_| rows[limit as usize - 1].0.to_string()),
            }])
        }
        .boxed()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        async move {
            let mut rows = self
                .ranged(
                    tx,
                    request.scope,
                    (request.from, request.to),
                    request.step_rows + 1,
                )
                .await?;
            let count = rows.len();
            rows.truncate(request.step_rows as usize);
            let processed = if matches!(self.table, Table::Pins)
                && !matches!(self.kind, ScopeKind::Tenant | ScopeKind::Space)
            {
                purge_record_pins(tx, &rows).await?
            } else {
                self.table.delete(tx, rows.iter().map(|row| row.0)).await?;
                rows.len()
            };
            Ok(PurgeStep {
                done: processed == count,
                last_key: rows
                    .get(..processed)
                    .and_then(|rows| rows.last())
                    .map(|row| row.0.to_string()),
            })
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
}

impl Table {
    async fn delete(
        self,
        tx: &DatabaseTransaction,
        ids: impl IntoIterator<Item = Uuid>,
    ) -> Result<(), StorageError> {
        let (table, key) = self.key();
        tx.execute(
            Query::delete()
                .from_table(table)
                .and_where(Expr::col(key).is_in(ids)),
        )
        .await
        .map_err(anyhow::Error::from)?;
        Ok(())
    }

    fn key(self) -> (DynIden, DynIden) {
        match self {
            Self::Locks => (lock::Entity.into_iden(), lock::Column::SpaceId.into_iden()),
            Self::Pins => (pin::Entity.into_iden(), pin::Column::Id.into_iden()),
        }
    }
}

impl PinPurge {
    async fn ranged(
        &self,
        tx: &DatabaseTransaction,
        scope: &Scope,
        (from, to): (Option<&str>, Option<&str>),
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, StorageError> {
        use pin::Column::{OuterId, SpaceId, TargetId, TargetKind, TenantId, VersionId};

        let id = scope.id;
        let filter = match scope.kind {
            ScopeKind::Tenant => Expr::col(TenantId).eq(id),
            ScopeKind::Space => Expr::col(SpaceId).eq(id),
            ScopeKind::Record => Expr::col(OuterId).eq(id),
            ScopeKind::File => Expr::col(TargetId)
                .eq(id)
                .and(Expr::col(TargetKind).is_in(["file", "link"])),
            ScopeKind::Version => Expr::col(VersionId).eq(id),
            _ => return Err(StorageError::Corrupt),
        };
        let (table, key) = self.table.key();
        let mut query = Query::select();
        query
            .column(key.clone())
            .columns([TenantId, SpaceId])
            .from(table)
            .and_where(filter)
            .order_by(key.clone(), Order::Asc)
            .limit(limit);
        let parse = |value| Uuid::parse_str(value).map_err(|_| StorageError::Corrupt);
        if let Some(from) = from {
            query.and_where(Expr::col(key.clone()).gt(parse(from)?));
        }
        if let Some(to) = to {
            query.and_where(Expr::col(key).lte(parse(to)?));
        }
        let rows = tx.query_all(&query).await.map_err(anyhow::Error::from)?;
        rows.iter()
            .map(|row| {
                Ok((
                    row.try_get_by_index(0)?,
                    row.try_get_by_index(1)?,
                    row.try_get_by_index(2)?,
                ))
            })
            .collect::<Result<_, DbErr>>()
            .map_err(anyhow::Error::from)
            .map_err(Into::into)
    }
}

async fn wait_for_pin_lock_inserts(
    tx: &DatabaseTransaction,
    scope: &Scope,
) -> Result<(), StorageError> {
    if tx.get_database_backend() == DbBackend::Postgres {
        // Wait for the tenant write guard or the space FK lock held by a pre-tombstone insert.
        match scope.kind {
            ScopeKind::Tenant => tenant::Entity::find_by_id(scope.id)
                .lock_exclusive()
                .one(tx)
                .await
                .map(|_| ()),
            ScopeKind::Space => space::Entity::find_by_id(scope.id)
                .lock_exclusive()
                .one(tx)
                .await
                .map(|_| ()),
            _ => return Err(StorageError::Corrupt),
        }
        .map_err(anyhow::Error::from)?;
    }
    Ok(())
}

async fn purge_record_pins(
    tx: &DatabaseTransaction,
    rows: &[(Uuid, Uuid, Uuid)],
) -> Result<usize, StorageError> {
    let Some(&(_, tenant, space)) = rows.first() else {
        return Ok(0);
    };
    let ids: Vec<_> = rows
        .iter()
        .take_while(|&&(_, row_tenant, row_space)| (row_tenant, row_space) == (tenant, space))
        .map(|row| row.0)
        .collect();
    let locks = PinLockRepository(tx);
    let locked = locks
        .lock_existing(tenant, space)
        .await
        .map_err(anyhow::Error::from)?;
    if locks.scope_gone(tenant, space).await? {
        Table::Pins.delete(tx, ids.iter().copied()).await?;
        return Ok(ids.len());
    }
    if !locked {
        return Err(anyhow::anyhow!("Missing pin lock").into());
    }
    Ok(PinRepository(tx)
        .purge_matching((tenant, space), &ids)
        .await
        .map_err(anyhow::Error::from)?)
}
