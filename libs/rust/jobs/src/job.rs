use std::future::{Future, pending};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_database::{Database, LEASE_CLASS};
use lorebay_types::Parts;
use serde::Deserialize;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::{Instant, timeout};
use tokio_util::sync::CancellationToken;

use crate::metrics::{JobMetrics, LastSuccessGuard};
use crate::{JobLimits, RunnerSettings};

/// Work the server runs in the background through the job runner.
pub trait Job: Send + Sync {
    /// Names the job and is unique across every job a server registers.
    fn key(&self) -> &str;

    fn role(&self) -> ProcessRole;

    fn mode(&self) -> RunMode;

    /// Runs until the context stops and bounds each step through `context.step`.
    /// An early return or error restarts the job after a backoff.
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>>;
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ProcessRole {
    Serve,
    Work,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunMode {
    ClaimsRows,
    Leased(LeaseKey),
}

/// A leased job's advisory lock: a class and a key, fixed per job and never reused or
/// renumbered, since a running older process may still hold it.
/// Library jobs take `lorebay_database::LEASE_CLASS` through `new` and are listed below;
/// a Host gives its jobs its own class through `in_class`, so no Host key can take one
/// the library gives out.
///
/// | Key | Job | Constant | Crate |
/// | --- | --- | --- | --- |
/// | 2 | `storage.orphan_scan` | `ORPHAN_SCAN_LEASE` | `lorebay-storage` |
/// | 3 | `events.notifications` (odd generations) | `NOTIFICATIONS_LEASE` | `lorebay-notifications` |
/// | 4 | `events.audit` | `AUDIT_LEASE` | `lorebay-audit` |
/// | 5 | `events.live_hints` | `LIVE_HINTS_LEASE` | `lorebay-live` |
/// | 6 | `notifications_relay_copy` | `RELAY_COPY_LEASE` | `lorebay-notifications` |
/// | 7 | `notifications_digest` | `DIGEST_LEASE` | `lorebay-notifications` |
/// | 8 | `event_retention` | `EVENT_RETENTION_LEASE` | `lorebay-core` |
/// | 9 | `notifications_retention` | `NOTIFICATIONS_RETENTION_LEASE` | `lorebay-notifications` |
/// | 1 | `retention` | `RETENTION_LEASE` | `lorebay-jobs` |
/// | 10 | `events.notifications_rebuild` (even generations) | `NOTIFICATIONS_REBUILD_LEASE` | `lorebay-notifications` |
/// | 11 | `sign_in_cleanup` | `SIGN_IN_CLEANUP_LEASE` | `lorebay-auth` |
/// | 12 | `account_changes` | `ACCOUNT_CHANGES_LEASE` | `lorebay-auth` |
/// | 13 | `core.settle_held_decisions` | `SETTLE_HELD_DECISIONS_LEASE` | `lorebay-core` |
/// | 14 | `core.change_lapsed_claims` | `LAPSED_CLAIMS_LEASE` | `lorebay-core` |
/// | 15 | `core.change_quiet_flags` | `QUIET_FLAGS_LEASE` | `lorebay-core` |
/// | 16 | `core.add_request_reminders` | `REQUEST_REMINDERS_LEASE` | `lorebay-core` |
/// | 17 | `core.build_exports` | `BUILD_EXPORTS_LEASE` | `lorebay-core` |
/// | 21 | `core.change_goal_health` | `CHANGE_GOAL_HEALTH_LEASE` | `lorebay-core` |
/// | 19 | `core.revoke_exports` | `REVOKE_EXPORTS_LEASE` | `lorebay-core` |
/// | 23 | `core.preview_backfill` | `PREVIEW_BACKFILL_LEASE` | `lorebay-core` |
/// | 24 | `server.retain_preview_grants` | `PREVIEW_GRANT_RETENTION_LEASE` | `lorebay-server` |
/// | 26 | `storage.restore_mark` | `RESTORE_MARK_LEASE` | `lorebay-storage` |
/// | 27 | `events.consumer_lag` | `CONSUMER_LAG_LEASE` | `lorebay-core` |
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LeaseKey {
    class: i32,
    key: i32,
}

impl LeaseKey {
    /// A library job's key in `lorebay_database::LEASE_CLASS`.
    pub const fn new(key: i32) -> Self {
        Self {
            class: LEASE_CLASS,
            key,
        }
    }

    /// A key in the given class; a Host passes its own class, distinct from
    /// `lorebay_database::LEASE_CLASS`.
    pub const fn in_class(class: i32, key: i32) -> Self {
        Self { class, key }
    }

    pub const fn class(self) -> i32 {
        self.class
    }

    pub const fn key(self) -> i32 {
        self.key
    }
}

/// A running job's database, stop signal and step guard.
#[derive(Clone, Debug)]
pub struct JobContext {
    database: Database,
    parts: Arc<Parts>,
    stop: CancellationToken,
    stalls: UnboundedSender<String>,
    key: String,
    limits: JobLimits,
    metrics: Arc<JobMetrics>,
}

impl JobContext {
    pub fn database(&self) -> &Database {
        &self.database
    }

    /// The server's assembled ports and states.
    pub fn parts(&self) -> &Parts {
        &self.parts
    }

    pub fn is_stopping(&self) -> bool {
        self.stop.is_cancelled()
    }

    pub async fn stopped(&self) {
        self.stop.cancelled().await;
    }

    /// The time between clean-up passes, `capacity.advanced.clean_up_every`.
    pub fn clean_up_every(&self) -> Duration {
        self.limits.clean_up_every
    }

    /// Runs one step. Past `capacity.advanced.job_step_time` the step never returns and the runner
    /// cancels the job.
    pub async fn step<T>(&self, work: impl Future<Output = T>) -> T {
        let started = Instant::now();
        if let Ok(output) = timeout(self.limits.step_time, work).await {
            self.metrics
                .record_step_duration(&self.key, started.elapsed());
            return output;
        }

        self.metrics.record_stall(&self.key);
        let _ = self.stalls.send(self.key.clone());
        pending().await
    }

    /// Maximum rows claimed by one clean-up query.
    pub fn clean_up_batch(&self) -> u64 {
        self.limits.clean_up
    }

    pub(crate) fn sqlite_regrow(&self) -> u32 {
        self.limits.sqlite_regrow
    }

    pub(crate) fn record_tick(&self, ok: bool) {
        self.metrics.record_tick(&self.key, ok);
    }

    pub(crate) fn track_last_success(&self) -> LastSuccessGuard {
        self.metrics.track_last_success(&self.key)
    }

    pub(crate) fn new(
        settings: RunnerSettings,
        stop: CancellationToken,
        stalls: UnboundedSender<String>,
        key: String,
        metrics: Arc<JobMetrics>,
    ) -> Self {
        Self {
            database: settings.database,
            parts: settings.parts,
            stop,
            stalls,
            key,
            limits: settings.limits,
            metrics,
        }
    }
}
