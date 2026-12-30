use std::sync::Arc;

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
    previous_email_batch: u64,
) -> Vec<Arc<dyn Job>> {
    let capabilities = settings.notifier.capabilities();
    let directory = settings.directory.clone();
    let clock = settings.clock.clone();
    let emails = settings.emails;
    vec![
        Arc::new(DeliveryWorker::new(registry, settings)),
        Arc::new(RelayCopyJob::new(
            directory.clone(),
            clock.clone(),
            emails,
            capabilities.clone(),
        )),
        Arc::new(DigestJob::new(
            directory,
            clock.clone(),
            emails,
            capabilities,
        )),
        Arc::new(
            NotificationRetentionJob::new(bus, clock)
                .with_batches(emails.notification_clean_up_batch, previous_email_batch),
        ),
    ]
}
