//! The packs a rendition is stored from and the writes that record a preview attempt's outcome.

use std::future::ready;
use std::result::Result as StdResult;
use std::time::{Duration, SystemTime};

use anyhow::{Result, anyhow};
use bytes::BufMut;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use futures_util::{FutureExt, StreamExt, stream};
use lorebay_renderer::{Facts, Pack, PreviewText, write_pack};
use lorebay_storage::{
    ByteStream, Location, PurgeClass, StorageError, covering_tombstones, lock_scope_for_publish,
    record_bytes, take_bytes,
};
use sea_orm::sea_query::LockType;
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::agent_file_stores::{PreparedText, scope_chain, text_location, version_scopes};
use super::super::agent_files::agent_file_refs;
use super::super::request_decide::database_now;
use super::super::tenants::lock_live_job_tenant;
use super::dispatch::AttemptFailure;
use super::kinds::Reason;
use super::{RenditionState, TEXT_PART};
use crate::entity::{render_job, space_agent_file as file, space_agent_file_version as version};
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, RenderJobRepository,
    file_text::FileTextRepository,
};
use crate::{Write, WriteOperation};

/// Which failure ends an attempt.
#[derive(Clone, Copy, Debug)]
pub(super) enum Failing {
    Attempt {
        id: Uuid,
        over_bound: bool,
        reason: Reason,
    },
    /// The last attempt's claim lapsed without an answer.
    Lapsed,
}

/// A converted rendition's pack, the parts its index names and its facts.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Rendition {
    pub bytes: Vec<u8>,
    pub parts: u32,
    pub facts: Facts,
}

/// A rendition on its way to storage: its pack's `size` bytes as they arrive, then its facts.
#[derive(TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct RenditionStream {
    pub bytes: ByteStream<'static>,
    pub parts: u32,
    pub size: u64,
    pub facts: BoxFuture<'static, Result<Facts, AttemptFailure>>,
}

impl From<Rendition> for RenditionStream {
    fn from(rendition: Rendition) -> Self {
        Self {
            parts: rendition.parts,
            size: rendition.bytes.len() as u64,
            bytes: stream::iter([Ok(rendition.bytes.into())]).boxed(),
            facts: ready(Ok(rendition.facts)).boxed(),
        }
    }
}

/// Packs `text` as a `text` rendition keeping `facts`, refusing one that passes `bound` while its JSON is written.
pub(super) fn pack_text(
    text: &PreviewText,
    facts: Facts,
    bound: u64,
) -> Result<Rendition, AttemptFailure> {
    let limit = usize::try_from(bound).unwrap_or(usize::MAX);
    let mut json = Vec::new().limit(limit).writer();
    serde_json::to_writer(&mut json, text).map_err(|error| {
        // The writer fails only for a write past its limit.
        if error.is_io() {
            AttemptFailure::OverBound
        } else {
            AttemptFailure::Failed(error.into())
        }
    })?;
    let mut pack = Pack::default();
    pack.part(
        TEXT_PART,
        "application/json",
        json.into_inner().into_inner(),
    );
    let bytes =
        write_pack(pack).map_err(|error| AttemptFailure::Failed(anyhow!(error.to_string())))?;
    if bytes.len() as u64 > bound {
        return Err(AttemptFailure::OverBound);
    }
    Ok(Rendition {
        bytes,
        parts: 1,
        facts,
    })
}

/// Reserves the attempt's location for the purge job before any byte is written there.
pub(super) async fn reserve_rendition(
    write: &mut Write<'_>,
    job: &render_job::Model,
    (attempt, location): (Uuid, &Location),
) -> Result<bool> {
    write.begin_server_operation()?;
    let leftovers = write.state().settings().core.files.preview_work.leftovers;
    let tx = write.transaction();
    let current = RenderJobRepository::builder()
        .connection(tx)
        .build()
        .lock(job.id)
        .await?
        .is_some_and(|row| is_current(&row, attempt));
    let stands = current && version_stands(tx, job.version_id).await?.is_some();
    if stands {
        let due = SystemTime::from(database_now(tx).await?) + leftovers;
        record_bytes(tx, location, PurgeClass::Hour, due).await?;
    }
    write.finish_without_record();
    Ok(stands)
}

/// Distinguishes a text-swap failure so the caller can retry recording the rendition without text.
pub(super) enum RecordError {
    Rendition(anyhow::Error),
    Text(anyhow::Error),
}

impl From<anyhow::Error> for RecordError {
    fn from(error: anyhow::Error) -> Self {
        Self::Rendition(error)
    }
}

/// Records the attempt's stored rendition, unless its version, key or claim went meanwhile.
pub(super) async fn record_rendition(
    write: &mut Write<'_>,
    job: &render_job::Model,
    (attempt, location): (Uuid, &Location),
    (size, parts, facts): (u64, u32, &Facts),
    new_text: Option<&PreparedText>,
) -> StdResult<(), RecordError> {
    let Some(locked) = lock_for_change(write, job).await? else {
        write.finish_without_record();
        return Ok(());
    };
    let tx = write.transaction();
    let live = locked.version.completed_at.is_some() && locked.version.erased_at.is_none();
    // A rendition without a part reserved no location to take.
    let lost = !is_current(&locked.job, attempt)
        || !live
        || (parts > 0
            && !take_bytes(tx, location)
                .await
                .map_err(anyhow::Error::from)?);
    if lost {
        write.finish_without_record();
        return Ok(());
    }
    let now = database_now(tx).await.map_err(anyhow::Error::from)?;
    if let Some(prepared) = new_text {
        let leftovers = write.state().settings().core.files.preview_work.leftovers;
        swap_version_text(tx, &locked.version, prepared, now, leftovers)
            .await
            .map_err(RecordError::Text)?;
    }
    let facts = serde_json::to_value(facts).map_err(anyhow::Error::from)?;
    RenderJobRepository::builder()
        .connection(tx)
        .build()
        .record(
            job.id,
            (
                i64::try_from(size).map_err(anyhow::Error::from)?,
                i32::try_from(parts).map_err(anyhow::Error::from)?,
                facts,
            ),
            now.fixed_offset(),
        )
        .await
        .map_err(anyhow::Error::from)?;
    record_change(write, &locked, RenditionState::Recorded);
    Ok(())
}

async fn swap_version_text(
    tx: &DatabaseTransaction,
    version: &version::Model,
    prepared: &PreparedText,
    now: DateTime<Utc>,
    leftovers: Duration,
) -> Result<()> {
    if !take_bytes(tx, &prepared.location).await? {
        return Ok(());
    }
    if let Some(old_key) = version.text_storage_key.as_deref()
        && let Some(old_location) = text_location(old_key)?
    {
        let due = SystemTime::from(now) + leftovers;
        record_bytes(tx, &old_location, PurgeClass::Hour, due).await?;
    }
    let mut active = version.clone().into_active_model();
    FileTextRepository(tx)
        .delete(version.tenant_id, &[version.id])
        .await?;
    active.text_storage_key = Set(Some(prepared.location.as_str().to_owned()));
    active.text_indexed_at = Set(None);
    active.text_visibility_verified = Set(prepared.visibility_verified.then_some(true));
    active.text_size = Set(Some(i64::try_from(prepared.plain_size)?));
    active.hidden_runs = Set(Some(i64::try_from(prepared.hidden_runs)?));
    AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .update(active)
        .await?;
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
    let (ends, over_bound, reason) = match failing {
        Failing::Attempt {
            id,
            over_bound,
            reason,
        } => (is_current(row, id), over_bound, reason),
        Failing::Lapsed => (
            row.state == RenditionState::Pending.as_str()
                && row.attempts >= write.state().settings().core.preview_tries
                && row.claimed_until.is_some_and(|until| until < now),
            false,
            Reason::Failed,
        ),
    };
    if !ends {
        write.finish_without_record();
        return Ok(false);
    }
    let jobs = RenderJobRepository::builder().connection(tx).build();
    if over_bound || row.attempts >= write.state().settings().core.preview_tries {
        jobs.fail(job.id, reason.code(), now).await?;
        record_change(write, &locked, RenditionState::Failed);
    } else {
        jobs.release(job.id, now).await?;
        write.finish_without_record();
    }
    Ok(true)
}

/// Takes a claimed attempt back uncounted when the renderer didn't start it; it is due again after `wait`.
pub(super) async fn hand_back(
    write: &mut Write<'_>,
    job: &render_job::Model,
    attempt: Uuid,
    wait: Duration,
) -> Result<()> {
    write.begin_server_operation()?;
    let tx = write.transaction();
    let jobs = RenderJobRepository::builder().connection(tx).build();
    if let Some(row) = jobs.lock(job.id).await?
        && is_current(&row, attempt)
    {
        let now = database_now(tx).await.map_err(anyhow::Error::from)?;
        let until = (now + wait).fixed_offset();
        jobs.hand_back(&row, (now.fixed_offset(), until)).await?;
    }
    write.finish_without_record();
    Ok(())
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
        .in_tenant_by_id((job.tenant_id, job.file_id), Some(LockType::Update))
        .await?
    else {
        return Ok(None);
    };
    let Some(version) = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .in_tenant_by_id((job.tenant_id, job.version_id), Some(LockType::Update))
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

pub(super) fn is_current(row: &render_job::Model, attempt: Uuid) -> bool {
    row.state == RenditionState::Pending.as_str() && row.attempt_id == Some(attempt)
}

/// The version's row while it stands: completed, not erased and under no tombstone.
pub(super) async fn version_stands(
    tx: &DatabaseTransaction,
    id: Uuid,
) -> Result<Option<version::Model>> {
    let Some(row) = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .by_id(id, false)
        .await?
        .filter(|row| row.completed_at.is_some() && row.erased_at.is_none())
    else {
        return Ok(None);
    };
    let stands = covering_tombstones(tx, &version_scopes(&row))
        .await?
        .is_empty();
    Ok(stands.then_some(row))
}

fn record_change(write: &mut Write<'_>, locked: &Locked, state: RenditionState) {
    if locked.file.proposal_id.is_some() && locked.file.knowledge_name.is_none() {
        write.finish_without_record();
        return;
    }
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
