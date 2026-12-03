use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use lorebay_database::Database;
use tokio::task::{Id, JoinError, JoinSet};
use tokio::time::error::Elapsed;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at, timeout};
use tokio_util::sync::CancellationToken;
use tracing::{error, warn};

use crate::runner::{RestartBackoff, RunOutcome, run_job_once};
use crate::{Job, JobLeases, LeaseKey, LeaseSession, RunnerSettings};

pub(crate) struct Supervisor {
    database: Database,
    leases: Arc<dyn JobLeases>,
    stop: CancellationToken,
    jobs: BTreeMap<LeaseKey, LeasedJob>,
    running: JoinSet<RunOutcome>,
    session: Option<Box<dyn LeaseSession>>,
    runs: HashMap<Id, RunningLease>,
}

impl Supervisor {
    pub(crate) fn new(
        settings: &RunnerSettings,
        stop: CancellationToken,
        jobs: BTreeMap<LeaseKey, Arc<dyn Job>>,
    ) -> Self {
        Self {
            database: settings.database.clone(),
            leases: settings.leases.clone(),
            stop,
            jobs: jobs
                .into_iter()
                .map(|(key, job)| (key, LeasedJob::new(job)))
                .collect(),
            running: JoinSet::new(),
            session: None,
            runs: HashMap::new(),
        }
    }

    pub(crate) async fn round(&mut self) {
        if self.session.is_none() && !self.open().await {
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };

        let now = Instant::now();
        let candidates: Vec<LeaseKey> = self
            .jobs
            .iter()
            .filter(|(_, job)| !job.held && job.ready_at <= now)
            .map(|(&key, _)| key)
            .collect();
        let result = timeout(CALL_TIMEOUT, session.try_take(&candidates)).await;
        // A cancelled startup releases its session safely because no jobs start before this await.
        if let Some(keys) = self.finish_call(result).await {
            for key in keys {
                self.start_job(key);
            }
        }
    }

    pub(crate) async fn run(mut self) {
        let mut rounds = interval_at(Instant::now() + ROUND_INTERVAL, ROUND_INTERVAL);
        rounds.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                () = self.stop.cancelled() => break,
                Some(ended) = self.running.join_next_with_id() => self.end_job(ended).await,
                _ = rounds.tick() => self.round().await,
            }
        }
        self.drain(rounds).await;
    }

    async fn open(&mut self) -> bool {
        match timeout(CALL_TIMEOUT, self.leases.open()).await {
            Ok(Ok(session)) => {
                self.session = Some(session);
                true
            }
            Ok(Err(error)) => {
                error!(%error, "could not open a job lease session");
                false
            }
            Err(_) => {
                error!("opening a job lease session timed out");
                false
            }
        }
    }

    async fn finish_call<T>(&mut self, result: Result<Result<T>, Elapsed>) -> Option<T> {
        match result {
            Ok(Ok(answer)) => return Some(answer),
            Ok(Err(error)) => error!(%error, "lost the job lease session"),
            Err(_) => error!("a job lease call timed out"),
        }
        self.lose_session().await;
        None
    }

    async fn heartbeat(&mut self) {
        if let Some(session) = self.session.as_mut() {
            let result = timeout(CALL_TIMEOUT, session.heartbeat()).await;
            self.finish_call(result).await;
        }
    }

    fn start_job(&mut self, key: LeaseKey) {
        let Some(leased) = self.jobs.get_mut(&key) else {
            return;
        };
        leased.held = true;
        let started = Instant::now();
        let task = self.running.spawn(run_job_once(
            leased.job.clone(),
            self.database.clone(),
            self.stop.clone(),
        ));
        self.runs.insert(task.id(), RunningLease { key, started });
    }

    async fn end_job(&mut self, ended: Result<(Id, RunOutcome), JoinError>) {
        let id = match &ended {
            Ok((id, _)) => *id,
            Err(error) => error.id(),
        };
        let Some(RunningLease { key, started }) = self.runs.remove(&id) else {
            return;
        };
        let Some(leased) = self.jobs.get_mut(&key) else {
            return;
        };
        leased.held = false;
        let delay = match ended {
            Ok((_, RunOutcome::Stalled)) => {
                leased.backoff.reset_after(started.elapsed());
                Some(STEP_BACK)
            }
            result if !self.stop.is_cancelled() => {
                if let Err(error) = result {
                    error!(job = leased.job.key(), %error, "leased job task failed");
                }
                Some(leased.backoff.next_delay(started.elapsed()))
            }
            _ => None,
        };
        if let Some(session) = self.session.as_mut() {
            let result = timeout(CALL_TIMEOUT, session.free(key)).await;
            if self.finish_call(result).await == Some(false) {
                warn!(key = key.get(), "job lease was no longer held");
            }
        }
        if let Some(delay) = delay
            && let Some(leased) = self.jobs.get_mut(&key)
        {
            leased.ready_at = Instant::now() + delay;
        }
    }

    async fn lose_session(&mut self) {
        self.running.shutdown().await;
        self.session = None;
        self.runs.clear();
        for job in self.jobs.values_mut() {
            job.held = false;
        }
    }

    async fn drain(mut self, mut rounds: Interval) {
        while !self.running.is_empty() {
            tokio::select! {
                biased;
                Some(ended) = self.running.join_next_with_id() => self.end_job(ended).await,
                _ = rounds.tick() => {
                    self.heartbeat().await;
                }
            }
        }

        let Some(session) = self.session.take() else {
            return;
        };
        match timeout(CALL_TIMEOUT, session.close()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => error!(%error, "could not close the job lease session"),
            Err(_) => error!("closing the job lease session timed out"),
        }
    }
}

const CALL_TIMEOUT: Duration = Duration::from_secs(5);
const ROUND_INTERVAL: Duration = Duration::from_secs(5);
const STEP_BACK: Duration = Duration::from_secs(10);

struct LeasedJob {
    job: Arc<dyn Job>,
    ready_at: Instant,
    backoff: RestartBackoff,
    held: bool,
}

impl LeasedJob {
    fn new(job: Arc<dyn Job>) -> Self {
        Self {
            job,
            ready_at: Instant::now(),
            backoff: RestartBackoff::default(),
            held: false,
        }
    }
}

struct RunningLease {
    key: LeaseKey,
    started: Instant,
}
