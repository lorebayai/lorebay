use std::future::pending;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::future::BoxFuture;
use lorebay_database::Backend;
use lorebay_jobs::{
    InProcessLeases, Job, JobContext, JobLeases, JobLeasesCapabilities, JobRunner, LeaseKey,
    LeaseSession, ProcessRole, RunMode, RunnerError,
};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep, timeout};

use crate::helpers::{CountingJob, backend, eventually, test_database};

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
#[expect(
    clippy::disallowed_methods,
    reason = "the query builder cannot terminate Postgres backends"
)]
async fn lost_lease_connection_stops_every_job() -> Result<()> {
    if backend() == Backend::Sqlite {
        return Ok(());
    }

    let database = test_database().await?;
    let (leases, _) = database.leases_for_two_processes();
    let first = Arc::new(CountingJob::new(
        "first",
        RunMode::Leased(LeaseKey::new(900)),
    ));
    let second = Arc::new(CountingJob::new(
        "second",
        RunMode::Leased(LeaseKey::new(901)),
    ));
    let runner = JobRunner::start(
        database.settings(leases),
        vec![first.clone(), second.clone()],
    )
    .await?;
    eventually(Duration::from_secs(1), || {
        first.active() == 1 && second.active() == 1
    })
    .await?;

    let terminated = database
        .admin
        .query_all_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
         WHERE application_name = 'lorebay-job-leases' AND datname = current_database()",
        ))
        .await?;
    assert_eq!(
        terminated.len(),
        1,
        "all the jobs share one lease connection"
    );

    eventually(Duration::from_secs(10), || {
        first.active() == 0 && second.active() == 0
    })
    .await?;
    eventually(Duration::from_secs(20), || {
        first.active() == 1 && second.active() == 1
    })
    .await?;
    runner.stop().await;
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
async fn start_refuses_jobs_sharing_a_lease_key() -> Result<()> {
    let database = test_database().await?;
    let mode = RunMode::Leased(LeaseKey::new(901));
    let first = Arc::new(CountingJob::new("first", mode));
    let second = Arc::new(CountingJob {
        role: ProcessRole::Serve,
        ..CountingJob::new("second", mode)
    });

    let result = JobRunner::start(
        database.settings(database.leases_for_two_processes().0),
        vec![first, second],
    )
    .await;

    assert!(
        matches!(result, Err(RunnerError::DuplicateLeaseKey { first, second, key: 901 }) if first == "first" && second == "second"),
        "a key must stay unique across all registered roles"
    );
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
    assert!(
        session.try_take(LeaseKey::new(900)).await?,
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

#[tokio::test]
async fn cancelled_start_releases_lease_without_leaving_job_active() -> Result<()> {
    let database = test_database().await?;
    let first_key = LeaseKey::new(900);
    let next_key = LeaseKey::new(901);
    let leases = InProcessLeases::default();
    let mut peer = leases.open().await?;
    let next_attempt = Arc::new(Notify::new());
    let blocked_leases = Arc::new(BlockedLeases {
        leases,
        key: next_key,
        requested: next_attempt.clone(),
    });
    let first = Arc::new(CountingJob::new("first", RunMode::Leased(first_key)));
    let next = Arc::new(CountingJob::new("next", RunMode::Leased(next_key)));
    let mut startup = Box::pin(JobRunner::start(
        database.settings(blocked_leases),
        vec![first.clone(), next],
    ));
    tokio::select! {
        result = &mut startup => {
            result?.stop().await;
            bail!("startup must wait for the pending lease attempt");
        }
        reached = timeout(Duration::from_secs(1), next_attempt.notified()) => reached?,
    }
    assert!(
        !peer.try_take(first_key).await?,
        "startup holds the first lease while trying the second"
    );
    // A prematurely spawned job can start while startup waits for the second lease.
    let _ = eventually(Duration::from_millis(100), || first.active() == 1).await;

    drop(startup);

    assert!(
        peer.try_take(first_key).await?,
        "cancelled startup frees the lease for another session"
    );
    assert_eq!(
        first.active(),
        0,
        "an acquired key excludes any earlier job with that lease"
    );
    peer.close().await?;
    Ok(())
}

#[tokio::test]
async fn stop_holds_lease_until_active_step_finishes() -> Result<()> {
    let database = test_database().await?;
    let (leases, observer) = database.leases_for_two_processes();
    let key = LeaseKey::new(900);
    let job = Arc::new(DrainingJob {
        job: CountingJob::new("drain", RunMode::Leased(key)),
        entered: Notify::new(),
        stopping: Notify::new(),
        finish: Notify::new(),
    });
    let runner = JobRunner::start(database.settings(leases), vec![job.clone()]).await?;
    timeout(Duration::from_secs(1), job.entered.notified()).await?;

    let stop = tokio::spawn(runner.stop());
    timeout(Duration::from_secs(1), job.stopping.notified()).await?;
    if backend() == Backend::Postgres {
        // A draining runner must heartbeat longer than the session can stay idle.
        sleep(Duration::from_secs(21)).await;
    }

    let mut session = observer.open().await?;
    assert!(
        !session.try_take(key).await?,
        "shutdown keeps the lease during the current step"
    );
    job.finish.notify_one();
    timeout(Duration::from_secs(2), stop).await??;
    assert_eq!(job.job.active(), 0, "shutdown joins the completed step");
    assert!(
        session.try_take(key).await?,
        "the lease is free after the step finishes"
    );
    session.close().await?;
    Ok(())
}

#[tokio::test]
async fn stalled_leased_job_yields_to_another_runner() -> Result<()> {
    let database = test_database().await?;
    let (first, second) = database.leases_for_two_processes();
    let mode = RunMode::Leased(LeaseKey::new(900));
    let stalled = Arc::new(StalledJob(CountingJob::new("leased", mode)));
    let takeover = Arc::new(CountingJob::new("leased", mode));
    let holder = JobRunner::start(database.settings(first), vec![stalled.clone()]).await?;
    let peer = JobRunner::start(database.settings(second), vec![takeover.clone()]).await?;
    eventually(Duration::from_secs(1), || stalled.0.active() == 1).await?;

    eventually(Duration::from_secs(36), || takeover.active() == 1).await?;

    assert_eq!(
        stalled.0.active(),
        0,
        "the stalled step is cancelled before takeover"
    );
    assert_eq!(
        stalled.0.runs.load(Ordering::SeqCst),
        1,
        "the stalled holder leaves first chance to its peer"
    );
    holder.stop().await;
    peer.stop().await;
    Ok(())
}

#[tokio::test]
async fn stalled_claims_rows_job_restarts() -> Result<()> {
    let database = test_database().await?;
    let stalled = Arc::new(StalledJob(CountingJob::new("claims", RunMode::ClaimsRows)));
    let runner = JobRunner::start(
        database.settings(database.leases_for_two_processes().0),
        vec![stalled.clone()],
    )
    .await?;

    eventually(Duration::from_secs(34), || {
        stalled.0.runs.load(Ordering::SeqCst) >= 2
    })
    .await?;

    assert_eq!(
        stalled.0.max_running.load(Ordering::SeqCst),
        1,
        "the stalled task ends before its retry"
    );
    runner.stop().await;
    Ok(())
}

#[derive(Debug)]
struct BlockedLeases {
    leases: InProcessLeases,
    key: LeaseKey,
    requested: Arc<Notify>,
}

impl JobLeases for BlockedLeases {
    fn capabilities(&self) -> JobLeasesCapabilities {
        self.leases.capabilities()
    }

    fn open(&self) -> BoxFuture<'_, Result<Box<dyn LeaseSession>>> {
        Box::pin(async {
            let session: Box<dyn LeaseSession> = Box::new(BlockedSession {
                session: self.leases.open().await?,
                key: self.key,
                requested: self.requested.clone(),
            });
            Ok(session)
        })
    }
}

struct BlockedSession {
    session: Box<dyn LeaseSession>,
    key: LeaseKey,
    requested: Arc<Notify>,
}

impl LeaseSession for BlockedSession {
    fn try_take(&mut self, key: LeaseKey) -> BoxFuture<'_, Result<bool>> {
        if key == self.key {
            self.requested.notify_one();
            return Box::pin(pending());
        }
        self.session.try_take(key)
    }

    fn free(&mut self, key: LeaseKey) -> BoxFuture<'_, Result<bool>> {
        self.session.free(key)
    }

    fn heartbeat(&mut self) -> BoxFuture<'_, Result<()>> {
        self.session.heartbeat()
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, Result<()>> {
        self.session.close()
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

struct DrainingJob {
    job: CountingJob,
    entered: Notify,
    stopping: Notify,
    finish: Notify,
}

impl Job for DrainingJob {
    fn key(&self) -> &str {
        self.job.key()
    }

    fn role(&self) -> ProcessRole {
        self.job.role()
    }

    fn mode(&self) -> RunMode {
        self.job.mode()
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let _guard = self.job.enter();
            context
                .step(async {
                    self.entered.notify_one();
                    context.stopped().await;
                    self.stopping.notify_one();
                    self.finish.notified().await;
                })
                .await;
            Ok(())
        })
    }
}

struct StalledJob(CountingJob);

impl Job for StalledJob {
    fn key(&self) -> &str {
        self.0.key()
    }

    fn role(&self) -> ProcessRole {
        self.0.role()
    }

    fn mode(&self) -> RunMode {
        self.0.mode()
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let _guard = self.0.enter();
            if self.0.runs.fetch_add(1, Ordering::SeqCst) == 0 {
                context.step(pending::<()>()).await;
            }
            context.stopped().await;
            Ok(())
        })
    }
}
