use std::error::Error;
use std::iter::successors;
use std::time::{Duration, Instant};

use opentelemetry::global;
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{
    AccessMode, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbErr, IsolationLevel,
    RuntimeErr, SqliteTransactionMode, SqlxPostgresError, SqlxSqliteError, TransactionOptions,
    TransactionTrait,
};
use sqlx::Error as SqlxError;
use sqlx::error::DatabaseError as DriverError;
use thiserror::Error;
use tracing::warn;

use crate::{Backend, DatabaseError, DatabaseOptions};

/// Postgres transaction deadline and SQLite write-lock wait limit.
pub const WRITE_BOUND: Duration = Duration::from_secs(1);
/// Threshold for recording a slow write transaction.
pub const SLOW_WRITE: Duration = Duration::from_millis(500);

/// The runtime pool and the entry point for bounded writes.
#[derive(Clone, Debug)]
pub struct Database {
    connection: DatabaseConnection,
    backend: Backend,
}

#[derive(Debug, Error)]
pub enum WriteError<E> {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("the write failed")]
    Operation(E),
    #[error("the write ran past its bound")]
    Timeout,
}

impl Database {
    /// Opens the runtime pool.
    pub async fn connect(options: &DatabaseOptions) -> Result<Self, DatabaseError> {
        Ok(Self {
            connection: options.connect_runtime().await?,
            backend: options.backend(),
        })
    }

    /// The pool, with read-only sessions on Postgres.
    pub fn connection(&self) -> &DatabaseConnection {
        &self.connection
    }

    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// Runs `work` in one write transaction bounded by `WRITE_BOUND`, then commits.
    pub async fn write<T, E>(
        &self,
        work: impl AsyncFnOnce(&DatabaseTransaction) -> Result<T, E>,
    ) -> Result<T, WriteError<E>>
    where
        E: Error + Send + Sync + 'static,
    {
        let transaction = self
            .begin()
            .await
            .map_err(|error| self.database_failure(error))?;
        let _timer = WriteTimer(Instant::now());
        if self.backend == Backend::Postgres {
            set_postgres_bound(&transaction)
                .await
                .map_err(|error| self.database_failure(error))?;
        }

        let value = match work(&transaction).await {
            Ok(value) => value,
            Err(error) => {
                let _ = transaction.rollback().await;
                return Err(if is_timeout(self.backend, &error) {
                    WriteError::Timeout
                } else {
                    WriteError::Operation(error)
                });
            }
        };
        transaction
            .commit()
            .await
            .map_err(|error| self.database_failure(error))?;
        Ok(value)
    }

    async fn begin(&self) -> Result<DatabaseTransaction, DbErr> {
        match self.backend {
            Backend::Postgres => {
                self.connection
                    .begin_with_config(
                        Some(IsolationLevel::ReadCommitted),
                        Some(AccessMode::ReadWrite),
                    )
                    .await
            }
            Backend::Sqlite => {
                self.connection
                    .begin_with_options(TransactionOptions {
                        sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                        ..Default::default()
                    })
                    .await
            }
        }
    }

    fn database_failure<E>(&self, error: DbErr) -> WriteError<E> {
        if is_timeout(self.backend, &error) {
            WriteError::Timeout
        } else {
            WriteError::Database(error)
        }
    }
}

const POSTGRES_TRANSACTION_TIMEOUT: &str = "25P04";
const SQLITE_BUSY: i32 = 5;
const SQLITE_PRIMARY_CODE_MASK: i32 = 0xff;

struct WriteTimer(Instant);

impl Drop for WriteTimer {
    fn drop(&mut self) {
        let elapsed = self.0.elapsed();
        if elapsed > SLOW_WRITE {
            global::meter("lorebay-database")
                .u64_counter("database.write_transactions.slow")
                .build()
                .add(1, &[]);
            warn!(
                open_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
                "write transaction open past 500 ms"
            );
        }
    }
}

async fn set_postgres_bound(transaction: &DatabaseTransaction) -> Result<(), DbErr> {
    let timeout = format!("{}ms", WRITE_BOUND.as_millis());
    let set_config = Func::cust(Alias::new("set_config")).args([
        "transaction_timeout".into(),
        timeout.into(),
        true.into(),
    ]);
    transaction
        .execute(&Query::select().expr(set_config).to_owned())
        .await?;
    Ok(())
}

fn is_timeout(backend: Backend, error: &(dyn Error + 'static)) -> bool {
    successors(Some(error), |&error| error.source())
        .filter_map(driver_error)
        .filter_map(DriverError::code)
        .any(|code| match backend {
            Backend::Postgres => code == POSTGRES_TRANSACTION_TIMEOUT,
            Backend::Sqlite => code
                .parse::<i32>()
                .is_ok_and(|code| code & SQLITE_PRIMARY_CODE_MASK == SQLITE_BUSY),
        })
}

fn driver_error<'a>(error: &'a (dyn Error + 'static)) -> Option<&'a dyn DriverError> {
    let runtime = error
        .downcast_ref::<DbErr>()
        .and_then(|error| match error {
            DbErr::Conn(error) | DbErr::Exec(error) | DbErr::Query(error) => Some(error),
            _ => None,
        })
        .or_else(|| error.downcast_ref::<RuntimeErr>());
    let sqlx = runtime
        .and_then(|error| match error {
            RuntimeErr::SqlxError(error) => Some(error.as_ref()),
            _ => None,
        })
        .or_else(|| error.downcast_ref::<SqlxError>());
    sqlx.and_then(SqlxError::as_database_error)
        .or_else(|| {
            error
                .downcast_ref::<SqlxPostgresError>()
                .map(|error| error as _)
        })
        .or_else(|| {
            error
                .downcast_ref::<SqlxSqliteError>()
                .map(|error| error as _)
        })
}
