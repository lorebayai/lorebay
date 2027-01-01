use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::{BoxFuture, ready};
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
use crate::{
    DigestSections, EmailSettings, Notifier, RecipientDirectory, TypeRegistry, UnsubscribeKeys,
};

use self::claim::{Reason, Resolution, claim, record};
pub use self::claim::{retry_at, retry_jitter};
use self::read::BatchReads;

pub(crate) mod claim;
mod compose;
mod read;

// A wave refills this share of `send_at_once` at a time, so one claim serves several sends.
const REFILL_SHARE: usize = 4;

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
    #[builder(default = EmailSettings::default())]
    pub emails: EmailSettings,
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
        let mut more = false;
        let places = self.settings.emails.send_at_once;
        let refill = (places / REFILL_SHARE).max(1);
        loop {
            let free = places.saturating_sub(in_flight.len());
            tokio::select! {
                biased;
                () = context.stopped() => break,
                // Ahead of finished sends, so a wave can't hold back the metrics and expiry.
                () = sleep_until(next) => {
                    next = Instant::now() + self.settings.emails.email_claim;
                    let full = self.tick(context, &mut in_flight, &metrics).await;
                    more = full.unwrap_or(more);
                }
                result = in_flight.join_next(), if !in_flight.is_empty() => log_completion(result),
                () = ready(()), if more && free >= refill => {
                    let full = self.claim_free(context, &mut in_flight, &metrics, false).await;
                    more = full.unwrap_or(more);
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
    ) -> Option<bool> {
        let now = self.now();
        context.step(metrics.ages(context.database(), now)).await;
        self.claim_free(context, in_flight, metrics, true).await
    }

    /// Sends due emails in the free places, and with `expire` also fails expired ones, free places
    /// or not. Returns whether more may be due, or `None` when this claim can't tell.
    async fn claim_free(
        &self,
        context: &JobContext,
        in_flight: &mut JoinSet<()>,
        metrics: &DeliveryMetrics,
        expire: bool,
    ) -> Option<bool> {
        if context.is_stopping() {
            return None;
        }
        let database = context.database();
        let emails = &self.settings.emails;
        let free = emails.send_at_once.saturating_sub(in_flight.len()) as u64;
        let claimed = match context
            .step(claim(database, self.now(), free, expire, emails))
            .await
        {
            Ok(claimed) => claimed,
            Err(error) => {
                error!(%error, "could not claim notification deliveries");
                return Some(false);
            }
        };
        // A claim with no free place says nothing about what is due.
        let full = (free > 0).then_some(claimed.full);
        metrics.count(claimed.expired, "failed", Reason::Expired);
        metrics.count(claimed.deleted, "skipped", Reason::NoAccess);
        if claimed.deliveries.is_empty() {
            return full;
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
        full
    }

    async fn attempt(
        &self,
        database: &Database,
        row: &Model,
        reads: &BatchReads,
        metrics: &DeliveryMetrics,
    ) {
        let resolution = self.send(database, row, reads, metrics).await;
        let now = self.now();
        let resolution = resolution.at_record(row, now);
        let timing = (now, &self.settings.emails);
        let outcome = match record(database, row, &resolution, timing).await {
            Ok(true) => resolution.outcome(),
            Ok(false) => Resolution::Discarded.outcome(),
            Err(error) => {
                error!(%error, delivery_id = %row.id, "could not record notification delivery");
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
    if let Some(Err(error)) = result {
        let reason = if error.is_panic() {
            "panicked"
        } else {
            "cancelled"
        };
        error!(reason, task_id = %error.id(), "notification delivery task failed");
    }
}
