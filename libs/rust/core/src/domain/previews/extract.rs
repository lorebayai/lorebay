//! Claims and settles `extract` jobs for Office uploads before their versions commit.

use std::future::Future;
use std::str::from_utf8;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use futures_util::{StreamExt, TryStreamExt};
use lorebay_jobs::JobContext;
use lorebay_renderer::{Extract, PreviewKind, PreviewRenderer, RenditionKind};
use lorebay_storage::covering_tombstones;
use lorebay_types::{Secret, Sha256};
use tokio::sync::Mutex;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, timeout_at};
use url::Url;
use uuid::Uuid;

use super::super::agent_file_stores::{
    ExtractFence, PreparedText, StoreReport, complete_office_extract, end_scan_refusal,
    new_extract_report, version_bytes, version_scopes, write_texts_object,
};
use super::super::file_scan::{self, ExtractedText, Place, PlainTextBuffer, Verdict};
use super::super::request_decide::database_now;
use super::super::time::now_millis;
use super::dispatch::AttemptFailure;
use super::kinds::{PreviewFileKind, extension, file_kind, renderer_kind, rendition_name};
use super::outage::Outage;
use super::renditions::{MAX_JOB_ATTEMPTS, hand_back, is_current};
use super::rich::refusal;
use crate::entity::{render_job, space_agent_file_version as version};
use crate::repository::{AgentFileRepository, AgentFileVersionRepository, RenderJobRepository};
use crate::text_safety::find_first_secret;
use crate::{
    ActorChannel, AgentFileError, Caller, CallerError, FileStreams, LibraryState,
    PersonSignInLookup, TenantError,
};

/// Wait between `extract` attempts when the renderer cannot be reached.
pub(super) const UNREACHED_EXTRACT_WAIT: Duration = Duration::from_secs(30);

pub(super) fn extract_pairs(offered: &[PreviewKind]) -> Vec<(&'static str, &'static str)> {
    if !offered.contains(&PreviewKind::Office) {
        return Vec::new();
    }
    [
        PreviewFileKind::Document,
        PreviewFileKind::Slides,
        PreviewFileKind::Spreadsheet,
    ]
    .into_iter()
    .map(|kind| (kind.as_str(), rendition_name(RenditionKind::Extract)))
    .collect()
}

pub(super) async fn run_attempt(
    context: &JobContext,
    state: &LibraryState,
    streams: &FileStreams,
    job: &render_job::Model,
    (attempt, grant, deadline, outage, called): (
        Uuid,
        &Secret<String>,
        Instant,
        &Arc<Mutex<Outage>>,
        &AtomicBool,
    ),
) -> Result<()> {
    let Some(result) = until(
        context,
        deadline,
        extract_and_scan(context, state, streams, job, (attempt, grant, called)),
    )
    .await
    else {
        return Ok(());
    };
    if let Err(AttemptFailure::Unreached(error)) = &result
        && outage.lock().await.down(Instant::now())
    {
        tracing::warn!(
            key = "previews.renderer_url",
            %error,
            "the preview renderer is down; its files wait"
        );
    }
    match result {
        Ok(ExtractOutcome::Refusal(error, row, _name)) => {
            settle_refusal(
                (context, state, streams),
                job,
                &row,
                (error, ExtractFence::Attempt(attempt)),
            )
            .await
        }
        Ok(ExtractOutcome::Clean(prepared)) => {
            settle_clean((context, state, streams), job, attempt, prepared).await
        }
        Err(failure) => settle_failure((context, state, streams), job, attempt, failure).await,
    }
}

pub(super) async fn fail_lapsed(
    context: &JobContext,
    state: &LibraryState,
    streams: &FileStreams,
    job: &render_job::Model,
) -> Result<bool> {
    let Some((row, name)) = read_job_store(state, job).await? else {
        return delete_extract_job(context, state, job.id, ExtractFence::Lapsed).await;
    };
    let Some(error) = Verdict::CannotScan(file_scan::Reason::OfficeUnreadable).refusal(&name) else {
        return Ok(false);
    };
    settle_lapsed_refusal((context, state, streams), job, &row, error).await
}

struct PreparedExtract {
    row: version::Model,
    name: String,
    hash: String,
    extracted: ExtractedText,
}

enum ExtractOutcome {
    Clean(PreparedExtract),
    Refusal(AgentFileError, version::Model, String),
}

async fn until<T>(
    context: &JobContext,
    deadline: Instant,
    work: impl Future<Output = Result<T, AttemptFailure>>,
) -> Option<Result<T, AttemptFailure>> {
    tokio::select! {
        () = context.stopped() => None,
        done = timeout_at(deadline, work) => Some(
            done.unwrap_or_else(|error| Err(AttemptFailure::Failed(error.into()))),
        ),
    }
}

async fn extract_and_scan(
    context: &JobContext,
    state: &LibraryState,
    streams: &FileStreams,
    job: &render_job::Model,
    (attempt, grant, called): (Uuid, &Secret<String>, &AtomicBool),
) -> Result<ExtractOutcome, AttemptFailure> {
    let (row, name) = open_store(state, job).await?;
    let extract = request_extract(context, state, job, (&name, attempt, grant, called)).await?;
    let outcome = spawn_blocking(move || {
        let parsed: Extract = {
            let result = serde_json::from_slice(&extract);
            drop(extract);
            result.map_err(anyhow::Error::from)?
        };
        Ok::<_, anyhow::Error>(file_scan::scan_extracted_office(parsed))
    })
    .await
    .map_err(|error| AttemptFailure::Failed(error.into()))?
    .map_err(AttemptFailure::Failed)?
    .ok_or_else(|| AttemptFailure::Failed(anyhow!("renderer extract answer was malformed")))?;
    if let Some(error) = outcome.verdict.refusal(&name) {
        return Ok(ExtractOutcome::Refusal(error, row, name));
    }
    let extracted = outcome
        .extracted
        .ok_or_else(|| AttemptFailure::Failed(anyhow!("missing extracted Office text")))?;
    let (hash, raw_secret) = hash_and_scan_raw(streams, &row, &name).await?;
    if let Some(error) = raw_secret {
        return Ok(ExtractOutcome::Refusal(error, row, name));
    }
    Ok(ExtractOutcome::Clean(PreparedExtract {
        row,
        name,
        hash,
        extracted,
    }))
}

async fn open_store(
    state: &LibraryState,
    job: &render_job::Model,
) -> Result<(version::Model, String), AttemptFailure> {
    read_job_store(state, job)
        .await
        .map_err(AttemptFailure::Failed)?
        .ok_or(AttemptFailure::Refused)
}

async fn read_job_store(
    state: &LibraryState,
    job: &render_job::Model,
) -> Result<Option<(version::Model, String)>> {
    state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            let row = AgentFileVersionRepository::builder()
                .connection(tx)
                .build()
                .by_id(job.version_id, false)
                .await?
                .filter(|row| {
                    row.completed_at.is_none()
                        && row.refused_at.is_none()
                        && row.erased_at.is_none()
                });
            let Some(row) = row else {
                return Ok(None);
            };
            if !covering_tombstones(tx, &version_scopes(&row))
                .await?
                .is_empty()
            {
                return Ok(None);
            }
            let file = AgentFileRepository::builder()
                .connection(tx)
                .build()
                .by_id(job.file_id)
                .await?;
            Ok(file.and_then(|file| file.file_name).map(|name| (row, name)))
        })
        .await
}

async fn request_extract(
    context: &JobContext,
    state: &LibraryState,
    job: &render_job::Model,
    (name, attempt, grant, called): (&str, Uuid, &Secret<String>, &AtomicBool),
) -> Result<Vec<u8>, AttemptFailure> {
    let renderer = context
        .parts()
        .get::<Arc<dyn PreviewRenderer>>()
        .context("Renderer is missing")
        .map_err(AttemptFailure::Failed)?;
    let source = source_url(state, job.version_id)?;
    let kind = file_kind(name).ok_or(AttemptFailure::Refused)?;
    let (preview_kind, file_kind) =
        renderer_kind(kind).ok_or_else(|| AttemptFailure::Failed(anyhow!("no converter")))?;
    if preview_kind != PreviewKind::Office {
        return Err(AttemptFailure::Refused);
    }
    let size = u64::try_from(job.size).map_err(|error| AttemptFailure::Failed(error.into()))?;
    let bound = RenditionKind::Extract.bound_limit();
    let request = lorebay_renderer::RenderRequest::builder()
        .attempt_id(attempt)
        .kind(preview_kind)
        .file_kind(file_kind)
        .size(size)
        .rendition_kind(RenditionKind::Extract)
        .bound(bound)
        .extension(Some(extension(name)))
        .source(source)
        .grant(grant.clone())
        .build();
    called.store(true, Ordering::Relaxed);
    let mut rendered = renderer.render(&request).await.map_err(refusal)?;
    let limit = usize::try_from(bound).unwrap_or(usize::MAX);
    let mut bytes = Vec::new();
    while let Some(chunk) = rendered.bytes.next().await {
        let chunk = chunk.map_err(refusal)?;
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err(AttemptFailure::OverBound);
        }
        bytes.extend_from_slice(&chunk);
    }
    let _ = rendered.facts.await;
    Ok(bytes)
}

fn source_url(state: &LibraryState, store_id: Uuid) -> Result<Url, AttemptFailure> {
    let mut source = state
        .settings()
        .render_source_url
        .as_ref()
        .context("previews.render_source_url is unset")
        .map_err(AttemptFailure::Failed)?
        .clone();
    source.set_path(&format!("/render-sources/stores/{store_id}"));
    Ok(source)
}

async fn hash_and_scan_raw(
    streams: &FileStreams,
    row: &version::Model,
    name: &str,
) -> Result<(String, Option<AgentFileError>), AttemptFailure> {
    let bytes = version_bytes(streams, row).await?;
    let (buffer, hash) = bytes
        .try_fold(
            (PlainTextBuffer::new(), Sha256::new()),
            |(mut buffer, mut hash), chunk| async move {
                hash.update(&chunk);
                buffer.push(&chunk);
                Ok((buffer, hash))
            },
        )
        .await
        .map_err(AgentFileError::from)?;
    let hash = hash.finish_hex();
    let Some(raw) = buffer.finish() else {
        return Ok((hash, None));
    };
    let name = name.to_owned();
    let refusal = spawn_blocking(move || {
        let text = from_utf8(&raw).ok()?;
        let secret = find_first_secret(text)?;
        Verdict::Secret(Place::Line(secret.line)).refusal(&name)
    })
    .await
    .map_err(|error| AttemptFailure::Failed(error.into()))?;
    Ok((hash, refusal))
}

async fn settle_clean(
    (context, state, streams): (&JobContext, &LibraryState, &FileStreams),
    job: &render_job::Model,
    attempt: Uuid,
    prepared: PreparedExtract,
) -> Result<()> {
    let tenant = prepared.row.tenant_id.to_string();
    let written_text = match write_texts_object(
        state,
        streams,
        &tenant,
        (&prepared.row, &prepared.name),
        prepared.extracted,
    )
    .await
    {
        Ok(Some(text)) => text,
        Ok(None) => return Ok(()),
        Err(error) if !error.is_server_fault() => {
            delete_extract_job(context, state, job.id, ExtractFence::Attempt(attempt)).await?;
            return Ok(());
        }
        Err(error) => {
            return settle_failure(
                (context, state, streams),
                job,
                attempt,
                AttemptFailure::Failed(error.into()),
            )
            .await;
        }
    };
    settle_prepared_clean(
        (context, state, streams),
        job,
        attempt,
        (&prepared.row, &prepared.hash, written_text),
    )
    .await
}

async fn settle_prepared_clean(
    (context, state, streams): (&JobContext, &LibraryState, &FileStreams),
    job: &render_job::Model,
    attempt: Uuid,
    (row, hash, written_text): (&version::Model, &str, PreparedText),
) -> Result<()> {
    let caller = match rebuild_caller(state, job, row).await {
        Ok(Some(caller)) => caller,
        Ok(None) => {
            delete_extract_job(context, state, job.id, ExtractFence::Attempt(attempt)).await?;
            return Ok(());
        }
        Err(error) => {
            return settle_failure(
                (context, state, streams),
                job,
                attempt,
                AttemptFailure::Failed(error),
            )
            .await;
        }
    };
    let store = row.id.to_string();
    let reported_at = now_millis()?;
    let report = new_extract_report(
        StoreReport {
            at: None,
            store: &store,
            sent: u64::try_from(job.size)?,
        },
        reported_at,
        attempt,
        (hash.to_owned(), Some(written_text)),
    );
    match complete_office_extract(state, &caller, report).await {
        Ok(_) => Ok(()),
        Err(error) if !error.is_server_fault() => {
            delete_extract_job(context, state, job.id, ExtractFence::Attempt(attempt)).await?;
            Ok(())
        }
        Err(error) => {
            settle_failure(
                (context, state, streams),
                job,
                attempt,
                AttemptFailure::Failed(error.into()),
            )
            .await
        }
    }
}

async fn settle_refusal(
    (context, state, streams): (&JobContext, &LibraryState, &FileStreams),
    job: &render_job::Model,
    row: &version::Model,
    (error, fence): (AgentFileError, ExtractFence),
) -> Result<()> {
    let caller = match rebuild_caller(state, job, row).await {
        Ok(Some(caller)) => caller,
        Ok(None) => {
            delete_extract_job(context, state, job.id, fence).await?;
            return Ok(());
        }
        Err(fault) => {
            return match fence {
                ExtractFence::Attempt(attempt) => {
                    Box::pin(settle_failure(
                        (context, state, streams),
                        job,
                        attempt,
                        AttemptFailure::Failed(fault),
                    ))
                    .await
                }
                ExtractFence::Lapsed => Err(fault),
            };
        }
    };
    let store = row.id.to_string();
    let report = StoreReport {
        at: None,
        store: &store,
        sent: u64::try_from(job.size)?,
    };
    match end_scan_refusal((state, streams), &caller, &report, error, Some(fence)).await {
        Ok(_) => Ok(()),
        Err(error) if !error.is_server_fault() => {
            if matches!(
                error,
                AgentFileError::Caller(_)
                    | AgentFileError::Tenant(_)
                    | AgentFileError::Access(_)
                    | AgentFileError::StoreNameTaken
            ) {
                delete_extract_job(context, state, job.id, fence).await?;
            }
            Ok(())
        }
        Err(fault) => match fence {
            ExtractFence::Attempt(attempt) => {
                Box::pin(settle_failure(
                    (context, state, streams),
                    job,
                    attempt,
                    AttemptFailure::Failed(fault.into()),
                ))
                .await
            }
            ExtractFence::Lapsed => Err(fault.into()),
        },
    }
}

async fn settle_lapsed_refusal(
    (context, state, streams): (&JobContext, &LibraryState, &FileStreams),
    job: &render_job::Model,
    row: &version::Model,
    error: AgentFileError,
) -> Result<bool> {
    let caller = match rebuild_caller(state, job, row).await {
        Ok(Some(caller)) => caller,
        Ok(None) => return delete_extract_job(context, state, job.id, ExtractFence::Lapsed).await,
        Err(_) => return Ok(false),
    };
    let store = row.id.to_string();
    let report = StoreReport {
        at: None,
        store: &store,
        sent: u64::try_from(job.size)?,
    };
    match end_scan_refusal(
        (state, streams),
        &caller,
        &report,
        error,
        Some(ExtractFence::Lapsed),
    )
    .await
    {
        Ok(_) => Ok(true),
        Err(error) if !error.is_server_fault() => {
            if matches!(
                error,
                AgentFileError::Caller(_)
                    | AgentFileError::Tenant(_)
                    | AgentFileError::Access(_)
                    | AgentFileError::StoreNameTaken
            ) {
                return delete_extract_job(context, state, job.id, ExtractFence::Lapsed).await;
            }
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}

async fn settle_failure(
    (context, state, streams): (&JobContext, &LibraryState, &FileStreams),
    job: &render_job::Model,
    attempt: Uuid,
    failure: AttemptFailure,
) -> Result<()> {
    match failure {
        AttemptFailure::Busy => {
            let wait = state.settings().core.paces.preview_retry;
            return context
                .step(state.run_write(async |write| hand_back(write, job, attempt, wait).await))
                .await;
        }
        AttemptFailure::Refused => return Ok(()),
        AttemptFailure::Failed(ref error) => {
            tracing::warn!(%error, job = %job.id, "office extract attempt failed");
        }
        AttemptFailure::Locked
        | AttemptFailure::OverBound
        | AttemptFailure::SourceTooLarge
        | AttemptFailure::Unreached(_) => {}
    }
    let space_unreached = matches!(failure, AttemptFailure::Unreached(_));
    let immediate = matches!(
        failure,
        AttemptFailure::OverBound | AttemptFailure::SourceTooLarge
    );
    let reason = if matches!(failure, AttemptFailure::Locked) {
        file_scan::Reason::Encrypted
    } else {
        file_scan::Reason::OfficeUnreadable
    };
    let ended =
        release_or_finish_extract(context, state, job, attempt, (space_unreached, immediate))
            .await?;
    if ended {
        let Some((row, name)) = read_job_store(state, job).await? else {
            return Ok(());
        };
        if let Some(error) = Verdict::CannotScan(reason).refusal(&name) {
            settle_refusal(
                (context, state, streams),
                job,
                &row,
                (error, ExtractFence::Attempt(attempt)),
            )
            .await?;
        }
    }
    Ok(())
}

async fn release_or_finish_extract(
    context: &JobContext,
    state: &LibraryState,
    job: &render_job::Model,
    attempt: Uuid,
    (space_unreached, immediate): (bool, bool),
) -> Result<bool> {
    context
        .step(state.run_write(async |write| {
            write.begin_server_operation()?;
            let tx = write.transaction();
            let jobs = RenderJobRepository::builder().connection(tx).build();
            let Some(row) = jobs.lock(job.id).await? else {
                write.finish_without_record();
                return Ok(false);
            };
            if !is_current(&row, attempt) {
                write.finish_without_record();
                return Ok(false);
            }
            let now = database_now(tx).await?;
            let finish_store = immediate || row.attempts >= MAX_JOB_ATTEMPTS;
            if !finish_store {
                if space_unreached {
                    let until = (now + UNREACHED_EXTRACT_WAIT).fixed_offset();
                    jobs.space_attempt(&row, (now.fixed_offset(), until)).await?;
                } else {
                    jobs.release(job.id, now.fixed_offset()).await?;
                }
            }
            write.finish_without_record();
            Ok(finish_store)
        }))
        .await
}

async fn delete_extract_job(
    context: &JobContext,
    state: &LibraryState,
    job_id: Uuid,
    fence: ExtractFence,
) -> Result<bool> {
    context
        .step(state.run_write(async |write| {
            write.begin_server_operation()?;
            let tx = write.transaction();
            let jobs = RenderJobRepository::builder().connection(tx).build();
            let Some(row) = jobs.lock(job_id).await? else {
                write.finish_without_record();
                return Ok(false);
            };
            let now = database_now(tx).await?.fixed_offset();
            let matches_fence = match fence {
                ExtractFence::Attempt(attempt) => is_current(&row, attempt),
                ExtractFence::Lapsed => {
                    row.state == super::RenditionState::Pending.as_str()
                        && row.attempts >= MAX_JOB_ATTEMPTS
                        && row.claimed_until.is_some_and(|until| until < now)
                }
            };
            if matches_fence {
                jobs.delete_ids(&[job_id]).await?;
            }
            write.finish_without_record();
            Ok(matches_fence)
        }))
        .await
}

async fn rebuild_caller(
    state: &LibraryState,
    job: &render_job::Model,
    row: &version::Model,
) -> Result<Option<Caller>> {
    if let Some(sign_in) = job.agent_sign_in_id {
        return rebuild_agent_caller(state, job, row, sign_in).await;
    }
    let Some(sign_in) = job.person_sign_in_id else {
        return Ok(None);
    };
    rebuild_person_caller(state, job, row, sign_in).await
}

async fn rebuild_agent_caller(
    state: &LibraryState,
    job: &render_job::Model,
    row: &version::Model,
    sign_in: Uuid,
) -> Result<Option<Caller>> {
    let Some(agent) = row.agent_id else {
        return Ok(None);
    };
    let channel = match job.channel.as_deref() {
        Some("web_api") => Some(ActorChannel::WebApi),
        Some("mcp") => Some(ActorChannel::Mcp),
        None => None,
        Some(_) => return Ok(None),
    };
    let mut caller = match state
        .run_server_read(async |handle| {
            state
                .signed_in_agent(handle.transaction(), row.tenant_id, sign_in, agent)
                .await
        })
        .await
    {
        Ok(Some(caller)) => caller,
        Ok(None) => return Ok(None),
        Err(error) if !is_caller_server_fault(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    caller.agent_session_key = job.agent_session_key.clone();
    caller.channel = channel;
    Ok(Some(caller))
}

async fn rebuild_person_caller(
    state: &LibraryState,
    job: &render_job::Model,
    row: &version::Model,
    sign_in: Uuid,
) -> Result<Option<Caller>> {
    let Some(person) = row.person_id else {
        return Ok(None);
    };
    if row.agent_id.is_some() || row.person_sign_in_id != Some(sign_in) {
        return Ok(None);
    }
    let channel = match job.channel.as_deref() {
        Some("web") => Some(ActorChannel::Web),
        Some("cli") => Some(ActorChannel::Cli),
        None => None,
        Some(_) => return Ok(None),
    };
    let lookup = PersonSignInLookup::builder()
        .tenant_id(row.tenant_id)
        .sign_in(sign_in)
        .person(person)
        .channel(channel)
        .build();
    match state
        .run_server_read(async |handle| state.signed_in_person(handle.transaction(), lookup).await)
        .await
    {
        Ok(caller) => Ok(caller),
        Err(error) if !is_caller_server_fault(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

fn is_caller_server_fault(error: &anyhow::Error) -> bool {
    if error.is::<CallerError>() {
        return false;
    }
    if let Some(tenant) = error.downcast_ref::<TenantError>() {
        return matches!(tenant, TenantError::Database(_) | TenantError::Internal(_));
    }
    true
}
