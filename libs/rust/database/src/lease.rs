#[cfg(feature = "postgres")]
use std::collections::HashSet;
#[cfg(not(feature = "postgres"))]
use std::convert::Infallible;
use std::time::Duration;

use lorebay_types::Secret;
use sea_orm::{DbErr, RuntimeErr};
#[cfg(feature = "postgres")]
use sqlx::Connection;
#[cfg(feature = "postgres")]
use sqlx::postgres::{PgConnectOptions, PgConnection};
#[cfg(feature = "postgres")]
use tracing::Dispatch;
#[cfg(feature = "postgres")]
use tracing::instrument::WithSubscriber;

/// The advisory lock class of the library's job leases; a Host's job leases take its own class.
/// The one-key form is the migration lock's.
pub const LEASE_CLASS: i32 = 0x6a6f_6273;

/// One Postgres session outside the pool that holds every job lease of its process.
/// After a failed or cancelled call, close or drop the session to release its locks.
// SeaORM has no handle on one session outside a pool, and advisory locks live on their session.
pub struct LeaseConnection {
    #[cfg(feature = "postgres")]
    connection: PgConnection,
    #[cfg(feature = "postgres")]
    held: Option<HashSet<(i32, i32)>>,
    #[cfg(not(feature = "postgres"))]
    unavailable: Infallible,
}

#[cfg(feature = "postgres")]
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

        sqlx::query("SELECT set_config('default_transaction_read_only', 'on', false)")
            .execute(&mut connection)
            .await
            .map_err(connection_error)?;
        let idle_millis = if idle_session_timeout.is_zero() {
            0
        } else {
            idle_session_timeout.as_millis().max(1)
        };
        sqlx::query("SELECT set_config('idle_session_timeout', $1, false)")
            .bind(format!("{idle_millis}ms"))
            .execute(&mut connection)
            .await
            .map_err(connection_error)?;
        Ok(Self {
            connection,
            held: Some(HashSet::new()),
        })
    }

    /// Returns each distinct requested `(class, key)` lease the session holds.
    /// An empty batch still checks the session.
    pub async fn try_take(&mut self, keys: &[(i32, i32)]) -> Result<Vec<(i32, i32)>, DbErr> {
        self.call(async |connection, held| {
            let mut seen = HashSet::with_capacity(keys.len());
            let requested: Vec<(i32, i32)> = keys
                .iter()
                .copied()
                .filter(|&key| seen.insert(key))
                .collect();
            // Postgres counts repeated acquisitions, but each lease must be released by a single free.
            let (classes, missing): (Vec<i32>, Vec<i32>) = requested
                .iter()
                .copied()
                .filter(|key| !held.contains(key))
                .unzip();
            let answers = sqlx::query_as::<_, (i32, i32, bool)>(
                "SELECT t.c, t.k, pg_try_advisory_lock(t.c, t.k) \
                 FROM unnest($1::int4[], $2::int4[]) AS t(c, k)",
            )
            .bind(classes)
            .bind(missing)
            .fetch_all(connection)
            .await?;
            held.extend(
                answers
                    .into_iter()
                    .filter_map(|(class, key, taken)| taken.then_some((class, key))),
            );
            Ok(requested
                .into_iter()
                .filter(|key| held.contains(key))
                .collect())
        })
        .await
    }

    /// Frees the lease, or returns false if this session did not hold it.
    pub async fn free(&mut self, class: i32, key: i32) -> Result<bool, DbErr> {
        self.call(async |connection, held| {
            let freed = sqlx::query_scalar("SELECT pg_advisory_unlock($1, $2)")
                .bind(class)
                .bind(key)
                .fetch_one(connection)
                .await?;
            held.remove(&(class, key));
            Ok(freed)
        })
        .await
    }

    /// Keeps the session alive and reports a connection failure.
    pub async fn heartbeat(&mut self) -> Result<(), DbErr> {
        self.call(async |connection, _| sqlx::query("SELECT 1").execute(connection).await.map(drop))
            .await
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

    async fn call<T>(
        &mut self,
        operation: impl AsyncFnOnce(
            &mut PgConnection,
            &mut HashSet<(i32, i32)>,
        ) -> Result<T, sqlx::Error>,
    ) -> Result<T, DbErr> {
        // An interrupted query leaves ownership uncertain. Keep its locks until the owner closes or drops the session.
        let mut held = self.held.take().ok_or_else(|| {
            DbErr::Conn(RuntimeErr::Internal(
                "job lease ownership is unknown".into(),
            ))
        })?;
        let answer = operation(&mut self.connection, &mut held)
            .await
            .map_err(connection_error)?;
        self.held = Some(held);
        Ok(answer)
    }
}

#[cfg(feature = "postgres")]
fn connection_error(error: sqlx::Error) -> DbErr {
    DbErr::Conn(RuntimeErr::SqlxError(error.into()))
}

#[cfg(not(feature = "postgres"))]
impl LeaseConnection {
    /// Returns a connection error until the Host enables the Postgres backend.
    pub async fn open(
        _url: &Secret<String>,
        _idle_session_timeout: Duration,
    ) -> Result<Self, DbErr> {
        Err(DbErr::Conn(RuntimeErr::Internal(
            "Postgres job leases require the lorebay-database/postgres feature".into(),
        )))
    }

    pub async fn try_take(&mut self, _keys: &[(i32, i32)]) -> Result<Vec<(i32, i32)>, DbErr> {
        match self.unavailable {}
    }

    pub async fn free(&mut self, _class: i32, _key: i32) -> Result<bool, DbErr> {
        match self.unavailable {}
    }

    pub async fn heartbeat(&mut self) -> Result<(), DbErr> {
        match self.unavailable {}
    }

    pub async fn close(self) -> Result<(), DbErr> {
        match self.unavailable {}
    }
}
