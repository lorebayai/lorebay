use std::collections::HashSet;
use std::time::Duration;

use lorebay_types::Secret;
use sea_orm::{DbErr, RuntimeErr};
use sqlx::Connection;
use sqlx::postgres::{PgConnectOptions, PgConnection};
use tracing::Dispatch;
use tracing::instrument::WithSubscriber;

/// The advisory lock class every job lease takes; the one-key form is the migration lock's.
pub const LEASE_CLASS: i32 = 0x6a6f_6273;

/// One Postgres session outside the pool that holds every job lease of its process.
// SeaORM has no handle on one session outside a pool, and advisory locks live on their session.
pub struct LeaseConnection {
    connection: PgConnection,
}

impl LeaseConnection {
    /// Opens a read-only session that Postgres ends after the configured idle time.
    pub async fn open(url: &Secret<String>, idle_session_timeout: Duration) -> Result<Self, DbErr> {
        let url = url.expose();
        if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
            return Err(DbErr::Conn(RuntimeErr::Internal(
                "job leases require a Postgres database URL".into(),
            )));
        }
        // SQLx can log unrecognized connection parameters while parsing the URL.
        let mut connection = async {
            let options = url.parse::<PgConnectOptions>()?;
            PgConnection::connect_with(&options.application_name("lorebay-job-leases")).await
        }
        .with_subscriber(Dispatch::none())
        .await
        .map_err(connection_error)?;

        sqlx::query("SELECT set_config('idle_session_timeout', $1, false)")
            .bind(format!("{}ms", idle_session_timeout.as_millis()))
            .execute(&mut connection)
            .await
            .map_err(connection_error)?;
        sqlx::query("SELECT set_config('default_transaction_read_only', 'on', false)")
            .execute(&mut connection)
            .await
            .map_err(connection_error)?;
        Ok(Self { connection })
    }

    /// Tries each distinct key in one statement and returns the successful keys.
    /// An empty batch still checks the session.
    pub async fn try_take(&mut self, keys: &[i32]) -> Result<Vec<i32>, DbErr> {
        let mut seen = HashSet::with_capacity(keys.len());
        let keys: Vec<i32> = keys
            .iter()
            .copied()
            .filter(|&key| seen.insert(key))
            .collect();
        let answers = sqlx::query_as::<_, (i32, bool)>(
            "SELECT t.k, pg_try_advisory_lock($2, t.k) FROM unnest($1::int4[]) AS t(k)",
        )
        .bind(keys)
        .bind(LEASE_CLASS)
        .fetch_all(&mut self.connection)
        .await
        .map_err(connection_error)?;
        Ok(answers
            .into_iter()
            .filter_map(|(key, taken)| taken.then_some(key))
            .collect())
    }

    /// Frees the lease, or returns false if this session did not hold it.
    pub async fn free(&mut self, key: i32) -> Result<bool, DbErr> {
        sqlx::query_scalar("SELECT pg_advisory_unlock($1, $2)")
            .bind(LEASE_CLASS)
            .bind(key)
            .fetch_one(&mut self.connection)
            .await
            .map_err(connection_error)
    }

    /// Keeps the session alive and reports a connection failure.
    pub async fn heartbeat(&mut self) -> Result<(), DbErr> {
        sqlx::query("SELECT 1")
            .execute(&mut self.connection)
            .await
            .map(drop)
            .map_err(connection_error)
    }

    /// Frees every lease the session holds before closing the session.
    pub async fn close(mut self) -> Result<(), DbErr> {
        // Unlocking explicitly lets another holder acquire the keys before the backend exits.
        let unlocked = sqlx::query("SELECT pg_advisory_unlock_all()")
            .execute(&mut self.connection)
            .await
            .map(drop)
            .map_err(connection_error);
        let closed = self.connection.close().await.map_err(connection_error);
        unlocked.and(closed)
    }
}

fn connection_error(error: sqlx::Error) -> DbErr {
    DbErr::Conn(RuntimeErr::SqlxError(error.into()))
}
