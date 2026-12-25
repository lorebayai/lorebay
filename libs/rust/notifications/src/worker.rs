use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::Database;
use lorebay_jobs::{Job, JobContext, ProcessRole, RunMode};
use lorebay_messages::Catalogs;
use lorebay_types::{Clock, Surface};
use tokio::task::{JoinError, JoinSet};
use tokio::time::{Instant, sleep_until};
use tracing::error;
use typed_builder::TypedBuilder;
use url::Url;

use crate::entity::notification_delivery::Model;
use crate::metrics::DeliveryMetrics;
use crate::{DigestSections, Notifier, RecipientDirectory, TypeRegistry, UnsubscribeKeys};

use self::claim::{Reason, Resolution, claim, record};
pub use self::claim::{retry_at, retry_jitter};
use self::read::BatchReads;

pub(crate) mod claim;
mod compose;
mod read;

pub const CLAIM_EVERY: Duration = Duration::from_secs(1);
pub const CLAIM_EXPIRY: Duration = Duration::from_secs(120);
pub const FIRST_BACKOFF: Duration = Duration::from_secs(30);
pub const IN_FLIGHT: usize = 16;
pub const MAX_BACKOFF: Duration = Duration::from_secs(3_600);

/// Current ports and settings used for each attempt to send an email.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DeliverySettings {
    pub notifier: Arc<dyn Notifier>,
    pub directory: Arc<dyn RecipientDirectory>,
    pub sections: Arc<dyn DigestSections>,
    /// Words each email in its reader's language, else in the server's default.
    pub catalogs: Arc<Catalogs>,
    #[builder(setter(!into))]
    pub released: Arc<dyn Fn(Surface) -> bool + Send + Sync>,
    pub web_base: Option<Url>,
    /// Missing keys leave only email of a category waiting for configuration.
    #[builder(default = None)]
    pub unsubscribe_keys: Option<UnsubscribeKeys>,
    pub clock: Arc<dyn Clock>,
}

/// Sends due intents in each work process, using independent row claims.
#[derive(Clone, Debug)]
pub struct DeliveryWorker {
    registry: Arc<TypeRegistry>,
    settings: DeliverySettings,
}

impl Debug for DeliverySettings {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DeliverySettings")
            .field("has_web_base", &self.web_base.is_some())
            .field("has_unsubscribe_keys", &self.unsubscribe_keys.is_some())
            .finish_non_exhaustive()
    }
}

impl DeliveryWorker {
    pub fn new(registry: Arc<TypeRegistry>, settings: DeliverySettings) -> Self {
        Self { registry, settings }
    }

    async fn run_rounds(&self, context: &JobContext) {
        let metrics = DeliveryMetrics::new();
        let mut in_flight = JoinSet::new();
        let mut next = Instant::now();
        loop {
            tokio::select! {
                biased;
                () = context.stopped() => break,
                result = in_flight.join_next(), if !in_flight.is_empty() => log_completion(result),
                () = sleep_until(next) => {
                    next = Instant::now() + CLAIM_EVERY;
                    self.tick(context, &mut in_flight, &metrics).await;
                }
            }
        }
        while let Some(result) = in_flight.join_next().await {
            log_completion(Some(result));
        }
    }

    async fn tick(
        &self,
        context: &JobContext,
        in_flight: &mut JoinSet<()>,
        metrics: &DeliveryMetrics,
    ) {
        let database = context.database();
        let now = self.now();
        context.step(metrics.ages(database, now)).await;
        let free = IN_FLIGHT.saturating_sub(in_flight.len());
        if free == 0 || context.is_stopping() {
            return;
        }
        let Ok(claimed) = context.step(claim(database, self.now(), free as u64)).await else {
            error!("could not claim notification deliveries");
            return;
        };
        metrics.count(claimed.expired, "failed", Reason::Expired);
        metrics.count(claimed.deleted, "skipped", Reason::NoAccess);
        if claimed.deliveries.is_empty() {
            return;
        }
        let reads = Arc::new(BatchReads::new(
            database,
            &self.settings,
            &claimed.deliveries,
        ));
        for row in claimed.deliveries {
            let worker = self.clone();
            let database = database.clone();
            let reads = reads.clone();
            let metrics = metrics.clone();
            in_flight.spawn(async move {
                worker.attempt(&database, &row, &reads, &metrics).await;
            });
        }
    }

    async fn attempt(
        &self,
        database: &Database,
        row: &Model,
        reads: &BatchReads,
        metrics: &DeliveryMetrics,
    ) {
        let resolution = self.send(database, row, reads).await;
        let now = self.now();
        let resolution = resolution.at_record(row, now);
        let outcome = match record(database, row, &resolution, now).await {
            Ok(true) => resolution.outcome(),
            Ok(false) => Resolution::Discarded.outcome(),
            Err(_) => {
                error!(delivery_id = %row.id, "could not record notification delivery");
                return;
            }
        };
        metrics.count(1, outcome.0, outcome.1);
    }

    fn now(&self) -> DateTime<Utc> {
        DateTime::from(self.settings.clock.now())
    }
}

impl Job for DeliveryWorker {
    fn key(&self) -> &str {
        "notification_delivery"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::ClaimsRows
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.run_rounds(context).await;
            Ok(())
        })
    }
}

fn log_completion(result: Option<Result<(), JoinError>>) {
    if matches!(result, Some(Err(_))) {
        error!("notification delivery task failed");
    }
}
