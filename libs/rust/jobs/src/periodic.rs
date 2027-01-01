use std::time::Duration;

use anyhow::Result;
use tokio::time::{self, Instant, Interval, MissedTickBehavior};

use crate::JobContext;

/// Ticks at once and then at a positive interval, skipping missed ticks, until the job stops.
/// Each tick wraps its bounded units of work in `context.step`.
pub async fn every(
    context: &JobContext,
    interval: Duration,
    tick: impl AsyncFnMut() -> Result<()>,
) -> Result<()> {
    run_ticks(context, time::interval(interval), tick).await
}

/// Ticks after one interval and then at that positive interval, skipping missed ticks, until the job stops.
/// Each tick wraps its bounded units of work in `context.step`.
pub async fn every_after(
    context: &JobContext,
    interval: Duration,
    tick: impl AsyncFnMut() -> Result<()>,
) -> Result<()> {
    run_ticks(
        context,
        time::interval_at(Instant::now() + interval, interval),
        tick,
    )
    .await
}

async fn run_ticks(
    context: &JobContext,
    mut ticks: Interval,
    mut tick: impl AsyncFnMut() -> Result<()>,
) -> Result<()> {
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let _active = context.track_last_success();
    loop {
        tokio::select! {
            biased;
            () = context.stopped() => return Ok(()),
            _ = ticks.tick() => {
                let result = tick().await;
                context.record_tick(result.is_ok());
                result?;
            }
        }
    }
}
