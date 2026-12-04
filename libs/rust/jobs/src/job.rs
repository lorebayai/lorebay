use std::future::{Future, pending};
use std::time::Duration;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_database::Database;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

pub const STEP_LIMIT: Duration = Duration::from_secs(30);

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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ProcessRole {
    Serve,
    Work,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunMode {
    ClaimsRows,
    Leased(LeaseKey),
}

/// A job's fixed second key in the lease class, never reused for another job.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LeaseKey(i32);

impl LeaseKey {
    pub const fn new(key: i32) -> Self {
        Self(key)
    }

    pub const fn get(self) -> i32 {
        self.0
    }
}

/// A running job's database, stop signal and step guard.
#[derive(Clone, Debug)]
pub struct JobContext {
    database: Database,
    stop: CancellationToken,
    stalls: UnboundedSender<String>,
    key: String,
}

impl JobContext {
    pub fn database(&self) -> &Database {
        &self.database
    }

    pub fn is_stopping(&self) -> bool {
        self.stop.is_cancelled()
    }

    pub async fn stopped(&self) {
        self.stop.cancelled().await;
    }

    /// Runs one step. Past `STEP_LIMIT` the step never returns and the runner cancels the job.
    pub async fn step<T>(&self, work: impl Future<Output = T>) -> T {
        if let Ok(output) = timeout(STEP_LIMIT, work).await {
            return output;
        }

        let _ = self.stalls.send(self.key.clone());
        pending().await
    }

    pub(crate) fn new(
        database: Database,
        stop: CancellationToken,
        stalls: UnboundedSender<String>,
        key: String,
    ) -> Self {
        Self {
            database,
            stop,
            stalls,
            key,
        }
    }
}
