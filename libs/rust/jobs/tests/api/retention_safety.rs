use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::{Backend, RetentionChild, RetentionRule};
use lorebay_jobs::{
    InProcessLeases, Job, JobContext, JobRunner, ProcessRole, RETENTION_BATCH, RunMode, jobs,
};
use sea_orm::sea_query::{
    Alias, Asterisk, CommonTableExpression, Expr, ExprTrait, ForeignKey, ForeignKeyAction, Func,
    Index, LockType, Query, Table, UnionType, WithClause,
};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, DbErr, Statement, TransactionTrait};
use sea_orm_migration::SchemaManager;
use sea_orm_migration::schema::{integer, text, timestamp_with_time_zone};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::{sleep, timeout};

use crate::helpers::{TestDatabase, backend, test_database};

const PARENT: &str = "retention_target";
const CHILD: &str = "retention_child";
const LATER_CHILD: &str = "retention_later_child";
const CHILDREN: &[RetentionChild] = &[RetentionChild {
    table: CHILD,
    foreign_key: "parent_id",
    parent_key: "id",
}];
const TWO_CHILDREN: &[RetentionChild] = &[
    CHILDREN[0],
    RetentionChild {
        table: LATER_CHILD,
        foreign_key: "parent_id",
        parent_key: "id",
    },
];

#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no SQLite trigger builder"
)]
async fn retention_keeps_parent_until_declared_child_can_be_deleted() -> Result<()> {
    let fixture = test_database().await?;
    let admin = &fixture.admin;
    let reader = fixture.database.connection();
    create_logical_link(admin).await?;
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
    sweep_until_parent_removed(&fixture, "unrelated").await?;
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

    sweep_until_parent_removed(&fixture, "protected").await?;
    assert!(
        !has_row(reader, CHILD, Expr::val(1)).await?,
        "the next sweep removes the released child"
    );
    Ok(())
}

#[tokio::test]
async fn retention_keeps_children_when_parent_has_no_identifiable_rows() -> Result<()> {
    reject_target_without_pruning(PARENT).await
}

#[tokio::test]
async fn retention_keeps_children_when_later_child_has_no_identifiable_rows() -> Result<()> {
    reject_target_without_pruning(LATER_CHILD).await
}

#[tokio::test]
async fn retention_drains_sparse_expiry_with_indexed_child_keys() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    let fixture = test_database().await?;
    create_parent(&fixture.admin, false).await?;
    create_child(&fixture.admin, CHILD, false).await?;
    seed_sparse_rows(&fixture.admin).await?;
    let expired = Utc::now() - TimeDelta::days(2);
    insert_parent(&fixture.admin, "expired", expired).await?;
    insert_child(&fixture.admin, CHILD, -1, "expired").await?;
    prepare_sparse_indexes(&fixture.admin).await?;

    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule(CHILDREN)]),
    )
    .await?;
    let connection = fixture.database.connection();
    let completion = timeout(Duration::from_secs(8), async {
        while has_row(connection, PARENT, Expr::val("expired")).await? {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), DbErr>(())
    })
    .await;
    runner.stop().await;

    assert!(
        !has_row(connection, PARENT, Expr::val("expired")).await?,
        "indexed sparse expiry can finish within the runner's bounded writes"
    );
    assert!(
        !has_row(connection, CHILD, Expr::val(-1)).await?,
        "the expired parent's child is removed first"
    );
    assert!(
        has_row(connection, PARENT, Expr::val("1")).await?
            && has_row(connection, CHILD, Expr::val(1)).await?,
        "current parents and their children survive sparse expiry"
    );
    completion??;
    Ok(())
}

#[tokio::test]
async fn retention_drains_children_when_expired_parents_share_key() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    let fixture = test_database().await?;
    create_logical_link(&fixture.admin).await?;
    seed_shared_keys(&fixture.admin).await?;
    prepare_sparse_indexes(&fixture.admin).await?;

    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule(CHILDREN)]),
    )
    .await?;
    let connection = fixture.database.connection();
    let completion = timeout(Duration::from_secs(8), async {
        while has_row(connection, PARENT, Expr::val("shared")).await? {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), DbErr>(())
    })
    .await;
    runner.stop().await;

    let expired_children = Query::select()
        .expr(Expr::val(1))
        .from(Alias::new(CHILD))
        .and_where(Expr::col(Alias::new("parent_id")).eq("shared"))
        .limit(1)
        .to_owned();
    assert!(
        connection.query_one(&expired_children).await?.is_none(),
        "multiple expired parents with the same key qualify each child once"
    );
    assert!(
        !has_row(connection, PARENT, Expr::val("shared")).await?,
        "expiry continues through all parents that shared the key"
    );
    assert!(
        has_row(connection, PARENT, Expr::val("1")).await?
            && has_row(connection, CHILD, Expr::val(-1)).await?,
        "the current parent and its child survive expiry"
    );
    completion??;
    Ok(())
}

#[tokio::test]
async fn retention_drains_children_of_last_expired_key() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    let fixture = test_database().await?;
    create_logical_link(&fixture.admin).await?;
    seed_last_expired_key(&fixture.admin).await?;
    prepare_sparse_indexes(&fixture.admin).await?;

    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule(CHILDREN)]),
    )
    .await?;
    let connection = fixture.database.connection();
    let completion = timeout(Duration::from_secs(8), async {
        while has_row(connection, PARENT, Expr::val("matched")).await? {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), DbErr>(())
    })
    .await;
    runner.stop().await;

    let matched = Query::select()
        .expr(Expr::val(1))
        .from(Alias::new(CHILD))
        .and_where(Expr::col(Alias::new("parent_id")).eq("matched"))
        .limit(1)
        .take();
    assert!(
        connection.query_one(&matched).await?.is_none(),
        "every child of the last expired key is eligible in the batch"
    );
    assert!(
        !has_row(connection, PARENT, Expr::val("other-expired")).await?
            && !has_row(connection, PARENT, Expr::val("matched")).await?,
        "expiry continues through all matching parents"
    );
    assert!(
        has_row(connection, PARENT, Expr::val("current")).await?
            && has_row(connection, CHILD, Expr::val(901)).await?,
        "unrelated children and current parents survive expiry"
    );
    completion??;
    Ok(())
}

async fn seed_last_expired_key(admin: &DatabaseConnection) -> Result<()> {
    let now = Utc::now();
    let expired = now - TimeDelta::days(2);
    let number = Expr::col(Alias::new("number"));
    let sequence = Alias::new("sequence");
    let rows = Query::select()
        .expr(
            Expr::case(number.clone().eq(60_000), "matched")
                .case(number.clone().lt(60_000), "other-expired")
                .finally("current"),
        )
        .expr(Expr::case(number.clone().lte(60_000), expired).finally(now))
        .from(sequence.clone())
        .to_owned();
    let mut parents = Query::insert();
    parents
        .into_table(Alias::new(PARENT))
        .columns([Alias::new("id"), Alias::new("ended_at")]);
    parents.select_from(rows)?.with_cte(row_numbers(1_500_000));
    admin.execute(&parents).await?;

    let rows = Query::select()
        .expr(number.clone())
        .expr(
            Expr::case(number.clone().lte(900), "matched")
                .case(number.clone().eq(901), "current")
                .finally(number.cast_as(Alias::new("text"))),
        )
        .from(sequence)
        .to_owned();
    let mut children = Query::insert();
    children
        .into_table(Alias::new(CHILD))
        .columns([Alias::new("id"), Alias::new("parent_id")]);
    children.select_from(rows)?.with_cte(row_numbers(1_500_000));
    admin.execute(&children).await?;
    Ok(())
}

#[tokio::test]
async fn retention_advances_dense_batches_with_different_key_collations() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    const PARENTS: i32 = 2_500_001;
    const CHILD_COUNT: i32 = 2_600_000;
    let fixture = test_database().await?;
    create_parent(&fixture.admin, false).await?;
    seed_dense_foreign_keys(&fixture.admin, PARENTS, CHILD_COUNT).await?;
    prepare_sparse_indexes(&fixture.admin).await?;

    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule(CHILDREN)]),
    )
    .await?;
    let count = Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .from(Alias::new(CHILD))
        .take();
    let remaining = || async {
        fixture
            .admin
            .query_one(&count)
            .await?
            .context("a row count requires an aggregate result")?
            .try_get_by_index::<i64>(0)
            .map_err(anyhow::Error::from)
    };
    let after_two_batches = i64::from(CHILD_COUNT) - 2 * i64::try_from(RETENTION_BATCH)?;
    let completion = timeout(Duration::from_secs(20), async {
        while remaining().await? > after_two_batches {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), anyhow::Error>(())
    })
    .await;
    runner.stop().await;

    assert!(
        remaining().await? <= after_two_batches,
        "dense expiry advances through multiple committed child batches"
    );
    assert!(
        has_row(&fixture.admin, CHILD, Expr::val(PARENTS)).await?,
        "the child linked to the current parent survives"
    );
    completion??;
    Ok(())
}

async fn seed_dense_foreign_keys(
    admin: &DatabaseConnection,
    parent_count: i32,
    child_count: i32,
) -> Result<()> {
    SchemaManager::new(admin)
        .create_table(
            Table::create()
                .table(Alias::new(CHILD))
                .col(integer(Alias::new("id")).primary_key())
                .col(text(Alias::new("parent_id")).extra("COLLATE NOCASE"))
                .foreign_key(
                    ForeignKey::create()
                        .name("retention_child_parent_id_fkey")
                        .from(Alias::new(CHILD), Alias::new("parent_id"))
                        .to(Alias::new(PARENT), Alias::new("id"))
                        .on_delete(ForeignKeyAction::NoAction),
                )
                .take(),
        )
        .await?;
    let number = Expr::col(Alias::new("number"));
    let key = |n: Expr| Func::cust(Alias::new("printf")).args([Expr::val("k-%d"), n]);
    let now = Utc::now();
    let parents = Query::select()
        .expr(key(number.clone()))
        .expr(Expr::case(number.clone().eq(parent_count), now).finally(now - TimeDelta::days(2)))
        .from(Alias::new("sequence"))
        .take();
    let children = Query::select()
        .expr(number.clone())
        .expr(key(number.sub(1).modulo(parent_count).add(1)))
        .from(Alias::new("sequence"))
        .take();
    for (table, col, count, rows) in [
        (PARENT, "ended_at", parent_count, parents),
        (CHILD, "parent_id", child_count, children),
    ] {
        let mut insert = Query::insert();
        insert
            .into_table(Alias::new(table))
            .columns([Alias::new("id"), Alias::new(col)]);
        insert.select_from(rows)?.with_cte(row_numbers(count));
        admin.execute(&insert).await?;
    }
    Ok(())
}

async fn sweep_until_parent_removed(fixture: &TestDatabase, id: &str) -> Result<()> {
    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule(CHILDREN)]),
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

async fn reject_target_without_pruning(invalid_table: &str) -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    let fixture = test_database().await?;
    create_parent(&fixture.admin, invalid_table == PARENT).await?;
    create_child(&fixture.admin, CHILD, false).await?;
    create_child(&fixture.admin, LATER_CHILD, invalid_table == LATER_CHILD).await?;
    let now = Utc::now();
    insert_parent(&fixture.admin, "old", now - TimeDelta::days(2)).await?;
    insert_parent(&fixture.admin, "current", now).await?;
    for table in [CHILD, LATER_CHILD] {
        insert_child(&fixture.admin, table, 1, "old").await?;
        insert_child(&fixture.admin, table, 2, "current").await?;
    }

    let (report, mut failures) = unbounded_channel();
    let observed: Vec<Arc<dyn Job>> = jobs(vec![rule(TWO_CHILDREN)])
        .into_iter()
        .map(|job| -> Arc<dyn Job> {
            Arc::new(ObservedJob {
                job,
                report: report.clone(),
            })
        })
        .collect();
    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        observed,
    )
    .await?;
    let failure = timeout(Duration::from_secs(5), failures.recv()).await;
    runner.stop().await;
    failure?.context("a target without an identity rejects its rule")?;

    let connection = fixture.database.connection();
    for parent in ["old", "current"] {
        assert!(
            has_row(connection, PARENT, Expr::val(parent)).await?,
            "rejected rules preserve parents"
        );
    }
    for table in [CHILD, LATER_CHILD] {
        for id in [1, 2] {
            assert!(
                has_row(connection, table, Expr::val(id)).await?,
                "a rejected rule preserves every child table"
            );
        }
    }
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

async fn seed_sparse_rows(admin: &DatabaseConnection) -> Result<()> {
    const PARENTS: i32 = 500_000;
    const CHILDREN_PER_PARENT: i32 = 10;
    let sequence = Alias::new("sequence");
    let number = Expr::col(Alias::new("number"));
    let parent_rows = Query::select()
        .expr(number.clone().cast_as(Alias::new("text")))
        .expr(Expr::val(Utc::now()))
        .from(sequence.clone())
        .to_owned();
    let mut parents = Query::insert();
    parents
        .into_table(Alias::new(PARENT))
        .columns([Alias::new("id"), Alias::new("ended_at")]);
    parents
        .select_from(parent_rows)?
        .with_cte(row_numbers(PARENTS));
    admin.execute(&parents).await?;

    let child_rows = Query::select()
        .expr(number.cast_as(Alias::new("text")))
        .from(sequence)
        .from_values(0..CHILDREN_PER_PARENT, Alias::new("slots"))
        .to_owned();
    let mut children = Query::insert();
    children
        .into_table(Alias::new(CHILD))
        .columns([Alias::new("parent_id")]);
    children
        .select_from(child_rows)?
        .with_cte(row_numbers(PARENTS));
    admin.execute(&children).await?;
    Ok(())
}

async fn create_logical_link(admin: &DatabaseConnection) -> Result<(), DbErr> {
    let schema = SchemaManager::new(admin);
    schema
        .create_table(
            Table::create()
                .table(Alias::new(PARENT))
                .col(text(Alias::new("id")))
                .col(timestamp_with_time_zone(Alias::new("ended_at")))
                .to_owned(),
        )
        .await?;
    schema
        .create_table(
            Table::create()
                .table(Alias::new(CHILD))
                .col(integer(Alias::new("id")))
                .col(text(Alias::new("parent_id")))
                .primary_key(
                    Index::create()
                        .name("retention_child_pkey")
                        .col(Alias::new("id")),
                )
                .to_owned(),
        )
        .await?;
    schema
        .create_index(
            Index::create()
                .name("retention_target_id_idx")
                .table(Alias::new(PARENT))
                .col(Alias::new("id"))
                .to_owned(),
        )
        .await
}

async fn seed_shared_keys(admin: &DatabaseConnection) -> Result<()> {
    const PARENTS_PER_AGE: i32 = 250_000;
    const CHILDREN_WITH_SHARED_KEY: i32 = 900;
    let sequence = Alias::new("sequence");
    let number = Expr::col(Alias::new("number"));
    let now = Utc::now();
    for (key, time) in [
        (Expr::val("shared"), now - TimeDelta::days(2)),
        (number.clone().cast_as(Alias::new("text")), now),
    ] {
        let rows = Query::select()
            .expr(key)
            .expr(Expr::val(time))
            .from(sequence.clone())
            .to_owned();
        let mut insert = Query::insert();
        insert
            .into_table(Alias::new(PARENT))
            .columns([Alias::new("id"), Alias::new("ended_at")]);
        insert
            .select_from(rows)?
            .with_cte(row_numbers(PARENTS_PER_AGE));
        admin.execute(&insert).await?;
    }

    let rows = Query::select()
        .expr(number)
        .expr(Expr::val("shared"))
        .from(sequence)
        .to_owned();
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new(CHILD))
        .columns([Alias::new("id"), Alias::new("parent_id")]);
    insert
        .select_from(rows)?
        .with_cte(row_numbers(CHILDREN_WITH_SHARED_KEY));
    admin.execute(&insert).await?;
    insert_child(admin, CHILD, -1, "1").await?;
    Ok(())
}

fn row_numbers(count: i32) -> WithClause {
    let table = Alias::new("sequence");
    let col = Alias::new("number");
    let number = Expr::col(col.clone());
    let next = Query::select()
        .expr(number.clone().add(1))
        .from(table.clone())
        .and_where(number.lt(count))
        .to_owned();
    let rows = Query::select()
        .expr(Expr::val(1))
        .union(UnionType::All, next)
        .to_owned();
    WithClause::new()
        .recursive(true)
        .cte(
            CommonTableExpression::new()
                .table_name(table)
                .column(col)
                .query(rows)
                .to_owned(),
        )
        .to_owned()
}

#[expect(clippy::disallowed_methods, reason = "SeaQuery has no ANALYZE builder")]
async fn prepare_sparse_indexes(admin: &DatabaseConnection) -> Result<(), DbErr> {
    let schema = SchemaManager::new(admin);
    for (table, field, name) in [
        (PARENT, "ended_at", "retention_target_ended_at_idx"),
        (CHILD, "parent_id", "retention_child_parent_id_idx"),
    ] {
        schema
            .create_index(
                Index::create()
                    .name(name)
                    .table(Alias::new(table))
                    .col(Alias::new(field))
                    .to_owned(),
            )
            .await?;
    }
    admin
        .execute_raw(Statement::from_string(DbBackend::Sqlite, "ANALYZE"))
        .await?;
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

struct ObservedJob {
    job: Arc<dyn Job>,
    report: UnboundedSender<()>,
}

impl Job for ObservedJob {
    fn key(&self) -> &str {
        self.job.key()
    }

    fn role(&self) -> ProcessRole {
        self.job.role()
    }

    fn mode(&self) -> RunMode {
        self.job.mode()
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let result = self.job.run(context).await;
            if result.is_err() {
                let _ = self.report.send(());
            }
            result
        })
    }
}
