use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use futures_util::future::BoxFuture;
use futures_util::{StreamExt, stream};
use lorebay_jobs::{Job, JobContext, ProcessRole, RunMode, every};
use lorebay_renderer::RenditionKind;
use lorebay_storage::{Location, ObjectKind, Root, Scope, ScopeKind, StorageError, seal};
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

use super::super::agent_file_stores::scope_chain;
use super::super::request_decide::database_now;
use super::csv_table;
use super::image_process;
use super::kinds::{PreviewFileKind, rendition_name};
use super::plain_text;
use super::renditions::{
    Failing, MAX_JOB_ATTEMPTS, Rendition, fail_job, record_rendition, reserve_rendition,
};
use crate::entity::{render_job, space_agent_file_version as version};
use crate::repository::{AgentFileRepository, AgentFileVersionRepository, RenderJobRepository};
use crate::{AgentFileError, FileStreams, LibraryState, PREVIEWS_SURFACE, Write};

/// Why an attempt made no rendition.
pub(super) enum AttemptFailure {
    Failed(anyhow::Error),
    /// The rendition passes its kind's bound, so no later attempt can record it.
    OverBound,
    /// The version or its key is gone; the removal that took it settles the job.
    Refused,
}

/// Renders pending preview jobs, a few at once in each `work` process.
pub struct PreviewDispatchJob;

impl Job for PreviewDispatchJob {
    fn key(&self) -> &str {
        "core.preview_dispatch"
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::ClaimsRows
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            // Dropping the set, as a restarted job does, aborts its attempts.
            let attempts = Arc::new(Mutex::new(JoinSet::new()));
            let (tick_context, tick_attempts) = (context.clone(), attempts.clone());
            let result = every(context, TICK, async move || {
                tick(&tick_context, &mut *tick_attempts.lock().await).await
            })
            .await;
            attempts.lock().await.shutdown().await;
            result
        })
    }
}

impl From<AgentFileError> for AttemptFailure {
    fn from(error: AgentFileError) -> Self {
        match error {
            AgentFileError::NotFound | AgentFileError::VersionDeleted { .. } => Self::Refused,
            AgentFileError::Storage(error) => error.into(),
            error => Self::Failed(error.into()),
        }
    }
}

impl From<StorageError> for AttemptFailure {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::ScopeErased(_) | StorageError::NotFound => Self::Refused,
            error => Self::Failed(error.into()),
        }
    }
}

const TICK: Duration = Duration::from_secs(1);
const MAX_ATTEMPTS: usize = 4;
const CLAIM: Duration = Duration::from_secs(60);
// Ends before the claim lapses, so a slow attempt never overlaps its successor.
const ATTEMPT_LIMIT: Duration = Duration::from_secs(50);

enum Claimed {
    Attempt(render_job::Model, Uuid, Location),
    /// Every attempt is used and the last one's claim lapsed.
    Exhausted(render_job::Model),
}

struct Attempt {
    context: JobContext,
    state: LibraryState,
    streams: FileStreams,
    job: render_job::Model,
    id: Uuid,
    location: Location,
}

impl Attempt {
    async fn run(self) {
        if let Err(error) = self.render().await {
            tracing::warn!(%error, job = %self.job.id, "preview attempt was not settled");
        }
    }

    async fn render(&self) -> Result<()> {
        let deadline = Instant::now() + ATTEMPT_LIMIT;
        let Some(converted) = self.until(deadline, self.convert()).await else {
            return Ok(());
        };
        let (version, rendition) = match converted {
            Ok(converted) => converted,
            Err(failure) => return self.settle(failure).await,
        };
        let attempt = (self.id, &self.location);
        let reserved = self
            .context
            .step(
                self.state
                    .run_write(async |write| reserve_rendition(write, &self.job, attempt).await),
            )
            .await?;
        if !reserved {
            return Ok(());
        }
        let (size, parts, facts) = (rendition.bytes.len(), rendition.parts, rendition.facts);
        match self
            .until(deadline, self.store(&version, rendition.bytes))
            .await
        {
            None => return Ok(()),
            Some(Err(failure)) => return self.settle(failure).await,
            Some(Ok(())) => {}
        }
        self.context
            .step(self.state.run_write(async |write| {
                record_rendition(write, &self.job, attempt, (size, parts, &facts)).await
            }))
            .await
    }

    /// Runs `work` within the attempt's budget; `None` when the job is stopping.
    async fn until<T>(
        &self,
        deadline: Instant,
        work: impl Future<Output = Result<T, AttemptFailure>>,
    ) -> Option<Result<T, AttemptFailure>> {
        tokio::select! {
            () = self.context.stopped() => None,
            done = timeout_at(deadline, work) => Some(
                done.unwrap_or_else(|error| Err(AttemptFailure::Failed(error.into()))),
            ),
        }
    }

    async fn convert(&self) -> Result<(version::Model, Rendition), AttemptFailure> {
        use PreviewFileKind::{Code, Image, Json, Markdown, PlainText, Svg};
        let (version, name) = self.source().await?;
        let rendition = match (
            PreviewFileKind::parse(&self.job.file_kind),
            self.job.rendition_kind.as_str(),
        ) {
            (Some(PreviewFileKind::Csv), "text") => {
                csv_table::convert(&self.streams, &version).await?
            }
            (Some(kind @ (Code | Json | Markdown | PlainText)), "text") => {
                plain_text::convert(&self.streams, &version, (kind, name)).await?
            }
            (Some(kind @ (Image | Svg)), wanted @ ("display" | "still")) => {
                let rendition = if wanted == "still" {
                    RenditionKind::Still
                } else {
                    RenditionKind::Display
                };
                image_process::convert(&self.streams, &version, (kind, rendition)).await?
            }
            (Some(kind @ (Code | Json | Markdown | PlainText)), "still") => {
                let wanted = (kind, RenditionKind::Still);
                image_process::convert(&self.streams, &version, wanted).await?
            }
            _ => return Err(AttemptFailure::Failed(anyhow!("no converter for this job"))),
        };
        Ok((version, rendition))
    }

    /// The job's version, and its file's name, which gives a code file its language.
    async fn source(&self) -> Result<(version::Model, String), AttemptFailure> {
        let (version, file) = self
            .state
            .run_server_read(async |handle| {
                let version = AgentFileVersionRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(self.job.version_id, false)
                    .await?;
                let file = AgentFileRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(self.job.file_id)
                    .await?;
                Ok::<_, anyhow::Error>((version, file))
            })
            .await
            .map_err(AttemptFailure::Failed)?;
        let version = version
            .filter(|row| row.completed_at.is_some() && row.erased_at.is_none())
            .ok_or(AttemptFailure::Refused)?;
        let name = file
            .and_then(|file| file.file_name)
            .ok_or(AttemptFailure::Refused)?;
        Ok((version, name))
    }

    async fn store(&self, version: &version::Model, bytes: Vec<u8>) -> Result<(), AttemptFailure> {
        let key = self.streams.keys.for_write(&scope_chain(version)?).await?;
        let plain = stream::iter([Ok(bytes.into())]).boxed();
        lorebay_storage::write(
            self.streams.blobs.clone(),
            self.location.as_str(),
            seal(&key, &self.location, plain),
        )
        .await?;
        Ok(())
    }

    async fn settle(&self, failure: AttemptFailure) -> Result<()> {
        let over_bound = match failure {
            AttemptFailure::Failed(error) => {
                tracing::warn!(%error, job = %self.job.id, "preview attempt failed");
                false
            }
            AttemptFailure::OverBound => true,
            AttemptFailure::Refused => return Ok(()),
        };
        let failing = Failing::Attempt {
            id: self.id,
            over_bound,
        };
        self.context
            .step(
                self.state
                    .run_write(async |write| fail_job(write, &self.job, failing).await),
            )
            .await?;
        Ok(())
    }
}

/// The `(file kind, rendition kind)` pairs this build converts; other jobs stay pending.
fn converted_pairs() -> Vec<(&'static str, &'static str)> {
    use PreviewFileKind::{Code, Csv, Image, Json, Markdown, PlainText, Svg};
    let texts = [Code, Csv, Json, Markdown, PlainText].map(|kind| (kind, RenditionKind::Text));
    let pictures = [Image, Svg]
        .into_iter()
        .flat_map(|kind| [(kind, RenditionKind::Still), (kind, RenditionKind::Display)]);
    let text_stills = [Code, Json, Markdown, PlainText].map(|kind| (kind, RenditionKind::Still));
    texts
        .into_iter()
        .chain(pictures)
        .chain(text_stills)
        .map(|(kind, rendition)| (kind.as_str(), rendition_name(rendition)))
        .collect()
}

async fn tick(context: &JobContext, attempts: &mut JoinSet<()>) -> Result<()> {
    while let Some(done) = attempts.try_join_next() {
        if let Err(error) = done {
            tracing::error!(%error, "preview attempt panicked");
        }
    }
    let state = context
        .parts()
        .get::<LibraryState>()
        .context("Core state is missing")?;
    if !state.settings().released.contains(PREVIEWS_SURFACE) {
        return Ok(());
    }
    let streams = context
        .parts()
        .get::<FileStreams>()
        .context("File streams are missing")?;
    // Failing the tick would restart the job and abort the attempts already running.
    if let Err(error) = claim_attempts(context, &state, &streams, attempts).await {
        tracing::warn!(%error, "could not claim preview jobs");
    }
    Ok(())
}

async fn claim_attempts(
    context: &JobContext,
    state: &LibraryState,
    streams: &FileStreams,
    attempts: &mut JoinSet<()>,
) -> Result<()> {
    // A job no write changed, or one just claimed, is not claimed again in this tick.
    let mut skipped = Vec::new();
    while attempts.len() < MAX_ATTEMPTS && !context.is_stopping() {
        let claimed = context
            .step(state.run_write(async |write| claim(write, &streams.root, &skipped).await))
            .await?;
        match claimed {
            None => break,
            Some(Claimed::Exhausted(job)) => {
                let changed = context
                    .step(
                        state.run_write(async |write| fail_job(write, &job, Failing::Lapsed).await),
                    )
                    .await?;
                if !changed {
                    skipped.push(job.id);
                }
            }
            Some(Claimed::Attempt(job, id, location)) => {
                skipped.push(job.id);
                let attempt = Attempt {
                    context: context.clone(),
                    state: state.clone(),
                    streams: streams.clone(),
                    job,
                    id,
                    location,
                };
                attempts.spawn(attempt.run());
            }
        }
    }
    Ok(())
}

async fn claim(write: &mut Write<'_>, root: &Root, skipped: &[Uuid]) -> Result<Option<Claimed>> {
    write.begin_server_operation()?;
    let tx = write.transaction();
    let now = database_now(tx).await?;
    let jobs = RenderJobRepository::builder().connection(tx).build();
    let claimed = match jobs
        .claim(&converted_pairs(), skipped, now.fixed_offset())
        .await?
    {
        None => None,
        Some(job) if job.attempts >= MAX_JOB_ATTEMPTS => Some(Claimed::Exhausted(job)),
        Some(job) => {
            let id = Uuid::now_v7();
            let location = Location::new(
                root,
                &Scope {
                    kind: ScopeKind::Tenant,
                    id: job.tenant_id,
                },
                ObjectKind::Renditions,
                id,
            )?;
            let until = (now + CLAIM).fixed_offset();
            jobs.start_attempt(&job, (id, location.as_str()), (now.fixed_offset(), until))
                .await?;
            Some(Claimed::Attempt(job, id, location))
        }
    };
    write.finish_without_record();
    Ok(claimed)
}
