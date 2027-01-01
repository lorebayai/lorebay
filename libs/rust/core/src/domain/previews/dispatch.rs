use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, ProcessRole, RunMode, every};
use lorebay_renderer::{Facts, PreviewKind, PreviewRenderer, RenditionKind};
use lorebay_storage::{
    Location, ObjectKind, Root, Scope, ScopeKind, StorageError, seal, sealed_len,
};
use lorebay_types::{Secret, sha256_hex};
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

use super::super::agent_file_stores::{PreparedText, scope_chain};
use super::super::id::random_secret_hex;
use super::super::metrics::workflow_metrics;
use super::super::request_decide::database_now;
use super::csv_table;
use super::extract;
use super::image_process;
use super::kinds::{PreviewFileKind, Reason, renderer_pairs, rendition_name, renditions};
use super::outage::Outage;
use super::page_text;
use super::plain_text;
use super::renditions::{
    Failing, RecordError, RenditionStream, fail_job, hand_back, record_rendition, reserve_rendition,
};
use super::rich;
use crate::entity::{render_job, space_agent_file_version as version};
use crate::repository::{AgentFileRepository, AgentFileVersionRepository, RenderJobRepository};
use crate::{AgentFileError, FileStreams, LibraryState, PREVIEWS_SURFACE, Write};

/// Bounded outcome of a single preview attempt.
#[derive(Clone, Copy)]
pub(super) enum AttemptOutcome {
    Busy,
    Failed,
    Locked,
    Ok,
    OverBound,
    Refused,
    ScanRefused,
    Skipped,
    SourceTooLarge,
    Stopped,
    Unreached,
}

impl AttemptOutcome {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::Failed => "failed",
            Self::Locked => "locked",
            Self::Ok => "ok",
            Self::OverBound => "over_bound",
            Self::Refused => "refused",
            Self::ScanRefused => "scan_refused",
            Self::Skipped => "skipped",
            Self::SourceTooLarge => "source_too_large",
            Self::Stopped => "stopped",
            Self::Unreached => "unreached",
        }
    }
}

impl From<&AttemptFailure> for AttemptOutcome {
    fn from(failure: &AttemptFailure) -> Self {
        match failure {
            AttemptFailure::Busy => Self::Busy,
            AttemptFailure::Failed(_) => Self::Failed,
            AttemptFailure::Locked => Self::Locked,
            AttemptFailure::OverBound => Self::OverBound,
            AttemptFailure::Refused => Self::Refused,
            AttemptFailure::SourceTooLarge => Self::SourceTooLarge,
            AttemptFailure::Unreached(_) => Self::Unreached,
        }
    }
}

/// Why an attempt made no rendition.
pub(super) enum AttemptFailure {
    /// The renderer had no room to start, so the attempt doesn't count.
    Busy,
    Failed(anyhow::Error),
    /// The archive or document needs a password.
    Locked,
    /// The rendition passes its kind's bound, so no later attempt can record it.
    OverBound,
    /// The version or its key is gone; the removal that took it settles the job.
    Refused,
    /// The source passes the renderer's limit, so no later attempt can render it.
    SourceTooLarge,
    /// The renderer is down, so the attempt doesn't count and the job waits a minute.
    Unreached(anyhow::Error),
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
            let outage = Arc::new(Mutex::new(Outage::default()));
            let (tick_context, tick_attempts) = (context.clone(), attempts.clone());
            let library = context
                .parts()
                .get::<LibraryState>()
                .context("Core state is missing")?;
            let result = every(
                context,
                library.settings().core.paces.preview_claim,
                async move || tick(&tick_context, &mut *tick_attempts.lock().await, &outage).await,
            )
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

const CLAIM: Duration = Duration::from_secs(60);
// Fixed with `PAUSE` so the active probe finishes before the failed job is tried again.
const DOWN_WAIT: Duration = Duration::from_secs(60);

enum Claimed {
    Attempt(render_job::Model, Uuid, Location, Secret<String>),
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
    grant: Secret<String>,
    outage: Arc<Mutex<Outage>>,
    /// The outage's epoch, when this is the one try a passed pause let through.
    probe: Option<u64>,
    /// Whether the renderer was asked, without which the attempt says nothing about it.
    called: AtomicBool,
}

impl Attempt {
    async fn run(self) {
        let started = Instant::now();
        let result = self.render().await;
        let elapsed = started.elapsed();
        let duration_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        match result {
            Ok(outcome) => {
                let label = outcome.as_str();
                workflow_metrics().preview_attempt(label, elapsed);
                tracing::info!(
                    job = %self.job.id,
                    rendition_kind = %self.job.rendition_kind,
                    outcome = label,
                    duration_ms,
                    "preview attempt finished"
                );
            }
            Err(error) => {
                workflow_metrics().preview_attempt("failed", elapsed);
                tracing::warn!(
                    %error,
                    job = %self.job.id,
                    duration_ms,
                    "preview attempt was not settled"
                );
            }
        }
    }

    async fn render(&self) -> Result<AttemptOutcome> {
        let deadline = Instant::now() + self.state.settings().core.files.preview_time;
        if self.job.rendition_kind == rendition_name(RenditionKind::Extract) {
            return extract::run_attempt(
                &self.context,
                &self.state,
                &self.streams,
                &self.job,
                (self.id, &self.grant, deadline, &self.outage, &self.called),
            )
            .await;
        }
        let Some(converted) = until(&self.context, deadline, self.convert()).await else {
            return Ok(AttemptOutcome::Stopped);
        };
        // Told before the job is settled and its place is free, so the next claim sees it.
        self.report(converted.as_ref().err()).await;
        match converted {
            Ok((version, bound, rendition)) => {
                self.finish_converted(deadline, version, bound, rendition)
                    .await
            }
            Err(failure) => self.settle(failure).await,
        }
    }

    async fn finish_converted(
        &self,
        deadline: Instant,
        version: version::Model,
        bound: u64,
        rendition: RenditionStream,
    ) -> Result<AttemptOutcome> {
        let attempt = (self.id, &self.location);
        let (size, parts) = (rendition.size, rendition.parts);
        // Without a part there is no object to reserve or store.
        let stored = if parts == 0 {
            Some(rendition.facts.await)
        } else {
            let reserved =
                self.context
                    .step(self.state.run_write(async |write| {
                        reserve_rendition(write, &self.job, attempt).await
                    }))
                    .await?;
            if !reserved {
                return Ok(AttemptOutcome::Skipped);
            }
            let storing = self.store(&version, bound, rendition);
            until(&self.context, deadline, storing).await
        };
        let facts = match stored {
            None => return Ok(AttemptOutcome::Stopped),
            Some(Err(failure)) => return self.settle(failure).await,
            Some(Ok(facts)) => facts,
        };
        let Some(new_text) = self
            .recover_pdf_text(deadline, &version, (size, parts))
            .await
        else {
            return Ok(AttemptOutcome::Stopped);
        };
        self.record_attempt(attempt, (size, parts, &facts), new_text.as_ref())
            .await
    }

    async fn record_attempt(
        &self,
        attempt: (Uuid, &Location),
        rendition: (u64, u32, &Facts),
        new_text: Option<&PreparedText>,
    ) -> Result<AttemptOutcome> {
        let recorded = self
            .context
            .step(self.state.run_write(async |write| {
                record_rendition(write, &self.job, attempt, rendition, new_text).await
            }))
            .await;
        match recorded {
            Ok(()) => Ok(AttemptOutcome::Ok),
            Err(RecordError::Text(error)) => {
                tracing::warn!(
                    %error,
                    job = %self.job.id,
                    version = %self.job.version_id,
                    "could not store recovered PDF text with rendition; recording without text"
                );
                self.context
                    .step(self.state.run_write(async |write| {
                        record_rendition(write, &self.job, attempt, rendition, None)
                            .await
                            .map_err(|error| match error {
                                RecordError::Rendition(error) | RecordError::Text(error) => error,
                            })
                    }))
                    .await?;
                Ok(AttemptOutcome::Ok)
            }
            Err(RecordError::Rendition(error)) => Err(error),
        }
    }

    /// Reads optional PDF text from the stored `pages` pack; `None` when the job is stopping.
    async fn recover_pdf_text(
        &self,
        deadline: Instant,
        version: &version::Model,
        (size, parts): (u64, u32),
    ) -> Option<Option<PreparedText>> {
        if self.job.file_kind != "pdf" || self.job.rendition_kind != "pages" || parts == 0 {
            return Some(None);
        }
        let work = page_text::reread(
            (&self.state, &self.streams),
            version,
            (self.location.clone(), size),
        );
        match until(&self.context, deadline, async { Ok(work.await) }).await? {
            Ok(prepared) => Some(prepared),
            Err(_) => {
                tracing::warn!(
                    job = %self.job.id,
                    version = %self.job.version_id,
                    "recovered PDF text timed out; recording without text"
                );
                Some(None)
            }
        }
    }

    /// Tells the outage what the attempt found out about the renderer.
    async fn report(&self, failure: Option<&AttemptFailure>) {
        if let Some(AttemptFailure::Unreached(error)) = failure {
            if self.outage.lock().await.down(Instant::now()) {
                tracing::warn!(
                    key = "previews.renderer_url",
                    %error,
                    "the preview renderer is down; its files wait"
                );
            }
        } else if let Some(epoch) = self.probe
            && self.called.load(Ordering::Relaxed)
        {
            self.outage.lock().await.answered(epoch);
        }
    }
}

/// Runs `work` within the attempt's budget; `None` when the job is stopping.
pub(super) async fn until<T>(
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

impl Attempt {
    /// The job's version, its rendition's byte bound and the rendition on its way.
    async fn convert(&self) -> Result<(version::Model, u64, RenditionStream), AttemptFailure> {
        use PreviewFileKind::{Code, Csv, Image, Json, Markdown, PlainText, Svg};
        use RenditionKind::{Display, Still, Text};
        let none = || AttemptFailure::Failed(anyhow!("no converter for this job"));
        let file_kind = PreviewFileKind::parse(&self.job.file_kind).ok_or_else(none)?;
        let wanted = renditions(file_kind, &self.state.settings().preview_kinds)
            .into_iter()
            .find(|&kind| rendition_name(kind) == self.job.rendition_kind)
            .ok_or_else(none)?;
        let (version, name) = self.source().await?;
        let files = self.state.settings().core.files;
        let work = files.preview_work;
        let bound = work.rendition_bound(wanted);
        let rendition = match (file_kind, wanted) {
            (Csv, Text) => csv_table::convert(&self.streams, &version, work)
                .await?
                .into(),
            (kind @ (Code | Json | Markdown | PlainText), Text) => {
                plain_text::convert(&self.streams, &version, (kind, name), work)
                    .await?
                    .into()
            }
            (Image | Svg, Display | Still) | (Code | Json | Markdown | PlainText, Still) => {
                let kinds = (file_kind, wanted);
                image_process::convert(&self.streams, &version, kinds, &files).await?
            }
            _ => {
                self.render_rich(&version, &name, (file_kind, wanted, bound))
                    .await?
            }
        };
        Ok((version, bound, rendition))
    }

    async fn render_rich(
        &self,
        version: &version::Model,
        name: &str,
        kinds: (PreviewFileKind, RenditionKind, u64),
    ) -> Result<RenditionStream, AttemptFailure> {
        let renderer = self
            .context
            .parts()
            .get::<Arc<dyn PreviewRenderer>>()
            .context("Renderer is missing")
            .map_err(AttemptFailure::Failed)?;
        let source = self
            .state
            .settings()
            .render_source_url
            .as_ref()
            .context("previews.render_source_url is unset")
            .map_err(AttemptFailure::Failed)?;
        let size =
            u64::try_from(self.job.size).map_err(|error| AttemptFailure::Failed(error.into()))?;
        let attempt = (self.id, &self.grant);
        self.called.store(true, Ordering::Relaxed);
        rich::convert(
            renderer.as_ref(),
            (&self.streams, source),
            attempt,
            (version, name, size),
            kinds,
        )
        .await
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

    /// Stores the rendition's bytes as they arrive, refusing them past `bound`, then waits for its facts.
    async fn store(
        &self,
        version: &version::Model,
        bound: u64,
        rendition: RenditionStream,
    ) -> Result<Facts, AttemptFailure> {
        let key = self.streams.keys.for_write(&scope_chain(version)?).await?;
        let mut left = bound;
        let bounded = rendition.bytes.map(move |chunk| {
            let chunk = chunk?;
            left = left
                .checked_sub(chunk.len() as u64)
                .ok_or(StorageError::TooLarge { limit: bound })?;
            Ok(chunk)
        });
        let stored = lorebay_storage::write(
            self.streams.blobs.clone(),
            self.location.as_str(),
            seal(&key, &self.location, bounded.boxed()),
        )
        .await
        .map_err(|error| match error {
            StorageError::TooLarge { .. } => AttemptFailure::OverBound,
            error => error.into(),
        })?;
        if stored != sealed_len(rendition.size) {
            let error = anyhow!("the rendition isn't the size its pack gives");
            return Err(AttemptFailure::Failed(error));
        }
        rendition.facts.await
    }

    async fn settle(&self, failure: AttemptFailure) -> Result<AttemptOutcome> {
        let outcome = AttemptOutcome::from(&failure);
        let (over_bound, reason) = match failure {
            AttemptFailure::Busy => {
                self.hand_back(self.state.settings().core.paces.preview_retry)
                    .await?;
                return Ok(outcome);
            }
            AttemptFailure::Failed(error) => {
                tracing::warn!(%error, job = %self.job.id, "preview attempt failed");
                (false, Reason::Failed)
            }
            AttemptFailure::Locked => (false, Reason::PasswordProtected),
            AttemptFailure::OverBound => (true, Reason::Failed),
            AttemptFailure::Refused => return Ok(outcome),
            AttemptFailure::SourceTooLarge => (true, Reason::SourceTooLarge),
            AttemptFailure::Unreached(_) => {
                self.hand_back(DOWN_WAIT).await?;
                return Ok(outcome);
            }
        };
        let failing = Failing::Attempt {
            id: self.id,
            over_bound,
            reason,
        };
        self.context
            .step(
                self.state
                    .run_write(async |write| fail_job(write, &self.job, failing).await),
            )
            .await?;
        Ok(outcome)
    }

    async fn hand_back(&self, wait: Duration) -> Result<()> {
        self.context
            .step(
                self.state
                    .run_write(async |write| hand_back(write, &self.job, self.id, wait).await),
            )
            .await
    }
}

/// The `(file kind, rendition kind)` pairs this server converts, with the `offered` renderer kinds' own;
/// other jobs stay pending.
pub(super) fn converted_pairs(offered: &[PreviewKind]) -> Vec<(&'static str, &'static str)> {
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
        .chain(renderer_pairs(offered))
        .collect()
}

async fn tick(
    context: &JobContext,
    attempts: &mut JoinSet<()>,
    outage: &Arc<Mutex<Outage>>,
) -> Result<()> {
    while let Some(done) = attempts.try_join_next() {
        if let Err(error) = done {
            tracing::error!(%error, "preview attempt panicked");
        }
    }
    let state = context
        .parts()
        .get::<LibraryState>()
        .context("Core state is missing")?;
    let previews = state.settings().released.contains(PREVIEWS_SURFACE);
    let office = state
        .settings()
        .preview_kinds
        .contains(&PreviewKind::Office);
    if !previews && !office {
        return Ok(());
    }
    let streams = context
        .parts()
        .get::<FileStreams>()
        .context("File streams are missing")?;
    // Failing the tick would restart the job and abort the attempts already running.
    if let Err(error) = claim_attempts(context, &state, &streams, attempts, outage).await {
        tracing::warn!(%error, "could not claim preview jobs");
    }
    Ok(())
}

struct ClaimPairs {
    extract: Vec<(&'static str, &'static str)>,
    own: Vec<(&'static str, &'static str)>,
    paused: Vec<(&'static str, &'static str)>,
    all: Vec<(&'static str, &'static str)>,
}

fn claim_pairs(state: &LibraryState) -> ClaimPairs {
    let previews = state.settings().released.contains(PREVIEWS_SURFACE);
    let extract = extract::extract_pairs(&state.settings().preview_kinds);
    let own = if previews {
        converted_pairs(&[])
    } else {
        Vec::new()
    };
    let rich = if previews {
        renderer_pairs(&state.settings().preview_kinds)
    } else {
        Vec::new()
    };
    let paused: Vec<_> = extract.iter().copied().chain(own.iter().copied()).collect();
    let all: Vec<_> = paused.iter().copied().chain(rich.iter().copied()).collect();
    ClaimPairs {
        extract,
        own,
        paused,
        all,
    }
}

async fn claim_attempts(
    context: &JobContext,
    state: &LibraryState,
    streams: &FileStreams,
    attempts: &mut JoinSet<()>,
    outage: &Arc<Mutex<Outage>>,
) -> Result<()> {
    // A job no write changed, or one just claimed, is not claimed again in this tick.
    let mut skipped = Vec::new();
    let sets = claim_pairs(state);
    if sets.all.is_empty() {
        return Ok(());
    }
    // One job the server converts itself goes first, so a backlog for the renderer doesn't hold it up.
    let mut own_first = !sets.own.is_empty() && sets.all.len() > sets.paused.len();
    let places = state.settings().core.previews_at_once.get();
    while attempts.len() < places && !context.is_stopping() {
        let paused = outage.lock().await.paused(Instant::now());
        let own_turn = own_first && !attempts.is_empty();
        let pairs = if own_turn {
            &sets.own
        } else if paused {
            &sets.paused
        } else {
            &sets.all
        };
        let claimed = context
            .step(
                state.run_write(async |write| claim(write, &streams.root, (pairs, &skipped)).await),
            )
            .await?;
        match claimed {
            None if own_turn => own_first = false,
            None => break,
            Some(Claimed::Exhausted(job)) => {
                if !settle_exhausted(context, state, streams, &job).await? {
                    skipped.push(job.id);
                }
            }
            Some(Claimed::Attempt(job, id, location, grant)) => {
                skipped.push(job.id);
                let pair = (job.file_kind.as_str(), job.rendition_kind.as_str());
                let probe = if sets.own.contains(&pair) {
                    own_first = false;
                    None
                } else if sets.extract.contains(&pair) {
                    None
                } else {
                    outage.lock().await.claimed(Instant::now())
                };
                spawn_attempt(
                    attempts,
                    (context, state, streams, outage),
                    (job, id, location, grant),
                    probe,
                );
            }
        }
    }
    Ok(())
}

fn spawn_attempt(
    attempts: &mut JoinSet<()>,
    (context, state, streams, outage): (
        &JobContext,
        &LibraryState,
        &FileStreams,
        &Arc<Mutex<Outage>>,
    ),
    (job, id, location, grant): (render_job::Model, Uuid, Location, Secret<String>),
    probe: Option<u64>,
) {
    attempts.spawn(
        Attempt {
            context: context.clone(),
            state: state.clone(),
            streams: streams.clone(),
            job,
            id,
            location,
            grant,
            outage: outage.clone(),
            probe,
            called: AtomicBool::new(false),
        }
        .run(),
    );
}

async fn settle_exhausted(
    context: &JobContext,
    state: &LibraryState,
    streams: &FileStreams,
    job: &render_job::Model,
) -> Result<bool> {
    if job.rendition_kind == rendition_name(RenditionKind::Extract) {
        extract::fail_lapsed(context, state, streams, job).await
    } else {
        context
            .step(state.run_write(async |write| fail_job(write, job, Failing::Lapsed).await))
            .await
    }
}

async fn claim(
    write: &mut Write<'_>,
    root: &Root,
    (pairs, skipped): (&[(&str, &str)], &[Uuid]),
) -> Result<Option<Claimed>> {
    write.begin_server_operation()?;
    let tx = write.transaction();
    let now = database_now(tx).await?;
    let jobs = RenderJobRepository::builder().connection(tx).build();
    let claimed = match jobs.claim(pairs, skipped, now.fixed_offset()).await? {
        None => None,
        Some(job) if job.attempts >= write.state().settings().core.preview_tries => {
            Some(Claimed::Exhausted(job))
        }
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
            let grant = random_secret_hex()?;
            let attempt = (id, location.as_str(), sha256_hex(grant.expose()));
            let until = (now + CLAIM).fixed_offset();
            jobs.start_attempt(&job, attempt, (now.fixed_offset(), until))
                .await?;
            Some(Claimed::Attempt(job, id, location, grant))
        }
    };
    write.finish_without_record();
    Ok(claimed)
}
