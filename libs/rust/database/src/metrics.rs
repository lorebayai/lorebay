use std::sync::{Arc, Weak};
use std::time::Duration;

use opentelemetry::metrics::{Counter, Histogram, Meter};
use opentelemetry::{KeyValue, global};
use sea_orm::DatabaseConnection;

use crate::Backend;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PoolKind {
    #[cfg(feature = "sqlite")]
    Durable,
    Runtime,
}

impl PoolKind {
    const fn label(self) -> &'static str {
        match self {
            #[cfg(feature = "sqlite")]
            Self::Durable => "durable",
            Self::Runtime => "runtime",
        }
    }
}

#[derive(Debug)]
pub(crate) struct WriteMetrics {
    slow: Counter<u64>,
    duration: Histogram<f64>,
    begin_wait: Histogram<f64>,
    errors: Counter<u64>,
    pool_attributes: [KeyValue; 2],
    connection: DatabaseConnection,
}

impl WriteMetrics {
    pub(crate) fn build(
        connection: DatabaseConnection,
        backend: Backend,
        pool: PoolKind,
    ) -> Arc<Self> {
        let meter = global::meter("lorebay-database");
        let backend_label = backend_label(backend);
        let pool_label = pool.label();
        let metrics = Arc::new(Self {
            slow: meter.u64_counter("lorebay.db.write.slow").build(),
            duration: meter
                .f64_histogram("lorebay.db.write.duration")
                .with_unit("s")
                .build(),
            begin_wait: meter
                .f64_histogram("lorebay.db.write.begin_wait")
                .with_unit("s")
                .build(),
            errors: meter.u64_counter("lorebay.db.write.errors").build(),
            pool_attributes: [
                KeyValue::new("backend", backend_label),
                KeyValue::new("pool", pool_label),
            ],
            connection,
        });
        register_pool_gauge(&meter, Arc::downgrade(&metrics), backend, pool);
        metrics
    }

    pub(crate) fn record_write(&self, begin: Duration, open: Option<Duration>, slow: bool) {
        self.begin_wait
            .record(begin.as_secs_f64(), &self.pool_attributes);
        if let Some(open) = open {
            self.duration
                .record(open.as_secs_f64(), &self.pool_attributes);
        }
        if slow {
            self.slow.add(1, &[]);
        }
    }

    pub(crate) fn record_error(&self, kind: &'static str) {
        self.errors.add(
            1,
            &[
                self.pool_attributes[0].clone(),
                self.pool_attributes[1].clone(),
                KeyValue::new("kind", kind),
            ],
        );
    }
}

fn register_pool_gauge(
    meter: &Meter,
    metrics: Weak<WriteMetrics>,
    backend: Backend,
    pool: PoolKind,
) {
    let backend_label = backend_label(backend);
    let pool_label = pool.label();
    meter
        .i64_observable_gauge("lorebay.db.pool.connections")
        .with_unit("{connection}")
        .with_callback(move |observer| {
            let Some(metrics) = metrics.upgrade() else {
                return;
            };
            let Some((active, idle)) = pool_counts(&metrics.connection, backend) else {
                return;
            };
            observer.observe(
                active,
                &[
                    KeyValue::new("backend", backend_label),
                    KeyValue::new("pool", pool_label),
                    KeyValue::new("state", "active"),
                ],
            );
            observer.observe(
                idle,
                &[
                    KeyValue::new("backend", backend_label),
                    KeyValue::new("pool", pool_label),
                    KeyValue::new("state", "idle"),
                ],
            );
        })
        .build();
}

const fn backend_label(backend: Backend) -> &'static str {
    match backend {
        Backend::Postgres => "postgres",
        Backend::Sqlite => "sqlite",
    }
}

fn pool_counts(connection: &DatabaseConnection, backend: Backend) -> Option<(i64, i64)> {
    match backend {
        #[cfg(feature = "postgres")]
        Backend::Postgres => {
            let pool = connection.get_postgres_connection_pool();
            Some(split_pool_counts(pool.size(), pool.num_idle()))
        }
        #[cfg(feature = "sqlite")]
        Backend::Sqlite => {
            let pool = connection.get_sqlite_connection_pool();
            Some(split_pool_counts(pool.size(), pool.num_idle()))
        }
        #[cfg(not(all(feature = "postgres", feature = "sqlite")))]
        _ => {
            let _ = connection;
            None
        }
    }
}

#[cfg(any(feature = "postgres", feature = "sqlite"))]
fn split_pool_counts(size: u32, idle: usize) -> (i64, i64) {
    let active = (size as usize).saturating_sub(idle);
    (
        i64::try_from(active).unwrap_or(i64::MAX),
        i64::try_from(idle).unwrap_or(i64::MAX),
    )
}
