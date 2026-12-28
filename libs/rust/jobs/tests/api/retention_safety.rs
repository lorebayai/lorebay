use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_database::{Backend, RetentionChild, RetentionRule};
use lorebay_jobs::{InProcessLeases, JobRunner, jobs};
use lorebay_types::SystemClock;
use sea_orm::sea_query::{
    Alias, Expr, ExprTrait, ForeignKey, ForeignKeyAction, Index, LockType, Query, Table,
};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, DbErr, Statement, TransactionTrait};
use sea_orm_migration::SchemaManager;
use sea_orm_migration::schema::{integer, text, timestamp_with_time_zone};
use tokio::time::{sleep, timeout};

use crate::helpers::{TestDatabase, backend, test_database};

const PARENT: &str = "retention_target";
const CHILD: &str = "retention_child";
const CHILDREN: &[RetentionChild] = &[RetentionChild {
    table: CHILD,
    foreign_key: "parent_id",
    parent_key: "id",
}];

#[tokio::test]
async fn retention_keeps_parent_until_foreign_key_child_can_be_deleted() -> Result<()> {
    let fixture = test_database().await?;
    let admin = &fixture.admin;
    let reader = fixture.database.connection();
    create_parent(admin, false).await?;
    create_child(admin, CHILD, false).await?;
    let expired = Utc::now() - TimeDelta::days(2);
    insert_parent(admin, "protected", expired).await?;
    insert_parent(admin, "unrelated", expired).await?;
    insert_child(admin, CHILD, 1, "protected").await?;
    let lock = match backend() {
        Backend::Postgres => {
            let tx = admin.begin().await?;
            let lock_child = Query::select()
                .column(Alias::new("id"))
                .from(Alias::new(CHILD))
                .lock(LockType::Update)
                .take();
            tx.query_one(&lock_child)
                .await?
                .context("the declared child exists")?;
            Some(tx)
        }
        Backend::Sqlite => {
            admin
                .execute_raw(Statement::from_string(
                    DbBackend::Sqlite,
                    "CREATE TRIGGER keep_child BEFORE DELETE ON retention_child
                 BEGIN SELECT RAISE(IGNORE); END",
                ))
                .await?;
            None
        }
    };
    sweep_until_parent_removed(&fixture, rule(CHILDREN), "unrelated").await?;
    assert!(
        has_row(reader, PARENT, Expr::val("protected")).await?,
        "the retained parent identifies its remaining child in the next sweep"
    );
    assert!(
        has_row(reader, CHILD, Expr::val(1)).await?,
        "the protected child still exists"
    );
    if let Some(lock) = lock {
        lock.rollback().await?;
    } else {
        admin
            .execute_raw(Statement::from_string(
                DbBackend::Sqlite,
                "DROP TRIGGER keep_child",
            ))
            .await?;
    }

    sweep_until_parent_removed(&fixture, rule(CHILDREN), "protected").await?;
    assert!(
        !has_row(reader, CHILD, Expr::val(1)).await?,
        "the next sweep removes the released child"
    );
    Ok(())
}

async fn sweep_until_parent_removed(
    fixture: &TestDatabase,
    rule: RetentionRule,
    id: &str,
) -> Result<()> {
    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule], Arc::new(SystemClock)),
    )
    .await?;
    let removed = timeout(Duration::from_secs(8), async {
        while has_row(fixture.database.connection(), PARENT, Expr::val(id)).await? {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), DbErr>(())
    })
    .await;
    runner.stop().await;
    removed??;
    Ok(())
}

fn rule(children: &'static [RetentionChild]) -> RetentionRule {
    RetentionRule::builder()
        .table(PARENT)
        .age_column("ended_at")
        .window(Duration::from_secs(86_400))
        .children(children)
        .build()
}

async fn create_parent(admin: &DatabaseConnection, shadowed: bool) -> Result<(), DbErr> {
    let schema = SchemaManager::new(admin);
    let mut table = Table::create();
    table
        .table(Alias::new(PARENT))
        .col(text(Alias::new("id")))
        .col(timestamp_with_time_zone(Alias::new("ended_at")));
    if shadowed {
        for name in ["rowid", "_rowid_", "oid"] {
            table.col(integer(Alias::new(name)).default(0));
        }
    }
    schema.create_table(table).await?;
    schema
        .create_index(
            Index::create()
                .name("retention_target_id_key")
                .table(Alias::new(PARENT))
                .col(Alias::new("id"))
                .unique()
                .to_owned(),
        )
        .await
}

async fn create_child(admin: &DatabaseConnection, name: &str, shadowed: bool) -> Result<(), DbErr> {
    let mut table = Table::create();
    table
        .table(Alias::new(name))
        .col(integer(Alias::new("id")))
        .col(text(Alias::new("parent_id")))
        .foreign_key(
            ForeignKey::create()
                .name(format!("{name}_parent_id_fkey"))
                .from(Alias::new(name), Alias::new("parent_id"))
                .to(Alias::new(PARENT), Alias::new("id"))
                .on_delete(ForeignKeyAction::NoAction),
        );
    if shadowed {
        for name in ["rowid", "_rowid_", "oid"] {
            table.col(integer(Alias::new(name)).default(0));
        }
    } else {
        table.primary_key(
            Index::create()
                .name(format!("{name}_pkey"))
                .col(Alias::new("id")),
        );
    }
    SchemaManager::new(admin).create_table(table).await
}

async fn insert_parent(
    admin: &DatabaseConnection,
    id: &str,
    ended_at: DateTime<Utc>,
) -> Result<(), DbErr> {
    let query = Query::insert()
        .into_table(Alias::new(PARENT))
        .columns([Alias::new("id"), Alias::new("ended_at")])
        .values_panic([id.into(), ended_at.into()])
        .to_owned();
    admin.execute(&query).await?;
    Ok(())
}

async fn insert_child(
    admin: &DatabaseConnection,
    name: &str,
    id: i32,
    parent_id: &str,
) -> Result<(), DbErr> {
    let query = Query::insert()
        .into_table(Alias::new(name))
        .columns([Alias::new("id"), Alias::new("parent_id")])
        .values_panic([id.into(), parent_id.into()])
        .to_owned();
    admin.execute(&query).await?;
    Ok(())
}

async fn has_row(connection: &DatabaseConnection, table: &str, id: Expr) -> Result<bool, DbErr> {
    let query = Query::select()
        .expr(Expr::val(1))
        .from(Alias::new(table))
        .and_where(Expr::col(Alias::new("id")).eq(id))
        .limit(1)
        .to_owned();
    Ok(connection.query_one(&query).await?.is_some())
}
