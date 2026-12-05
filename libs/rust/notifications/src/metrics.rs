use chrono::{DateTime, Utc};
use lorebay_database::Database;
use opentelemetry::metrics::{Counter, Gauge};
use opentelemetry::{KeyValue, global};
use tracing::error;

use crate::repository::notification_delivery::DeliveryRows;
use crate::worker::claim::Reason;
use crate::{PRIORITY_LANE, STANDARD_LANE};

#[derive(Clone)]
pub(crate) struct DeliveryMetrics {
    oldest_pending_age: Gauge<f64>,
    outcomes: Counter<u64>,
}

impl DeliveryMetrics {
    pub(crate) fn new() -> Self {
        let meter = global::meter("lorebay-notifications");
        Self {
            oldest_pending_age: meter.f64_gauge(OLDEST_PENDING_AGE).with_unit("s").build(),
            outcomes: meter.u64_counter(OUTCOMES).build(),
        }
    }

    pub(crate) async fn ages(&self, database: &Database, now: DateTime<Utc>) {
        let rows = DeliveryRows::new(database.connection());
        let Ok(oldest) = rows.oldest_due_by_lane(now.fixed_offset()).await else {
            error!("could not read oldest pending delivery age");
            return;
        };
        for (lane, label) in [(PRIORITY_LANE, "priority"), (STANDARD_LANE, "standard")] {
            let age = oldest
                .iter()
                .find(|(value, _)| *value == lane)
                .and_then(|(_, at)| now.signed_duration_since(*at).to_std().ok())
                .map_or(0.0, |age| age.as_secs_f64());
            self.oldest_pending_age
                .record(age, &[KeyValue::new("lane", label)]);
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
}

const OLDEST_PENDING_AGE: &str = "notifications.deliveries.oldest_pending_age";
const OUTCOMES: &str = "notifications.deliveries.outcomes";
