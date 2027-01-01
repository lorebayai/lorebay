use std::sync::Arc;
use std::time::{self, Duration};

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::{self, BoxStream};
use lorebay_core::{Hint, LiveBus, LiveBusCapabilities, LiveMessage, Presence, Resync};
use lorebay_database::Database;
use sea_orm::{DatabaseTransaction, DbErr};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{Mutex, broadcast};
use tokio::time::sleep;

use lorebay_types::Secret;

use crate::metrics::LiveMetrics;
use crate::outbox::{drain_cutoff, has_rows, take_rows, write_hints};
use crate::{Config, LiveBusBackend, Settings};

/// Serves one process: drained hints go to this process's subscribers.
#[derive(Clone)]
pub struct InProcessLiveBus {
    sender: broadcast::Sender<LiveMessage>,
    draining: Arc<Mutex<()>>,
    drain_retry: Duration,
    metrics: LiveMetrics,
}

impl InProcessLiveBus {
    /// Sets the wait between attempts to drain a locked local outbox.
    pub fn with_drain_retry(mut self, drain_retry: Duration) -> Self {
        self.drain_retry = drain_retry;
        self
    }

    /// Holds ten times `queued_changes` messages for a subscriber that falls behind.
    pub fn new(queued_changes: usize) -> Self {
        Self {
            sender: broadcast::channel(bus_capacity(queued_changes)).0,
            draining: Arc::default(),
            drain_retry: Settings::default().local_drain,
            metrics: LiveMetrics::new(),
        }
    }
}

impl LiveBus for InProcessLiveBus {
    fn capabilities(&self) -> LiveBusCapabilities {
        LiveBusCapabilities {
            multi_replica: false,
        }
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

    fn drain<'a>(&'a self, database: &'a Database, age: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let cutoff = drain_cutoff(age)?;
            loop {
                let draining = self.draining.clone().lock_owned().await;
                if !has_rows(database.connection(), cutoff).await? {
                    return Ok(());
                }
                let database = database.clone();
                let sender = self.sender.clone();
                let metrics = self.metrics.clone();
                // An in-flight commit and its broadcast retain the lock if the caller is cancelled.
                let progress = tokio::spawn(async move {
                    let _draining = draining;
                    handoff_timed(&database, &sender, cutoff, &metrics).await
                })
                .await??;

                match progress {
                    DrainProgress::Complete => return Ok(()),
                    DrainProgress::Locked => sleep(self.drain_retry).await,
                    DrainProgress::More => {}
                }
            }
        })
    }

    fn announce(&self, presence: Presence) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let _ = self.sender.send(LiveMessage::Presence(presence));
            Ok(())
        })
    }

    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let _ = self.sender.send(LiveMessage::Wake);
            Ok(())
        })
    }

    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        Box::pin(ready(Ok(message_stream(
            self.sender.subscribe(),
            (),
            self.metrics.clone(),
        ))))
    }
}

/// Opens the configured bus for all of a process's live participants.
pub fn default_live_bus(
    config: &Config,
    database: Database,
    database_url: Option<Secret<String>>,
    settings: &Settings,
) -> Result<Arc<dyn LiveBus>> {
    match config.bus {
        LiveBusBackend::InProcess => Ok(Arc::new(
            InProcessLiveBus::new(settings.queued_changes).with_drain_retry(settings.local_drain),
        )),
        LiveBusBackend::Postgres => postgres_bus(database, database_url, settings),
    }
}

#[cfg(feature = "postgres")]
fn postgres_bus(
    database: Database,
    url: Option<Secret<String>>,
    settings: &Settings,
) -> Result<Arc<dyn LiveBus>> {
    let url = url.ok_or_else(|| anyhow::anyhow!("live.bus = postgres requires database_url"))?;
    Ok(Arc::new(
        crate::PostgresLiveBus::new(database, url, settings.queued_changes)
            .with_paces(settings.outbox_drain, settings.bus_reconnect),
    ))
}

#[cfg(not(feature = "postgres"))]
fn postgres_bus(
    _database: Database,
    _url: Option<Secret<String>>,
    _settings: &Settings,
) -> Result<Arc<dyn LiveBus>> {
    anyhow::bail!("live.bus = postgres requires the postgres feature")
}

// A process's bus carries every page's messages, so it holds more than one page queues.
pub(crate) fn bus_capacity(queued_changes: usize) -> usize {
    queued_changes.saturating_mul(BUS_PAGES).max(1)
}

const BUS_PAGES: usize = 10;

pub(crate) fn message_stream(
    receiver: broadcast::Receiver<LiveMessage>,
    owner: impl Send + 'static,
    metrics: LiveMetrics,
) -> BoxStream<'static, LiveMessage> {
    stream::unfold(
        (receiver, owner, metrics),
        async |(mut receiver, owner, metrics)| {
            let message = match receiver.recv().await {
                Ok(message) => message,
                Err(RecvError::Lagged(_)) => {
                    metrics.resync("lag");
                    LiveMessage::Resync(Resync::All)
                }
                Err(RecvError::Closed) => return None,
            };
            Some((message, (receiver, owner, metrics)))
        },
    )
    .boxed()
}

enum DrainBatch {
    Complete,
    Hints(Vec<Hint>),
    Locked,
}

enum DrainProgress {
    Complete,
    Locked,
    More,
}

async fn handoff_timed(
    database: &Database,
    sender: &broadcast::Sender<LiveMessage>,
    cutoff: DateTime<Utc>,
    metrics: &LiveMetrics,
) -> Result<DrainProgress> {
    let started = time::Instant::now();
    let progress = handoff_batch(database, sender, cutoff).await?;
    if matches!(progress, DrainProgress::More) {
        metrics.outbox_drain_duration(started.elapsed());
    }
    Ok(progress)
}

async fn handoff_batch(
    database: &Database,
    sender: &broadcast::Sender<LiveMessage>,
    cutoff: DateTime<Utc>,
) -> Result<DrainProgress> {
    let batch = database
        .write(async |transaction| claim_batch(transaction, cutoff).await)
        .await?;
    Ok(match batch {
        DrainBatch::Complete => DrainProgress::Complete,
        DrainBatch::Hints(hints) => {
            let _ = sender.send(LiveMessage::Hints(hints));
            DrainProgress::More
        }
        DrainBatch::Locked => DrainProgress::Locked,
    })
}

async fn claim_batch(
    transaction: &DatabaseTransaction,
    cutoff: DateTime<Utc>,
) -> Result<DrainBatch, DbErr> {
    let hints = take_rows(transaction, cutoff).await?;
    if !hints.is_empty() {
        return Ok(DrainBatch::Hints(hints));
    }
    // A row another transaction locked may still need handoff if that transaction rolls back.
    if has_rows(transaction, cutoff).await? {
        return Ok(DrainBatch::Locked);
    }
    Ok(DrainBatch::Complete)
}
