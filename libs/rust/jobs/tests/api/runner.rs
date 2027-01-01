use std::fmt::{Debug, Write as _};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, JobRunner, LeaseKey, ProcessRole, RunMode};
use tokio::runtime::Builder;
use tokio::sync::Notify;
use tokio::time::{Instant, timeout};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::with_default;
use tracing::{Event, Level, Metadata, Subscriber};

use crate::helpers::{CountingJob, eventually, test_database};

#[tokio::test]
async fn stop_frees_lease_for_other_runner() -> Result<()> {
    let database = test_database().await?;
    let (first, second) = database.leases_for_two_processes();
    let mode = RunMode::Leased(LeaseKey::new(900));
    let leader = Arc::new(CountingJob::new("leased", mode));
    let follower = Arc::new(CountingJob::new("leased", mode));
    let holder = JobRunner::start(database.settings(first), vec![leader.clone()]).await?;
    let peer = JobRunner::start(database.settings(second), vec![follower.clone()]).await?;
    eventually(Duration::from_secs(1), || leader.active() == 1).await?;
    assert_eq!(
        follower.active(),
        0,
        "the current holder excludes the waiting runner"
    );

    holder.stop().await;

    assert_eq!(leader.active(), 0, "shutdown joins the holder's job");
    eventually(Duration::from_secs(7), || follower.active() == 1).await?;
    peer.stop().await;
    Ok(())
}

#[tokio::test]
async fn failed_job_restarts_after_backoff() -> Result<()> {
    let database = test_database().await?;
    let job = Arc::new(FailingJob {
        attempts: CountingJob::new("retry", RunMode::ClaimsRows),
        first_failure: OnceLock::new(),
        retry_started: Notify::new(),
    });
    let runner = JobRunner::start(
        database.settings(database.leases_for_two_processes().0),
        vec![job.clone()],
    )
    .await?;

    timeout(Duration::from_secs(3), job.retry_started.notified()).await?;

    let failure = job
        .first_failure
        .get()
        .context("the retry follows a job failure")?;
    assert!(
        failure.elapsed() >= Duration::from_secs(1),
        "a job failure backs off before retrying"
    );
    runner.stop().await;
    Ok(())
}

#[tokio::test]
async fn claims_rows_job_runs_in_every_runner() -> Result<()> {
    let database = test_database().await?;
    let (first, second) = database.leases_for_two_processes();
    let job = Arc::new(CountingJob::new("claims", RunMode::ClaimsRows));
    let left = JobRunner::start(database.settings(first), vec![job.clone()]).await?;
    let right = JobRunner::start(database.settings(second), vec![job.clone()]).await?;

    eventually(Duration::from_secs(1), || job.active() == 2).await?;

    assert_eq!(
        job.max_running.load(Ordering::SeqCst),
        2,
        "claims-rows jobs run in every process"
    );
    left.stop().await;
    right.stop().await;
    Ok(())
}

#[tokio::test]
async fn start_runs_only_jobs_for_its_roles() -> Result<()> {
    let database = test_database().await?;
    let mode = RunMode::Leased(LeaseKey::new(900));
    let work = Arc::new(CountingJob::new("work", RunMode::ClaimsRows));
    let serve = Arc::new(CountingJob {
        role: ProcessRole::Serve,
        ..CountingJob::new("serve", mode)
    });
    let (leases, observer) = database.leases_for_two_processes();

    let runner =
        JobRunner::start(database.settings(leases), vec![serve.clone(), work.clone()]).await?;
    eventually(Duration::from_secs(1), || work.active() == 1).await?;
    let mut session = observer.open().await?;
    let unused_key = LeaseKey::new(900);
    assert_eq!(
        session.try_take(&[unused_key]).await?,
        [unused_key],
        "the runner leaves leases of other roles free"
    );
    session.close().await?;
    runner.stop().await;
    assert_eq!(
        serve.runs.load(Ordering::SeqCst),
        0,
        "serve jobs require the serve role"
    );
    Ok(())
}

#[test]
fn panicking_claims_rows_job_logs_panic_without_message() -> Result<()> {
    assert_panicking_job_logs(
        "panicking-claims",
        RunMode::ClaimsRows,
        "sensitive-claims-panic-payload",
    )
}

#[test]
fn panicking_leased_job_logs_panic_without_message() -> Result<()> {
    assert_panicking_job_logs(
        "panicking-leased",
        RunMode::Leased(LeaseKey::new(901)),
        "sensitive-leased-panic-payload",
    )
}

fn assert_panicking_job_logs(key: &'static str, mode: RunMode, secret: &'static str) -> Result<()> {
    let logs = capture_panicking_job_logs(key, mode, secret)?;
    assert!(logs.contains("ERROR"), "missing ERROR level:\n{logs}");
    assert!(logs.contains(key), "missing job key:\n{logs}");
    assert!(logs.contains("panicked"), "missing panic reason:\n{logs}");
    assert!(!logs.contains(secret), "panic payload leaked:\n{logs}");
    Ok(())
}

fn capture_panicking_job_logs(
    key: &'static str,
    mode: RunMode,
    message: &'static str,
) -> Result<String> {
    let output = Arc::new(Mutex::new(Vec::new()));
    let subscriber = ErrorLogs(output.clone());
    let runtime = Builder::new_current_thread().enable_all().build()?;
    with_default(subscriber, || {
        runtime.block_on(async {
            let database = test_database().await?;
            let job = Arc::new(PanickingJob {
                key,
                mode,
                message,
                panicked: AtomicBool::new(false),
            });
            let runner = JobRunner::start(
                database.settings(database.leases_for_two_processes().0),
                vec![job.clone()],
            )
            .await?;
            eventually(Duration::from_secs(60), || {
                job.panicked.load(Ordering::SeqCst)
                    && output
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .iter()
                        .any(|line| line.contains("job task failed"))
            })
            .await
            .context("the panicking job did not emit an error log")?;
            runner.stop().await;
            Ok::<_, anyhow::Error>(())
        })
    })?;
    Ok(output
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .join("\n"))
}

struct ErrorLogs(Arc<Mutex<Vec<String>>>);

impl Subscriber for ErrorLogs {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= Level::ERROR
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        if !self.enabled(event.metadata()) {
            return;
        }
        let mut line = event.metadata().level().to_string();
        event.record(&mut FieldVisitor(&mut line));
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(line);
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

struct FieldVisitor<'a>(&'a mut String);

impl Visit for FieldVisitor<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let _ = write!(self.0, " {}={value:?}", field.name());
    }
}

struct PanickingJob {
    key: &'static str,
    mode: RunMode,
    message: &'static str,
    panicked: AtomicBool,
}

impl Job for PanickingJob {
    fn key(&self) -> &str {
        self.key
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        self.mode
    }

    #[expect(
        clippy::panic,
        reason = "the test job panics to verify runner log redaction"
    )]
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if !self.panicked.swap(true, Ordering::SeqCst) {
                panic!("{}", self.message);
            }
            context.stopped().await;
            Ok(())
        })
    }
}

struct FailingJob {
    attempts: CountingJob,
    first_failure: OnceLock<Instant>,
    retry_started: Notify,
}

impl Job for FailingJob {
    fn key(&self) -> &str {
        self.attempts.key()
    }

    fn role(&self) -> ProcessRole {
        self.attempts.role()
    }

    fn mode(&self) -> RunMode {
        self.attempts.mode()
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if self.attempts.runs.fetch_add(1, Ordering::SeqCst) == 0 {
                let _ = self.first_failure.set(Instant::now());
                bail!("first attempt fails");
            }
            self.retry_started.notify_one();
            context.stopped().await;
            Ok(())
        })
    }
}
