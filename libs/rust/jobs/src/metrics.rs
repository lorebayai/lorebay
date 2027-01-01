use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use opentelemetry::metrics::{Counter, Histogram, Meter};
use opentelemetry::{KeyValue, global};
use tokio::time::Instant;

#[derive(Debug)]
pub(crate) struct JobMetrics {
    restarts: Counter<u64>,
    ticks: Counter<u64>,
    stalls: Counter<u64>,
    lease_losses: Counter<u64>,
    step_duration: Histogram<f64>,
    last_success: Mutex<HashMap<String, Instant>>,
}

impl JobMetrics {
    pub(crate) fn new() -> Arc<Self> {
        let meter = global::meter("lorebay-jobs");
        let metrics = Arc::new(Self {
            restarts: meter.u64_counter("lorebay.jobs.restarts").build(),
            ticks: meter.u64_counter("lorebay.jobs.ticks").build(),
            stalls: meter.u64_counter("lorebay.jobs.stalls").build(),
            lease_losses: meter.u64_counter("lorebay.jobs.lease_losses").build(),
            step_duration: meter
                .f64_histogram("lorebay.jobs.step.duration")
                .with_unit("s")
                .build(),
            last_success: Mutex::new(HashMap::new()),
        });
        register_last_success_gauge(&meter, Arc::downgrade(&metrics));
        metrics
    }

    pub(crate) fn record_restart(&self, job: &str, reason: &'static str) {
        self.restarts.add(
            1,
            &[
                KeyValue::new("job", job.to_owned()),
                KeyValue::new("reason", reason),
            ],
        );
    }

    pub(crate) fn record_tick(&self, job: &str, ok: bool) {
        let outcome = if ok { "ok" } else { "error" };
        if ok {
            self.last_success
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(job.to_owned(), Instant::now());
        }
        self.ticks.add(
            1,
            &[
                KeyValue::new("job", job.to_owned()),
                KeyValue::new("outcome", outcome),
            ],
        );
    }

    pub(crate) fn record_stall(&self, job: &str) {
        self.stalls.add(1, &[KeyValue::new("job", job.to_owned())]);
    }

    pub(crate) fn record_step_duration(&self, job: &str, elapsed: Duration) {
        self.step_duration.record(
            elapsed.as_secs_f64(),
            &[KeyValue::new("job", job.to_owned())],
        );
    }

    pub(crate) fn record_lease_loss(&self, job: &str) {
        self.lease_losses
            .add(1, &[KeyValue::new("job", job.to_owned())]);
    }

    pub(crate) fn track_last_success(self: &Arc<Self>, job: &str) -> LastSuccessGuard {
        self.last_success
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(job.to_owned(), Instant::now());
        LastSuccessGuard {
            metrics: Arc::clone(self),
            job: job.to_owned(),
        }
    }
}

pub(crate) struct LastSuccessGuard {
    metrics: Arc<JobMetrics>,
    job: String,
}

impl Drop for LastSuccessGuard {
    fn drop(&mut self) {
        self.metrics
            .last_success
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.job);
    }
}

fn register_last_success_gauge(meter: &Meter, metrics: Weak<JobMetrics>) {
    meter
        .f64_observable_gauge("lorebay.jobs.last_success_age")
        .with_unit("s")
        .with_callback(move |observer| {
            let Some(metrics) = metrics.upgrade() else {
                return;
            };
            let now = Instant::now();
            let entries = metrics
                .last_success
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            for (job, since) in entries.iter() {
                observer.observe(
                    now.saturating_duration_since(*since).as_secs_f64(),
                    &[KeyValue::new("job", job.clone())],
                );
            }
        })
        .build();
}
