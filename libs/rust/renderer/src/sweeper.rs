use std::time::Duration;

use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;
use tracing::error;

use crate::sandbox::DockerSandboxes;

/// Removes sandboxes a crashed renderer left, at start and every 30 seconds.
pub(crate) async fn run(sandboxes: DockerSandboxes, shutdown: CancellationToken) {
    tokio::select! {
        biased;
        () = shutdown.cancelled() => {},
        () = sweep(sandboxes) => {},
    }
}

// No live sandbox passes 50 seconds, so replicas sharing one engine never remove each other's.
const ORPHAN_AGE: Duration = Duration::from_secs(60);
const SWEEP_EVERY: Duration = Duration::from_secs(30);

async fn sweep(sandboxes: DockerSandboxes) {
    let mut ticks = interval(SWEEP_EVERY);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        if let Err(error) = sandboxes.remove_older_than(ORPHAN_AGE).await {
            error!(%error, "could not sweep orphaned sandboxes");
        }
    }
}
