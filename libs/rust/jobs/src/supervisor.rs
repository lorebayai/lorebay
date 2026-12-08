use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use lorebay_database::Database;
use lorebay_types::Parts;
use tokio::task::{Id, JoinError, JoinHandle, JoinSet};
use tokio::time::error::Elapsed;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at, timeout};
use tokio_util::sync::CancellationToken;
use tracing::{error, warn};

use crate::runner::{RestartBackoff, RunOutcome, run_job_once};
use crate::{Job, JobLeases, LeaseKey, LeaseSession, RunnerSettings};

pub(crate) struct Supervisor {
    database: Database,
    parts: Arc<Parts>,
    leases: Arc<dyn JobLeases>,
    stop: CancellationToken,
    jobs: BTreeMap<LeaseKey, LeasedJob>,
    running: JoinSet<RunOutcome>,
    session: Option<Box<dyn LeaseSession>>,
    releases: VecDeque<(LeaseKey, Option<Duration>)>,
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
            parts: settings.parts.clone(),
            leases: settings.leases.clone(),
            stop,
            jobs: jobs
                .into_iter()
                .map(|(key, job)| (key, LeasedJob::new(job)))
                .collect(),
            running: JoinSet::new(),
            session: None,
            releases: VecDeque::new(),
            runs: HashMap::new(),
        }
    }

    pub(crate) async fn start(mut self) -> JoinHandle<()> {
        let mut rounds = interval_at(Instant::now() + ROUND_INTERVAL, ROUND_INTERVAL);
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
        let result = timeout(CALL_TIMEOUT, session.try_take(&candidates)).await;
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
        let Some(leased) = self.jobs.get_mut(&key).filter(|job| !job.held) else {
            return;
        };
        leased.held = true;
        let started = Instant::now();
        let task = self.running.spawn(run_job_once(
            leased.job.clone(),
            self.database.clone(),
            self.parts.clone(),
            self.stop.clone(),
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
        self.releases.push_back((key, delay));
    }

    async fn free_next(&mut self) {
        let Some((key, delay)) = self.releases.pop_front() else {
            return;
        };
        if let Some(session) = self.session.as_mut() {
            let result = timeout(CALL_TIMEOUT, session.free(key)).await;
            if self.finish_call(result).await == Some(false) {
                warn!(
                    class = key.class(),
                    key = key.key(),
                    "job lease was no longer held"
                );
            }
        }
        self.finish_release(key, delay);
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
        for job in self.jobs.values_mut() {
            job.held = false;
        }
    }

    async fn close(mut self) {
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
