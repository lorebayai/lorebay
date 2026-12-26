use std::sync::Arc;

use lorebay_jobs::Job;
use lorebay_types::Clock;
use opentelemetry::global;

use crate::{BlobStore, DeletionLate, ErasureRegistry, OrphanScan, PurgeJob, Root};

/// The purge job and the orphan scan over `root`, run by the server's work processes.
pub fn jobs(
    store: Arc<dyn BlobStore>,
    registry: ErasureRegistry,
    root: Root,
    clock: Arc<dyn Clock>,
    late: DeletionLate,
) -> Vec<Arc<dyn Job>> {
    let meter = global::meter(METER_SCOPE);
    vec![
        Arc::new(PurgeJob::new(
            store.clone(),
            registry.clone(),
            clock.clone(),
            meter,
            late,
        )),
        Arc::new(OrphanScan::new(store, registry, root, clock)),
    ]
}

const METER_SCOPE: &str = "lorebay-storage";
