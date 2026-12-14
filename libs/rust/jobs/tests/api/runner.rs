use std::future::pending;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::future::BoxFuture;
use lorebay_database::{Backend, LEASE_CLASS};
use lorebay_jobs::{
    InProcessLeases, Job, JobContext, JobLeases, JobLeasesCapabilities, JobRunner, LeaseKey,
    LeaseSession, ProcessRole, RunMode, RunnerError, RunningJobs, jobs,
};
use lorebay_types::SystemClock;
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{Instant, sleep, timeout};

use crate::helpers::{CountingJob, HOST_CLASS, TestDatabase, backend, eventually, test_database};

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
async fn runner_batches_every_missing_lease_and_checks_an_empty_round() -> Result<()> {
    let database = test_database().await?;
    let (leases, holder) = database.leases_for_two_processes();
    let mut holder = holder.open().await?;
    let keys: Vec<LeaseKey> = (910..930).map(LeaseKey::new).collect();
    let held = &keys[10..];
    assert_eq!(
        holder.try_take(held).await?,
        held,
        "half the keys are held at startup"
    );
    let jobs: Vec<_> = keys
        .iter()
        .map(|&key| CountingJob::new(key.key().to_string(), RunMode::Leased(key)))
        .map(Arc::new)
        .collect();
    let (runner, mut observed) = start_observed_runner(&database, leases, &jobs).await?;
    let (startup, first) = next_call(&mut observed).await?;
    assert_eq!(
        first,
        SessionCall::Take(keys.clone()),
        "startup tries every key in one session call"
    );
    eventually(Duration::from_secs(1), || {
        jobs[..10].iter().all(|job| job.active() == 1)
    })
    .await?;
    assert!(
        jobs[10..].iter().all(|job| job.active() == 0),
        "the first batch respects held keys"
    );
    holder.close().await?;

    let (next_round, second) = next_call(&mut observed).await?;
    assert!(
        next_round - startup < Duration::from_secs(7),
        "a slow startup take counts toward the five-second period"
    );
    assert_eq!(
        second,
        SessionCall::Take(held.to_vec()),
        "the next round tries every missing key in one call"
    );
    eventually(Duration::from_secs(5), || {
        jobs.iter().all(|job| job.active() == 1)
    })
    .await?;
    assert_eq!(
        next_call(&mut observed).await?.1,
        SessionCall::Take(Vec::new()),
        "a round with no missing keys still checks the session in one call"
    );
    if backend() == Backend::Postgres {
        terminate_lease_connection(&database).await?;
        eventually(Duration::from_secs(10), || {
            jobs.iter().all(|job| job.active() == 0)
        })
        .await?;
    }
    runner.stop().await;
    Ok(())
}

#[tokio::test]
async fn runner_takes_newly_available_key_between_slow_releases() -> Result<()> {
    let database = test_database().await?;
    let leases = InProcessLeases::default();
    let mut peer = leases.open().await?;
    let missing = LeaseKey::new(905);
    assert_eq!(
        peer.try_take(&[missing]).await?,
        [missing],
        "the peer owns the missing key"
    );
    let (calls, mut observed) = unbounded_channel();
    let adapter = Arc::new(ObservedLeases {
        leases: Arc::new(leases),
        calls,
        round_delay: Duration::ZERO,
        free_delay: Duration::from_secs(3),
        extra_grant: None,
    });
    let mut jobs: Vec<Arc<dyn Job>> = (900..905)
        .map(|key| {
            Arc::new(FailingJob {
                attempts: CountingJob::new(
                    format!("retry-{key}"),
                    RunMode::Leased(LeaseKey::new(key)),
                ),
                first_failure: OnceLock::new(),
                retry_started: Notify::new(),
            }) as Arc<dyn Job>
        })
        .collect();
    let waiting = Arc::new(CountingJob::new("waiting", RunMode::Leased(missing)));
    jobs.push(waiting.clone());
    let runner = JobRunner::start(database.settings(adapter), jobs).await?;
    let (_, startup) = next_call(&mut observed).await?;
    assert!(
        matches!(startup, SessionCall::Take(keys) if keys.contains(&missing)),
        "startup includes the unavailable key"
    );
    peer.close().await?;

    let mut releases = 0;
    loop {
        match next_call(&mut observed).await?.1 {
            SessionCall::Free(_) => releases += 1,
            SessionCall::Take(keys) => {
                assert!(
                    keys.contains(&missing),
                    "the due round retries the missing key"
                );
                break;
            }
            _ => bail!("a running session releases or acquires its leases"),
        }
    }
    assert!(
        releases <= 2,
        "two three-second releases already span the five-second period"
    );
    eventually(Duration::from_secs(2), || waiting.active() == 1).await?;
    runner.stop().await;
    Ok(())
}

#[tokio::test]
async fn runner_ignores_duplicate_grants_and_keys_outside_the_requested_batch() -> Result<()> {
    let database = test_database().await?;
    let failed_key = LeaseKey::new(900);
    let waiting_key = LeaseKey::new(901);
    let leases = InProcessLeases::default();
    let mut peer = leases.open().await?;
    peer.try_take(&[waiting_key]).await?;
    let (calls, mut observed) = unbounded_channel();
    let adapter = Arc::new(ObservedLeases {
        leases: Arc::new(leases),
        calls,
        round_delay: Duration::from_secs(3),
        free_delay: Duration::from_secs(3),
        extra_grant: Some(failed_key),
    });
    let failed = Arc::new(FailingJob {
        attempts: CountingJob::new("retry", RunMode::Leased(failed_key)),
        first_failure: OnceLock::new(),
        retry_started: Notify::new(),
    });
    let waiting = Arc::new(CountingJob::new("waiting", RunMode::Leased(waiting_key)));
    let runner = JobRunner::start(
        database.settings(adapter),
        vec![failed.clone(), waiting.clone()],
    )
    .await?;
    peer.close().await?;
    assert_eq!(
        next_call(&mut observed).await?.1,
        SessionCall::Take(vec![failed_key, waiting_key]),
        "both jobs are candidates at startup"
    );
    assert_eq!(
        next_call(&mut observed).await?.1,
        SessionCall::Free(failed_key),
        "the failed run releases its lease before backoff"
    );
    assert_eq!(
        failed.attempts.runs.load(Ordering::SeqCst),
        1,
        "a repeated grant in one batch starts a single run"
    );
    assert_eq!(
        next_call(&mut observed).await?.1,
        SessionCall::Take(vec![waiting_key]),
        "the next batch omits the job whose release just started its backoff"
    );
    eventually(Duration::from_secs(5), || waiting.active() == 1).await?;
    runner.stop().await;
    assert_eq!(
        failed.attempts.runs.load(Ordering::SeqCst),
        1,
        "a returned key outside the requested batch cannot bypass backoff"
    );
    Ok(())
}

#[tokio::test]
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

    terminate_lease_connection(&database).await?;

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
        matches!(result, Err(RunnerError::DuplicateLeaseKey { first, second, class: LEASE_CLASS, key: 901 }) if first == "first" && second == "second"),
        "a key must stay unique across all registered roles"
    );
    Ok(())
}

#[tokio::test]
async fn start_refuses_lease_key_bound_to_another_job() -> Result<()> {
    let database = test_database().await?;
    let (first, second) = database.leases_for_two_processes();
    let mode = RunMode::Leased(LeaseKey::new(902));
    let alpha = Arc::new(CountingJob::new("alpha", mode));
    let runner = JobRunner::start(database.settings(first), vec![alpha]).await?;
    runner.stop().await;

    let beta = Arc::new(CountingJob::new("beta", mode));
    let result = JobRunner::start(database.settings(second), vec![beta]).await;

    assert!(
        matches!(result, Err(RunnerError::LeaseKeyTaken { job, holder, class: LEASE_CLASS, key: 902 }) if job == "beta" && holder == "alpha"),
        "shutdown frees the lease without releasing its name binding"
    );

    let rebound = Arc::new(CountingJob::new(
        "alpha",
        RunMode::Leased(LeaseKey::in_class(HOST_CLASS, 902)),
    ));
    let (third, _) = database.leases_for_two_processes();
    let result = JobRunner::start(database.settings(third), vec![rebound]).await;

    assert!(
        matches!(result, Err(RunnerError::LeaseKeyTaken { job, holder, class: LEASE_CLASS, key: 902 }) if job == "alpha" && holder == "alpha"),
        "a job keeps the class it was bound to"
    );
    Ok(())
}

#[tokio::test]
async fn start_runs_same_key_in_two_classes() -> Result<()> {
    let database = test_database().await?;
    let (first, second) = database.leases_for_two_processes();
    let host_key = RunMode::Leased(LeaseKey::in_class(HOST_CLASS, 906));
    let library = Arc::new(CountingJob::new(
        "library",
        RunMode::Leased(LeaseKey::new(906)),
    ));
    let host = Arc::new(CountingJob::new("host", host_key));
    let host_peer = Arc::new(CountingJob::new("host", host_key));
    let runner = JobRunner::start(
        database.settings(first),
        vec![library.clone(), host.clone()],
    )
    .await?;
    let peer = JobRunner::start(database.settings(second), vec![host_peer.clone()]).await?;

    eventually(Duration::from_secs(1), || {
        library.active() == 1 && host.active() == 1
    })
    .await?;
    assert_eq!(
        host_peer.active(),
        0,
        "a Host class lease still runs in one process"
    );
    runner.stop().await;
    peer.stop().await;
    Ok(())
}

#[tokio::test]
async fn retention_keeps_key_one_in_library_class() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }
    let database = test_database().await?;
    let (leases, _) = database.leases_for_two_processes();
    let runner = JobRunner::start(
        database.settings(leases),
        jobs(Vec::new(), Arc::new(SystemClock)),
    )
    .await?;

    let answer = database
        .admin
        .query_one(
            Query::select().expr(
                Func::cust(Alias::new("pg_try_advisory_lock"))
                    .arg(LEASE_CLASS)
                    .arg(1),
            ),
        )
        .await?
        .context("pg_try_advisory_lock returns one row")?;
    assert!(
        !answer.try_get_by_index::<bool>(0)?,
        "retention holds the lock an older process takes for key 1"
    );
    runner.stop().await;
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
        peer.try_take(&[first_key]).await?.is_empty(),
        "startup holds the first lease while trying the second"
    );
    // A prematurely spawned job can start while startup waits for the second lease.
    let _ = eventually(Duration::from_millis(100), || first.active() == 1).await;

    drop(startup);

    assert_eq!(
        peer.try_take(&[first_key]).await?,
        [first_key],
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
        session.try_take(&[key]).await?.is_empty(),
        "shutdown keeps the lease during the current step"
    );
    job.finish.notify_one();
    timeout(Duration::from_secs(2), stop).await??;
    assert_eq!(job.job.active(), 0, "shutdown joins the completed step");
    assert_eq!(
        session.try_take(&[key]).await?,
        [key],
        "the lease is free after the step finishes"
    );
    session.close().await?;
    Ok(())
}

#[tokio::test]
async fn dropped_stop_aborts_unfinished_jobs() -> Result<()> {
    let database = test_database().await?;
    let (leases, observer) = database.leases_for_two_processes();
    let key = LeaseKey::new(900);
    let job = Arc::new(DrainingJob {
        job: CountingJob::new("drain", RunMode::Leased(key)),
        entered: Notify::new(),
        stopping: Notify::new(),
        finish: Notify::new(),
    });
    let claims = Arc::new(DrainingJob {
        job: CountingJob::new("drain_claims", RunMode::ClaimsRows),
        entered: Notify::new(),
        stopping: Notify::new(),
        finish: Notify::new(),
    });
    let runner =
        JobRunner::start(database.settings(leases), vec![job.clone(), claims.clone()]).await?;
    timeout(Duration::from_secs(1), job.entered.notified()).await?;
    timeout(Duration::from_secs(1), claims.entered.notified()).await?;
    assert!(
        timeout(Duration::from_millis(200), runner.stop())
            .await
            .is_err()
    );
    eventually(Duration::from_secs(1), || job.job.active() == 0)
        .await
        .context("leased job stays active after stop is dropped")?;
    eventually(Duration::from_secs(1), || claims.job.active() == 0)
        .await
        .context("claims job stays active after stop is dropped")?;
    let mut session = observer.open().await?;
    assert_eq!(session.try_take(&[key]).await?, [key]);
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

async fn start_observed_runner(
    database: &TestDatabase,
    leases: Arc<dyn JobLeases>,
    jobs: &[Arc<CountingJob>],
) -> Result<(RunningJobs, UnboundedReceiver<(Instant, SessionCall)>)> {
    let registered = jobs
        .iter()
        .cloned()
        .map(|job| job as Arc<dyn Job>)
        .collect();
    let (calls, observed) = unbounded_channel();
    let round_delay = if backend() == Backend::Postgres {
        Duration::from_secs(3)
    } else {
        Duration::ZERO
    };
    let leases = Arc::new(ObservedLeases {
        leases,
        calls,
        round_delay,
        free_delay: Duration::ZERO,
        extra_grant: None,
    });
    let runner = JobRunner::start(database.settings(leases), registered).await?;
    Ok((runner, observed))
}

async fn next_call(
    observed: &mut UnboundedReceiver<(Instant, SessionCall)>,
) -> Result<(Instant, SessionCall)> {
    timeout(Duration::from_secs(7), observed.recv())
        .await?
        .context("the runner keeps its lease session active")
}

#[expect(
    clippy::disallowed_methods,
    reason = "the query builder cannot terminate Postgres backends"
)]
async fn terminate_lease_connection(database: &TestDatabase) -> Result<()> {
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

    Ok(())
}

#[derive(Debug, Eq, PartialEq)]
enum SessionCall {
    Close,
    Free(LeaseKey),
    Heartbeat,
    Take(Vec<LeaseKey>),
}

#[derive(Debug)]
struct ObservedLeases {
    leases: Arc<dyn JobLeases>,
    calls: UnboundedSender<(Instant, SessionCall)>,
    round_delay: Duration,
    free_delay: Duration,
    extra_grant: Option<LeaseKey>,
}

impl JobLeases for ObservedLeases {
    fn capabilities(&self) -> JobLeasesCapabilities {
        self.leases.capabilities()
    }

    fn open(&self) -> BoxFuture<'_, Result<Box<dyn LeaseSession>>> {
        Box::pin(async {
            let session: Box<dyn LeaseSession> = Box::new(ObservedSession {
                session: self.leases.open().await?,
                calls: self.calls.clone(),
                round_delay: self.round_delay,
                free_delay: self.free_delay,
                extra_grant: self.extra_grant,
            });
            Ok(session)
        })
    }
}

struct ObservedSession {
    session: Box<dyn LeaseSession>,
    calls: UnboundedSender<(Instant, SessionCall)>,
    round_delay: Duration,
    free_delay: Duration,
    extra_grant: Option<LeaseKey>,
}

impl LeaseSession for ObservedSession {
    fn try_take<'a>(&'a mut self, keys: &'a [LeaseKey]) -> BoxFuture<'a, Result<Vec<LeaseKey>>> {
        Box::pin(async move {
            let _ = self
                .calls
                .send((Instant::now(), SessionCall::Take(keys.to_vec())));
            sleep(self.round_delay).await;
            let mut granted = self.session.try_take(keys).await?;
            granted.extend(self.extra_grant);
            Ok(granted)
        })
    }

    fn free(&mut self, key: LeaseKey) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move {
            let _ = self.calls.send((Instant::now(), SessionCall::Free(key)));
            sleep(self.free_delay).await;
            self.session.free(key).await
        })
    }

    fn heartbeat(&mut self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async {
            let _ = self.calls.send((Instant::now(), SessionCall::Heartbeat));
            sleep(self.round_delay).await;
            self.session.heartbeat().await
        })
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, Result<()>> {
        let _ = self.calls.send((Instant::now(), SessionCall::Close));
        self.session.close()
    }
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
    fn try_take<'a>(&'a mut self, keys: &'a [LeaseKey]) -> BoxFuture<'a, Result<Vec<LeaseKey>>> {
        Box::pin(async move {
            if keys.contains(&self.key) {
                let available: Vec<_> = keys
                    .iter()
                    .copied()
                    .filter(|&key| key != self.key)
                    .collect();
                self.session.try_take(&available).await?;
                self.requested.notify_one();
                return pending().await;
            }
            self.session.try_take(keys).await
        })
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
