use std::mem;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use lorebay_core::{Hint, LiveBus, LiveBusCapabilities, LiveMessage, Presence, Resync};
use lorebay_database::{Database, WriteError};
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr};
use sqlx::postgres::PgListener;
use tokio::sync::{Mutex as AsyncMutex, OnceCell, OwnedMutexGuard, broadcast, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, sleep_until};
use tracing::Dispatch;
use tracing::instrument::WithSubscriber;
use tracing::warn;

use crate::Settings;
use crate::in_process::{bus_capacity, message_stream};
use crate::outbox::{drain_cutoff, oldest_row, take_rows, write_hints};
use crate::payload::{WAKE_PAYLOAD, pack, pack_presence, unpack};

/// The live channel: one LISTEN connection per process outside the pool, and NOTIFY in the drain's transaction.
pub struct PostgresLiveBus {
    database: Database,
    listener: Arc<Listener>,
    drains: DrainPace,
}

impl PostgresLiveBus {
    /// Sets the outbox claim cadence and the listener reconnect wait before use.
    pub fn with_paces(mut self, drain: Duration, reconnect: Duration) -> Self {
        self.drains.every = drain;
        if let Some(listener) = Arc::get_mut(&mut self.listener) {
            listener.reconnect = reconnect;
        }
        self
    }

    /// Sets how many outbox hints one drain step reads and sends.
    pub fn with_outbox_batch(mut self, batch: u64) -> Self {
        self.drains.batch = batch;
        self
    }

    /// Holds ten times `queued_changes` messages for a subscriber that falls behind.
    pub fn new(database: Database, url: Secret<String>, queued_changes: usize) -> Self {
        Self {
            database,
            listener: Arc::new(Listener {
                url,
                local: broadcast::channel(bus_capacity(queued_changes)).0,
                task: OnceCell::new(),
                reconnect: Settings::default().bus_reconnect,
            }),
            drains: DrainPace::default(),
        }
    }
}

impl LiveBus for PostgresLiveBus {
    fn announce(&self, presence: Presence) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            if let Some(payload) = pack_presence(presence) {
                notify_at_commit(&self.database, &payload).await?;
            }
            Ok(())
        })
    }

    fn capabilities(&self) -> LiveBusCapabilities {
        LiveBusCapabilities {
            multi_replica: true,
        }
    }

    fn drain<'a>(&'a self, database: &'a Database, age: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { self.drains.drain(database, drain_cutoff(age)?).await })
    }

    fn drain_step<'a>(
        &'a self,
        database: &'a Database,
        cutoff: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move { self.drains.drain_step(database, cutoff).await })
    }

    fn publish<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        hints: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            write_hints(transaction, hints, Utc::now()).await?;
            Ok(())
        })
    }

    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        Box::pin(async {
            let receiver = self.listener.local.subscribe();
            let mut readiness = self.listener.wait_until_ready().await?;
            let stopped = async move {
                // Reconnect changes readiness. Only the worker dropping its sender ends the stream.
                let _ = readiness.wait_for(|_| false).await;
            };
            Ok(message_stream(receiver, self.listener.clone())
                .take_until(stopped)
                .boxed())
        })
    }

    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(notify_at_commit(&self.database, WAKE_PAYLOAD))
    }
}

const CHANNEL: &str = "live";
const LISTENER_STOPPED: &str = "PostgreSQL live listener stopped; create a new PostgresLiveBus";

struct DrainPace {
    every: Duration,
    batch: u64,
    last_claim: Arc<AsyncMutex<Option<Instant>>>,
    pending: Mutex<Vec<DrainRequest>>,
}

impl Default for DrainPace {
    fn default() -> Self {
        let settings = Settings::default();
        Self {
            every: settings.outbox_drain,
            batch: settings.outbox_batch,
            last_claim: Arc::default(),
            pending: Mutex::default(),
        }
    }
}

impl DrainPace {
    async fn drain(&self, database: &Database, cutoff: DateTime<Utc>) -> Result<()> {
        while self.drain_step(database, cutoff).await? {}
        Ok(())
    }

    async fn drain_step(&self, database: &Database, cutoff: DateTime<Utc>) -> Result<bool> {
        let mut receipt = self.request(cutoff);
        let outcome = tokio::select! {
            biased;
            outcome = &mut receipt => outcome,
            guard = self.wait_to_claim() => {
                self.start_claim(database.clone(), guard);
                receipt.await
            }
        };
        Ok(matches!(
            outcome
                .context("PostgreSQL live outbox claim stopped before reporting its outcome")??,
            ClaimProgress::More
        ))
    }

    fn request(&self, cutoff: DateTime<Utc>) -> oneshot::Receiver<ClaimOutcome> {
        let (reply, receipt) = oneshot::channel();
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        pending.retain(|request| !request.reply.is_closed());
        pending.push(DrainRequest { cutoff, reply });
        receipt
    }

    fn start_claim(&self, database: Database, mut guard: OwnedMutexGuard<Option<Instant>>) {
        let mut requests =
            mem::take(&mut *self.pending.lock().unwrap_or_else(PoisonError::into_inner));
        requests.retain(|request| !request.reply.is_closed());
        let Some(cutoff) = requests.iter().map(|request| request.cutoff).max() else {
            return;
        };
        let batch = self.batch;
        let every = self.every;
        // A started claim owns the pace through commit and handoff even if its caller is cancelled.
        tokio::spawn(async move {
            *guard = Some(Instant::now());
            let outcome = claim_page(&database, cutoff, batch, every).await;
            for request in requests {
                request.finish(&outcome);
            }
        });
    }

    async fn wait_to_claim(&self) -> OwnedMutexGuard<Option<Instant>> {
        let guard = self.last_claim.clone().lock_owned().await;
        if let Some(last) = *guard {
            sleep_until(last + self.every).await;
        }
        guard
    }
}

type ClaimOutcome = Result<ClaimProgress, WriteError<DbErr>>;

enum ClaimProgress {
    Complete,
    More,
}

struct DrainRequest {
    cutoff: DateTime<Utc>,
    reply: oneshot::Sender<ClaimOutcome>,
}

impl DrainRequest {
    fn finish(self, outcome: &Result<Option<DateTime<Utc>>, WriteError<DbErr>>) {
        let outcome = match outcome {
            Ok(Some(oldest)) if *oldest <= self.cutoff => Ok(ClaimProgress::More),
            Ok(_) => Ok(ClaimProgress::Complete),
            Err(WriteError::Database(error)) => Err(WriteError::Database(error.clone())),
            Err(WriteError::Operation(error)) => Err(WriteError::Operation(error.clone())),
            Err(WriteError::Timeout(error)) => Err(WriteError::Timeout(*error)),
        };
        let _ = self.reply.send(outcome);
    }
}

struct Listener {
    reconnect: Duration,
    url: Secret<String>,
    local: broadcast::Sender<LiveMessage>,
    task: OnceCell<ListenerTask>,
}

impl Listener {
    async fn wait_until_ready(&self) -> Result<watch::Receiver<bool>> {
        let task = self
            .task
            .get_or_try_init(|| async {
                let listener = connect_listener(&self.url).await?;
                let (ready, readiness) = watch::channel(true);
                let handle = tokio::spawn(listen(
                    listener,
                    self.url.clone(),
                    self.local.clone(),
                    ready,
                    self.reconnect,
                ));
                Ok::<_, anyhow::Error>(ListenerTask { handle, readiness })
            })
            .await?;
        let mut readiness = task.readiness.clone();
        readiness
            .wait_for(|ready| *ready)
            .await
            .context(LISTENER_STOPPED)?;
        // A closed watch can still retain a true value from the last successful LISTEN.
        readiness.has_changed().context(LISTENER_STOPPED)?;
        ensure!(!task.handle.is_finished(), LISTENER_STOPPED);
        Ok(readiness)
    }
}

struct ListenerTask {
    handle: JoinHandle<()>,
    readiness: watch::Receiver<bool>,
}

impl Drop for ListenerTask {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn claim_page(
    database: &Database,
    cutoff: DateTime<Utc>,
    batch: u64,
    every: Duration,
) -> Result<Option<DateTime<Utc>>, WriteError<DbErr>> {
    database
        .write(async |transaction| {
            let hints = take_rows(transaction, cutoff, batch).await?;
            // SKIP LOCKED can miss a row that a concurrent transaction later rolls back.
            let oldest = oldest_row(transaction, cutoff).await?;
            let late_next = oldest.is_some_and(|at| {
                Utc::now() + TimeDelta::from_std(every).unwrap_or(TimeDelta::MAX)
                    >= at + TimeDelta::seconds(3)
            });
            if late_next {
                // Send one covering resync inside the 3 s recovery window when paced batches cannot finish in time.
                notify(transaction, r#"{"resync":"all"}"#).await?;
            } else if !hints.is_empty() {
                // NOTIFY is delivered at commit, so a rolled-back drain publishes nothing and a row is published once.
                notify(transaction, &pack(hints)).await?;
            }
            Ok(oldest)
        })
        .await
}

async fn connect_listener(url: &Secret<String>) -> Result<PgListener> {
    // SQLx can log unrecognized connection parameters while parsing the URL.
    let mut listener = PgListener::connect(url.expose())
        .with_subscriber(Dispatch::none())
        .await
        .context("connect the PostgreSQL live listener")?;
    listener.eager_reconnect(false);
    listener
        .listen(CHANNEL)
        .await
        .context("LISTEN on the PostgreSQL live channel")?;
    Ok(listener)
}

async fn listen(
    mut listener: PgListener,
    url: Secret<String>,
    local: broadcast::Sender<LiveMessage>,
    ready: watch::Sender<bool>,
    reconnect_delay: Duration,
) {
    loop {
        // A dropped listening connection may have lost notifications, so every stream resyncs.
        let disconnected = receive(&mut listener, &local).await;
        ready.send_replace(false);
        drop(listener);
        if let Err(error) = disconnected {
            warn!(%error, "PostgreSQL live listener disconnected");
        }
        listener = reconnect(&url, reconnect_delay).await;
        let _ = local.send(LiveMessage::Resync(Resync::All));
        ready.send_replace(true);
    }
}

async fn notify(transaction: &DatabaseTransaction, payload: &str) -> Result<(), DbErr> {
    let notify = Func::cust(Alias::new("pg_notify")).args([CHANNEL.into(), payload.into()]);
    transaction
        .execute(&Query::select().expr(notify).to_owned())
        .await?;
    Ok(())
}

async fn notify_at_commit(database: &Database, payload: &str) -> Result<()> {
    database
        .write(async |transaction| notify(transaction, payload).await)
        .await?;
    Ok(())
}

async fn receive(
    listener: &mut PgListener,
    local: &broadcast::Sender<LiveMessage>,
) -> Result<(), sqlx::Error> {
    while let Some(notification) = listener.try_recv().await? {
        match unpack(notification.payload()) {
            Ok(message) => {
                let _ = local.send(message);
            }
            Err(error) => {
                warn!(%error, "invalid PostgreSQL live notification");
                let _ = local.send(LiveMessage::Resync(Resync::All));
            }
        }
    }
    Ok(())
}

async fn reconnect(url: &Secret<String>, delay: Duration) -> PgListener {
    loop {
        sleep(delay).await;
        match connect_listener(url).await {
            Ok(listener) => return listener,
            Err(error) => warn!(%error, "PostgreSQL live listener reconnect failed"),
        }
    }
}
