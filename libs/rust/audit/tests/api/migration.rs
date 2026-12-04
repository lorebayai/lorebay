use anyhow::Result;
use chrono::Utc;
use lorebay_database::{Backend, Database, WriteError};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DbErr, SqlErr};
use serde_json::json;
use uuid::Uuid;

use crate::helpers::{backend, test_database};

#[tokio::test]
async fn migrations_prepare_audit_event_storage() -> Result<()> {
    let fixture = test_database().await?;
    let database = &fixture.database;
    let event_id = Uuid::now_v7();
    assert!(
        insert_entry(database, event_id, "kind", "task.created")
            .await
            .is_ok(),
        "the host can start recording audit events after migrating"
    );
    for (index, reason) in [
        (
            "audit_event_tenant_id_occurred_at_idx",
            "tenant reads can find the newest entries without scanning other tenants",
        ),
        (
            "audit_event_occurred_at_idx",
            "retention can find expired entries across tenants",
        ),
    ] {
        assert!(has_index(database.connection(), index).await?, "{reason}");
    }

    let duplicate = insert_entry(database, event_id, "kind", "task.created").await;
    assert!(
        matches!(duplicate, Err(WriteError::Operation(error))
            if matches!(error.sql_err(), Some(SqlErr::UniqueConstraintViolation(_)))),
        "each source event can have only one audit entry"
    );

    for (column, value) in [
        ("kind", "ab"),
        ("actor_kind", "service"),
        ("actor_channel", "console"),
        ("target_kind", ""),
        ("target_key", ""),
        ("target_token", ""),
    ] {
        let result = insert_entry(database, Uuid::now_v7(), column, value).await;
        let constraint = format!("audit_event_{column}_check");
        assert!(
            matches!(result, Err(WriteError::Operation(error))
                if error.to_string().contains(&constraint)),
            "invalid event descriptors are rejected by storage"
        );
    }
    Ok(())
}

async fn has_index(connection: &impl ConnectionTrait, name: &str) -> Result<bool, DbErr> {
    let (catalog, table_column, index_column) = match backend() {
        Backend::Postgres => ("pg_indexes", "tablename", "indexname"),
        Backend::Sqlite => ("sqlite_schema", "tbl_name", "name"),
    };
    let query = Query::select()
        .expr(Expr::val(1))
        .from(Alias::new(catalog))
        .and_where(Expr::col(Alias::new(table_column)).eq("audit_event"))
        .and_where(Expr::col(Alias::new(index_column)).eq(name))
        .take();
    Ok(connection.query_one(&query).await?.is_some())
}

async fn insert_entry(
    database: &Database,
    event_id: Uuid,
    column: &str,
    value: &str,
) -> Result<(), WriteError<DbErr>> {
    let mut row = vec![
        ("event_id", Expr::val(event_id)),
        ("tenant_id", Expr::val(Uuid::now_v7())),
        ("codes", Expr::val(json!({"role": "owner"}))),
        ("is_deletion", Expr::val(false)),
        ("occurred_at", Expr::val(Utc::now())),
        ("created_at", Expr::val(Utc::now())),
    ];
    if column != "kind" {
        row.push(("kind", Expr::val("task.created")));
    }
    row.push((column, Expr::val(value)));
    let statement = Query::insert()
        .into_table(Alias::new("audit_event"))
        .columns(row.iter().map(|(name, _)| Alias::new(*name)))
        .values_panic(row.into_iter().map(|(_, value)| value))
        .to_owned();
    database
        .write(async |transaction| {
            transaction.execute(&statement).await?;
            Ok(())
        })
        .await
}
