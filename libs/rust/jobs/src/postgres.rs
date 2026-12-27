use std::time::Duration;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_database::LeaseConnection;
use lorebay_types::Secret;

use crate::{JobLeases, JobLeasesCapabilities, LeaseKey, LeaseSession};

/// Session-level advisory leases on one Postgres connection outside the pool.
#[derive(Clone, Debug)]
pub struct PostgresLeases {
    url: Secret<String>,
    session_time: Duration,
}

impl PostgresLeases {
    /// Sets the session idle limit derived from the runner's lease paces.
    pub fn with_session_time(mut self, session_time: Duration) -> Self {
        self.session_time = session_time;
        self
    }

    pub fn new(url: Secret<String>) -> Self {
        Self {
            url,
            session_time: crate::JobLimits::default().lease_session_time(),
        }
    }
}

impl JobLeases for PostgresLeases {
    fn capabilities(&self) -> JobLeasesCapabilities {
        JobLeasesCapabilities {
            multi_replica: true,
        }
    }

    fn open(&self) -> BoxFuture<'_, Result<Box<dyn LeaseSession>>> {
        Box::pin(async {
            let connection = LeaseConnection::open(&self.url, self.session_time).await?;
            let session: Box<dyn LeaseSession> = Box::new(PostgresSession { connection });
            Ok(session)
        })
    }
}

struct PostgresSession {
    connection: LeaseConnection,
}

impl LeaseSession for PostgresSession {
    fn try_take<'a>(&'a mut self, keys: &'a [LeaseKey]) -> BoxFuture<'a, Result<Vec<LeaseKey>>> {
        Box::pin(async move {
            let requested: Vec<_> = keys.iter().map(|key| (key.class(), key.key())).collect();
            let held = self.connection.try_take(&requested).await?;
            Ok(held
                .into_iter()
                .map(|(class, key)| LeaseKey::in_class(class, key))
                .collect())
        })
    }

    fn free(&mut self, key: LeaseKey) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move { Ok(self.connection.free(key.class(), key.key()).await?) })
    }

    fn heartbeat(&mut self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(self.connection.heartbeat().await?) })
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(self.connection.close().await?) })
    }
}
