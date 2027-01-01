use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_database::Database;
use opentelemetry::metrics::{Counter, Gauge, Histogram};
use opentelemetry::{KeyValue, global};
use tracing::error;

use crate::repository::notification_delivery::DeliveryRows;
use crate::worker::claim::Reason;
use crate::{Delivery, EmailClass, PRIORITY_LANE, STANDARD_LANE};

#[derive(Clone)]
pub(crate) struct DeliveryMetrics {
    oldest_pending_age: Gauge<f64>,
    outcomes: Counter<u64>,
    pending: Gauge<u64>,
    provider_duration: Histogram<f64>,
}

impl DeliveryMetrics {
    pub(crate) fn new() -> Self {
        let meter = global::meter("lorebay-notifications");
        Self {
            oldest_pending_age: meter.f64_gauge(OLDEST_PENDING_AGE).with_unit("s").build(),
            outcomes: meter.u64_counter(OUTCOMES).build(),
            pending: meter.u64_gauge(PENDING).with_unit("{delivery}").build(),
            provider_duration: meter
                .f64_histogram(PROVIDER_DURATION)
                .with_unit("s")
                .build(),
        }
    }

    pub(crate) async fn ages(&self, database: &Database, now: DateTime<Utc>) {
        let rows = DeliveryRows::new(database.connection());
        let oldest = match rows.oldest_due_by_lane(now.fixed_offset()).await {
            Ok(oldest) => oldest,
            Err(error) => {
                error!(%error, "could not read oldest pending delivery age");
                return;
            }
        };
        for (lane, label) in [(PRIORITY_LANE, "priority"), (STANDARD_LANE, "standard")] {
            let found = oldest.iter().find(|(value, ..)| *value == lane);
            let age = found
                .and_then(|(_, at, _)| now.signed_duration_since(*at).to_std().ok())
                .map_or(0.0, |age| age.as_secs_f64());
            let pending = found.map_or(0, |(_, _, count)| u64::try_from(*count).unwrap_or(0));
            let attributes = [KeyValue::new("lane", label)];
            self.oldest_pending_age.record(age, &attributes);
            self.pending.record(pending, &attributes);
        }
    }

    pub(crate) fn count(&self, count: u64, state: &'static str, reason: Reason) {
        if count > 0 {
            self.outcomes.add(
                count,
                &[
                    KeyValue::new("state", state),
                    KeyValue::new("reason", reason.key()),
                ],
            );
        }
    }

    pub(crate) fn record_provider(
        &self,
        class: EmailClass,
        delivery: &Delivery,
        duration: Duration,
    ) {
        let class = match class {
            EmailClass::Activity => "activity",
            EmailClass::Security => "security",
            EmailClass::Transactional => "transactional",
        };
        let outcome = match delivery {
            Delivery::Sent { .. } => "sent",
            Delivery::Retry { .. } => "retry",
            Delivery::Failed { .. } => "failed",
        };
        self.provider_duration.record(
            duration.as_secs_f64(),
            &[
                KeyValue::new("class", class),
                KeyValue::new("outcome", outcome),
            ],
        );
    }
}

const OLDEST_PENDING_AGE: &str = "lorebay.notifications.deliveries.oldest_pending_age";
const OUTCOMES: &str = "lorebay.notifications.deliveries.outcomes";
const PENDING: &str = "lorebay.notifications.pending";
const PROVIDER_DURATION: &str = "lorebay.notifications.provider.duration";
