use std::iter::{once, repeat};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use anyhow::Result;
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_database::{Backend, RetentionChild, RetentionRule};
use lorebay_jobs::{InProcessLeases, JobRunner, jobs};
use lorebay_types::{Clock, SystemClock};
use sea_orm::sea_query::{
    Alias, Asterisk, Expr, ForeignKey, ForeignKeyAction, Func, Index, IntoTableRef, Query, Table,
};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, DbErr, DeriveIden, Statement};
use sea_orm_migration::SchemaManager;
use sea_orm_migration::schema::{integer, integer_null, text, timestamp_with_time_zone, uuid};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{TestDatabase, backend, test_database};

#[derive(Clone)]
struct TestClock(Arc<Mutex<SystemTime>>);

impl TestClock {
    fn new(now: SystemTime) -> Self {
        Self(Arc::new(Mutex::new(now)))
    }

    fn advance(&self, by: Duration) {
        let mut guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *guard += by;
    }
}

impl Clock for TestClock {
    fn now(&self) -> SystemTime {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[tokio::test]
async fn retention_deletes_rows_past_window_children_first() -> Result<()> {
    let fixture = test_database().await?;
    create_tables(&fixture.admin).await?;
    let base_now =
        DateTime::<Utc>::from_timestamp(Utc::now().timestamp(), 0).unwrap_or_else(Utc::now);
    seed_rows(&fixture.admin, base_now).await?;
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
    let clock = Arc::new(TestClock::new(SystemTime::from(base_now)));
    run_sweep_until(&fixture, &rule, clock.clone(), 5).await?;
    clock.advance(Duration::from_micros(500));
    run_sweep_until(&fixture, &rule, clock.clone(), 5).await?;
    clock.advance(Duration::from_micros(500));
    run_sweep_until(&fixture, &rule, clock, 4).await?;

    let connection = fixture.database.connection();
    assert_eq!(
        row_count(connection, Parent::Table).await?,
        4,
        "boundary parent is swept only once age exceeds the window"
    );
    assert_eq!(
        row_count(connection, Child::Table).await?,
        4,
        "only children of retained current parents remain"
    );
    Ok(())
}

async fn run_sweep_until(
    fixture: &TestDatabase,
    rule: &RetentionRule,
    clock: Arc<TestClock>,
    expected: i64,
) -> Result<()> {
    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![*rule], clock),
    )
    .await?;
    let connection = fixture.database.connection();
    let completion = timeout(Duration::from_secs(20), async {
        while row_count(connection, Parent::Table).await? > expected {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), DbErr>(())
    })
    .await;
    runner.stop().await;
    assert_eq!(row_count(connection, Parent::Table).await?, expected);
    assert_eq!(row_count(connection, Child::Table).await?, expected);
    completion??;
    Ok(())
}

#[tokio::test]
async fn retention_keeps_current_row_when_physical_handles_match() -> Result<()> {
    let fixture = test_database().await?;
    create_colliding_table(&fixture.admin).await?;

    retain_and_check(
        &fixture,
        &[(0, "expired"), (1, "current")],
        &[(1, "current")],
    )
    .await
}

#[tokio::test]
async fn retention_keeps_current_rows_when_table_has_composite_key_without_rowid() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    let fixture = test_database().await?;
    create_without_rowid_table(&fixture.admin).await?;

    retain_and_check(
        &fixture,
        &[(0, "expired"), (0, "EXPIRED"), (1, "expired")],
        &[(0, "EXPIRED"), (1, "expired")],
    )
    .await
}

#[tokio::test]
async fn retention_keeps_current_children_using_parent_key_collation() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    let fixture = test_database().await?;
    create_self_referencing_table(&fixture.admin).await?;
    retain_children_and_check(&fixture, &["EXPIRED", "child-case"]).await
}

#[tokio::test]
async fn retention_keeps_current_children_using_parent_key_affinity() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    let fixture = test_database().await?;
    create_mixed_affinity_table(&fixture.admin).await?;
    retain_children_and_check(&fixture, &["1", "child-current"]).await
}

async fn retain_children_and_check(fixture: &TestDatabase, expected: &[&str]) -> Result<()> {
    const CHILDREN: &[RetentionChild] = &[RetentionChild {
        table: "retention_parent",
        foreign_key: "parent_id",
        parent_key: "id",
    }];
    let rule = RetentionRule::builder()
        .table("retention_parent")
        .age_column("ended_at")
        .window(Duration::from_secs(86_400))
        .children(CHILDREN)
        .build();
    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule], Arc::new(SystemClock)),
    )
    .await?;
    let connection = fixture.database.connection();
    let table = Alias::new("retention_parent");
    let completion = timeout(Duration::from_secs(20), async {
        while row_count(connection, table.clone()).await? > expected.len() as i64 {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), DbErr>(())
    })
    .await;
    runner.stop().await;

    let query = Query::select()
        .column(Alias::new("id"))
        .from(table)
        .to_owned();
    let mut remaining = connection
        .query_all(&query)
        .await?
        .iter()
        .map(|row| row.try_get_by_index::<String>(0))
        .collect::<Result<Vec<_>, _>>()?;
    remaining.sort();
    assert_eq!(
        remaining, expected,
        "children remain with the current parents their foreign keys identify"
    );
    completion??;
    Ok(())
}

async fn create_colliding_table(admin: &DatabaseConnection) -> Result<(), DbErr> {
    let schema = SchemaManager::new(admin);
    let mut table = Table::create();
    table
        .table(Item::Table)
        .col(integer(Item::Bucket))
        .col(text(Item::Id))
        .col(timestamp_with_time_zone(Item::EndedAt))
        .primary_key(
            Index::create()
                .name("retention_item_pkey")
                .col(Item::Bucket)
                .col(Item::Id),
        );
    match backend() {
        Backend::Postgres => {
            table.partition_by_list([Item::Bucket]);
        }
        Backend::Sqlite => {
            table.col(integer(Alias::new("RoWiD")).default(42));
        }
    }
    schema.create_table(table).await?;
    if backend() == Backend::Postgres {
        for (partition, bucket) in [("retention_item_a", 0), ("retention_item_b", 1)] {
            schema
                .create_table(
                    Table::create()
                        .table(Alias::new(partition))
                        .partition_of(Item::Table)
                        .values_in([bucket])
                        .to_owned(),
                )
                .await?;
        }
    }
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no builder for WITHOUT ROWID or indexed-column collations"
)]
async fn create_without_rowid_table(admin: &DatabaseConnection) -> Result<(), DbErr> {
    admin
        .execute_raw(Statement::from_string(
            DbBackend::Sqlite,
            "CREATE TABLE retention_item (
                bucket INTEGER NOT NULL,
                id TEXT COLLATE NOCASE NOT NULL,
                ended_at TIMESTAMPTZ NOT NULL,
                CONSTRAINT retention_item_pkey PRIMARY KEY (bucket, id COLLATE BINARY)
            ) WITHOUT ROWID",
        ))
        .await?;
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no builder for a column's collation"
)]
async fn create_self_referencing_table(admin: &DatabaseConnection) -> Result<(), DbErr> {
    admin
        .execute_raw(Statement::from_string(
            DbBackend::Sqlite,
            "CREATE TABLE retention_parent (
                id TEXT COLLATE BINARY NOT NULL,
                parent_id TEXT COLLATE NOCASE,
                ended_at TIMESTAMPTZ NOT NULL,
                CONSTRAINT retention_parent_pkey PRIMARY KEY (id),
                CONSTRAINT retention_parent_parent_id_fkey
                    FOREIGN KEY (parent_id) REFERENCES retention_parent (id) ON DELETE NO ACTION
            )",
        ))
        .await?;

    let now = Utc::now();
    let expired = now - TimeDelta::days(2);
    let no_parent = Expr::val(Option::<String>::None);
    seed_linked_rows(
        admin,
        [
            ("expired", no_parent.clone(), expired),
            ("EXPIRED", no_parent, now),
            ("child-expired", Expr::val("expired"), now),
            ("child-case", Expr::val("EXPIRED"), now),
        ],
    )
    .await
}

async fn create_mixed_affinity_table(admin: &DatabaseConnection) -> Result<(), DbErr> {
    // Use a logical link because SQLite can block deleting `001` while a child references `1`.
    SchemaManager::new(admin)
        .create_table(
            Table::create()
                .table(Alias::new("retention_parent"))
                .col(text(Alias::new("id")))
                .col(integer_null(Alias::new("parent_id")))
                .col(timestamp_with_time_zone(Alias::new("ended_at")))
                .primary_key(
                    Index::create()
                        .name("retention_parent_pkey")
                        .col(Alias::new("id")),
                )
                .to_owned(),
        )
        .await?;

    let now = Utc::now();
    let expired = now - TimeDelta::days(2);
    let no_parent = Expr::val(Option::<i32>::None);
    seed_linked_rows(
        admin,
        [
            ("001", no_parent.clone(), expired),
            ("1", no_parent.clone(), now),
            ("2", no_parent, expired),
            ("child-expired", Expr::val(2), now),
            ("child-current", Expr::val(1), now),
        ],
    )
    .await
}

async fn seed_linked_rows(
    admin: &DatabaseConnection,
    rows: impl IntoIterator<Item = (&'static str, Expr, DateTime<Utc>)>,
) -> Result<(), DbErr> {
    let mut insert = Query::insert();
    insert.into_table(Alias::new("retention_parent")).columns([
        Alias::new("id"),
        Alias::new("parent_id"),
        Alias::new("ended_at"),
    ]);
    for (id, parent, ended_at) in rows {
        insert.values_panic([id.into(), parent, ended_at.into()]);
    }
    admin.execute(&insert).await?;
    Ok(())
}

async fn retain_and_check(
    fixture: &TestDatabase,
    rows: &[(i32, &str)],
    expected: &[(i32, &str)],
) -> Result<()> {
    let now = Utc::now();
    let times = once(now - TimeDelta::days(2)).chain(repeat(now));
    let mut insert = Query::insert();
    insert
        .into_table(Item::Table)
        .columns([Item::Bucket, Item::Id, Item::EndedAt]);
    for ((bucket, id), ended_at) in rows.iter().zip(times) {
        insert.values_panic([(*bucket).into(), (*id).into(), ended_at.into()]);
    }
    fixture.admin.execute(&insert).await?;

    let rule = RetentionRule::builder()
        .table("retention_item")
        .age_column("ended_at")
        .window(Duration::from_secs(86_400))
        .build();
    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule], Arc::new(SystemClock)),
    )
    .await?;
    let connection = fixture.database.connection();
    let completion = timeout(Duration::from_secs(20), async {
        while row_count(connection, Item::Table).await? > expected.len() as i64 {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), DbErr>(())
    })
    .await;
    runner.stop().await;

    let query = Query::select()
        .columns([Item::Bucket, Item::Id])
        .from(Item::Table)
        .to_owned();
    let mut remaining = connection
        .query_all(&query)
        .await?
        .iter()
        .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index::<String>(1)?)))
        .collect::<Result<Vec<_>, DbErr>>()?;
    remaining.sort();
    assert_eq!(
        remaining
            .iter()
            .map(|(bucket, id)| (*bucket, id.as_str()))
            .collect::<Vec<_>>(),
        expected,
        "every row outside the claim keeps its identity"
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

async fn seed_rows(admin: &impl ConnectionTrait, now: DateTime<Utc>) -> Result<(), DbErr> {
    let expired = now - TimeDelta::days(2);
    let boundary = now - TimeDelta::days(1);
    let parents: Vec<_> = (0..2_500)
        .map(|_| (Uuid::now_v7(), expired))
        .chain(once((Uuid::now_v7(), boundary)))
        .chain((0..4).map(|_| (Uuid::now_v7(), now)))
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
enum Item {
    Bucket,
    EndedAt,
    Id,
    #[sea_orm(iden = "retention_item")]
    Table,
}

#[derive(DeriveIden)]
enum Parent {
    EndedAt,
    Id,
    Table,
}
