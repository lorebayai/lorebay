use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use lorebay_database::{Database, WriteError};
use lorebay_types::Parts;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, Condition, DbErr, EntityTrait, QueryFilter, Set};
use thiserror::Error;
use tokio::sync::mpsc::unbounded_channel;
use tokio::task::{JoinError, JoinHandle, JoinSet};
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;
use tracing::{error, warn};
use typed_builder::TypedBuilder;

use crate::entity::job_lease;
use crate::metrics::JobMetrics;
use crate::supervisor::Supervisor;
use crate::{Job, JobContext, JobLeases, JobLimits, LeaseKey, ProcessRole, RunMode};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RunnerSettings {
    pub database: Database,
    pub leases: Arc<dyn JobLeases>,
    pub roles: Vec<ProcessRole>,
    pub parts: Arc<Parts>,
    /// The numbers jobs run under; unset, the defaults.
    #[builder(default = JobLimits::default())]
    pub limits: JobLimits,
}

#[derive(Debug, Error)]
pub enum RunnerError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("duplicate job {key}")]
    DuplicateJob { key: String },
    #[error("jobs {first} and {second} share lease key {key} in class {class}")]
    DuplicateLeaseKey {
        first: String,
        second: String,
        class: i32,
        key: i32,
    },
    #[error("lease key {key} in class {class} belongs to job {holder}, not {job}")]
    LeaseKeyTaken {
        job: String,
        holder: String,
        class: i32,
        key: i32,
    },
}

pub struct JobRunner;

impl JobRunner {
    /// Starts jobs in the configured roles, attempting to take each lease before returning.
    pub async fn start(
        settings: RunnerSettings,
        jobs: Vec<Arc<dyn Job>>,
    ) -> Result<RunningJobs, RunnerError> {
        check_jobs(&jobs)?;
        let stop = CancellationToken::new();
        let mut leased = BTreeMap::new();
        let mut claims = Vec::new();
        for job in jobs {
            if !settings.roles.contains(&job.role()) {
                continue;
            }
            match job.mode() {
                RunMode::Leased(key) => {
                    leased.insert(key, job);
                }
                RunMode::ClaimsRows => claims.push(job),
            }
        }

        let metrics = JobMetrics::new();
        let supervisor = if leased.is_empty() {
            None
        } else {
            register_leases(&settings.database, &leased).await?;
            let supervisor = Supervisor::new(&settings, stop.clone(), leased, metrics.clone());
            Some(supervisor.start().await)
        };
        let claims = claims
            .into_iter()
            .map(|job| {
                tokio::spawn(run_claims(
                    job,
                    settings.clone(),
                    stop.clone(),
                    metrics.clone(),
                ))
            })
            .collect();
        Ok(RunningJobs {
            stop,
            supervisor,
            claims,
        })
    }
}

/// A runner's active jobs. Dropping this handle aborts its jobs.
pub struct RunningJobs {
    stop: CancellationToken,
    supervisor: Option<JoinHandle<()>>,
    claims: Vec<JoinHandle<()>>,
}

impl RunningJobs {
    /// Lets jobs finish their current steps, frees their leases and closes the lease session.
    pub async fn stop(mut self) {
        self.stop.cancel();
        if let Some(task) = self.supervisor.as_mut() {
            join_runner(task).await;
        }
        self.supervisor = None;
        while let Some(task) = self.claims.last_mut() {
            join_runner(task).await;
            self.claims.pop();
        }
    }
}

impl Drop for RunningJobs {
    fn drop(&mut self) {
        self.stop.cancel();
        if let Some(task) = &self.supervisor {
            task.abort();
        }
        for task in &self.claims {
            task.abort();
        }
    }
}

pub(crate) enum RunOutcome {
    Ended,
    Stalled,
}

pub(crate) struct RestartBackoff {
    delay: Duration,
    first: Duration,
    longest: Duration,
}

impl RestartBackoff {
    pub(crate) fn new(limits: &JobLimits) -> Self {
        Self {
            delay: limits.restart_first,
            first: limits.restart_first,
            longest: limits.restart_longest,
        }
    }

    pub(crate) fn next_delay(&mut self, run_time: Duration) -> Duration {
        self.reset_after(run_time);
        let delay = self.delay;
        self.delay = (delay * 2).min(self.longest);
        delay
    }

    pub(crate) fn reset_after(&mut self, run_time: Duration) {
        if run_time >= self.longest {
            self.delay = self.first;
        }
    }
}

pub(crate) async fn run_job_once(
    job: Arc<dyn Job>,
    settings: RunnerSettings,
    stop: CancellationToken,
    metrics: Arc<JobMetrics>,
) -> RunOutcome {
    // Each run owns its stall receiver, so a report can only cancel the run that sent it.
    let (stalls, mut reports) = unbounded_channel();
    let context = JobContext::new(
        settings,
        stop,
        stalls,
        job.key().to_owned(),
        metrics.clone(),
    );
    if context.is_stopping() {
        return RunOutcome::Ended;
    }
    tokio::select! {
        biased;
        Some(key) = reports.recv() => {
            error!(job = %key, "job step stalled");
            if !context.is_stopping() {
                metrics.record_restart(&key, "stalled");
            }
            RunOutcome::Stalled
        }
        result = job.run(&context) => {
            match result {
                Err(error) => {
                    error!(job = job.key(), %error, "job failed");
                    if !context.is_stopping() {
                        metrics.record_restart(job.key(), "failed");
                    }
                }
                Ok(()) if !context.is_stopping() => {
                    warn!(job = job.key(), "job returned before shutdown");
                    metrics.record_restart(job.key(), "returned");
                }
                Ok(()) => {}
            }
            RunOutcome::Ended
        }
    }
}

// JoinError's Display includes the panic payload, which can hold user content.
pub(crate) fn join_failure_reason(error: &JoinError) -> &'static str {
    if error.is_panic() {
        "panicked"
    } else if error.is_cancelled() {
        "cancelled"
    } else {
        "failed"
    }
}

/// Refuses duplicate job names and shared advisory lease keys before running any job.
pub fn check_jobs(jobs: &[Arc<dyn Job>]) -> Result<(), RunnerError> {
    let mut names = BTreeSet::new();
    for job in jobs {
        if !names.insert(job.key()) {
            return Err(RunnerError::DuplicateJob {
                key: job.key().into(),
            });
        }
    }
    let mut keys = HashMap::new();
    for job in jobs {
        if let RunMode::Leased(key) = job.mode()
            && let Some(first) = keys.insert(key, job.key())
        {
            return Err(RunnerError::DuplicateLeaseKey {
                first: first.to_owned(),
                second: job.key().to_owned(),
                class: key.class(),
                key: key.key(),
            });
        }
    }
    Ok(())
}

async fn register_leases(
    database: &Database,
    leased: &BTreeMap<LeaseKey, Arc<dyn Job>>,
) -> Result<(), RunnerError> {
    let created_at = Utc::now().fixed_offset();
    database
        .write(async |transaction| {
            let rows: Vec<_> = leased
                .iter()
                .map(|(&key, job)| job_lease::ActiveModel {
                    job: Set(job.key().to_owned()),
                    lock_class: Set(key.class()),
                    lock_key: Set(key.key()),
                    created_at: Set(created_at),
                })
                .collect();
            job_lease::Entity::insert_many(rows)
                .on_conflict(OnConflict::new().do_nothing().to_owned())
                .exec_without_returning(transaction)
                .await?;

            let lock_keys: BTreeSet<i32> = leased.keys().map(|key| key.key()).collect();
            let registered = job_lease::Entity::find()
                .filter(
                    Condition::any()
                        .add(job_lease::Column::Job.is_in(leased.values().map(|job| job.key())))
                        .add(job_lease::Column::LockKey.is_in(lock_keys)),
                )
                .all(transaction)
                .await?;
            check_lease_bindings(leased, &registered)
        })
        .await
        .map_err(|error| match error {
            WriteError::Database(error) => error.into(),
            WriteError::Operation(error) => error,
            WriteError::Timeout(_) => DbErr::Custom(error.to_string()).into(),
        })
}

fn check_lease_bindings(
    leased: &BTreeMap<LeaseKey, Arc<dyn Job>>,
    registered: &[job_lease::Model],
) -> Result<(), RunnerError> {
    let by_key: HashMap<_, _> = registered
        .iter()
        .map(|row| ((row.lock_class, row.lock_key), row))
        .collect();
    for (&key, job) in leased {
        let binding = by_key
            .get(&(key.class(), key.key()))
            .copied()
            .or_else(|| registered.iter().find(|row| row.job == job.key()))
            .ok_or_else(|| DbErr::RecordNotFound("the job has no lease binding".into()))?;
        if binding.lock_class != key.class()
            || binding.lock_key != key.key()
            || binding.job != job.key()
        {
            return Err(RunnerError::LeaseKeyTaken {
                job: job.key().to_owned(),
                holder: binding.job.clone(),
                class: binding.lock_class,
                key: binding.lock_key,
            });
        }
    }
    Ok(())
}

async fn run_claims(
    job: Arc<dyn Job>,
    settings: RunnerSettings,
    stop: CancellationToken,
    metrics: Arc<JobMetrics>,
) {
    let mut backoff = RestartBackoff::new(&settings.limits);
    let mut running = JoinSet::new();
    while !stop.is_cancelled() {
        let started = Instant::now();
        running.spawn(run_job_once(
            job.clone(),
            settings.clone(),
            stop.clone(),
            metrics.clone(),
        ));
        if let Some(Err(error)) = running.join_next().await {
            error!(
                job = job.key(),
                reason = join_failure_reason(&error),
                "claims-rows job task failed"
            );
            if error.is_panic() && !stop.is_cancelled() {
                metrics.record_restart(job.key(), "panicked");
            }
        }
        let delay = backoff.next_delay(started.elapsed());
        tokio::select! {
            biased;
            () = stop.cancelled() => break,
            () = sleep(delay) => {}
        }
    }
}

async fn join_runner(task: &mut JoinHandle<()>) {
    if let Err(error) = task.await {
        error!(
            reason = join_failure_reason(&error),
            "job supervision task failed"
        );
    }
}
