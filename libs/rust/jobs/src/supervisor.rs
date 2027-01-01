use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use tokio::task::{Id, JoinError, JoinHandle, JoinSet};
use tokio::time::error::Elapsed;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at, timeout};
use tokio_util::sync::CancellationToken;
use tracing::{error, warn};

use crate::metrics::JobMetrics;
use crate::runner::{RestartBackoff, RunOutcome, join_failure_reason, run_job_once};
use crate::{Job, JobLimits, LeaseKey, LeaseSession, RunnerSettings};

pub(crate) struct Supervisor {
    settings: RunnerSettings,
    stop: CancellationToken,
    jobs: BTreeMap<LeaseKey, LeasedJob>,
    running: JoinSet<RunOutcome>,
    session: Option<Box<dyn LeaseSession>>,
    releases: VecDeque<(LeaseKey, Option<Duration>)>,
    runs: HashMap<Id, RunningLease>,
    metrics: Arc<JobMetrics>,
}

impl Supervisor {
    pub(crate) fn new(
        settings: &RunnerSettings,
        stop: CancellationToken,
        jobs: BTreeMap<LeaseKey, Arc<dyn Job>>,
        metrics: Arc<JobMetrics>,
    ) -> Self {
        Self {
            settings: settings.clone(),
            stop,
            jobs: jobs
                .into_iter()
                .map(|(key, job)| (key, LeasedJob::new(job, &settings.limits)))
                .collect(),
            running: JoinSet::new(),
            session: None,
            releases: VecDeque::new(),
            runs: HashMap::new(),
            metrics,
        }
    }

    pub(crate) async fn start(mut self) -> JoinHandle<()> {
        let mut rounds = interval_at(
            Instant::now() + self.settings.limits.lease_round,
            self.settings.limits.lease_round,
        );
        rounds.set_missed_tick_behavior(MissedTickBehavior::Delay);
        self.round().await;
        tokio::spawn(self.run(rounds))
    }

    async fn round(&mut self) {
        if self.session.is_none() && (!self.open().await || self.stop.is_cancelled()) {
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
        let result = timeout(
            self.settings.limits.lease_call,
            session.try_take(&candidates),
        )
        .await;
        // A cancelled startup releases its session safely because no jobs start before this await.
        if let Some(keys) = self.finish_call(result).await {
            for key in keys {
                if candidates.binary_search(&key).is_ok() {
                    self.start_job(key);
                }
            }
        }
    }

    async fn run(mut self, mut rounds: Interval) {
        let mut last_call_was_round = true;
        loop {
            while let Some(ended) = self.running.try_join_next_with_id() {
                self.queue_release(ended);
            }
            let draining = self.stop.is_cancelled();
            let pending = !self.releases.is_empty();
            if draining && self.running.is_empty() && !pending {
                break;
            }
            tokio::select! {
                biased;
                () = self.stop.cancelled(), if !draining => {}
                Some(ended) = self.running.join_next_with_id() => self.queue_release(ended),
                // A slow call can leave a release and a round due together. Give both a turn.
                _ = rounds.tick(), if !last_call_was_round || !pending => {
                    if draining {
                        self.heartbeat().await;
                    } else {
                        self.round().await;
                    }
                    last_call_was_round = true;
                }
                () = ready(()), if pending => {
                    self.free_next().await;
                    last_call_was_round = false;
                }
            }
        }
        self.close().await;
    }

    async fn open(&mut self) -> bool {
        match timeout(self.settings.limits.lease_call, self.settings.leases.open()).await {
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
            let result = timeout(self.settings.limits.lease_call, session.heartbeat()).await;
            self.finish_call(result).await;
        }
    }

    fn start_job(&mut self, key: LeaseKey) {
        let Some(leased) = self.jobs.get_mut(&key).filter(|job| !job.held) else {
            return;
        };
        leased.held = true;
        let started = Instant::now();
        let task = self.running.spawn(run_job_once(
            leased.job.clone(),
            self.settings.clone(),
            self.stop.clone(),
            self.metrics.clone(),
        ));
        self.runs.insert(task.id(), RunningLease { key, started });
    }

    fn queue_release(&mut self, ended: Result<(Id, RunOutcome), JoinError>) {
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
        let delay = match ended {
            Ok((_, RunOutcome::Stalled)) => {
                leased.backoff.reset_after(started.elapsed());
                Some(self.settings.limits.lease_stall)
            }
            result if !self.stop.is_cancelled() => {
                if let Err(error) = result {
                    error!(
                        job = leased.job.key(),
                        reason = join_failure_reason(&error),
                        "leased job task failed"
                    );
                    if error.is_panic() {
                        self.metrics.record_restart(leased.job.key(), "panicked");
                    }
                }
                Some(leased.backoff.next_delay(started.elapsed()))
            }
            _ => None,
        };
        self.releases.push_back((key, delay));
    }

    async fn free_next(&mut self) {
        let Some((key, delay)) = self.releases.front().copied() else {
            return;
        };
        if let Some(session) = self.session.as_mut() {
            let result = timeout(self.settings.limits.lease_call, session.free(key)).await;
            if self.finish_call(result).await == Some(false) {
                warn!(
                    class = key.class(),
                    key = key.key(),
                    "job lease was no longer held"
                );
                if !self.stop.is_cancelled()
                    && let Some(leased) = self.jobs.get(&key)
                {
                    self.metrics.record_lease_loss(leased.job.key());
                }
            }
        }
        if self
            .releases
            .front()
            .is_some_and(|&(front, _)| front == key)
        {
            self.releases.pop_front();
            self.finish_release(key, delay);
        }
    }

    fn finish_release(&mut self, key: LeaseKey, delay: Option<Duration>) {
        if let Some(leased) = self.jobs.get_mut(&key) {
            leased.held = false;
            if let Some(delay) = delay {
                leased.ready_at = Instant::now() + delay;
            }
        }
    }

    async fn lose_session(&mut self) {
        self.running.shutdown().await;
        self.session = None;
        self.runs.clear();
        while let Some((key, delay)) = self.releases.pop_front() {
            self.finish_release(key, delay);
        }
        let stopping = self.stop.is_cancelled();
        for job in self.jobs.values_mut() {
            if job.held && !stopping {
                self.metrics.record_lease_loss(job.job.key());
            }
            job.held = false;
        }
    }

    async fn close(mut self) {
        let Some(session) = self.session.take() else {
            return;
        };
        match timeout(self.settings.limits.lease_call, session.close()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => error!(%error, "could not close the job lease session"),
            Err(_) => error!("closing the job lease session timed out"),
        }
    }
}

struct LeasedJob {
    job: Arc<dyn Job>,
    ready_at: Instant,
    backoff: RestartBackoff,
    held: bool,
}

impl LeasedJob {
    fn new(job: Arc<dyn Job>, limits: &JobLimits) -> Self {
        Self {
            job,
            ready_at: Instant::now(),
            backoff: RestartBackoff::new(limits),
            held: false,
        }
    }
}

struct RunningLease {
    key: LeaseKey,
    started: Instant,
}
