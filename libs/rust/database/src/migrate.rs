use std::future::Future;
use std::pin::Pin;

use anyhow::{Context, Error, Result};
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, DynIden,
    SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use sea_orm_migration::{MigratorTrait, MigratorTraitSelf, async_trait};

/// Postgres transaction-scoped advisory key shared by schema migration callers.
pub const MIGRATION_LOCK: i64 = 0x6c6f7265626179;

/// A migration set that preserves typed startup refusals in the caller's transaction.
#[async_trait::async_trait]
pub trait MigrationSet: Send + Sync {
    fn history_table(&self) -> DynIden;

    async fn apply(&self, transaction: &DatabaseTransaction) -> Result<()>;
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
) -> Result<()> {
    if let Some(host) = &host.0 {
        let history = (host.history)().to_string();
        anyhow::ensure!(
            history != oss.history_table().to_string()
                && history != "seaql_migrations"
                && history != "space_migration"
                && !history.starts_with("lorebay_"),
            "Host migration history {history} must use the host's own prefix"
        );
    }
    let transaction = database
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .context("could not begin database migration transaction")?;
    let result: Result<()> = async {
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
            (host.run)(&transaction).await?;
        }
        Ok(())
    }
    .await;
    if let Err(error) = result {
        let error = match error.downcast_ref::<DbErr>() {
            Some(DbErr::Custom(message)) => Error::msg(message.clone()),
            _ => error,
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
        .context("could not commit database migrations")
}

type MigrationRun = for<'a> fn(
    &'a DatabaseTransaction,
) -> Pin<Box<dyn Future<Output = Result<(), DbErr>> + Send + 'a>>;

#[derive(Clone, Debug)]
struct HostMigrator {
    history: fn() -> DynIden,
    run: MigrationRun,
}
