use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_database::begin_read;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_types::Clock;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect};

use super::{BYTES, database_error};
use crate::entity::purge_rows::{Column, Entity};
use crate::{
    BlobObject, BlobStore, ErasureRegistry, RestoreMarks, Root, Settings, StorageError,
    restore_keep_until,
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
        }
    }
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
        while !context.is_stopping() {
            let page = context
                .step(self.store.list(&prefix, cursor.as_deref()))
                .await?;
            if let Err(error) = self
                .scan_page(context, page.objects, &prefix, keep_owners)
                .await
            {
                tracing::error!(%error, "orphan scan page failed");
            }
            if page.cursor.is_none() || page.cursor == cursor {
                break;
            }
            cursor = page.cursor;
        }
        Ok(())
    }

    async fn scan_page(
        &self,
        context: &JobContext,
        objects: Vec<BlobObject>,
        prefix: &str,
        keep_owners: bool,
    ) -> Result<(), StorageError> {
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
        if context.is_stopping() {
            return Ok(());
        }
        let named = context
            .step(self.named(context.database().connection(), &aged))
            .await?;
        for location in aged.iter().filter(|location| !named.contains(*location)) {
            if context.is_stopping() {
                break;
            }
            context.step(self.store.delete(location)).await?;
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
