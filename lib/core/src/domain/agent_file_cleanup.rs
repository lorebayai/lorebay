use std::collections::HashSet;
use std::time::{Duration, UNIX_EPOCH};

use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use tokio::time::timeout;
use typed_builder::TypedBuilder;

use crate::entity::{space_cleanup, space_cleanup_file};
use crate::repository::{AgentFileRepository, CleanupFileRepository, CleanupRepository};
use crate::{FilePage, LibraryState, StoredFilePage, WriteOperation};

use super::time::now_millis;

pub const AGENT_FILE_CLEANUP_BATCH_SIZE: usize = 100;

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
        let _guard = state.cleanup.lock().await;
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
            CleanupKind::Abandoned => abandoned_batch(state, kind, progress).await?,
            CleanupKind::Orphaned => orphaned_batch(state, kind, progress).await?,
        };
    }
    for file in &pending {
        state.storage.delete(&file.storage_key).await?;
        *removed += 1;
    }
    if !pending.is_empty() {
        run_write(state, kind, async |transaction| {
            CleanupFileRepository::builder()
                .connection(transaction)
                .build()
                .acknowledge(pending.into_iter().map(|file| file.id).collect())
                .await?;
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
    run_write(state, kind, async |transaction| {
        let repository = CleanupRepository::builder().connection(transaction).build();
        let mut progress = repository.load(kind.name()).await?;
        let pending = CleanupFileRepository::builder()
            .connection(transaction)
            .build()
            .pending(&progress.id)
            .await?;
        if pending.is_empty() && progress.cutoff_at.is_none() {
            let age =
                i64::try_from(kind.lifetime(state).as_millis()).map_err(anyhow::Error::from)?;
            progress.cutoff_at = Some(now_millis()?.saturating_sub(age));
            progress = repository.save(progress).await?;
        }
        Ok((progress, pending))
    })
    .await
}

async fn abandoned_batch(
    state: &LibraryState,
    kind: CleanupKind,
    mut progress: space_cleanup::Model,
) -> Result<(space_cleanup::Model, Vec<space_cleanup_file::Model>), AgentFileCleanupError> {
    run_write(state, kind, async |transaction| {
        let repository = AgentFileRepository::builder()
            .connection(transaction)
            .build();
        let candidates = repository
            .abandoned(
                progress
                    .cutoff_at
                    .ok_or_else(|| anyhow::anyhow!("Cleanup has no cutoff"))?,
                progress.cursor.as_deref(),
                AGENT_FILE_CLEANUP_BATCH_SIZE as u64,
            )
            .await?;
        progress.cursor = candidates.last().map(|file| file.id.clone());
        if candidates.len() < AGENT_FILE_CLEANUP_BATCH_SIZE {
            progress.cutoff_at = None;
            progress.cursor = None;
        }
        let locations = repository
            .delete_abandoned(candidates.into_iter().map(|file| file.id).collect())
            .await?;
        save_batch(transaction, progress, locations).await
    })
    .await
}

async fn orphaned_batch(
    state: &LibraryState,
    kind: CleanupKind,
    mut progress: space_cleanup::Model,
) -> Result<(space_cleanup::Model, Vec<space_cleanup_file::Model>), AgentFileCleanupError> {
    let page = state
        .storage
        .list(FilePage {
            cursor: progress.cursor.as_deref(),
            limit: AGENT_FILE_CLEANUP_BATCH_SIZE,
        })
        .await?;
    let locations = scan_page(page, &mut progress)?;
    run_write(state, kind, async |transaction| {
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
        save_batch(transaction, progress, orphaned).await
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
    transaction: &DatabaseTransaction,
    progress: space_cleanup::Model,
    locations: Vec<String>,
) -> Result<(space_cleanup::Model, Vec<space_cleanup_file::Model>), AgentFileCleanupError> {
    let files = CleanupFileRepository::builder()
        .connection(transaction)
        .build();
    files.enqueue(&progress.id, locations).await?;
    let progress = CleanupRepository::builder()
        .connection(transaction)
        .build()
        .save(progress)
        .await?;
    let pending = files.pending(&progress.id).await?;
    Ok((progress, pending))
}

async fn run_write<T>(
    state: &LibraryState,
    kind: CleanupKind,
    operation: impl AsyncFnOnce(&DatabaseTransaction) -> Result<T, AgentFileCleanupError>,
) -> Result<T, AgentFileCleanupError> {
    state
        .run_write(async |write| {
            write.begin_operation(None)?;
            write.require_first_operation()?;
            let result = operation(write.transaction()).await?;
            write.record(kind.operation(), None);
            Ok(result)
        })
        .await
}
