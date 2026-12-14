#![expect(
    clippy::print_stdout,
    reason = "the generator reads the selected table list"
)]

use std::env::args;

use anyhow::{Context, Result};
use lorebay_database::{HostMigrations, MIGRATION_LOCK, MigrationSet, migrate};
use lorebay_server::OssMigrator;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Order, Query, SelectStatement};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DatabaseTransaction, DbBackend,
    DynIden, Statement, TransactionTrait,
};
use sea_orm_migration::async_trait;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let arguments: Vec<_> = args().skip(1).collect();
    let [url, mode, rest @ ..] = arguments.as_slice() else {
        anyhow::bail!(
            "Expected <database-url> <--clean | --require-empty | --tables <table-list>>"
        );
    };
    anyhow::ensure!(
        url.starts_with("postgres://") || url.starts_with("postgresql://"),
        "Entity generation requires a Postgres database URL"
    );
    let mut options = ConnectOptions::new(url);
    options
        .max_connections(1)
        .sqlx_logging(false)
        .set_schema_search_path("public");
    let database = Database::connect(options)
        .await
        .context("Could not open entity database")?;
    let result = match (mode.as_str(), rest) {
        ("--require-empty", []) => migrate(&database, EmptySchema, HostMigrations::default())
            .await
            .map_err(anyhow::Error::from),
        ("--clean", []) => clean(&database).await,
        ("--tables", [tables]) => print_tables(&database, tables).await,
        _ => anyhow::bail!("Expected --clean, --require-empty or --tables <table-list>"),
    };
    database.close().await?;
    result
}

struct EmptySchema;

#[async_trait::async_trait]
impl MigrationSet for EmptySchema {
    fn history_table(&self) -> DynIden {
        OssMigrator.history_table()
    }

    async fn apply(&self, database: &DatabaseTransaction) -> Result<()> {
        anyhow::ensure!(
            database.query_all(&table_query()).await?.is_empty(),
            "Entity generation requires an empty public schema; use a disposable database"
        );
        OssMigrator.apply(database).await
    }
}

fn table_query() -> SelectStatement {
    Query::select()
        .column(Alias::new("table_name"))
        .from((Alias::new("information_schema"), Alias::new("tables")))
        .and_where(Expr::col(Alias::new("table_schema")).eq("public"))
        .order_by(Alias::new("table_name"), Order::Asc)
        .to_owned()
}

async fn print_tables(database: &DatabaseConnection, tables: &str) -> Result<()> {
    let mut query = table_query();
    query.and_where(Expr::col(Alias::new("table_name")).is_in(tables.split(',')));
    let names = database
        .query_all(&query)
        .await?
        .into_iter()
        .map(|row| row.try_get::<String>("", "table_name"))
        .collect::<Result<Vec<_>, _>>()?;
    for table in tables.split(',') {
        anyhow::ensure!(
            names.iter().any(|name| name == table),
            "Entity table does not exist: {table}"
        );
    }
    println!("{}", names.join(","));
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no DROP/CREATE SCHEMA builder; this tool owns a disposable public schema"
)]
async fn clean(database: &DatabaseConnection) -> Result<()> {
    let transaction = database.begin().await?;
    transaction
        .query_one(
            Query::select()
                .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(MIGRATION_LOCK)),
        )
        .await?;
    for sql in ["DROP SCHEMA public CASCADE", "CREATE SCHEMA public"] {
        transaction
            .execute_raw(Statement::from_string(DbBackend::Postgres, sql))
            .await?;
    }
    transaction.commit().await?;
    Ok(())
}
