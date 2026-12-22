//! The pack of a text rendition and the writes that record a preview attempt's outcome.

use std::io;
use std::time::{Duration, SystemTime};

use anyhow::{Result, anyhow};
use lorebay_renderer::{Pack, PreviewText, RenditionKind, write_pack};
use lorebay_storage::{
    Location, PurgeClass, StorageError, covering_tombstones, lock_scope_for_publish, record_bytes,
    take_bytes,
};
use sea_orm::DatabaseTransaction;
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::agent_file_stores::{scope_chain, version_scopes};
use super::super::agent_files::agent_file_refs;
use super::super::request_decide::database_now;
use super::super::tenants::lock_live_job_tenant;
use super::dispatch::AttemptFailure;
use super::kinds::Reason;
use super::{RenditionState, TEXT_PART};
use crate::entity::{render_job, space_agent_file as file, space_agent_file_version as version};
use crate::repository::{AgentFileRepository, AgentFileVersionRepository, RenderJobRepository};
use crate::{Write, WriteOperation};

pub(super) const MAX_JOB_ATTEMPTS: i16 = 3;

/// Which failure ends an attempt.
#[derive(Clone, Copy, Debug)]
pub(super) enum Failing {
    Attempt {
        id: Uuid,
        over_bound: bool,
    },
    /// The last attempt's claim lapsed without an answer.
    Lapsed,
}

/// A converted rendition's pack and the parts its index names.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Rendition {
    pub bytes: Vec<u8>,
    pub parts: u32,
}

/// Packs `text` as a `text` rendition, refusing one that passes its bound while its JSON is written.
pub(super) fn pack_text(text: &PreviewText) -> Result<Rendition, AttemptFailure> {
    let bound = RenditionKind::Text.bound_limit();
    let mut json = BoundedBytes {
        bytes: Vec::new(),
        limit: usize::try_from(bound).unwrap_or(usize::MAX),
    };
    serde_json::to_writer(&mut json, text).map_err(|error| {
        // The writer fails only for a write past its limit.
        if error.is_io() {
            AttemptFailure::OverBound
        } else {
            AttemptFailure::Failed(error.into())
        }
    })?;
    let mut pack = Pack::default();
    pack.part(TEXT_PART, "application/json", json.bytes);
    let bytes =
        write_pack(pack).map_err(|error| AttemptFailure::Failed(anyhow!(error.to_string())))?;
    if bytes.len() as u64 > bound {
        return Err(AttemptFailure::OverBound);
    }
    Ok(Rendition { bytes, parts: 1 })
}

/// Reserves the attempt's location for the purge job before any byte is written there.
pub(super) async fn reserve_rendition(
    write: &mut Write<'_>,
    job: &render_job::Model,
    (attempt, location): (Uuid, &Location),
) -> Result<bool> {
    write.begin_server_operation()?;
    let tx = write.transaction();
    let current = RenderJobRepository::builder()
        .connection(tx)
        .build()
        .lock(job.id)
        .await?
        .is_some_and(|row| is_current(&row, attempt));
    let stands = current && version_stands(tx, job.version_id).await?;
    if stands {
        let due = SystemTime::from(database_now(tx).await?) + BYTES_DUE;
        record_bytes(tx, location, PurgeClass::Hour, due).await?;
    }
    write.finish_without_record();
    Ok(stands)
}

/// Records the attempt's stored rendition, unless its version, key or claim went meanwhile.
pub(super) async fn record_rendition(
    write: &mut Write<'_>,
    job: &render_job::Model,
    (attempt, location): (Uuid, &Location),
    (size, parts): (usize, u32),
) -> Result<()> {
    let Some(locked) = lock_for_change(write, job).await? else {
        write.finish_without_record();
        return Ok(());
    };
    let tx = write.transaction();
    let live = locked.version.completed_at.is_some() && locked.version.erased_at.is_none();
    if !is_current(&locked.job, attempt) || !live || !take_bytes(tx, location).await? {
        write.finish_without_record();
        return Ok(());
    }
    let now = database_now(tx).await?.fixed_offset();
    RenderJobRepository::builder()
        .connection(tx)
        .build()
        .record(job.id, (i64::try_from(size)?, i32::try_from(parts)?), now)
        .await?;
    record_change(write, &locked, RenditionState::Recorded);
    Ok(())
}

/// Ends a failed attempt, failing the job on its last one; false when the job was left as it was.
pub(super) async fn fail_job(
    write: &mut Write<'_>,
    job: &render_job::Model,
    failing: Failing,
) -> Result<bool> {
    let Some(locked) = lock_for_change(write, job).await? else {
        write.finish_without_record();
        return Ok(false);
    };
    let tx = write.transaction();
    let now = database_now(tx).await?.fixed_offset();
    let row = &locked.job;
    let (ends, over_bound) = match failing {
        Failing::Attempt { id, over_bound } => (is_current(row, id), over_bound),
        Failing::Lapsed => (
            row.state == RenditionState::Pending.as_str()
                && row.attempts >= MAX_JOB_ATTEMPTS
                && row.claimed_until.is_some_and(|until| until < now),
            false,
        ),
    };
    if !ends {
        write.finish_without_record();
        return Ok(false);
    }
    let jobs = RenderJobRepository::builder().connection(tx).build();
    if over_bound || row.attempts >= MAX_JOB_ATTEMPTS {
        jobs.fail(job.id, Reason::Failed.code(), now).await?;
        record_change(write, &locked, RenditionState::Failed);
    } else {
        jobs.release(job.id, now).await?;
        write.finish_without_record();
    }
    Ok(true)
}

const BYTES_DUE: Duration = Duration::from_secs(3600);

/// Bytes that refuse a write past `limit`, so no more than that is ever held.
struct BoundedBytes {
    bytes: Vec<u8>,
    limit: usize,
}

impl io::Write for BoundedBytes {
    fn write(&mut self, part: &[u8]) -> io::Result<usize> {
        if part.len() > self.limit - self.bytes.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.bytes.extend_from_slice(part);
        Ok(part.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Locked {
    file: file::Model,
    version: version::Model,
    job: render_job::Model,
}

/// Locks the tenant, the file, the version's keys and the job, the order every change takes.
async fn lock_for_change(write: &mut Write<'_>, job: &render_job::Model) -> Result<Option<Locked>> {
    write.begin_server_operation_as(WriteOperation::AddRenditions)?;
    let tx = write.transaction();
    if !lock_live_job_tenant(tx, job.tenant_id).await? {
        return Ok(None);
    }
    let Some(file) = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .lock_by_id(job.file_id)
        .await?
    else {
        return Ok(None);
    };
    let Some(version) = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .by_id(job.version_id, false)
        .await?
    else {
        return Ok(None);
    };
    match lock_scope_for_publish(tx, &scope_chain(&version)?).await {
        Ok(()) => {}
        Err(StorageError::ScopeErased(_)) => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let job = RenderJobRepository::builder()
        .connection(tx)
        .build()
        .lock(job.id)
        .await?;
    Ok(job.map(|job| Locked { file, version, job }))
}

fn is_current(row: &render_job::Model, attempt: Uuid) -> bool {
    row.state == RenditionState::Pending.as_str() && row.attempt_id == Some(attempt)
}

async fn version_stands(tx: &DatabaseTransaction, id: Uuid) -> Result<bool> {
    let Some(row) = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .by_id(id, false)
        .await?
        .filter(|row| row.completed_at.is_some() && row.erased_at.is_none())
    else {
        return Ok(false);
    };
    Ok(covering_tombstones(tx, &version_scopes(&row))
        .await?
        .is_empty())
}

fn record_change(write: &mut Write<'_>, locked: &Locked, state: RenditionState) {
    let mut refs = agent_file_refs(&locked.file);
    refs.version = locked.version.version_number;
    write.record_metadata(
        WriteOperation::AddRenditions,
        &locked.job.tenant_id.to_string(),
        vec![refs],
        [
            ("rendition".into(), json!(locked.job.rendition_kind)),
            ("state".into(), json!(state.preview_state())),
        ]
        .into(),
    );
}
