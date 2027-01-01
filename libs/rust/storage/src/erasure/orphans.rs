use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_database::begin_read;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_types::Clock;
use opentelemetry::metrics::{Counter, Histogram};
use opentelemetry::{KeyValue, global};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect};

use super::{BYTES, database_error};
use crate::entity::purge_rows::{Column, Entity};
use crate::{
    BlobObject, BlobStore, ErasureRegistry, METER_SCOPE, RestoreMarks, Root, Settings,
    StorageError, restore_keep_until,
};

/// This scan's lease in the library class, listed at `lorebay_jobs::LeaseKey`.
pub const ORPHAN_SCAN_LEASE: LeaseKey = LeaseKey::new(2);

/// Scans the configured root at startup and then every `orphans.scan_every` under its lease,
/// deleting an unnamed location older than `orphans.delete_after`.
#[derive(Clone)]
pub struct OrphanScan {
    store: Arc<dyn BlobStore>,
    registry: ErasureRegistry,
    root: Root,
    clock: Arc<dyn Clock>,
    call_time: Duration,
    scan_every: Duration,
    delete_after: Duration,
    metrics: OrphanMetrics,
}

impl OrphanScan {
    /// Uses `JobContext`'s database and the runner's lease for this scan.
    pub fn new(
        store: Arc<dyn BlobStore>,
        registry: ErasureRegistry,
        root: Root,
        clock: Arc<dyn Clock>,
        settings: &Settings,
    ) -> Self {
        Self {
            store,
            registry,
            root,
            clock,
            call_time: settings.storage_timeout,
            scan_every: settings.orphan_scan_every,
            delete_after: settings.orphan_delete_after,
            metrics: OrphanMetrics::new(),
        }
    }
}

#[derive(Clone)]
struct OrphanMetrics {
    objects: Counter<u64>,
    duration: Histogram<f64>,
}

impl OrphanMetrics {
    fn new() -> Self {
        let meter = global::meter(METER_SCOPE);
        Self {
            objects: meter
                .u64_counter("lorebay.storage.orphan_scan.objects")
                .build(),
            duration: meter
                .f64_histogram("lorebay.storage.orphan_scan.duration")
                .with_unit("s")
                .build(),
        }
    }

    fn record(&self, counts: &ScanCounts, elapsed: Duration) {
        self.objects
            .add(counts.deleted, &[KeyValue::new("result", "deleted")]);
        self.objects
            .add(counts.kept, &[KeyValue::new("result", "kept")]);
        self.duration.record(elapsed.as_secs_f64(), &[]);
    }
}

#[derive(Default)]
struct ScanCounts {
    scanned: u64,
    deleted: u64,
    kept: u64,
    errors: u64,
}

impl Job for OrphanScan {
    fn key(&self) -> &str {
        "storage.orphan_scan"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(ORPHAN_SCAN_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, anyhow::Result<()>> {
        let job = self.clone();
        let tick_context = context.clone();
        async move {
            every(context, job.scan_every, async move || {
                let context = tick_context.clone();
                let job = job.clone();
                job.scan(&context).await.map_err(anyhow::Error::from)
            })
            .await
        }
        .boxed()
    }
}

impl OrphanScan {
    async fn scan(&self, context: &JobContext) -> Result<(), StorageError> {
        let started = Instant::now();
        let db_keep = context
            .step(restore_keep_until(context.database().connection()))
            .await
            .map_err(database_error)?;
        let marks = RestoreMarks::new(self.store.clone(), self.root.clone(), self.call_time);
        let store_keep = context
            .step(marks.latest_keep_until())
            .await
            .map_err(StorageError::Other)?;
        let now = self.clock.now();
        let keep_owners = db_keep.is_some_and(|until| now < SystemTime::from(until))
            || store_keep.is_some_and(|until| now < until);
        let prefix = self.root.prefix();
        let mut cursor = None;
        let mut counts = ScanCounts::default();
        while !context.is_stopping() {
            let page = context
                .step(self.store.list(&prefix, cursor.as_deref()))
                .await?;
            if let Err(error) = self
                .scan_page(context, page.objects, (&prefix, keep_owners), &mut counts)
                .await
            {
                counts.errors += 1;
                tracing::error!(%error, "orphan scan page failed");
            }
            if page.cursor.is_none() || page.cursor == cursor {
                break;
            }
            cursor = page.cursor;
        }
        let elapsed = started.elapsed();
        let duration_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        self.metrics.record(&counts, elapsed);
        tracing::info!(
            scanned = counts.scanned,
            deleted = counts.deleted,
            kept = counts.kept,
            errors = counts.errors,
            duration_ms,
            "orphan scan finished"
        );
        Ok(())
    }

    async fn scan_page(
        &self,
        context: &JobContext,
        objects: Vec<BlobObject>,
        (prefix, keep_owners): (&str, bool),
        counts: &mut ScanCounts,
    ) -> Result<(), StorageError> {
        let listed = u64::try_from(objects.len()).unwrap_or(u64::MAX);
        counts.scanned += listed;
        let marks = self.root.marks_prefix();
        let aged: Vec<_> = objects
            .into_iter()
            .filter(|object| {
                object.location.starts_with(prefix)
                    && !object.location.starts_with(&marks)
                    && !(keep_owners && under_owner_prefix(prefix, &object.location))
                    && self
                        .clock
                        .now()
                        .duration_since(object.modified_at)
                        .unwrap_or_default()
                        > self.delete_after
            })
            .map(|object| object.location)
            .collect();
        counts.kept += listed.saturating_sub(u64::try_from(aged.len()).unwrap_or(u64::MAX));
        if context.is_stopping() {
            return Ok(());
        }
        let named = context
            .step(self.named(context.database().connection(), &aged))
            .await?;
        counts.kept += u64::try_from(
            aged.iter()
                .filter(|location| named.contains(*location))
                .count(),
        )
        .unwrap_or(u64::MAX);
        for location in aged.iter().filter(|location| !named.contains(*location)) {
            if context.is_stopping() {
                break;
            }
            context.step(self.store.delete(location)).await?;
            counts.deleted += 1;
        }
        Ok(())
    }

    async fn named(
        &self,
        database: &DatabaseConnection,
        locations: &[String],
    ) -> Result<HashSet<String>, StorageError> {
        if locations.is_empty() {
            return Ok(HashSet::new());
        }
        // A save moves a location from its bytes row to an owner's row in one commit.
        let tx = begin_read(database).await.map_err(database_error)?;
        let rows: Vec<Option<String>> = Entity::find()
            .select_only()
            .column(Column::Location)
            .filter(Column::Cause.eq(BYTES))
            .filter(Column::Location.is_in(locations.iter().cloned()))
            .into_tuple()
            .all(&tx)
            .await
            .map_err(database_error)?;
        let mut named: HashSet<_> = rows.into_iter().flatten().collect();
        for owner in &self.registry.owners {
            named.extend(owner.names(&tx, locations).await?);
        }
        tx.commit().await.map_err(database_error)?;
        Ok(named)
    }
}

fn under_owner_prefix(prefix: &str, location: &str) -> bool {
    location
        .strip_prefix(prefix)
        .is_some_and(|rest| rest.starts_with("tenants/") || rest.starts_with("accounts/"))
}
