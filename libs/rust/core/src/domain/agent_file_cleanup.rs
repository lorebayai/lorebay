use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, UNIX_EPOCH};

use sea_orm::sea_query::LockType;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, EntityTrait, QuerySelect};
use thiserror::Error;
use tokio::sync::Mutex;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_files::agent_file_refs;
use crate::domain::stored::{stored_time, wire_time};
use crate::entity::{space_cleanup, space_cleanup_file};
use crate::operation::object_refs;
use crate::repository::{
    AgentFileRepository, CleanupFileRepository, CleanupRepository, TenantRepository,
};
use crate::{FilePage, LibraryState, StoredFilePage, Write, WriteOperation};

use super::time::now_millis;

pub(crate) const AGENT_FILE_CLEANUP_BATCH_SIZE: usize = 100;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum AgentFileCleanupError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl AgentFileCleanupError {
    pub const fn code(&self) -> &'static str {
        "server.internal"
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CleanupResult {
    pub removed: u64,
    pub work_left: bool,
}

/// Processes at most 100 files in 20 seconds; call again immediately while `work_left` is true.
pub async fn remove_abandoned_agent_files(
    state: &LibraryState,
) -> Result<CleanupResult, AgentFileCleanupError> {
    cleanup(state, CleanupKind::Abandoned).await
}

/// Resumes the persisted storage scan and pending deletions, with the same bound as abandoned files.
pub async fn remove_orphaned_files(
    state: &LibraryState,
) -> Result<CleanupResult, AgentFileCleanupError> {
    cleanup(state, CleanupKind::Orphaned).await
}

const CLEANUP_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy)]
enum CleanupKind {
    Abandoned,
    Orphaned,
}

impl CleanupKind {
    fn mutex(self, state: &LibraryState) -> &Mutex<()> {
        match self {
            Self::Abandoned => &state.abandoned_cleanup,
            Self::Orphaned => &state.orphaned_cleanup,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Abandoned => "abandoned_agent_files",
            Self::Orphaned => "orphaned_files",
        }
    }

    fn operation(self) -> WriteOperation {
        match self {
            Self::Abandoned => WriteOperation::RemoveAbandonedAgentFiles,
            Self::Orphaned => WriteOperation::RemoveOrphanedFiles,
        }
    }

    fn lifetime(self, state: &LibraryState) -> Duration {
        match self {
            Self::Abandoned => state.settings().abandoned_agent_file_lifetime,
            Self::Orphaned => state.settings().orphaned_file_lifetime,
        }
    }
}

async fn cleanup(
    state: &LibraryState,
    kind: CleanupKind,
) -> Result<CleanupResult, AgentFileCleanupError> {
    let mut removed = 0;
    let work_left = match timeout(CLEANUP_TIMEOUT, async {
        let _guard = kind.mutex(state).lock().await;
        cleanup_batch(state, kind, &mut removed).await
    })
    .await
    {
        Ok(result) => result?,
        Err(_) => true,
    };
    Ok(CleanupResult { removed, work_left })
}

async fn cleanup_batch(
    state: &LibraryState,
    kind: CleanupKind,
    removed: &mut u64,
) -> Result<bool, AgentFileCleanupError> {
    let (mut progress, mut pending) = load(state, kind).await?;
    if pending.is_empty() {
        (progress, pending) = match kind {
            CleanupKind::Abandoned => abandoned_batch(state, progress).await?,
            CleanupKind::Orphaned => orphaned_batch(state, progress).await?,
        };
    }
    for file in pending {
        match state.storage.delete(&file.storage_key).await {
            Ok(()) => *removed += 1,
            Err(cause) => {
                tracing::warn!(%cause, location = %file.storage_key, "could not delete stored file; inspect this location if it remains after later orphan scans");
            }
        }
        // Each completed attempt must be durable before a deadline can interrupt the next one.
        run_write(state, async |write| {
            let changed = CleanupFileRepository::builder()
                .connection(write.transaction())
                .build()
                .acknowledge(file.id)
                .await?;
            if let Some(changed) = changed {
                write.record_system(
                    kind.operation(),
                    vec![object_refs("cleanup_file", changed.id, None)],
                );
            }
            Ok(())
        })
        .await?;
    }
    Ok(progress.cutoff_at.is_some())
}

async fn load(
    state: &LibraryState,
    kind: CleanupKind,
) -> Result<(space_cleanup::Model, Vec<space_cleanup_file::Model>), AgentFileCleanupError> {
    run_write(state, async |write| {
        let transaction = write.transaction();
        let repository = CleanupRepository::builder().connection(transaction).build();
        let mut progress = repository.load(kind.name()).await?;
        if progress.cutoff_at.is_none() {
            progress = lock_progress(transaction, progress.id).await?;
        }
        let pending = CleanupFileRepository::builder()
            .connection(transaction)
            .build()
            .pending(progress.id)
            .await?;
        if pending.is_empty() && progress.cutoff_at.is_none() {
            let age =
                i64::try_from(kind.lifetime(state).as_millis()).map_err(anyhow::Error::from)?;
            progress.cutoff_at = Some(stored_time(now_millis()?.saturating_sub(age))?);
            progress = repository.save(progress).await?;
            write.record_system(
                kind.operation(),
                vec![object_refs("cleanup", progress.id, None)],
            );
        }
        Ok((progress, pending))
    })
    .await
}

async fn abandoned_batch(
    state: &LibraryState,
    mut progress: space_cleanup::Model,
) -> Result<(space_cleanup::Model, Vec<space_cleanup_file::Model>), AgentFileCleanupError> {
    let expected = progress.clone();
    let candidates = state
        .run_server_read(async |handle| {
            AgentFileRepository::builder()
                .connection(handle.transaction())
                .build()
                .abandoned(
                    wire_time(
                        progress
                            .cutoff_at
                            .ok_or_else(|| anyhow::anyhow!("Cleanup has no cutoff"))?,
                    ),
                    progress.cursor.as_deref(),
                    AGENT_FILE_CLEANUP_BATCH_SIZE as u64,
                )
                .await
                .map_err(AgentFileCleanupError::from)
        })
        .await?;
    progress.cursor = candidates.last().map(|(id, _)| id.to_string());
    if candidates.len() < AGENT_FILE_CLEANUP_BATCH_SIZE {
        progress.cutoff_at = None;
        progress.cursor = None;
    }
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (id, tenant) in candidates {
        groups.entry(tenant).or_default().push(id);
    }
    for (tenant, ids) in groups {
        abandoned_group(state, tenant, ids, progress.id).await?;
    }
    run_write(state, async |write| {
        save_batch(
            write,
            CleanupKind::Abandoned,
            expected,
            progress,
            Vec::new(),
        )
        .await
    })
    .await
}

async fn orphaned_batch(
    state: &LibraryState,
    mut progress: space_cleanup::Model,
) -> Result<(space_cleanup::Model, Vec<space_cleanup_file::Model>), AgentFileCleanupError> {
    let expected = progress.clone();
    let page = state
        .storage
        .list(FilePage {
            cursor: progress.cursor.as_deref(),
            limit: AGENT_FILE_CLEANUP_BATCH_SIZE,
        })
        .await?;
    let locations = scan_page(page, &mut progress)?;
    run_write(state, async |write| {
        let transaction = write.transaction();
        let referenced: HashSet<_> = AgentFileRepository::builder()
            .connection(transaction)
            .build()
            .referenced_locations(locations.clone())
            .await?
            .into_iter()
            .collect();
        let orphaned = locations
            .into_iter()
            .filter(|location| !referenced.contains(location))
            .collect();
        save_batch(write, CleanupKind::Orphaned, expected, progress, orphaned).await
    })
    .await
}

fn scan_page(
    page: StoredFilePage,
    progress: &mut space_cleanup::Model,
) -> anyhow::Result<Vec<String>> {
    anyhow::ensure!(
        page.files.len() <= AGENT_FILE_CLEANUP_BATCH_SIZE,
        "Storage exceeded the page limit"
    );
    anyhow::ensure!(
        page.next_cursor.is_none() || page.next_cursor != progress.cursor,
        "Storage did not advance its cursor"
    );
    let cutoff = progress
        .cutoff_at
        .ok_or_else(|| anyhow::anyhow!("Cleanup has no cutoff"))?;
    let cutoff = wire_time(cutoff);
    let age = Duration::from_millis(cutoff.unsigned_abs());
    let before = if cutoff >= 0 {
        UNIX_EPOCH.checked_add(age)
    } else {
        UNIX_EPOCH.checked_sub(age)
    }
    .ok_or_else(|| anyhow::anyhow!("Cleanup cutoff is out of range"))?;
    let locations = page
        .files
        .into_iter()
        .filter(|file| file.modified < before)
        .map(|file| file.location)
        .collect();
    progress.cursor = page.next_cursor;
    if progress.cursor.is_none() {
        progress.cutoff_at = None;
    }
    Ok(locations)
}

async fn save_batch(
    write: &mut Write<'_>,
    kind: CleanupKind,
    expected: space_cleanup::Model,
    progress: space_cleanup::Model,
    locations: Vec<String>,
) -> Result<(space_cleanup::Model, Vec<space_cleanup_file::Model>), AgentFileCleanupError> {
    let transaction = write.transaction();
    let previous = lock_progress(transaction, progress.id).await?;
    let files = CleanupFileRepository::builder()
        .connection(transaction)
        .build();
    let inserted = files.enqueue(progress.id, locations).await?;
    let mut refs: Vec<_> = inserted
        .into_iter()
        .map(|row| object_refs("cleanup_file", row.id, None))
        .collect();
    let repository = CleanupRepository::builder().connection(transaction).build();
    let progress = if previous.cursor == expected.cursor
        && previous.cutoff_at == expected.cutoff_at
        && (previous.cursor != progress.cursor || previous.cutoff_at != progress.cutoff_at)
    {
        refs.push(object_refs("cleanup", progress.id, None));
        repository.save(progress).await?
    } else {
        previous
    };
    let pending = files.pending(progress.id).await?;
    if !refs.is_empty() {
        write.record_system(kind.operation(), refs);
    }
    Ok((progress, pending))
}

async fn run_write<T>(
    state: &LibraryState,
    operation: impl AsyncFnOnce(&mut Write<'_>) -> Result<T, AgentFileCleanupError>,
) -> Result<T, AgentFileCleanupError> {
    state
        .run_write(async |write| {
            write.begin_server_operation()?;
            write.finish_without_record();
            operation(write).await
        })
        .await
}

async fn abandoned_group(
    state: &LibraryState,
    tenant: Uuid,
    ids: Vec<Uuid>,
    progress_id: Uuid,
) -> Result<(), AgentFileCleanupError> {
    let tenant = tenant.to_string();
    run_write(state, async |write| {
        let transaction = write.transaction();
        // A deleted tenant keeps its rows; skip it so later groups and progress continue.
        let Some(_) = TenantRepository::builder()
            .connection(transaction)
            .build()
            .lock_for_write(&tenant)
            .await?
        else {
            return Ok(());
        };
        let deleted = AgentFileRepository::builder()
            .connection(transaction)
            .build()
            .delete_abandoned(ids)
            .await?;
        CleanupFileRepository::builder()
            .connection(transaction)
            .build()
            .enqueue(
                progress_id,
                deleted
                    .iter()
                    .map(|file| file.storage_key.clone())
                    .collect(),
            )
            .await?;
        for file in deleted {
            write.record(
                WriteOperation::RemoveAbandonedAgentFiles,
                &tenant,
                vec![agent_file_refs(&file)],
            );
        }
        Ok(())
    })
    .await
}

async fn lock_progress(
    transaction: &DatabaseTransaction,
    id: Uuid,
) -> Result<space_cleanup::Model, AgentFileCleanupError> {
    let query = space_cleanup::Entity::find_by_id(id);
    let query = if transaction.get_database_backend() == DbBackend::Postgres {
        query.lock(LockType::NoKeyUpdate)
    } else {
        query
    };
    query
        .one(transaction)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Cleanup progress is missing").into())
}
