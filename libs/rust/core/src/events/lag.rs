use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::Database;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_types::Clock;
use opentelemetry::{KeyValue, global};
use sea_orm::DbErr;

use super::ChangeConsumer;
use super::job::written_at_id;
use super::log::next_event_timestamp;
use super::parked::unapplied_parks;
use super::positions::applied_position;

/// Advisory lease key for the cluster-wide event consumer lag sampler.
pub const CONSUMER_LAG_LEASE: LeaseKey = LeaseKey::new(27);

/// Samples log consumers' lag and unapplied parked counts on an interval under its lease.
#[derive(Clone)]
pub struct ConsumerLagJob {
    consumers: Arc<[String]>,
    interval: Duration,
    clock: Arc<dyn Clock>,
    snapshot: Arc<Mutex<Vec<LagSample>>>,
}

impl ConsumerLagJob {
    /// Registers observable lag and parked gauges once for `consumers` with a log handler.
    pub fn new(
        consumers: &[Arc<dyn ChangeConsumer>],
        interval: Duration,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let consumers: Arc<[String]> = consumers
            .iter()
            .filter(|consumer| consumer.after_commit().is_some())
            .map(|consumer| consumer.name().to_owned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let snapshot = Arc::new(Mutex::new(Vec::new()));
        register_gauges(Arc::downgrade(&snapshot));
        Self {
            consumers,
            interval,
            clock,
            snapshot,
        }
    }
}

impl Job for ConsumerLagJob {
    fn key(&self) -> &str {
        "events.consumer_lag"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(CONSUMER_LAG_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let job = self.clone();
        let tick_context = context.clone();
        Box::pin(async move {
            let _active = ClearOnDrop(Arc::clone(&job.snapshot));
            every(context, job.interval, async move || {
                let job = job.clone();
                let context = tick_context.clone();
                let samples = context.step(job.sample(context.database())).await?;
                if !context.is_stopping() {
                    *job.snapshot.lock().unwrap_or_else(PoisonError::into_inner) = samples;
                }
                Ok(())
            })
            .await
        })
    }
}

impl ConsumerLagJob {
    async fn sample(&self, database: &Database) -> Result<Vec<LagSample>, DbErr> {
        let connection = database.connection();
        let now: DateTime<Utc> = self.clock.now().into();
        let mut samples = Vec::with_capacity(self.consumers.len());
        for consumer in &*self.consumers {
            let Some(position) = applied_position(connection, consumer).await? else {
                continue;
            };
            let lag_seconds = match next_event_timestamp(connection, position).await? {
                Some((id, occurred_at)) => now
                    .signed_duration_since(written_at_id(id, occurred_at))
                    .to_std()
                    .ok()
                    .map_or(0.0, |age| age.as_secs_f64()),
                None => 0.0,
            };
            let parked = unapplied_parks(connection, consumer).await?;
            samples.push(LagSample {
                consumer: consumer.clone(),
                lag_seconds,
                parked,
            });
        }
        Ok(samples)
    }
}

struct LagSample {
    consumer: String,
    lag_seconds: f64,
    parked: u64,
}

struct ClearOnDrop(Arc<Mutex<Vec<LagSample>>>);

impl Drop for ClearOnDrop {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

fn register_gauges(snapshot: Weak<Mutex<Vec<LagSample>>>) {
    let meter = global::meter("lorebay-core");
    let lag_snapshot = snapshot.clone();
    meter
        .f64_observable_gauge("lorebay.events.consumer.lag")
        .with_unit("s")
        .with_callback(move |observer| {
            let Some(snapshot) = lag_snapshot.upgrade() else {
                return;
            };
            let samples = snapshot.lock().unwrap_or_else(PoisonError::into_inner);
            for sample in samples.iter() {
                observer.observe(
                    sample.lag_seconds,
                    &[KeyValue::new("consumer", sample.consumer.clone())],
                );
            }
        })
        .build();

    meter
        .u64_observable_gauge("lorebay.events.consumer.parked")
        .with_unit("{event}")
        .with_callback(move |observer| {
            let Some(snapshot) = snapshot.upgrade() else {
                return;
            };
            let samples = snapshot.lock().unwrap_or_else(PoisonError::into_inner);
            for sample in samples.iter() {
                observer.observe(
                    sample.parked,
                    &[KeyValue::new("consumer", sample.consumer.clone())],
                );
            }
        })
        .build();
}
