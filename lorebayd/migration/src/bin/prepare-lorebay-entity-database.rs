use std::env::args;

use anyhow::Result;
use lorebay_lib_migration::{
    Migrator as LibraryMigrator, check_entity_schema, connect_entity_database,
    require_empty_entity_database,
};
use lorebayd_migration::Migrator as ProductMigrator;
use sea_orm_migration::sea_orm::sea_query::{Alias, Func, Query};
use sea_orm_migration::{
    MigratorTrait,
    sea_orm::{
        ConnectionTrait, DbBackend, SqliteTransactionMode, TransactionOptions, TransactionTrait,
    },
};

const MIGRATION_LOCK: i64 = 0x6c6f7265626179;

#[tokio::main]
async fn main() -> Result<()> {
    let mut arguments = args().skip(1);
    let url = arguments
        .next()
        .ok_or_else(|| anyhow::anyhow!("Expected database URL"))?;
    let mode = arguments.next();
    anyhow::ensure!(
        arguments.next().is_none()
            && matches!(mode.as_deref(), None | Some("--clean" | "--require-empty")),
        "Expected <database-url> [--clean | --require-empty]"
    );
    let database = connect_entity_database(&url).await?;
    let transaction = database
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await?;
    if transaction.get_database_backend() == DbBackend::Postgres {
        lock_startup(&transaction).await?;
    }
    if mode.as_deref() == Some("--require-empty") {
        require_empty_entity_database(&transaction).await?;
    }
    if mode.as_deref() == Some("--clean") {
        ProductMigrator::down(&transaction, None).await?;
        ProductMigrator::uninstall(&transaction).await?;
        LibraryMigrator::down(&transaction, None).await?;
        LibraryMigrator::uninstall(&transaction).await?;
    } else {
        ProductMigrator::up_in_transaction(&transaction).await?;
        check_entity_schema(&transaction, None).await?;
    }
    transaction.commit().await?;
    database.close().await?;
    Ok(())
}

async fn lock_startup(database: &impl ConnectionTrait) -> Result<()> {
    database
        .query_one(
            Query::select()
                .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(MIGRATION_LOCK)),
        )
        .await?;
    Ok(())
}
