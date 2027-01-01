use std::time::Duration;

use opentelemetry::metrics::{Counter, Histogram};
use opentelemetry::{KeyValue, global};

pub(super) struct ConsumerMetrics {
    applied: Counter<u64>,
    batch_duration: Histogram<f64>,
}

impl ConsumerMetrics {
    pub(super) fn new() -> Self {
        let meter = global::meter("lorebay-core");
        Self {
            applied: meter.u64_counter("lorebay.events.consumer.applied").build(),
            batch_duration: meter
                .f64_histogram("lorebay.events.consumer.batch.duration")
                .with_unit("s")
                .build(),
        }
    }

    pub(super) fn record_applied(&self, consumer: &str, count: u64) {
        if count > 0 {
            self.applied
                .add(count, &[KeyValue::new("consumer", consumer.to_owned())]);
        }
    }

    pub(super) fn record_batch_duration(&self, consumer: &str, elapsed: Duration) {
        self.batch_duration.record(
            elapsed.as_secs_f64(),
            &[KeyValue::new("consumer", consumer.to_owned())],
        );
    }
}
