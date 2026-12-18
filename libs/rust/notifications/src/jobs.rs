use std::sync::Arc;
use std::time::Duration;

use lorebay_core::LiveBus;
use lorebay_jobs::Job;

use crate::{
    DeliverySettings, DeliveryWorker, DigestJob, NotificationRetentionJob, RelayCopyJob,
    TypeRegistry,
};

/// Registers the delivery worker, relay copy, digest scheduler and retention jobs.
pub fn jobs(
    registry: Arc<TypeRegistry>,
    settings: DeliverySettings,
    bus: Arc<dyn LiveBus>,
    digest_timer: Duration,
) -> Vec<Arc<dyn Job>> {
    let capabilities = settings.notifier.capabilities();
    let directory = settings.directory.clone();
    let clock = settings.clock.clone();
    vec![
        Arc::new(DeliveryWorker::new(registry, settings)),
        Arc::new(RelayCopyJob::new(
            directory.clone(),
            clock.clone(),
            capabilities.clone(),
        )),
        Arc::new(DigestJob::new(
            directory,
            clock.clone(),
            digest_timer,
            capabilities,
        )),
        Arc::new(NotificationRetentionJob::new(bus, clock)),
    ]
}
