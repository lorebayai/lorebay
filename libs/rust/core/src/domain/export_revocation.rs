use std::slice::from_ref;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_storage::{
    ScopeKind, StoredTombstone, TombstoneCursor, advance_tombstone_cutoff, erase_export_keys,
    matching_tombstone_up_to, next_tombstone_before, queue_erased_bytes,
};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, LockType};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, EntityTrait, QuerySelect, Set};
use uuid::Uuid;

use super::export_storage::location;
use super::request_decide::database_now;
use crate::entity::{export, export_revocation_position as position};
use crate::operation::object_refs;
use crate::repository::{ExportRepository, contents_match};
use crate::{LibraryState, Write, WriteOperation};

pub const REVOKE_EXPORTS_LEASE: LeaseKey = LeaseKey::new(19);

/// Revokes affected exports and accounts for tombstones passed during their build.
pub struct RevokeExportsJob;

impl Job for RevokeExportsJob {
    fn key(&self) -> &str {
        "core.revoke_exports"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(REVOKE_EXPORTS_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let tick_context = context.clone();
        Box::pin(async move {
            let library = context
                .parts()
                .get::<LibraryState>()
                .ok_or_else(|| anyhow::anyhow!("Core state is missing"))?;
            every(
                context,
                library.settings().core.paces.export_build,
                async move || tick(&tick_context).await,
            )
            .await
        })
    }
}

async fn tick(context: &JobContext) -> Result<()> {
    let state = context
        .parts()
        .get::<LibraryState>()
        .context("Core state is missing")?;
    let cutoff = context
        .step(advance_tombstone_cutoff(context.database()))
        .await?;
    if let Some(cutoff) = cutoff {
        drain_tombstones(context, &state, cutoff).await?;
    }
    while !context.is_stopping() {
        let next = context
            .step(state.run_server_read(async |handle| {
                Ok::<_, anyhow::Error>(
                    ExportRepository::builder()
                        .connection(handle.transaction())
                        .build()
                        .next_uncaught()
                        .await?,
                )
            }))
            .await?;
        let Some(row) = next else { break };
        context
            .step(state.run_write(async |write| catch_up(write, &row).await))
            .await?;
    }
    Ok(())
}

async fn drain_tombstones(
    context: &JobContext,
    state: &LibraryState,
    cutoff: DateTimeWithTimeZone,
) -> Result<()> {
    while !context.is_stopping() {
        let next = context
            .step(state.run_server_read(async |handle| {
                let tx = handle.transaction();
                let position = load_position(tx, None).await?;
                Ok::<_, anyhow::Error>(next_tombstone_before(tx, cursor(&position), cutoff).await?)
            }))
            .await?;
        let Some(tombstone) = next else { break };
        while !context.is_stopping()
            && context
                .step(state.run_write(async |write| revoke_batch(write, &tombstone).await))
                .await?
        {}
    }
    Ok(())
}

async fn revoke_batch(write: &mut Write<'_>, tombstone: &StoredTombstone) -> Result<bool> {
    write.begin_server_operation_as(WriteOperation::RevokeExports)?;
    let tx = write.transaction();
    let position = load_position(tx, Some(LockType::Update)).await?;
    if cursor(&position).is_some_and(|passed| passed >= tombstone.cursor()) {
        write.finish_without_record();
        return Ok(false);
    }
    let repo = ExportRepository::builder().connection(tx).build();
    let now = database_now(tx).await?.fixed_offset();
    if let Some(tenant) = tombstone.tenant_id
        && matches!(
            tombstone.scope.kind,
            ScopeKind::Space | ScopeKind::Record | ScopeKind::File | ScopeKind::Version
        )
    {
        let rows = repo
            .matching_exports(
                tenant,
                tombstone,
                write.state().settings().core.export_batch,
            )
            .await?;
        if !rows.is_empty() {
            revoke(write, tenant, &rows, tombstone, now).await?;
            return Ok(true);
        }
    }
    position::Entity::update(position::ActiveModel {
        id: Set(true),
        tombstone_created_at: Set(Some(tombstone.created_at)),
        tombstone_id: Set(Some(tombstone.id)),
        updated_at: Set(now),
        ..Default::default()
    })
    .exec(tx)
    .await?;
    write.finish_without_record();
    Ok(false)
}

async fn catch_up(write: &mut Write<'_>, row: &export::Model) -> Result<()> {
    write.begin_server_operation_as(WriteOperation::RevokeExports)?;
    let tx = write.transaction();
    let position = load_position(tx, Some(LockType::Share)).await?;
    let now = database_now(tx).await?.fixed_offset();
    if let Some(cursor) = cursor(&position)
        && let Some(tombstone) = matching_tombstone_up_to(
            tx,
            row.tenant_id,
            row.revocation_since,
            Some(cursor),
            |tombstone| {
                contents_match(
                    Expr::val(row.id),
                    Expr::val(row.record_erasure_since),
                    &tombstone,
                )
            },
        )
        .await?
    {
        return revoke(write, row.tenant_id, from_ref(row), &tombstone, now).await;
    }
    let repo = ExportRepository::builder().connection(tx).build();
    if repo.catch_up(row, now).await? {
        record(write, row.tenant_id, from_ref(row));
    } else {
        write.finish_without_record();
    }
    Ok(())
}

pub(super) async fn revoke(
    write: &mut Write<'_>,
    tenant: Uuid,
    candidates: &[export::Model],
    tombstone: &StoredTombstone,
    now: DateTimeWithTimeZone,
) -> Result<()> {
    let tx = write.transaction();
    let ids = candidates.iter().map(|row| row.id).collect::<Vec<_>>();
    let repo = ExportRepository::builder().connection(tx).build();
    let rows = repo.lock_unrevoked(tenant, &ids).await?;
    if rows.is_empty() {
        write.finish_without_record();
        return Ok(());
    }
    let keys = rows
        .iter()
        .map(|row| (row.id, tenant, row.space_id))
        .collect::<Vec<_>>();
    erase_export_keys(tx, &keys, now).await?;
    let locations = rows
        .iter()
        .filter_map(|row| row.storage_key.as_deref())
        .map(location)
        .collect::<Result<Vec<_>, _>>()?;
    queue_erased_bytes(tx, &locations, tombstone.class, now).await?;
    repo.revoke(tenant, rows.iter().map(|row| row.id), tombstone.id, now)
        .await?;
    record(write, tenant, &rows);
    Ok(())
}

fn record(write: &mut Write<'_>, tenant: Uuid, rows: &[export::Model]) {
    write.record(
        WriteOperation::RevokeExports,
        &tenant.to_string(),
        rows.iter()
            .map(|row| object_refs("export", row.id, row.space_id))
            .collect(),
    );
}

pub(super) async fn load_position(
    tx: &DatabaseTransaction,
    lock: Option<LockType>,
) -> Result<position::Model> {
    let mut query = position::Entity::find_by_id(true);
    if tx.get_database_backend() == DbBackend::Postgres
        && let Some(lock) = lock
    {
        query = query.lock(lock);
    }
    query
        .one(tx)
        .await?
        .context("Export revocation position is missing")
}

fn cursor(row: &position::Model) -> Option<TombstoneCursor> {
    let (created_at, id) = row.tombstone_created_at.zip(row.tombstone_id)?;
    Some(TombstoneCursor { created_at, id })
}
