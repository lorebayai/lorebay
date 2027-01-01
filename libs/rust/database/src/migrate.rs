use std::future::Future;
use std::pin::Pin;
use std::time::Instant;

use anyhow::{Context, Error, Result};
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, DynIden,
    SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use sea_orm_migration::{MigratorTrait, MigratorTraitSelf, async_trait};
use thiserror::Error;
use tracing::info;

use crate::protected_tables;

/// Postgres transaction-scoped advisory key shared by schema migration callers.
pub const MIGRATION_LOCK: i64 = 0x6c6f7265626179;

/// A migration set that preserves typed startup refusals in the caller's transaction.
#[async_trait::async_trait]
pub trait MigrationSet: Send + Sync {
    fn history_table(&self) -> DynIden;

    /// Tables a later migration set must not drop, change columns on, or reference with foreign keys.
    fn protected_tables(&self) -> &'static [&'static str] {
        &[]
    }

    async fn apply(&self, transaction: &DatabaseTransaction) -> Result<()>;
}

/// A migration failure or a host's forbidden change to protected tables.
#[derive(Debug, Error)]
pub enum MigrateError {
    #[error("host migration changes OSS table {table}")]
    ChangesOssTable { table: String },
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
    #[error("host table {table} has a foreign key into OSS table {oss_table}")]
    ForeignKeyIntoOssTable { table: String, oss_table: String },
}

#[async_trait::async_trait]
impl<M: MigratorTraitSelf> MigrationSet for M {
    fn history_table(&self) -> DynIden {
        self.migration_table_name()
    }

    async fn apply(&self, transaction: &DatabaseTransaction) -> Result<()> {
        self.up(transaction, None).await?;
        Ok(())
    }
}

/// A host's migrator and history identity; the default registers no host set.
#[derive(Clone, Debug, Default)]
pub struct HostMigrations(Option<HostMigrator>);

impl HostMigrations {
    /// Retains the host migrator's history table and migration implementation.
    pub fn of<M: MigratorTrait + 'static>() -> Self {
        Self(Some(HostMigrator {
            history: M::migration_table_name,
            run: |transaction| Box::pin(M::up(transaction, None)),
        }))
    }
}

/// Applies OSS then host migrations in one locked transaction, awaiting rollback on failure.
pub async fn migrate<O: MigrationSet>(
    database: &DatabaseConnection,
    oss: O,
    host: HostMigrations,
) -> Result<(), MigrateError> {
    let started = Instant::now();
    check_history(&oss, &host)?;
    let transaction = database
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .context("could not begin database migration transaction")?;
    let result: Result<(), MigrateError> = async {
        if database.get_database_backend() == DbBackend::Postgres {
            transaction
                .query_one(
                    Query::select()
                        .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(MIGRATION_LOCK)),
                )
                .await
                .context("could not acquire database_url startup lock")?;
        }
        oss.apply(&transaction).await?;
        if let Some(host) = host.0 {
            apply_host(&transaction, &oss, host).await?;
        }
        Ok(())
    }
    .await;
    if let Err(error) = result {
        let error = match error {
            MigrateError::Failed(error) => match error.downcast_ref::<DbErr>() {
                Some(DbErr::Custom(message)) => MigrateError::Failed(Error::msg(message.clone())),
                _ => MigrateError::Failed(error),
            },
            error => error,
        };
        // SQLx queues rollback on drop, so startup failure must await it before process exit.
        transaction.rollback().await.with_context(|| {
            format!("could not roll back database after startup failure: {error:#}")
        })?;
        return Err(error);
    }
    transaction
        .commit()
        .await
        .context("could not commit database migrations")?;
    let backend = match database.get_database_backend() {
        DbBackend::Postgres => "postgres",
        DbBackend::Sqlite => "sqlite",
        _ => "unknown",
    };
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    info!(duration_ms, backend, "migrations finished");
    Ok(())
}

type MigrationRun = for<'a> fn(
    &'a DatabaseTransaction,
) -> Pin<Box<dyn Future<Output = Result<(), DbErr>> + Send + 'a>>;

#[derive(Clone, Debug)]
struct HostMigrator {
    history: fn() -> DynIden,
    run: MigrationRun,
}

async fn apply_host(
    transaction: &DatabaseTransaction,
    oss: &impl MigrationSet,
    host: HostMigrator,
) -> Result<(), MigrateError> {
    let tables = oss.protected_tables();
    let guards = protected_tables::install_guards(transaction, tables).await?;
    let before = protected_tables::snapshot(transaction, tables, &guards).await?;
    if let Err(error) = (host.run)(transaction).await {
        return Err(protected_tables::host_error(transaction, error, &before, &guards).await);
    }
    let histories = [
        oss.history_table().to_string(),
        (host.history)().to_string(),
    ];
    protected_tables::check(transaction, before, tables, &histories, &guards).await?;
    protected_tables::remove_guards(transaction, &guards).await?;
    Ok(())
}

fn check_history(oss: &impl MigrationSet, host: &HostMigrations) -> Result<(), MigrateError> {
    if let Some(host) = &host.0 {
        let history = (host.history)().to_string();
        if history == oss.history_table().to_string()
            || history == "seaql_migrations"
            || history == "space_migration"
            || history.starts_with("lorebay_")
        {
            return Err(Error::msg(format!(
                "Host migration history {history} must use the host's own prefix"
            ))
            .into());
        }
    }
    Ok(())
}
