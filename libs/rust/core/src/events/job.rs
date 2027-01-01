use std::error::Error as StdError;
use std::iter::once;
use std::slice::from_ref;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::{DatabaseError, WriteError, is_database_timeout};
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode};
use lorebay_types::{Clock, Parts, SystemClock};
#[cfg(feature = "postgres")]
use sea_orm::SqlxPostgresError;
#[cfg(feature = "sqlite")]
use sea_orm::SqlxSqliteError;
use sea_orm::{DatabaseTransaction, DbErr};
#[cfg(any(feature = "postgres", feature = "sqlite"))]
use sea_orm::{RuntimeErr, SqlxError};
use thiserror::Error;
use tokio::time::{Instant, sleep};
use tracing::{error, warn};
use uuid::Uuid;

use super::log::{MAX_EVENT_SCOPES, events_by_id};
use super::metrics::ConsumerMetrics;
use super::parked::{ParkedPass, Parking, park, process_parked, record_parking};
use super::positions::{Progress, Taken, advance, holds_position, publish_position, take};
use super::{
    APPLY_FAILED, Applied, ChangeConsumer, Event, EventError, EventWake, HandlerFailure,
    LogHandler, UNSUPPORTED_VERSION, event_scopes, head_position, read_events,
};

/// Takes a log consumer under its lease, recovers publication and parked events, then advances the log.
/// The runner's parts must include Core `Settings`.
/// An idle run returns once another holder takes the consumer's position or it is retired or removed.
pub struct LogConsumerJob {
    consumer: Arc<dyn ChangeConsumer>,
    wake: EventWake,
    clock: Arc<dyn Clock>,
    key: String,
    lease_key: LeaseKey,
}

impl LogConsumerJob {
    /// Refuses a consumer with no log handler.
    pub fn new(
        consumer: Arc<dyn ChangeConsumer>,
        wake: EventWake,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, EventError> {
        let handler = log_handler(&*consumer)?;
        let lease_key = handler.lease_key();
        let key = handler
            .job_key()
            .map_or_else(|| format!("events.{}", consumer.name()), str::to_owned);
        Ok(Self {
            key,
            consumer,
            wake,
            clock,
            lease_key,
        })
    }
}

impl Job for LogConsumerJob {
    fn key(&self) -> &str {
        &self.key
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(self.lease_key)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let handler = log_handler(&*self.consumer)?;
            let name = self.consumer.name();
            let runtime = ConsumerRun {
                context,
                settings: context
                    .parts()
                    .get::<crate::Settings>()
                    .context("missing Core Settings")?,
                handler,
                clock: &*self.clock,
                metrics: ConsumerMetrics::new(),
                needs_resync: AtomicBool::new(false),
                timed_out: AtomicBool::new(false),
            };
            let taken = context
                .step(take(context.database(), name, handler, runtime.now()))
                .await;
            let mut taken = match taken {
                Ok(Some(taken)) => taken,
                Ok(None) => {
                    warn!(
                        consumer = name,
                        "a newer handler version holds this consumer"
                    );
                    return Ok(());
                }
                Err(error @ EventError::Unregistered { .. }) => {
                    error!(consumer = name, "consumer has no registered position");
                    return Err(error.into());
                }
                Err(error) => return Err(error.into()),
            };

            runtime.recover_inherited(&mut taken).await?;
            runtime.process_log(&mut taken, &self.wake).await
        })
    }
}

/// One job per consumer with a log handler, each woken by the shared wake.
pub fn log_jobs(
    consumers: &[Arc<dyn ChangeConsumer>],
    wake: &EventWake,
) -> Result<Vec<Arc<dyn Job>>, EventError> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let mut jobs: Vec<Arc<dyn Job>> = Vec::new();
    for consumer in consumers
        .iter()
        .filter(|consumer| consumer.after_commit().is_some())
    {
        jobs.push(Arc::new(LogConsumerJob::new(
            consumer.clone(),
            wake.clone(),
            clock.clone(),
        )?));
    }
    Ok(jobs)
}

const TIMEOUT_BACKOFF_MULTIPLIER: u32 = 4;

fn delay_after(timed_out: &AtomicBool, poll: Duration) -> Duration {
    if timed_out.swap(false, Ordering::Relaxed) {
        poll * TIMEOUT_BACKOFF_MULTIPLIER
    } else {
        poll
    }
}

pub(super) struct ConsumerRun<'a> {
    pub(super) settings: crate::Settings,
    pub context: &'a JobContext,
    pub handler: &'a dyn LogHandler,
    clock: &'a dyn Clock,
    pub(super) metrics: ConsumerMetrics,
    needs_resync: AtomicBool,
    timed_out: AtomicBool,
}

impl ConsumerRun<'_> {
    pub fn now(&self) -> DateTime<Utc> {
        self.clock.now().into()
    }

    async fn process_log(&self, taken: &mut Taken, wake: &EventWake) -> Result<()> {
        let mut parked_pending = process_parked(self, taken, ParkedPass::Replay).await?;
        let mut recover_after = Instant::now() + self.settings.paces.event_poll;
        while !self.context.is_stopping() {
            let pending_before = parked_pending || taken.published != taken.applied;
            if pending_before && Instant::now() >= recover_after {
                self.recover_live(taken).await?;
                // A partial fan-out can carry its publication gap into a new park.
                parked_pending = process_parked(self, taken, ParkedPass::Recover).await?;
                recover_after =
                    Instant::now() + delay_after(&self.timed_out, self.settings.paces.event_poll);
            }
            if !self.step_log(taken, wake).await? {
                break;
            }
            if !pending_before && taken.published != taken.applied {
                recover_after =
                    Instant::now() + delay_after(&self.timed_out, self.settings.paces.event_poll);
            }
        }
        Ok(())
    }

    async fn step_log(&self, taken: &mut Taken, wake: &EventWake) -> Result<bool> {
        match self.run_batch(taken).await {
            Ok(0) => self.idle(taken, wake).await,
            Ok(_) => Ok(true),
            Err(error)
                if error.chain().any(|cause| cause.is::<WriteLockTimeout>())
                    && !self.context.is_stopping() =>
            {
                warn!(consumer = taken.consumer, %error, "event batch timed out");
                tokio::select! {
                    biased;
                    () = self.context.stopped() => Ok(false),
                    () = sleep(self.settings.paces.event_poll * TIMEOUT_BACKOFF_MULTIPLIER) => Ok(true),
                }
            }
            Err(error) => Err(error),
        }
    }

    pub async fn read(&self, events: &[Event]) -> Result<Parts, StepError> {
        self.context
            .step(self.handler.read(self.context.database(), events))
            .await
            .map_err(StepError::from_handler)
    }

    async fn recover_inherited(&self, taken: &mut Taken) -> Result<()> {
        self.needs_resync
            .store(taken.published != taken.applied, Ordering::Relaxed);
        while !self.context.is_stopping() {
            self.recover_live(taken).await?;
            if taken.published == taken.applied
                && !process_parked(self, taken, ParkedPass::Recover).await?
            {
                return Ok(());
            }
            tokio::select! {
                biased;
                () = self.context.stopped() => break,
                () = sleep(delay_after(&self.timed_out, self.settings.paces.event_poll)) => {}
            }
        }
        Ok(())
    }

    async fn recover_live(&self, taken: &mut Taken) -> Result<()> {
        if taken.published == taken.applied {
            self.needs_resync.store(false, Ordering::Relaxed);
            return Ok(());
        }
        let database = self.context.database();
        if self.needs_resync.load(Ordering::Relaxed) {
            let mut after = taken.published.position;
            while after < taken.applied.position && !self.context.is_stopping() {
                let mut page = self
                    .context
                    .step(read_events(
                        database.connection(),
                        after,
                        self.settings.events_batch,
                    ))
                    .await?;
                page.retain(|event| event.position <= taken.applied.position);
                after = page
                    .last()
                    .ok_or_else(|| {
                        DbErr::RecordNotFound("the unpublished log range is missing".into())
                    })?
                    .position;
                // A skipped range covers scopes even for kinds the handler passes by.
                if !self.resync(&taken.consumer, &page).await {
                    return Ok(());
                }
            }
            if let Some((id, _)) = taken.applied.fan_out
                && !self.context.is_stopping()
            {
                let events = self
                    .context
                    .step(events_by_id(database.connection(), [id]))
                    .await?;
                if events.is_empty() {
                    return Err(missing_fan_out(id).into());
                }
                if !self.resync(&taken.consumer, &events).await {
                    return Ok(());
                }
            }
            if !self.context.is_stopping() {
                self.needs_resync.store(false, Ordering::Relaxed);
            }
        }
        self.acknowledge(taken).await
    }

    pub async fn resync(&self, consumer: &str, events: &[Event]) -> bool {
        if self.context.is_stopping() {
            return false;
        }
        let database = self.context.database();
        if let Err(error) = self
            .context
            .step(self.handler.resync(database, events))
            .await
        {
            if is_database_timeout(error.as_ref()) {
                self.timed_out.store(true, Ordering::Relaxed);
            }
            error!(consumer, %error, "event publication recovery failed");
            return false;
        }
        true
    }

    async fn acknowledge(&self, taken: &mut Taken) -> Result<()> {
        if self.context.is_stopping() {
            return Ok(());
        }
        match self
            .context
            .step(publish_position(self.context.database(), taken))
            .await
        {
            Ok(()) => {
                taken.published = taken.applied;
                Ok(())
            }
            Err(error)
                if matches!(error, WriteError::Timeout(_)) || is_database_timeout(&error) =>
            {
                self.timed_out.store(true, Ordering::Relaxed);
                warn!(
                    consumer = taken.consumer,
                    %error,
                    "event publication acknowledgement timed out"
                );
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Waits for more events; returns `false` when the job stops or the consumer loses its position.
    async fn idle(&self, taken: &Taken, wake: &EventWake) -> Result<bool> {
        if self.context.is_stopping() {
            return Ok(false);
        }
        let connection = self.context.database().connection();
        // No commit fences an idle holder, so it reads its epoch to free the lease once deposed or retired.
        if !self.context.step(holds_position(connection, taken)).await? {
            warn!(
                consumer = taken.consumer.as_str(),
                "this consumer's position was taken, retired or removed"
            );
            return Ok(false);
        }
        tokio::select! {
            biased;
            () = self.context.stopped() => Ok(false),
            () = wake.woken() => Ok(true),
            () = sleep(self.settings.paces.event_poll) => Ok(true),
        }
    }

    async fn run_batch(&self, taken: &mut Taken) -> Result<usize> {
        if self.context.is_stopping() {
            return Ok(0);
        }
        let connection = self.context.database().connection();
        let limit = if taken.applied.fan_out.is_some() {
            1
        } else {
            self.settings.events_batch
        };
        let events = self
            .context
            .step(read_events(connection, taken.applied.position, limit))
            .await?;
        let Some(first) = events.first() else {
            if let Some((id, _)) = taken.applied.fan_out {
                return Err(missing_fan_out(id).into());
            }
            return Ok(0);
        };
        if self.context.is_stopping() {
            return Ok(0);
        }

        let batch = match taken.applied.fan_out {
            Some((id, _)) => {
                if first.id != id {
                    return Err(missing_fan_out(id).into());
                }
                from_ref(first)
            }
            None if self.should_skip(first) => {
                self.skip(taken).await?;
                return Ok(events.len());
            }
            None => events.as_slice(),
        };
        match self.attempt(taken, batch).await {
            Ok(Some(commit)) => self.after_commit(taken, commit).await?,
            Ok(None) => return Ok(0),
            Err(StepError::Handler(_)) => self.apply_individually(taken, batch).await?,
            Err(StepError::Runtime(error)) => return Err(error),
        }
        Ok(batch.len())
    }

    async fn attempt(
        &self,
        taken: &Taken,
        events: &[Event],
    ) -> Result<Option<BatchCommit>, StepError> {
        let started = Instant::now();
        let applicable: Vec<_> = events
            .iter()
            .filter(|event| matches!(handling(self.handler, event), Handling::Apply))
            .cloned()
            .collect();
        let read = if applicable.is_empty() {
            Parts::default()
        } else {
            self.read(&applicable).await?
        };
        if self.context.is_stopping() {
            return Ok(None);
        }

        let commit = self
            .context
            .step(self.context.database().write(async |tx| {
                let commit = self.apply_batch(tx, taken, events, &read).await?;
                Ok(commit)
            }))
            .await
            .map_err(StepError::from_write)?;
        self.metrics
            .record_batch_duration(&taken.consumer, started.elapsed());
        Ok(Some(commit))
    }

    async fn apply_batch(
        &self,
        transaction: &DatabaseTransaction,
        taken: &Taken,
        events: &[Event],
        read: &Parts,
    ) -> Result<BatchCommit, StepError> {
        let now = self.now();
        let mut commit = BatchCommit {
            progress: taken.applied,
            applied: Vec::new(),
            completed: 0,
            parked: Vec::new(),
        };
        for event in events {
            let applied = match handling(self.handler, event) {
                Handling::Apply => {
                    let after = commit.progress.fan_out.map(|(_, recipient)| recipient);
                    commit.applied.push(event.clone());
                    let applied = apply_part(self.handler, transaction, event, read, after).await?;
                    if matches!(applied, Applied::Done) {
                        commit.completed += 1;
                    }
                    applied
                }
                Handling::Ignore if commit.progress.fan_out.is_none() => Applied::Done,
                // A build that stops handling a partially applied kind must keep its saved cursor.
                Handling::Ignore | Handling::Park => {
                    commit.parked.push(Parking::for_event(
                        event,
                        UNSUPPORTED_VERSION.into(),
                        0,
                        now,
                    ));
                    Applied::Done
                }
            };
            if let Applied::Part { last_recipient } = applied {
                commit.progress.fan_out = Some((event.id, last_recipient));
                break;
            }
            commit.progress = Progress {
                position: event.position,
                fan_out: None,
            };
        }
        record_parking(transaction, taken, &commit.parked).await?;
        advance(transaction, taken, commit.progress, now).await?;
        Ok(commit)
    }

    async fn apply_individually(&self, taken: &mut Taken, events: &[Event]) -> Result<()> {
        for event in events {
            while !self.context.is_stopping() {
                if self.apply_one(taken, event).await? {
                    break;
                }
            }
        }
        Ok(())
    }

    async fn apply_one(&self, taken: &mut Taken, event: &Event) -> Result<bool> {
        for attempt in 1..=self.settings.event_tries {
            match self.attempt(taken, from_ref(event)).await {
                Ok(Some(commit)) => {
                    let done = commit.progress.fan_out.is_none();
                    self.after_commit(taken, commit).await?;
                    return Ok(done);
                }
                Ok(None) => return Ok(true),
                Err(StepError::Handler(error)) if attempt == self.settings.event_tries => {
                    if !self.context.is_stopping() {
                        self.park_failure(taken, event, &error).await?;
                    }
                }
                Err(StepError::Handler(_)) => {
                    tokio::select! {
                        biased;
                        () = self.context.stopped() => return Ok(true),
                        () = sleep(self.settings.paces.event_retry * 2_u32.pow(attempt - 1)) => {}
                    }
                }
                Err(StepError::Runtime(error)) => return Err(error),
            }
        }
        Ok(true)
    }

    async fn park_failure(
        &self,
        taken: &mut Taken,
        event: &Event,
        error: &anyhow::Error,
    ) -> Result<()> {
        let parking = Parking::for_event(
            event,
            failure_code(error),
            self.settings.event_tries as i32,
            self.now(),
        );
        let database = self.context.database();
        let progress = self
            .context
            .step(database.write(async |tx| park(tx, taken, &parking).await))
            .await
            .map_err(super::positions::event_write_error)?;
        self.after_commit(
            taken,
            BatchCommit {
                progress,
                applied: Vec::new(),
                completed: 0,
                parked: vec![parking],
            },
        )
        .await
    }

    async fn after_commit(&self, taken: &mut Taken, commit: BatchCommit) -> Result<()> {
        taken.applied = commit.progress;
        self.metrics
            .record_applied(&taken.consumer, commit.completed);
        for parked in commit.parked {
            error!(consumer = taken.consumer, event_id = %parked.event_id, code = parked.code, "event parked");
        }
        self.publish(taken, &commit.applied).await
    }

    async fn publish(&self, taken: &mut Taken, events: &[Event]) -> Result<()> {
        let database = self.context.database();
        if let Err(error) = self
            .context
            .step(self.handler.committed(database, events))
            .await
        {
            self.needs_resync.store(true, Ordering::Relaxed);
            if is_database_timeout(error.as_ref()) {
                self.timed_out.store(true, Ordering::Relaxed);
            }
            error!(consumer = taken.consumer, %error, "event publication failed");
            return Ok(());
        }

        // A later drain cannot prove that hints from an earlier failed publication reached listeners.
        if !self.needs_resync.load(Ordering::Relaxed) {
            self.acknowledge(taken).await?;
        }
        Ok(())
    }

    fn should_skip(&self, first: &Event) -> bool {
        self.handler.skip_after().is_some_and(|limit| {
            self.now()
                .signed_duration_since(written_at(first))
                .to_std()
                .is_ok_and(|age| age > limit)
        })
    }

    async fn skip(&self, taken: &mut Taken) -> Result<()> {
        let database = self.context.database();
        let head = self
            .context
            .step(head_position(database.connection()))
            .await?;
        if self.context.is_stopping() {
            return Ok(());
        }

        let now = self.now();
        let progress = Progress {
            position: head,
            fan_out: None,
        };
        self.context
            .step(database.write(async |transaction| {
                let scopes =
                    event_scopes(transaction, taken.applied.position, head, MAX_EVENT_SCOPES)
                        .await?;
                self.handler
                    .skipped(transaction, &scopes)
                    .await
                    .map_err(StepError::from_handler)?;
                advance(transaction, taken, progress, now).await?;
                Ok(())
            }))
            .await
            .map_err(StepError::from_write)?;
        taken.applied = progress;
        self.publish(taken, &[]).await
    }
}

#[derive(Debug, Error)]
#[error(transparent)]
struct WriteLockTimeout(#[from] anyhow::Error);

#[derive(Debug, Error)]
pub(super) enum StepError {
    #[error("event handler failed")]
    Handler(#[source] anyhow::Error),
    #[error(transparent)]
    Runtime(anyhow::Error),
}

impl StepError {
    pub fn from_handler(error: anyhow::Error) -> Self {
        if is_database_timeout(error.as_ref()) || error.chain().any(is_runtime_cause) {
            Self::Runtime(error)
        } else {
            Self::Handler(error)
        }
    }

    pub fn from_write(error: WriteError<Self>) -> Self {
        match error {
            WriteError::Database(error) if is_database_timeout(&error) => {
                Self::Runtime(WriteLockTimeout(EventError::from(error).into()).into())
            }
            WriteError::Database(error) => Self::Runtime(EventError::from(error).into()),
            WriteError::Operation(error) => error,
            WriteError::Timeout(error) => Self::Runtime(WriteLockTimeout(error.into()).into()),
        }
    }
}

impl From<EventError> for StepError {
    fn from(error: EventError) -> Self {
        Self::Runtime(error.into())
    }
}

pub(super) async fn apply_part(
    handler: &dyn LogHandler,
    transaction: &DatabaseTransaction,
    event: &Event,
    read: &Parts,
    after: Option<Uuid>,
) -> Result<Applied, StepError> {
    let applied = handler
        .apply(transaction, event, read, after)
        .await
        .map_err(StepError::from_handler)?;
    if let Applied::Part { last_recipient } = applied
        && Some(last_recipient) <= after
    {
        return Err(StepError::Handler(
            HandlerFailure {
                code: "fan_out_stalled",
                step: None,
            }
            .into(),
        ));
    }
    Ok(applied)
}

pub(super) fn failure_code(error: &anyhow::Error) -> String {
    const MAX_PARK_CODE_CHARS: usize = 128;
    let Some(failure) = error.downcast_ref::<HandlerFailure>() else {
        return APPLY_FAILED.into();
    };
    let characters = failure.code.chars().chain(
        failure
            .step
            .into_iter()
            .flat_map(|step| once(':').chain(step.chars())),
    );
    if failure.code.is_empty()
        || characters
            .enumerate()
            .any(|(index, ch)| index == MAX_PARK_CODE_CHARS || ch == '\0')
    {
        return APPLY_FAILED.into();
    }
    failure.to_string()
}

struct BatchCommit {
    progress: Progress,
    applied: Vec<Event>,
    completed: u64,
    parked: Vec<Parking>,
}

enum Handling {
    Apply,
    Ignore,
    Park,
}

fn handling(handler: &dyn LogHandler, event: &Event) -> Handling {
    match handler.versions(&event.kind) {
        Some(versions) if versions.contains(&event.schema_version) => Handling::Apply,
        Some(_) => Handling::Park,
        None => Handling::Ignore,
    }
}

fn is_runtime_cause(cause: &(dyn StdError + 'static)) -> bool {
    #[cfg(any(feature = "postgres", feature = "sqlite"))]
    if let Some(error) = cause.downcast_ref::<SqlxError>().or_else(|| {
        // SeaORM's RuntimeErr does not expose the driver error as a source.
        let RuntimeErr::SqlxError(error) = cause.downcast_ref::<RuntimeErr>()? else {
            return None;
        };
        Some(error.as_ref())
    }) {
        return is_runtime_driver_failure(error);
    }
    cause.is::<DatabaseError>()
        || cause.is::<EventError>()
        || matches!(
            cause.downcast_ref::<DbErr>(),
            Some(
                DbErr::BackendNotSupported { .. }
                    | DbErr::Conn(_)
                    | DbErr::ConnectionAcquire(_)
                    | DbErr::Migration(_)
                    | DbErr::MutexPoisonError
            )
        )
}

#[cfg(any(feature = "postgres", feature = "sqlite"))]
fn is_runtime_driver_failure(error: &SqlxError) -> bool {
    if let Some(error) = error.as_database_error() {
        #[cfg(feature = "postgres")]
        if let Some(error) = error.try_downcast_ref::<SqlxPostgresError>() {
            let code = error.code();
            // An aborted transaction can follow bad event data. Class 25 alone does not identify an outage.
            return matches!(
                code.get(..2),
                Some("08" | "28" | "40" | "53" | "57" | "58" | "F0" | "XX")
            ) || matches!(code, "25P03" | "55P03");
        }
        #[cfg(feature = "sqlite")]
        if let Some(error) = error.try_downcast_ref::<SqlxSqliteError>() {
            use sea_orm::sqlx::error::DatabaseError as _;
            // Extended result codes retain the primary storage or connection error in the low byte.
            return error.code().is_some_and(|code| {
                code.parse::<i32>().is_ok_and(
                    |code| matches!(code & 0xff, 2..=11 | 13..=15 | 17 | 21 | 23 | 24 | 26),
                )
            });
        }
        return false;
    }
    !matches!(
        error,
        SqlxError::ColumnDecode { .. }
            | SqlxError::ColumnIndexOutOfBounds { .. }
            | SqlxError::ColumnNotFound(_)
            | SqlxError::Decode(_)
            | SqlxError::Encode(_)
            | SqlxError::InvalidArgument(_)
            | SqlxError::RowNotFound
            | SqlxError::TypeNotFound { .. }
    )
}

fn log_handler(consumer: &dyn ChangeConsumer) -> Result<&dyn LogHandler, EventError> {
    consumer
        .after_commit()
        .ok_or_else(|| EventError::NotALogConsumer {
            consumer: consumer.name().to_owned(),
        })
}

fn missing_fan_out(id: Uuid) -> EventError {
    DbErr::RecordNotFound(format!("pending fan-out event {id} is missing")).into()
}

pub(super) fn written_at_id(id: Uuid, occurred_at: DateTime<Utc>) -> DateTime<Utc> {
    id.get_timestamp()
        .and_then(|time| {
            let (seconds, nanos) = time.to_unix();
            DateTime::from_timestamp(i64::try_from(seconds).ok()?, nanos)
        })
        .unwrap_or(occurred_at)
}

/// A deadline's event records when the deadline passed; only its UUIDv7 ID says when it was written.
fn written_at(event: &Event) -> DateTime<Utc> {
    written_at_id(event.id, event.occurred_at)
}
