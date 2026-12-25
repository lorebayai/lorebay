use std::time::Duration;

use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;
use tracing::error;

use crate::sandbox::DockerSandboxes;

/// Removes sandboxes a crashed renderer left, at start and then at each `every`.
pub(crate) async fn run(sandboxes: DockerSandboxes, every: Duration, shutdown: CancellationToken) {
    tokio::select! {
        biased;
        () = shutdown.cancelled() => {},
        () = sweep(sandboxes, every) => {},
    }
}

// No live sandbox passes 50 seconds, so replicas sharing one engine never remove each other's.
const ORPHAN_AGE: Duration = Duration::from_secs(60);

async fn sweep(sandboxes: DockerSandboxes, every: Duration) {
    let mut ticks = interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        if let Err(error) = sandboxes.remove_older_than(ORPHAN_AGE).await {
            error!(%error, "could not sweep orphaned sandboxes");
        }
    }
}
