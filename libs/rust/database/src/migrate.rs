use anyhow::{Context, Result};
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, SqliteTransactionMode,
    TransactionOptions, TransactionTrait,
};

/// Postgres transaction-scoped advisory key shared by schema migration callers.
pub const MIGRATION_LOCK: i64 = 0x6c6f7265626179;

/// Uses SQLite's immediate transaction or Postgres's advisory lock and awaits rollback on failure.
pub async fn migrate_database(
    database: &DatabaseConnection,
    migrate: impl AsyncFnOnce(&DatabaseTransaction) -> Result<()>,
) -> Result<()> {
    let transaction = database
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .context("could not begin database migration transaction")?;
    let result = async {
        if database.get_database_backend() == DbBackend::Postgres {
            transaction
                .query_one(
                    Query::select()
                        .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(MIGRATION_LOCK)),
                )
                .await
                .context("could not acquire database_url startup lock")?;
        }
        migrate(&transaction).await
    }
    .await;
    if let Err(error) = result {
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
