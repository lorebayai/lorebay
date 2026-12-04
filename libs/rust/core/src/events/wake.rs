use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use tokio::sync::Notify;
use tokio::time::sleep;

pub const POLL_INTERVAL: Duration = Duration::from_millis(500);
pub const WAKE_INTERVAL: Duration = Duration::from_millis(100);
pub const WAKE_WINDOW: Duration = Duration::from_secs(1);

// TODO(#354): run one per process beside the log consumers.
/// Shares a process's recent append marks and wakes among its log consumers.
#[derive(Clone, Debug, Default)]
pub struct EventWake {
    inner: Arc<Inner>,
}

impl EventWake {
    /// Records an append time without sending a wake inside the write.
    pub fn mark(&self) {
        self.inner
            .marked_at_ms
            .fetch_max(now_ms(), Ordering::Relaxed);
    }

    /// Wakes all local log consumers currently waiting.
    pub fn wake_local(&self) {
        self.inner.notify.notify_waiters();
    }

    pub async fn woken(&self) {
        self.inner.notify.notified().await;
    }

    /// Wakes this process's log consumers every 100 ms while an append happened within the last second; a wake inside each write would serialize commits across tenants.
    pub async fn run(&self, stop: impl Future<Output = ()>) {
        tokio::pin!(stop);
        loop {
            tokio::select! {
                biased;
                () = &mut stop => return,
                () = sleep(WAKE_INTERVAL) => {}
            }
            let marked_at = self.inner.marked_at_ms.load(Ordering::Relaxed);
            if marked_at != 0
                && Duration::from_millis(now_ms().saturating_sub(marked_at)) <= WAKE_WINDOW
            {
                self.wake_local();
            }
        }
    }
}

#[derive(Debug, Default)]
struct Inner {
    notify: Notify,
    marked_at_ms: AtomicU64,
}

fn now_ms() -> u64 {
    static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);
    // Zero is reserved for a process that has never marked an append.
    u64::try_from(STARTED.elapsed().as_millis())
        .unwrap_or(u64::MAX)
        .saturating_add(1)
}
