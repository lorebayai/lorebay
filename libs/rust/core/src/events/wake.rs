use std::fmt::{self, Debug, Formatter};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, ProcessRole, RunMode};
use tokio::sync::Notify;
use tokio::time::sleep;

use crate::LiveBus;

pub const POLL_INTERVAL: Duration = Duration::from_millis(500);
pub const WAKE_INTERVAL: Duration = Duration::from_millis(100);
pub const WAKE_WINDOW: Duration = Duration::from_secs(1);

/// Shares a process's recent append marks and wakes among its log consumers.
#[derive(Clone, Default)]
pub struct EventWake {
    inner: Arc<Inner>,
}

/// Runs the wake once in its process: it wakes the local log consumers and sends the bus wakes.
pub struct EventWakeJob {
    role: ProcessRole,
    wake: EventWake,
}

impl EventWake {
    // TODO(#355): send log wakes through the server's bus.
    /// With a bus, a wake reaches the log consumers of every process.
    /// The first bus set on any clone is shared by all clones.
    pub fn with_bus(self, bus: Arc<dyn LiveBus>) -> Self {
        self.inner.bus.get_or_init(|| bus);
        self
    }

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

    /// Waits 100 ms before checking for appends marked within the last second.
    /// On a recent mark, wakes local consumers and awaits the configured bus wake before the next check.
    pub async fn run(&self, stop: impl Future<Output = ()>) {
        tokio::pin!(stop);
        loop {
            tokio::select! {
                biased;
                () = &mut stop => return,
                () = sleep(WAKE_INTERVAL) => {}
            }
            let marked_at = self.inner.marked_at_ms.load(Ordering::Relaxed);
            if marked_at == 0
                || Duration::from_millis(now_ms().saturating_sub(marked_at)) > WAKE_WINDOW
            {
                continue;
            }
            self.wake_local();
            let Some(bus) = self.inner.bus.get() else {
                continue;
            };
            let result = tokio::select! {
                biased;
                () = &mut stop => return,
                result = bus.wake() => result,
            };
            if let Err(cause) = result {
                tracing::error!(%cause, "could not wake log consumers through the live bus");
            }
        }
    }
}

impl Debug for EventWake {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("EventWake").finish_non_exhaustive()
    }
}

impl EventWakeJob {
    /// `role` is one the process runs, so the runner starts the wake in every process, once.
    pub const fn new(wake: EventWake, role: ProcessRole) -> Self {
        Self { role, wake }
    }
}

impl Job for EventWakeJob {
    fn key(&self) -> &str {
        "events.wake"
    }

    fn role(&self) -> ProcessRole {
        self.role
    }

    // Each process runs its own wake, so it takes no lease.
    fn mode(&self) -> RunMode {
        RunMode::ClaimsRows
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            self.wake.run(context.stopped()).await;
            Ok(())
        })
    }
}

#[derive(Default)]
struct Inner {
    notify: Notify,
    marked_at_ms: AtomicU64,
    bus: OnceLock<Arc<dyn LiveBus>>,
}

fn now_ms() -> u64 {
    static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);
    // Zero is reserved for a process that has never marked an append.
    u64::try_from(STARTED.elapsed().as_millis())
        .unwrap_or(u64::MAX)
        .saturating_add(1)
}
