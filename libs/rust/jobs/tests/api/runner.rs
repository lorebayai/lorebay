use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, JobRunner, LeaseKey, ProcessRole, RunMode};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep, timeout};

use crate::helpers::{CountingJob, eventually, test_database};

#[tokio::test]
async fn two_runners_run_a_job_once() -> Result<()> {
    let database = test_database().await?;
    let (first, second) = database.leases_for_two_processes();
    let job = Arc::new(CountingJob::new(
        "leased",
        RunMode::Leased(LeaseKey::new(900)),
    ));
    let holder = JobRunner::start(database.settings(first), vec![job.clone()]).await?;
    let peer = JobRunner::start(database.settings(second), vec![job.clone()]).await?;

    sleep(Duration::from_secs(1)).await;

    assert!(
        job.runs.load(Ordering::SeqCst) >= 1,
        "readiness follows a lease attempt"
    );
    assert_eq!(
        job.max_running.load(Ordering::SeqCst),
        1,
        "a lease runs on one runner"
    );
    holder.stop().await;
    peer.stop().await;
    Ok(())
}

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
