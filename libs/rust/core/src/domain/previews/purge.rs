use std::collections::HashSet;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_storage::{
    ErasureCause, KeyRange, LocationOwner, ObjectKind, PurgeClass, PurgeFunction, PurgeRequest,
    PurgeStep, Scope, ScopeKind, StorageError, queue_erased_bytes,
};
use sea_orm::DatabaseTransaction;
use sea_orm::prelude::DateTimeWithTimeZone;
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::agent_file_stores::object_location;
use super::super::request_decide::database_now;
use crate::repository::{RESULT_BATCH, RenderJobRepository};

/// Protects the objects of recorded renditions.
pub fn render_job_location_owners() -> Vec<Arc<dyn LocationOwner>> {
    vec![Arc::new(RenditionLocations)]
}

pub fn render_job_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [
        ErasureCause::Deletion,
        ErasureCause::Erasure,
        ErasureCause::Removal,
    ]
    .into_iter()
    .flat_map(|cause| {
        [
            ScopeKind::Tenant,
            ScopeKind::Space,
            ScopeKind::Record,
            ScopeKind::File,
            ScopeKind::Version,
        ]
        .map(move |kind| Arc::new(RenderJobPurge { kind, cause }) as Arc<dyn PurgeFunction>)
    })
    .collect()
}

/// Queues the bytes of recorded renditions whose rows a removal is about to delete.
pub(crate) async fn queue_rendition_bytes(
    tx: &DatabaseTransaction,
    recorded: &[String],
    class: PurgeClass,
    now: DateTimeWithTimeZone,
) -> Result<(), StorageError> {
    let mut locations = Vec::with_capacity(recorded.len());
    for value in recorded {
        let location = object_location(value, ObjectKind::Renditions)
            .map_err(anyhow::Error::from)?
            .ok_or(StorageError::Corrupt)?;
        locations.push(location);
    }
    for chunk in locations.chunks(RESULT_BATCH) {
        queue_erased_bytes(tx, chunk, class, now).await?;
    }
    Ok(())
}

const STEP_ROWS: usize = 250;

struct RenditionLocations;

impl LocationOwner for RenditionLocations {
    fn names<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        locations: &'a [String],
    ) -> BoxFuture<'a, Result<HashSet<String>, StorageError>> {
        Box::pin(async move {
            let held = RenderJobRepository::builder()
                .connection(tx)
                .build()
                .recorded_among(locations)
                .await
                .map_err(anyhow::Error::from)?;
            Ok(held.into_iter().collect())
        })
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RenderJobPurge {
    kind: ScopeKind,
    cause: ErasureCause,
}

impl PurgeFunction for RenderJobPurge {
    fn name(&self) -> &'static str {
        "core.render_jobs"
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
        Box::pin(async move {
            if limit == 0 {
                return Err(StorageError::Corrupt);
            }
            let rows = ranged(tx, scope, (after, None), limit + 1).await?;
            if rows.is_empty() || (after.is_none() && rows.len() as u64 <= limit) {
                return Ok(Vec::new());
            }
            Ok(vec![KeyRange {
                from: after.map(str::to_owned),
                to: rows
                    .get(limit as usize)
                    .map(|_| rows[limit as usize - 1].to_string()),
            }])
        })
    }
    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        Box::pin(async move {
            let mut rows = ranged(
                tx,
                request.scope,
                (request.from, request.to),
                STEP_ROWS as u64 + 1,
            )
            .await?;
            let count = rows.len();
            rows.truncate(STEP_ROWS);
            let jobs = RenderJobRepository::builder().connection(tx).build();
            let recorded = jobs
                .recorded_locations_for_ids(&rows)
                .await
                .map_err(anyhow::Error::from)?;
            let now = database_now(tx).await.map_err(anyhow::Error::from)?;
            queue_rendition_bytes(tx, &recorded, request.class, now.fixed_offset()).await?;
            jobs.delete_ids(&rows).await.map_err(anyhow::Error::from)?;
            Ok(PurgeStep {
                done: rows.len() == count,
                last_key: rows.last().map(ToString::to_string),
            })
        })
    }
    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        Box::pin(async { Ok(()) })
    }
}

async fn ranged(
    tx: &DatabaseTransaction,
    scope: &Scope,
    (from, to): (Option<&str>, Option<&str>),
    limit: u64,
) -> Result<Vec<Uuid>, StorageError> {
    let parse = |value| Uuid::parse_str(value).map_err(|_| StorageError::Corrupt);
    RenderJobRepository::builder()
        .connection(tx)
        .build()
        .ranged(
            scope,
            from.map(parse).transpose()?,
            to.map(parse).transpose()?,
            limit,
        )
        .await
        .map_err(anyhow::Error::from)
        .map_err(Into::into)
}
