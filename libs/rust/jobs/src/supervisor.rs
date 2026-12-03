use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use lorebay_database::Database;
use tokio::task::{Id, JoinError, JoinSet};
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

    pub(crate) async fn start(&mut self) {
        self.round(Round::Startup).await;
    }

    async fn round(&mut self, round: Round) {
        if self.session.is_none() && !self.open().await {
            return;
        }
        if self.call(LeaseCall::Heartbeat).await.is_none() {
            return;
        }

        let now = Instant::now();
        let candidates: Vec<LeaseKey> = self
            .jobs
            .iter()
            .filter(|(_, job)| !job.held && job.ready_at <= now)
            .map(|(&key, _)| key)
            .collect();
        // Startup can be cancelled at any lease await, so jobs start only once those calls end.
        let mut staged = Vec::new();
        for key in candidates {
            if self.stop.is_cancelled() {
                break;
            }
            match self.call(LeaseCall::Take(key)).await {
                Some(true) if matches!(round, Round::Startup) => staged.push(key),
                Some(true) => self.start_job(key),
                Some(false) => {}
                None => return,
            }
        }
        for key in staged {
            self.start_job(key);
        }
    }

    pub(crate) async fn run(mut self) {
        let mut rounds = interval_at(Instant::now() + ROUND_INTERVAL, ROUND_INTERVAL);
        rounds.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                () = self.stop.cancelled() => break,
                Some(ended) = self.running.join_next_with_id() => self.end_job(ended).await,
                _ = rounds.tick() => self.round(Round::Scheduled).await,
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

    async fn call(&mut self, call: LeaseCall) -> Option<bool> {
        let session = self.session.as_mut()?;
        match timeout(CALL_TIMEOUT, async {
            match call {
                LeaseCall::Free(key) => session.free(key).await,
                LeaseCall::Heartbeat => session.heartbeat().await.map(|()| true),
                LeaseCall::Take(key) => session.try_take(key).await,
            }
        })
        .await
        {
            Ok(Ok(answer)) => return Some(answer),
            Ok(Err(error)) => error!(%error, "lost the job lease session"),
            Err(_) => error!("a job lease call timed out"),
        }
        self.lose_session().await;
        None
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
        if self.call(LeaseCall::Free(key)).await == Some(false) {
            warn!(key = key.get(), "job lease was no longer held");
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
                    self.call(LeaseCall::Heartbeat).await;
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

enum LeaseCall {
    Free(LeaseKey),
    Heartbeat,
    Take(LeaseKey),
}

enum Round {
    Scheduled,
    Startup,
}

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
