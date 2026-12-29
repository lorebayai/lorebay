use std::error::Error;
#[cfg(feature = "sqlite")]
use std::io;
use std::iter::successors;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use opentelemetry::global;
#[cfg(any(feature = "postgres", feature = "sqlite"))]
use sea_orm::RuntimeErr;
#[cfg(feature = "postgres")]
use sea_orm::SqlxPostgresError;
#[cfg(feature = "sqlite")]
use sea_orm::SqlxSqliteError;
use sea_orm::sea_query::{Alias, Expr, Func, Query};
use sea_orm::{
    AccessMode, ConnAcquireErr, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbErr,
    IsolationLevel, SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use sqlx::Error as SqlxError;
use sqlx::error::DatabaseError as DriverError;
#[cfg(feature = "sqlite")]
use sqlx::sqlite::SqliteSynchronous;
use thiserror::Error;
#[cfg(feature = "sqlite")]
use tokio::sync::OnceCell;
use tokio::time::{Instant as TokioInstant, timeout_at};
use tracing::warn;

#[cfg(feature = "sqlite")]
use crate::options::SqliteWriteDeadline;
use crate::{Backend, DatabaseError, DatabaseOptions};

/// The source marker for a database pool wait or write deadline.
#[derive(Clone, Copy, Debug, Error)]
#[error("the database operation timed out")]
pub struct DatabaseTimeout;

/// The runtime pool and the entry point for bounded writes.
#[derive(Clone, Debug)]
pub struct Database {
    connection: DatabaseConnection,
    backend: Backend,
    write_time: Duration,
    #[cfg(feature = "sqlite")]
    sqlite_deadline: SqliteWriteDeadline,
    #[cfg(feature = "sqlite")]
    durable_sqlite: Option<Arc<DurableSqlite>>,
}

#[cfg(feature = "sqlite")]
#[derive(Debug)]
struct DurableSqlite {
    options: DatabaseOptions,
    pool: OnceCell<Database>,
}

/// A bounded write failure with its operation or database cause in the error chain.
/// Implements `Error` when `E: Error + 'static`.
#[derive(Debug, Error)]
pub enum WriteError<E> {
    // The DbErr tag identifies connection failures that its own source may not identify.
    #[error("{0}")]
    Database(#[from] DbErr),
    #[error("the write failed")]
    Operation(#[source] E),
    #[error("the write ran past its bound")]
    Timeout(#[source] DatabaseTimeout),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommitTimeout {
    Disabled,
    Retained,
}

impl Database {
    /// Opens the runtime pool when the selected backend's feature is enabled.
    pub async fn connect(options: &DatabaseOptions) -> Result<Self, DatabaseError> {
        let database = Self::connect_runtime(
            options,
            #[cfg(feature = "sqlite")]
            SqliteSynchronous::Normal,
        )
        .await?;
        #[cfg(feature = "sqlite")]
        let database = if options.backend() == Backend::Sqlite && !options.is_transient()? {
            Self {
                durable_sqlite: Some(Arc::new(DurableSqlite {
                    options: options.clone(),
                    pool: OnceCell::new(),
                })),
                ..database
            }
        } else {
            database
        };
        Ok(database)
    }

    /// Selects the write pool for commits that must reach disk before publishing to another store.
    /// File-backed SQLite uses a separate, lazily opened pool with a WAL sync at each commit.
    pub async fn durable(&self) -> Result<&Self, DatabaseError> {
        #[cfg(feature = "sqlite")]
        if let Some(durable) = &self.durable_sqlite {
            return durable
                .pool
                .get_or_try_init(|| {
                    Self::connect_runtime(&durable.options, SqliteSynchronous::Full)
                })
                .await;
        }
        Ok(self)
    }

    async fn connect_runtime(
        options: &DatabaseOptions,
        #[cfg(feature = "sqlite")] synchronous: SqliteSynchronous,
    ) -> Result<Self, DatabaseError> {
        #[cfg(feature = "sqlite")]
        let sqlite_deadline = SqliteWriteDeadline::default();
        Ok(Self {
            connection: options
                .connect_runtime(
                    #[cfg(feature = "sqlite")]
                    sqlite_deadline.clone(),
                    #[cfg(feature = "sqlite")]
                    synchronous,
                )
                .await?,
            backend: options.backend(),
            write_time: options.write_time(),
            #[cfg(feature = "sqlite")]
            sqlite_deadline,
            #[cfg(feature = "sqlite")]
            durable_sqlite: None,
        })
    }

    /// The pool, with read-only sessions on Postgres.
    pub fn connection(&self) -> &DatabaseConnection {
        &self.connection
    }

    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// The time a write's work may take, `database.write_time`.
    pub fn write_time(&self) -> Duration {
        self.write_time
    }

    /// Bounds `work` by the write time in one transaction, followed by an unbounded commit.
    pub async fn write<T, E>(
        &self,
        work: impl AsyncFnOnce(&DatabaseTransaction) -> Result<T, E>,
    ) -> Result<T, WriteError<E>>
    where
        E: Error + Send + Sync + 'static,
    {
        self.write_transaction(work, CommitTimeout::Disabled).await
    }

    /// Bounds work and keeps the PostgreSQL transaction timeout active until COMMIT.
    pub async fn write_with_transaction_timeout<T, E>(
        &self,
        work: impl AsyncFnOnce(&DatabaseTransaction) -> Result<T, E>,
    ) -> Result<T, WriteError<E>>
    where
        E: Error + Send + Sync + 'static,
    {
        self.write_transaction(work, CommitTimeout::Retained).await
    }

    async fn write_transaction<T, E>(
        &self,
        work: impl AsyncFnOnce(&DatabaseTransaction) -> Result<T, E>,
        commit_timeout: CommitTimeout,
    ) -> Result<T, WriteError<E>>
    where
        E: Error + Send + Sync + 'static,
    {
        let transaction = self
            .begin()
            .await
            .map_err(|error| self.database_failure(error))?;
        let started = Instant::now();
        let deadline = started + self.write_time;
        // Measure the async timeout from Tokio's clock so paused-time advances before a write do not expire it.
        let tokio_deadline = TokioInstant::now() + self.write_time;
        #[cfg(feature = "sqlite")]
        if self.backend == Backend::Sqlite {
            self.sqlite_deadline.set(Some(deadline));
        }

        let bounded_work = async {
            if self.backend == Backend::Postgres {
                let setup = set_postgres_timeout(&transaction, self.write_time).await;
                if Instant::now() >= deadline {
                    return Err(WriteError::Timeout(DatabaseTimeout));
                }
                setup.map_err(|error| self.database_failure(error))?;
            }
            work(&transaction).await.map_err(|error| {
                if is_database_timeout(&error) {
                    WriteError::Timeout(DatabaseTimeout)
                } else {
                    WriteError::Operation(error)
                }
            })
        };
        let outcome = match timeout_at(tokio_deadline, bounded_work).await {
            Ok(Ok(value)) if Instant::now() < deadline => {
                if self.backend == Backend::Sqlite || commit_timeout == CommitTimeout::Disabled {
                    self.prepare_commit(&transaction, deadline, tokio_deadline)
                        .await
                        .map(|()| value)
                } else {
                    Ok(value)
                }
            }
            Ok(Err(error)) => Err(error),
            _ => Err(WriteError::Timeout(DatabaseTimeout)),
        };
        let value = match outcome {
            Ok(value) => value,
            Err(error) => {
                let _ = transaction.rollback().await;
                return Err(error);
            }
        };
        #[cfg(feature = "sqlite")]
        if self.backend == Backend::Sqlite {
            // SQLite must allow commit to finish even after the work deadline.
            self.sqlite_deadline.set(None);
        }
        transaction
            .commit()
            .await
            .map_err(|error| self.database_failure(error))?;
        Ok(value)
    }

    /// Starts a database-bounded write without a client-side timeout.
    pub async fn begin_write(&self) -> Result<DatabaseTransaction, DbErr> {
        let transaction = self.begin().await?;
        if self.backend == Backend::Postgres
            && let Err(error) = set_postgres_timeout(&transaction, self.write_time).await
        {
            let _ = transaction.rollback().await;
            return Err(error);
        }
        #[cfg(feature = "sqlite")]
        if self.backend == Backend::Sqlite {
            self.sqlite_deadline
                .set(Some(Instant::now() + self.write_time));
        }
        Ok(transaction)
    }

    /// Ends database-bounded work with an unbounded commit and no client timeout.
    pub async fn commit_write(&self, transaction: DatabaseTransaction) -> Result<(), DbErr> {
        if let Err(error) = self.prepare_unbounded_commit(&transaction).await {
            let _ = transaction.rollback().await;
            return Err(error);
        }
        #[cfg(feature = "sqlite")]
        if self.backend == Backend::Sqlite {
            self.sqlite_deadline.set(None);
        }
        transaction.commit().await
    }

    async fn prepare_unbounded_commit(
        &self,
        transaction: &DatabaseTransaction,
    ) -> Result<(), DbErr> {
        match self.backend {
            Backend::Postgres => {
                // Deferred triggers run before Postgres disables its transaction timer.
                set_postgres_timeout(transaction, Duration::ZERO).await
            }
            Backend::Sqlite => {
                // A dropped query future can leave its statement running on SQLite's worker.
                transaction
                    .execute(&Query::select().expr(Expr::val(1)).to_owned())
                    .await?;
                #[cfg(feature = "sqlite")]
                if self.sqlite_deadline.expired() {
                    return Err(DbErr::Query(RuntimeErr::SqlxError(
                        SqlxError::Io(io::Error::new(io::ErrorKind::TimedOut, DatabaseTimeout))
                            .into(),
                    )));
                }
                Ok(())
            }
        }
    }

    async fn prepare_commit<E>(
        &self,
        transaction: &DatabaseTransaction,
        deadline: Instant,
        tokio_deadline: TokioInstant,
    ) -> Result<(), WriteError<E>> {
        let prepare = self.prepare_unbounded_commit(transaction);
        match timeout_at(tokio_deadline, prepare).await {
            Ok(Ok(())) if Instant::now() < deadline => Ok(()),
            Ok(Err(error)) => Err(self.database_failure(error)),
            _ => Err(WriteError::Timeout(DatabaseTimeout)),
        }
    }

    async fn begin(&self) -> Result<DatabaseTransaction, DbErr> {
        let timer = Arc::new(WriteTimer::new(self.write_time / 2));
        let observer = Arc::clone(&timer);
        // SeaORM has no hook for a transaction's end, but drops this callback with the transaction.
        let mut connection = self.connection.clone();
        connection.set_metric_callback(move |_| _ = &observer);
        let transaction = match self.backend {
            Backend::Postgres => {
                connection
                    .begin_with_config(
                        Some(IsolationLevel::ReadCommitted),
                        Some(AccessMode::ReadWrite),
                    )
                    .await
            }
            Backend::Sqlite => {
                connection
                    .begin_with_options(TransactionOptions {
                        sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                        ..Default::default()
                    })
                    .await
            }
        }?;
        timer.opened.get_or_init(Instant::now);
        Ok(transaction)
    }

    fn database_failure<E>(&self, error: DbErr) -> WriteError<E> {
        if is_database_timeout(&error) {
            WriteError::Timeout(DatabaseTimeout)
        } else {
            WriteError::Database(error)
        }
    }
}

/// Recognizes unavailable connections and transient backend failures through error sources.
pub fn is_database_timeout(error: &(dyn Error + 'static)) -> bool {
    successors(Some(error), |&error| error.source()).any(|error| {
        error.is::<DatabaseTimeout>()
            || is_runtime_timeout(error)
            || driver_error(error).is_some_and(is_write_timeout)
    })
}

#[cfg(feature = "postgres")]
const POSTGRES_TRANSACTION_TIMEOUT: &str = "25P04";
#[cfg(feature = "sqlite")]
const SQLITE_BUSY: i32 = 5;
#[cfg(feature = "sqlite")]
const SQLITE_INTERRUPT: i32 = 9;
#[cfg(feature = "sqlite")]
const SQLITE_PRIMARY_CODE_MASK: i32 = 0xff;

struct WriteTimer {
    asked: Instant,
    opened: OnceLock<Instant>,
    slow_after: Duration,
}

impl WriteTimer {
    fn new(slow_after: Duration) -> Self {
        Self {
            asked: Instant::now(),
            opened: OnceLock::new(),
            slow_after,
        }
    }
}

impl Drop for WriteTimer {
    fn drop(&mut self) {
        let (begin, open, slow) = match self.opened.get() {
            Some(opened) => {
                let open = opened.elapsed();
                (opened.duration_since(self.asked), open, open)
            }
            None => {
                let waited = self.asked.elapsed();
                (waited, Duration::ZERO, waited)
            }
        };
        if slow > self.slow_after {
            global::meter("lorebay-database")
                .u64_counter("database.write_transactions.slow")
                .build()
                .add(1, &[]);
            warn!(
                open_ms = millis(open),
                begin_ms = millis(begin),
                "slow write transaction"
            );
        }
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

async fn set_postgres_timeout(
    transaction: &DatabaseTransaction,
    timeout: Duration,
) -> Result<(), DbErr> {
    let timeout = format!("{}ms", timeout.as_millis());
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

fn is_runtime_timeout(error: &(dyn Error + 'static)) -> bool {
    let sqlx = error.downcast_ref::<SqlxError>();
    #[cfg(any(feature = "postgres", feature = "sqlite"))]
    let sqlx = sqlx.or_else(|| sqlx_runtime_error(error));
    matches!(
        error.downcast_ref::<DbErr>(),
        Some(DbErr::ConnectionAcquire(
            ConnAcquireErr::Timeout | ConnAcquireErr::ConnectionClosed
        ))
    ) || matches!(
        error.downcast_ref::<ConnAcquireErr>(),
        Some(ConnAcquireErr::Timeout | ConnAcquireErr::ConnectionClosed)
    ) || matches!(
        sqlx,
        Some(SqlxError::PoolTimedOut | SqlxError::PoolClosed | SqlxError::Io(_))
    )
}

#[cfg(any(feature = "postgres", feature = "sqlite"))]
fn is_write_timeout(error: &dyn DriverError) -> bool {
    #[cfg(feature = "postgres")]
    if let Some(error) = error.try_downcast_ref::<SqlxPostgresError>() {
        return error.code() == POSTGRES_TRANSACTION_TIMEOUT
            || ["57014", "55P03", "40P01", "57P01", "57P02", "57P03"].contains(&error.code())
            || error.code().starts_with("08");
    }
    #[cfg(feature = "sqlite")]
    if let Some(error) = error.try_downcast_ref::<SqlxSqliteError>() {
        return error.code().is_some_and(|code| {
            code.parse::<i32>().is_ok_and(|code| {
                matches!(
                    code & SQLITE_PRIMARY_CODE_MASK,
                    SQLITE_BUSY | SQLITE_INTERRUPT
                )
            })
        });
    }
    false
}

#[cfg(not(any(feature = "postgres", feature = "sqlite")))]
fn is_write_timeout(_error: &dyn DriverError) -> bool {
    false
}

fn driver_error<'a>(error: &'a (dyn Error + 'static)) -> Option<&'a dyn DriverError> {
    #[cfg(feature = "postgres")]
    if let Some(error) = error.downcast_ref::<SqlxPostgresError>() {
        return Some(error);
    }
    #[cfg(feature = "sqlite")]
    if let Some(error) = error.downcast_ref::<SqlxSqliteError>() {
        return Some(error);
    }

    let sqlx = error.downcast_ref::<SqlxError>();
    #[cfg(any(feature = "postgres", feature = "sqlite"))]
    let sqlx = sqlx.or_else(|| sqlx_runtime_error(error));
    sqlx.and_then(SqlxError::as_database_error)
}

#[cfg(any(feature = "postgres", feature = "sqlite"))]
fn sqlx_runtime_error<'a>(error: &'a (dyn Error + 'static)) -> Option<&'a SqlxError> {
    error
        .downcast_ref::<DbErr>()
        .and_then(|error| match error {
            DbErr::Conn(error) | DbErr::Exec(error) | DbErr::Query(error) => Some(error),
            _ => None,
        })
        .or_else(|| error.downcast_ref::<RuntimeErr>())
        .and_then(|error| match error {
            RuntimeErr::SqlxError(error) => Some(error.as_ref()),
            _ => None,
        })
}
