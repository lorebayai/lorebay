use anyhow::{Context, Result};
use sea_orm_migration::sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm_migration::sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection};

/// Opens a disposable database URL with one connection and the public Postgres schema.
pub async fn connect_entity_database(url: &str) -> Result<DatabaseConnection> {
    anyhow::ensure!(
        url.starts_with("postgres://") || url.starts_with("postgresql://"),
        "Entity generation requires a Postgres database URL"
    );
    let mut options = ConnectOptions::new(url);
    options
        .max_connections(1)
        .sqlx_logging(false)
        .set_schema_search_path("public");
    Database::connect(options)
        .await
        .context("Could not open entity database")
}

/// Refuses a nonempty database before a generation script takes ownership of its schema.
pub async fn require_empty_entity_database<C: ConnectionTrait>(database: &C) -> Result<()> {
    let rows = database
        .query_all(
            Query::select()
                .column(Alias::new("table_name"))
                .from((Alias::new("information_schema"), Alias::new("tables")))
                .and_where(Expr::col(Alias::new("table_schema")).eq("public")),
        )
        .await?;
    anyhow::ensure!(
        rows.is_empty(),
        "Entity generation requires an empty public schema; use a disposable database"
    );
    Ok(())
}

/// Checks every application column and, when supplied, every table's namespace.
pub async fn check_entity_schema<C: ConnectionTrait>(
    database: &C,
    prefix: Option<&str>,
) -> Result<()> {
    if let Some(prefix) = prefix {
        check_entity_tables(database, prefix).await?;
    }
    let rows = database
        .query_all(
            Query::select()
                .columns([
                    Alias::new("table_name"),
                    Alias::new("column_name"),
                    Alias::new("data_type"),
                ])
                .from((Alias::new("information_schema"), Alias::new("columns")))
                .and_where(Expr::col(Alias::new("table_schema")).eq("public")),
        )
        .await?;
    for row in rows {
        let table: String = row.try_get("", "table_name")?;
        let column: String = row.try_get("", "column_name")?;
        let kind: String = row.try_get("", "data_type")?;
        if table != "space_migration" && table != "seaql_migrations" {
            anyhow::ensure!(
                matches!(kind.as_str(), "bigint" | "text"),
                "Column {table}.{column} uses {kind}; only INTEGER (BIGINT) and TEXT are allowed"
            );
        }
    }
    Ok(())
}

async fn check_entity_tables<C: ConnectionTrait>(database: &C, prefix: &str) -> Result<()> {
    let rows = database
        .query_all(
            Query::select()
                .column(Alias::new("table_name"))
                .from((Alias::new("information_schema"), Alias::new("tables")))
                .and_where(Expr::col(Alias::new("table_schema")).eq("public")),
        )
        .await?;
    for row in rows {
        let table: String = row.try_get("", "table_name")?;
        anyhow::ensure!(
            table == "member" || table == prefix || table.starts_with(&format!("{prefix}_")),
            "Library table {table} must be member, {prefix} or start with {prefix}_"
        );
    }
    Ok(())
}
