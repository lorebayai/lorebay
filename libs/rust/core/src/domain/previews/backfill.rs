use std::collections::HashSet;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_renderer::RenditionKind;
use sea_orm::prelude::DateTimeWithTimeZone;
use tokio::time::sleep;
use uuid::Uuid;

use super::super::request_decide::database_now;
use super::consumer::create_jobs;
use super::dispatch::converted_pairs;
use super::kinds::{Planned, plan, rendition_name};
use crate::repository::{AgentFileVersionRepository, NamedVersion, RenderJobRepository};
use crate::{LibrarySettings, LibraryState, PREVIEWS_SURFACE};

const PREVIEW_BACKFILL_LEASE: LeaseKey = LeaseKey::new(23);

/// One fewer than `capacity.previews_at_once`, at least 1 so an upload's job finds a free place without stalling backfill.
fn pending_limit(previews_at_once: usize) -> usize {
    previews_at_once.saturating_sub(1).max(1)
}

/// Makes the preview jobs that retained versions lack, at start and once a day.
pub(crate) struct PreviewBackfillJob;

impl Job for PreviewBackfillJob {
    fn key(&self) -> &str {
        "core.preview_backfill"
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::Leased(PREVIEW_BACKFILL_LEASE)
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let state = context
                .parts()
                .get::<LibraryState>()
                .context("Core state is missing")?;
            let tick = context.clone();
            every(
                context,
                state.settings().core.paces.preview_backfill,
                async move || pass(&tick).await,
            )
            .await
        })
    }
}

async fn pass(context: &JobContext) -> Result<()> {
    let state = context
        .parts()
        .get::<LibraryState>()
        .context("Core state is missing")?;
    if !state.settings().released.contains(PREVIEWS_SURFACE) {
        return Ok(());
    }
    let mut before = None;
    while !context.is_stopping() {
        let versions = context.step(versions_page(&state, before)).await?;
        let Some(last) = versions.last() else {
            break;
        };
        before = Some((last.completed_at, last.id));
        let made = context.step(made_jobs(&state, &versions)).await?;
        for version in &versions {
            fill(context, &state, version, &made).await?;
        }
    }
    Ok(())
}

async fn versions_page(
    state: &LibraryState,
    before: Option<(DateTimeWithTimeZone, Uuid)>,
) -> Result<Vec<NamedVersion>> {
    state
        .run_server_read(async |handle| {
            let versions = AgentFileVersionRepository::builder()
                .connection(handle.transaction())
                .build()
                .newest_named(before, state.settings().core.preview_backfill_batch)
                .await?;
            Ok(versions)
        })
        .await
}

/// The `(version, rendition kind)` of the jobs the versions have.
async fn made_jobs(
    state: &LibraryState,
    versions: &[NamedVersion],
) -> Result<HashSet<(Uuid, String)>> {
    let ids: Vec<_> = versions.iter().map(|version| version.id).collect();
    state
        .run_server_read(async |handle| {
            let made = RenderJobRepository::builder()
                .connection(handle.transaction())
                .build()
                .rendition_kinds(&ids)
                .await?;
            Ok(made.into_iter().collect())
        })
        .await
}

/// Makes the jobs the version lacks, one at a time; a version that can't be done is passed by.
async fn fill(
    context: &JobContext,
    state: &LibraryState,
    version: &NamedVersion,
    made: &HashSet<(Uuid, String)>,
) -> Result<()> {
    let (number, missing) = match missing_jobs(version, state.settings(), made) {
        Ok(missing) => missing,
        Err(error) => {
            tracing::warn!(%error, version = %version.id, "could not read a version to backfill");
            return Ok(());
        }
    };
    for kind in missing {
        if !wait_for_room(context, state).await? {
            return Ok(());
        }
        let job = make_job(state, (version.file_id, number), kind);
        if let Err(error) = context.step(job).await {
            tracing::warn!(%error, version = %version.id, "could not make a preview job");
            return Ok(());
        }
    }
    Ok(())
}

/// The version's number and the renditions it has no job for, in the order they are planned.
fn missing_jobs(
    version: &NamedVersion,
    settings: &LibrarySettings,
    made: &HashSet<(Uuid, String)>,
) -> Result<(i64, Vec<RenditionKind>)> {
    let number = version.version_number.context("version has no number")?;
    let size = u64::try_from(version.size.context("version has no size")?)?;
    let scanned = version.scanned == Some(true);
    let sizes = (size, settings.core.files.largest_preview);
    let renderer = &settings.preview_kinds;
    let Planned::Jobs(_, mut kinds) = plan(&version.file_name, sizes, renderer, scanned) else {
        return Ok((number, Vec::new()));
    };
    kinds.retain(|&kind| !made.contains(&(version.id, rendition_name(kind).to_owned())));
    Ok((number, kinds))
}

/// Waits until fewer than `pending_limit` jobs are pending; `false` when the job is stopping.
async fn wait_for_room(context: &JobContext, state: &LibraryState) -> Result<bool> {
    let pairs = converted_pairs(&state.settings().preview_kinds);
    let limit = pending_limit(state.settings().core.previews_at_once.get());
    while !context.is_stopping() {
        if context.step(pending_jobs(state, &pairs, limit)).await? < limit {
            return Ok(true);
        }
        tokio::select! {
            () = context.stopped() => {}
            () = sleep(state.settings().core.paces.preview_retry) => {}
        }
    }
    Ok(false)
}

async fn pending_jobs(state: &LibraryState, pairs: &[(&str, &str)], limit: usize) -> Result<usize> {
    state
        .run_server_read(async |handle| {
            let count = RenderJobRepository::builder()
                .connection(handle.transaction())
                .build()
                .pending_count(pairs, limit as u64)
                .await?;
            Ok(count)
        })
        .await
}

async fn make_job(state: &LibraryState, version: (Uuid, i64), kind: RenditionKind) -> Result<()> {
    state
        .run_write(async |write| {
            write.begin_server_operation()?;
            let tx = write.transaction();
            // Dated at upload, the job would be claimed ahead of uploads already waiting.
            let now = database_now(tx).await?;
            let settings = state.settings();
            let planning = (
                settings.preview_kinds.as_slice(),
                settings.core.files.largest_preview,
            );
            create_jobs(tx, version, planning, Some(kind), now).await?;
            write.finish_without_record();
            Ok(())
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::pending_limit;

    #[test]
    fn pending_limit_follows_previews_at_once() {
        assert_eq!(pending_limit(1), 1);
        assert_eq!(pending_limit(4), 3);
        assert_eq!(pending_limit(12), 11);
    }
}
