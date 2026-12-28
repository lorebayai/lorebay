//! The bytes of a version or store, for the renderer sidecar rendering one attempt of it.

use anyhow::Result;
use chrono::{DateTime, Utc};
use lorebay_renderer::RenditionKind;
use lorebay_storage::{ByteStream, covering_tombstones};
use lorebay_types::{Secret, sha256_hex};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::super::agent_file_stores::{version_bytes, version_scopes};
use super::super::request_decide::database_now;
use super::RenditionState;
use super::kinds::rendition_name;
use super::read::gone_since_read;
use super::renditions::version_stands;
use crate::entity::space_agent_file_version as version;
use crate::repository::{AgentFileVersionRepository, RenderJobRepository};
use crate::{AgentFileError, FileStreams, LibraryState};

/// The size and bytes of the version that the attempt `attempt` renders, for a caller holding its grant.
/// `None` for an ended or unknown attempt, a wrong grant or a removed version, which a caller can't tell apart.
pub async fn read_render_source(
    state: &LibraryState,
    streams: &FileStreams,
    attempt: Uuid,
    grant: &Secret<String>,
) -> Result<Option<(u64, ByteStream<'static>)>> {
    let hash = sha256_hex(grant.expose());
    let found = state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            let jobs = RenderJobRepository::builder().connection(tx).build();
            let Some(job) = jobs.by_attempt(attempt).await? else {
                return Ok(None);
            };
            let now = database_now(tx).await?;
            let current = job.state == RenditionState::Pending.as_str()
                && job.claimed_until.is_some_and(|until| until > now)
                && job.grant_hash.as_ref() == Some(&hash);
            if !current {
                return Ok(None);
            }
            let version = version_stands(tx, job.version_id).await?;
            Ok::<_, anyhow::Error>(version.map(|version| (version, job.size)))
        })
        .await?;
    stream_source(streams, found).await
}

/// The size and bytes of the open store `store` for an extract attempt holding its grant.
/// `None` when the store is not `scanning`, its grant does not match or lapsed, or a tombstone covers it.
pub async fn read_store_render_source(
    state: &LibraryState,
    streams: &FileStreams,
    store: Uuid,
    grant: &Secret<String>,
) -> Result<Option<(u64, ByteStream<'static>)>> {
    let hash = sha256_hex(grant.expose());
    let found = state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            let jobs = RenderJobRepository::builder().connection(tx).build();
            let Some(job) = jobs
                .for_version(store)
                .await?
                .into_iter()
                .find(|job| job.rendition_kind == rendition_name(RenditionKind::Extract))
            else {
                return Ok(None);
            };
            let now = database_now(tx).await?;
            let current = job.state == RenditionState::Pending.as_str()
                && job.claimed_until.is_some_and(|until| until > now)
                && job.grant_hash.as_ref() == Some(&hash);
            if !current {
                return Ok(None);
            }
            let version = store_stands(tx, store, now).await?;
            Ok::<_, anyhow::Error>(version.map(|version| (version, job.size)))
        })
        .await?;
    stream_source(streams, found).await
}

async fn store_stands(
    tx: &DatabaseTransaction,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<version::Model>> {
    let Some(row) = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .by_id(id, false)
        .await?
        .filter(|row| {
            row.completed_at.is_none()
                && row.refused_at.is_none()
                && row.erased_at.is_none()
                && row
                    .expires_at
                    .is_some_and(|expires| expires > now.fixed_offset())
        })
    else {
        return Ok(None);
    };
    let stands = covering_tombstones(tx, &version_scopes(&row))
        .await?
        .is_empty();
    Ok(stands.then_some(row))
}

async fn stream_source(
    streams: &FileStreams,
    found: Option<(version::Model, i64)>,
) -> Result<Option<(u64, ByteStream<'static>)>> {
    let Some((version, size)) = found else {
        return Ok(None);
    };
    match version_bytes(streams, &version)
        .await
        .map_err(gone_since_read)
    {
        Ok(bytes) => Ok(Some((u64::try_from(size)?, bytes))),
        Err(AgentFileError::NotFound) => Ok(None),
        Err(error) => Err(error.into()),
    }
}
