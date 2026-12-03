#[cfg(feature = "postgres")]
use std::collections::HashSet;
#[cfg(feature = "postgres")]
use std::time::Duration;

use anyhow::Result;
use futures_util::future::BoxFuture;
#[cfg(feature = "postgres")]
use lorebay_database::LeaseConnection;
use lorebay_types::Secret;

#[cfg(feature = "postgres")]
use crate::LeaseKey;
use crate::{JobLeases, JobLeasesCapabilities, LeaseSession};

/// Session-level advisory leases on one Postgres connection outside the pool.
#[derive(Clone, Debug)]
pub struct PostgresLeases {
    #[cfg(feature = "postgres")]
    url: Secret<String>,
}

impl PostgresLeases {
    pub fn new(url: Secret<String>) -> Self {
        #[cfg(not(feature = "postgres"))]
        drop(url);
        Self {
            #[cfg(feature = "postgres")]
            url,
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
        #[cfg(feature = "postgres")]
        return Box::pin(async {
            let connection = LeaseConnection::open(&self.url, IDLE_SESSION_TIMEOUT).await?;
            let session: Box<dyn LeaseSession> = Box::new(PostgresSession {
                connection,
                held: HashSet::new(),
            });
            Ok(session)
        });

        #[cfg(not(feature = "postgres"))]
        Box::pin(async {
            anyhow::bail!(
                "Postgres job leases require the lorebay-jobs postgres feature (lorebay-database/postgres)"
            );
        })
    }
}

#[cfg(feature = "postgres")]
const IDLE_SESSION_TIMEOUT: Duration = Duration::from_secs(20);

#[cfg(feature = "postgres")]
struct PostgresSession {
    connection: LeaseConnection,
    held: HashSet<LeaseKey>,
}

#[cfg(feature = "postgres")]
impl LeaseSession for PostgresSession {
    fn try_take(&mut self, key: LeaseKey) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move {
            // Postgres counts repeated acquisitions, but the port releases a key in one call.
            if self.held.contains(&key) {
                self.connection.heartbeat().await?;
                return Ok(true);
            }
            let acquired = self.connection.try_take(key.get()).await?;
            if acquired {
                self.held.insert(key);
            }
            Ok(acquired)
        })
    }

    fn free(&mut self, key: LeaseKey) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move {
            let freed = self.connection.free(key.get()).await?;
            self.held.remove(&key);
            Ok(freed)
        })
    }

    fn heartbeat(&mut self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(self.connection.heartbeat().await?) })
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(self.connection.close().await?) })
    }
}
