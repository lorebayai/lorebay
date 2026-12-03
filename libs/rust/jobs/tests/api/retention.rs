use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use chrono::{TimeDelta, Utc};
use lorebay_database::{RetentionChild, RetentionRule};
use lorebay_jobs::{InProcessLeases, JobRunner, jobs};
use sea_orm::sea_query::{
    Asterisk, Expr, ForeignKey, ForeignKeyAction, Func, Index, IntoTableRef, Query, Table,
};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbErr, DeriveIden};
use sea_orm_migration::SchemaManager;
use sea_orm_migration::schema::{timestamp_with_time_zone, uuid};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::test_database;

#[tokio::test]
async fn retention_deletes_rows_past_window_children_first() -> Result<()> {
    let fixture = test_database().await?;
    create_tables(&fixture.admin).await?;
    seed_rows(&fixture.admin).await?;
    const CHILDREN: &[RetentionChild] = &[RetentionChild {
        table: "child",
        foreign_key: "parent_id",
        parent_key: "id",
    }];
    let rule = RetentionRule::builder()
        .table("parent")
        .age_column("ended_at")
        .window(Duration::from_secs(86_400))
        .children(CHILDREN)
        .build();
    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule]),
    )
    .await?;

    let connection = fixture.database.connection();
    let completion = timeout(Duration::from_secs(20), async {
        while row_count(connection, Parent::Table).await? > 5 {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), DbErr>(())
    })
    .await;
    runner.stop().await;

    assert_eq!(
        row_count(connection, Parent::Table).await?,
        5,
        "every expired parent falls within the sweep across batches"
    );
    assert_eq!(
        row_count(connection, Child::Table).await?,
        5,
        "only children of retained parents remain"
    );
    completion??;
    Ok(())
}

async fn create_tables(admin: &DatabaseConnection) -> Result<(), DbErr> {
    let schema = SchemaManager::new(admin);
    schema
        .create_table(
            Table::create()
                .table(Parent::Table)
                .col(uuid(Parent::Id))
                .col(timestamp_with_time_zone(Parent::EndedAt))
                .primary_key(Index::create().name("parent_pkey").col(Parent::Id))
                .to_owned(),
        )
        .await?;
    schema
        .create_table(
            Table::create()
                .table(Child::Table)
                .col(uuid(Child::Id))
                .col(uuid(Child::ParentId))
                .primary_key(Index::create().name("child_pkey").col(Child::Id))
                .foreign_key(
                    ForeignKey::create()
                        .name("child_parent_id_fkey")
                        .from(Child::Table, Child::ParentId)
                        .to(Parent::Table, Parent::Id)
                        .on_delete(ForeignKeyAction::NoAction),
                )
                .to_owned(),
        )
        .await
}

async fn seed_rows(admin: &impl ConnectionTrait) -> Result<(), DbErr> {
    let now = Utc::now();
    let expired = now - TimeDelta::days(2);
    let parents: Vec<_> = (0..2_500)
        .map(|_| (Uuid::now_v7(), expired))
        .chain((0..5).map(|_| (Uuid::now_v7(), now)))
        .collect();
    let mut children = Query::insert();
    children
        .into_table(Child::Table)
        .columns([Child::Id, Child::ParentId]);
    for (parent_id, _) in parents.iter().take(10) {
        for _ in 0..3 {
            children.values_panic([Uuid::now_v7().into(), (*parent_id).into()]);
        }
    }
    for (parent_id, _) in parents.iter().skip(2_500) {
        children.values_panic([Uuid::now_v7().into(), (*parent_id).into()]);
    }

    for batch in parents.chunks(100) {
        let mut insert = Query::insert();
        insert
            .into_table(Parent::Table)
            .columns([Parent::Id, Parent::EndedAt]);
        for (id, ended_at) in batch {
            insert.values_panic([(*id).into(), (*ended_at).into()]);
        }
        admin.execute(&insert).await?;
    }
    admin.execute(&children).await?;
    Ok(())
}

async fn row_count(
    connection: &impl ConnectionTrait,
    table: impl IntoTableRef,
) -> Result<i64, DbErr> {
    let query = Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .from(table)
        .to_owned();
    connection
        .query_one(&query)
        .await?
        .ok_or_else(|| DbErr::Custom("a row count requires an aggregate result".into()))?
        .try_get_by_index(0)
}

#[derive(DeriveIden)]
enum Child {
    Id,
    ParentId,
    Table,
}

#[derive(DeriveIden)]
enum Parent {
    EndedAt,
    Id,
    Table,
}
