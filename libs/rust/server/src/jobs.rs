use std::sync::Arc;
use std::time::Duration;

use lorebay_database::RetentionRule;
use lorebay_jobs::Job;
use lorebay_storage::{BlobStore, ErasureRegistry, Root};
use lorebay_types::Clock;

use crate::ServerConfig;
use crate::previews;

pub(crate) fn oss_jobs(
    config: &ServerConfig,
    blobs: Arc<dyn BlobStore>,
    erasure: ErasureRegistry,
    root: Root,
    clock: Arc<dyn Clock>,
) -> Vec<Arc<dyn Job>> {
    [
        lorebay_core::jobs(),
        lorebay_storage::jobs(blobs, erasure, root, clock.clone()),
        lorebay_jobs::jobs(oss_retention_rules(config), clock),
        lorebay_notifications::jobs(),
        lorebay_auth::jobs(
            Duration::from_secs(config.credential_cleanup_interval_seconds),
            config.timers.oauth_client_unused,
        ),
    ]
    .concat()
}

fn oss_retention_rules(config: &ServerConfig) -> Vec<RetentionRule> {
    [
        lorebay_http::retention_rules(&config.http),
        lorebay_core::retention_rules(&config.core),
        lorebay_auth::retention_rules(&config.identity, config.timers.sign_in_retention),
        lorebay_notifications::retention_rules(&config.notifications),
        lorebay_audit::retention_rules(),
        lorebay_storage::retention_rules(&config.storage),
        previews::retention_rules(&config.previews),
    ]
    .concat()
}
