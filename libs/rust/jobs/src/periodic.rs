use std::time::Duration;

use anyhow::Result;
use tokio::time::{self, MissedTickBehavior};

use crate::JobContext;

// TODO(#347): the server's workers run as jobs through `every`, and `run_job` goes.
/// Ticks at once and then at a positive interval, skipping missed ticks, until the job stops.
/// Each tick wraps its bounded units of work in `context.step`.
pub async fn every(
    context: &JobContext,
    interval: Duration,
    mut tick: impl AsyncFnMut() -> Result<()>,
) -> Result<()> {
    let mut ticks = time::interval(interval);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            () = context.stopped() => return Ok(()),
            _ = ticks.tick() => tick().await?,
        }
    }
}
