use std::error::Error as StdError;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream};
use lorebay_types::Secret;
use thiserror::Error;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc::{self, Sender};
use tokio::task::{JoinError, JoinHandle};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_util::sync::CancellationToken;
use tracing::warn;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use crate::Facts;
use crate::capacity::Capacity;
use crate::job::{EXIT_PASSWORD_PROTECTED, EXIT_TEXT_CHANGED, RenditionHead, SandboxJob};
use crate::sandbox::{DockerSandboxes, Removal};
use crate::source::HttpSources;
use crate::wire::{JOB_TIMEOUT, JsonObject};

pub(crate) type BoxError = Box<dyn StdError + Send + Sync>;

#[derive(Debug, Error)]
pub(crate) enum JobError {
    #[error("every sandbox is busy")]
    Busy,
    #[error(transparent)]
    Cut(#[from] RenditionCut),
    #[error("no sandbox started: {0}")]
    NoSandbox(#[source] BoxError),
    #[error("the file is password protected")]
    PasswordProtected,
    #[error("the sandbox could not run: {0}")]
    Sandbox(#[source] BoxError),
    #[error("the renderer is shutting down")]
    ShuttingDown,
    #[error("the render source failed: {0}")]
    Source(#[source] BoxError),
    #[error("the text differs from the extract the hidden runs came from")]
    TextChanged,
}

/// Why a rendition's answer ended before its trailer.
#[derive(Debug, Error)]
#[error("rendition cut: {message}")]
pub(crate) struct RenditionCut {
    kind: CutKind,
    message: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CutKind {
    Deadline,
    Other,
}

#[derive(Clone, Debug)]
pub(crate) struct CallBudget {
    deadline: Instant,
    shutdown: CancellationToken,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RenderJob {
    pub(crate) attempt_id: Uuid,
    pub(crate) sandbox: SandboxJob,
    pub(crate) source: Url,
    pub(crate) grant: Secret<String>,
    /// The rendition's chunks held for a slow caller.
    pub(crate) chunks_at_once: usize,
}

pub(crate) struct SourceBody {
    /// The byte count the source declared, if any.
    pub(crate) length: Option<u64>,
    pub(crate) chunks: BoxStream<'static, Result<Bytes, BoxError>>,
}

pub(crate) struct SandboxRun {
    pub(crate) input: Pin<Box<dyn AsyncWrite + Send>>,
    pub(crate) output: BoxStream<'static, Result<Bytes, BoxError>>,
    pub(crate) exit: BoxFuture<'static, Result<i64, BoxError>>,
    pub(crate) removal: Removal,
}

/// The bytes end cleanly only after the source is checked and the sandbox exits 0.
pub(crate) struct Rendition {
    pub(crate) facts: Facts,
    pub(crate) bytes: BoxStream<'static, Result<Bytes, RenditionCut>>,
}

impl CallBudget {
    pub(crate) fn new(shutdown: CancellationToken) -> Self {
        Self {
            deadline: Instant::now() + JOB_TIMEOUT,
            shutdown,
        }
    }

    pub(crate) async fn enforce<T>(&self, future: impl Future<Output = T>) -> Result<T, JobError> {
        if self.shutdown.is_cancelled() {
            return Err(JobError::ShuttingDown);
        }
        if Instant::now() >= self.deadline {
            return Err(RenditionCut::past_deadline().into());
        }
        tokio::select! {
            biased;
            () = self.shutdown.cancelled() => Err(JobError::ShuttingDown),
            () = sleep_until(self.deadline) => Err(RenditionCut::past_deadline().into()),
            output = future => Ok(output),
        }
    }
}

impl RenditionCut {
    pub(crate) fn new(reason: impl Into<String>) -> Self {
        Self {
            kind: CutKind::Other,
            message: reason.into(),
        }
    }

    pub(crate) fn past_deadline() -> Self {
        Self {
            kind: CutKind::Deadline,
            message: PAST_DEADLINE.to_owned(),
        }
    }

    pub(crate) fn timed_out(&self) -> bool {
        self.kind == CutKind::Deadline
    }
}

/// Starts a render after admission. The same deadline governs preparation, output and exit.
pub(crate) async fn render(
    capacity: &Capacity,
    sandboxes: &DockerSandboxes,
    sources: &HttpSources,
    mut job: RenderJob,
    budget: CallBudget,
) -> Result<Rendition, JobError> {
    let slot = capacity.try_take().ok_or(JobError::Busy)?;
    sandboxes.log_runtime(job.attempt_id);
    let source = budget
        .enforce(sources.open(job.source, job.grant))
        .await?
        .map_err(JobError::Source)?;
    if source
        .length
        .is_some_and(|length| length != job.sandbox.size)
    {
        return Err(JobError::Source(
            "the render source's length isn't the job's size".into(),
        ));
    }
    let run = budget
        .enforce(timeout(
            START_TIMEOUT,
            sandboxes.start(job.attempt_id, slot),
        ))
        .await?
        .map_err(BoxError::from)
        .flatten()
        .map_err(JobError::NoSandbox)?;
    // Measure remaining request time after sandbox startup, right before feeding stdin,
    // so container startup delay is never added to the converter's text budget.
    job.sandbox.time_left = Some(budget.deadline.saturating_duration_since(Instant::now()));
    let mut line =
        serde_json::to_vec(&job.sandbox).map_err(|error| JobError::Sandbox(error.into()))?;
    line.push(b'\n');
    let mut running = Running {
        attempt_id: job.attempt_id,
        output: run.output,
        exit: run.exit,
        feed: FeedProgress::Pending(tokio::spawn(feed(
            run.input,
            line,
            source.chunks,
            job.sandbox.size,
        ))),
        chunks_at_once: job.chunks_at_once,
        _removal: run.removal,
    };
    let (head, first) = budget.enforce(running.read_head()).await??;
    // The converter can produce a head before a chunked source reaches EOF.
    if !budget.enforce(running.finished_feed()).await?? {
        return Err(cut("the sandbox stopped reading its input").into());
    }
    if head.length > job.sandbox.bound {
        return Err(cut("the rendition passes its bound").into());
    }
    check_length(head.length, &first)?;
    Ok(Rendition {
        facts: head.facts,
        bytes: running.into_stream(first, head.length, budget),
    })
}

const HEAD_LIMIT: usize = 64 * 1024;
const PAST_DEADLINE: &str = "the job passed 50 seconds";
// A Docker Engine that hangs counts as down, well before the job's deadline.
const START_TIMEOUT: Duration = Duration::from_secs(20);

enum FeedProgress {
    Complete(bool),
    Pending(JoinHandle<Result<bool, BoxError>>),
}

/// A channel that closes before `End` cuts the answer.
enum Piece {
    Chunk(Bytes),
    End,
}

struct Running {
    attempt_id: Uuid,
    output: BoxStream<'static, Result<Bytes, BoxError>>,
    exit: BoxFuture<'static, Result<i64, BoxError>>,
    feed: FeedProgress,
    chunks_at_once: usize,
    _removal: Removal,
}

impl Drop for Running {
    fn drop(&mut self) {
        if let FeedProgress::Pending(feed) = &self.feed {
            feed.abort();
        }
    }
}

impl Running {
    async fn read_head(&mut self) -> Result<(RenditionHead, Bytes), JobError> {
        let mut line = BytesMut::new();
        while let Some(chunk) = self.next_output().await? {
            let available = HEAD_LIMIT - line.len();
            if let Some(end) = chunk.iter().take(available).position(|byte| *byte == b'\n') {
                line.extend_from_slice(&chunk[..=end]);
                let JsonObject(head) = serde_json::from_slice(&line)
                    .map_err(|_| cut("the sandbox wrote an unreadable head"))?;
                return Ok((head, chunk.slice(end + 1..)));
            }
            if chunk.len() >= available {
                return Err(cut("the sandbox's head passed 64 KiB").into());
            }
            line.extend_from_slice(&chunk);
        }
        Err(self.ended_without_rendition().await)
    }

    async fn next_output(&mut self) -> Result<Option<Bytes>, JobError> {
        if let FeedProgress::Pending(feed) = &mut self.feed {
            let result = tokio::select! {
                biased;
                result = feed => result,
                chunk = self.output.next() => return output(chunk),
            };
            self.feed = FeedProgress::Complete(feed_result(result)?);
        }
        output(self.output.next().await)
    }

    async fn ended_without_rendition(&mut self) -> JobError {
        if let Err(error) = self.finished_feed().await {
            return error;
        }
        match (&mut self.exit).await {
            Ok(code) if code == i64::from(EXIT_PASSWORD_PROTECTED) => JobError::PasswordProtected,
            Ok(code) if code == i64::from(EXIT_TEXT_CHANGED) => JobError::TextChanged,
            Ok(code) => cut(format!("the sandbox exited {code} with no rendition")).into(),
            Err(error) => JobError::Sandbox(error),
        }
    }

    fn into_stream(
        self,
        first: Bytes,
        length: u64,
        budget: CallBudget,
    ) -> BoxStream<'static, Result<Bytes, RenditionCut>> {
        let (sender, receiver) = mpsc::channel(self.chunks_at_once);
        tokio::spawn(self.pump(first, length, sender, budget.clone()));
        stream::unfold(Some((receiver, budget)), |state| async move {
            let (mut receiver, budget) = state?;
            match budget.enforce(receiver.recv()).await {
                Ok(Some(Piece::Chunk(bytes))) => Some((Ok(bytes), Some((receiver, budget)))),
                Ok(Some(Piece::End)) => None,
                Ok(None) => Some((Err(cut("the rendition stopped before its end")), None)),
                Err(JobError::Cut(error)) => Some((Err(error), None)),
                Err(error) => Some((Err(cut(error.to_string())), None)),
            }
        })
        .boxed()
    }

    async fn pump(mut self, first: Bytes, length: u64, sender: Sender<Piece>, budget: CallBudget) {
        let sent = tokio::select! {
            biased;
            () = sender.closed() => return,
            result = budget.enforce(self.send_all(first, length, &sender)) => result,
        };
        match sent {
            Ok(Ok(())) => {}
            Ok(Err(error)) | Err(error) => {
                warn!(attempt_id = %self.attempt_id, %error, "rendition cut")
            }
        }
    }

    async fn send_all(
        &mut self,
        first: Bytes,
        length: u64,
        sender: &Sender<Piece>,
    ) -> Result<(), JobError> {
        let mut remaining = length;
        let mut chunk = first;
        loop {
            remaining = check_length(remaining, &chunk)?;
            if !chunk.is_empty() && sender.send(Piece::Chunk(chunk)).await.is_err() {
                return Ok(());
            }
            match self.next_output().await? {
                Some(next) => chunk = next,
                None => break,
            }
        }
        if remaining > 0 {
            return Err(cut("the sandbox ended before its rendition's length").into());
        }
        self.finished().await?;
        let _closed = sender.send(Piece::End).await;
        Ok(())
    }

    async fn finished(&mut self) -> Result<(), JobError> {
        let code = (&mut self.exit).await.map_err(JobError::Sandbox)?;
        if code != 0 {
            return Err(cut(format!("the sandbox exited {code}")).into());
        }
        Ok(())
    }

    async fn finished_feed(&mut self) -> Result<bool, JobError> {
        let result = match &mut self.feed {
            FeedProgress::Complete(written) => return Ok(*written),
            FeedProgress::Pending(feed) => feed_result(feed.await)?,
        };
        self.feed = FeedProgress::Complete(result);
        Ok(result)
    }
}

async fn feed(
    mut input: Pin<Box<dyn AsyncWrite + Send>>,
    line: Vec<u8>,
    mut chunks: BoxStream<'static, Result<Bytes, BoxError>>,
    size: u64,
) -> Result<bool, BoxError> {
    let mut written = input.write_all(&line).await.is_ok();
    let mut received = 0u64;
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk?;
        received = received.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
        if received > size {
            return Err("the render source sent more than the job's size".into());
        }
        // A converter may stop reading before the source's byte count is known.
        if written {
            written = input.write_all(&chunk).await.is_ok();
        }
    }
    if received < size {
        return Err("the render source ended before the job's size".into());
    }
    let _closed = input.shutdown().await;
    Ok(written)
}

fn check_length(remaining: u64, chunk: &Bytes) -> Result<u64, RenditionCut> {
    let count = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
    remaining
        .checked_sub(count)
        .ok_or_else(|| cut("the sandbox wrote past its rendition's length"))
}

fn cut(reason: impl Into<String>) -> RenditionCut {
    RenditionCut::new(reason)
}

fn feed_result(result: Result<Result<bool, BoxError>, JoinError>) -> Result<bool, JobError> {
    result
        .map_err(|error| JobError::Sandbox(error.into()))?
        .map_err(JobError::Source)
}

fn output(chunk: Option<Result<Bytes, BoxError>>) -> Result<Option<Bytes>, JobError> {
    chunk.transpose().map_err(JobError::Sandbox)
}
