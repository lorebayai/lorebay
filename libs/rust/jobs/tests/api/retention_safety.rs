use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::{Backend, RetentionChild, RetentionRule, is_database_timeout};
use lorebay_jobs::{
    InProcessLeases, Job, JobContext, JobLimits, JobRunner, ProcessRole, RunMode, jobs,
};
use lorebay_types::SystemClock;
use sea_orm::sea_query::{
    Alias, Asterisk, ColumnDef, CommonTableExpression, Expr, ExprTrait, ForeignKey,
    ForeignKeyAction, Func, Index, LockType, Query, SelectStatement, Table, UnionType, WithClause,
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

#[derive(Clone, Copy)]
enum Link {
    DeferredForeignKey,
    ForeignKey,
    Logical,
}

#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no SQLite trigger builder"
)]
async fn retention_commits_configured_batches_before_a_later_failure() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    let fixture = test_database().await?;
    create_parent(&fixture.admin, false).await?;
    let expired = Utc::now() - TimeDelta::days(2);
    for number in 0..250 {
        insert_parent(
            &fixture.admin,
            &format!("row-{number:03}"),
            expired + TimeDelta::milliseconds(number),
        )
        .await?;
    }
    fixture
        .admin
        .execute_raw(Statement::from_string(
            DbBackend::Sqlite,
            "CREATE TRIGGER keep_last BEFORE DELETE ON retention_target WHEN OLD.id = 'row-249'
         BEGIN SELECT RAISE(ABORT, 'held row'); END",
        ))
        .await?;
    let limits = JobLimits::builder().clean_up(100_u64).build();
    wait_for_failed_sweep_with_limits(&fixture, vec![rule(&[])], limits).await?;
    assert_eq!(row_count(fixture.database.connection(), PARENT).await?, 50);
    Ok(())
}

#[tokio::test]
async fn retention_keeps_parent_until_declared_child_can_be_deleted() -> Result<()> {
    keep_parent_until_child_can_be_deleted(Link::Logical).await
}

#[tokio::test]
async fn retention_keeps_parent_until_foreign_key_child_can_be_deleted() -> Result<()> {
    keep_parent_until_child_can_be_deleted(Link::ForeignKey).await
}

#[tokio::test]
async fn retention_keeps_parent_until_deferred_foreign_key_child_can_be_deleted() -> Result<()> {
    keep_parent_until_child_can_be_deleted(Link::DeferredForeignKey).await
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no SQLite trigger builder"
)]
async fn keep_parent_until_child_can_be_deleted(link: Link) -> Result<()> {
    let fixture = test_database().await?;
    let admin = &fixture.admin;
    let reader = fixture.database.connection();
    create_link(admin, link).await?;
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

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no deferrable foreign key builder"
)]
async fn create_link(admin: &DatabaseConnection, link: Link) -> Result<(), DbErr> {
    match link {
        Link::DeferredForeignKey => {
            create_parent(admin, false).await?;
            admin
                .execute_raw(Statement::from_string(
                    admin.get_database_backend(),
                    format!(
                        "CREATE TABLE {CHILD} (id integer PRIMARY KEY, parent_id text
                         REFERENCES {PARENT} (id) DEFERRABLE INITIALLY DEFERRED)"
                    ),
                ))
                .await?;
            Ok(())
        }
        Link::ForeignKey => {
            create_parent(admin, false).await?;
            create_child(admin, CHILD, false).await
        }
        Link::Logical => create_logical_link(admin).await,
    }
}

#[tokio::test]
async fn retention_sweeps_later_rules_after_an_earlier_rule_fails() -> Result<()> {
    let fixture = test_database().await?;
    let admin = &fixture.admin;
    create_logical_link(admin).await?;
    insert_parent(admin, "expired", Utc::now() - TimeDelta::days(2)).await?;
    insert_parent(admin, "current", Utc::now()).await?;
    insert_child(admin, CHILD, 1, "current").await?;
    let rejected = RetentionRule {
        table: CHILD,
        ..rule(&[])
    };
    wait_for_failed_sweep(&fixture, vec![rejected, rule(&[])]).await?;
    assert!(
        !has_row(admin, PARENT, Expr::val("expired")).await?,
        "later rules still remove expired rows in a sweep that reports an error"
    );
    assert!(
        has_row(admin, PARENT, Expr::val("current")).await?
            && has_row(admin, CHILD, Expr::val(1)).await?,
        "current rows and data owned by the rejected rule survive"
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
async fn retention_prunes_expired_batch_when_many_children_reference_one_current_parent()
-> Result<()> {
    let key = Alias::new("parent_id");
    let (column, value) = match backend() {
        Backend::Sqlite => (integer(key), Expr::val(1)),
        Backend::Postgres => (text(key), Expr::val("1")),
    };
    check_expired_batch(column, value, "1", "01").await
}

#[tokio::test]
async fn retention_prunes_parents_with_a_different_child_key_collation() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    let mut column = text(Alias::new("parent_id"));
    column.extra("COLLATE NOCASE");
    check_expired_batch(column, Expr::val("current"), "current", "CURRENT").await
}

async fn check_expired_batch(
    column: ColumnDef,
    child_key: Expr,
    current: &str,
    expired: &str,
) -> Result<()> {
    let fixture = test_database().await?;
    let admin = &fixture.admin;
    create_parent(admin, false).await?;
    SchemaManager::new(admin)
        .create_table(Table::create().table(Alias::new(CHILD)).col(column).take())
        .await?;
    seed_parents_with_many_current_children(admin, child_key, current, expired).await?;

    let completion = sweep_until_parent_removed(&fixture, rule(CHILDREN), expired).await;
    let reader = fixture.database.connection();
    for (table, expected) in [(PARENT, 1_i64), (CHILD, 120_000)] {
        let remaining = row_count(reader, table).await?;
        assert_eq!(
            remaining, expected,
            "only the current parent and its children survive expiry"
        );
    }
    assert!(
        has_row(reader, PARENT, Expr::val(current)).await?,
        "the remaining parent owns the surviving children"
    );
    completion
}

async fn seed_parents_with_many_current_children(
    admin: &DatabaseConnection,
    child_key: Expr,
    current: &str,
    expired_key: &str,
) -> Result<()> {
    let number = Expr::col(Alias::new("number"));
    let expired = Utc::now() - TimeDelta::days(2);
    let parents = Query::select()
        .expr(
            Expr::case(number.clone().eq(1), expired_key)
                .finally(number.cast_as(Alias::new("text"))),
        )
        .expr(Expr::val(expired))
        .from(Alias::new("sequence"))
        .take();
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new(PARENT))
        .columns([Alias::new("id"), Alias::new("ended_at")])
        .select_from(parents)?
        .with_cte(row_numbers(1_000));
    admin.execute(&insert).await?;
    insert_parent(admin, current, Utc::now()).await?;
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new(CHILD))
        .columns([Alias::new("parent_id")])
        .select_from(
            Query::select()
                .expr(child_key)
                .from(Alias::new("sequence"))
                .take(),
        )?
        .with_cte(row_numbers(120_000));
    admin.execute(&insert).await?;
    prepare_sparse_indexes(admin).await?;
    Ok(())
}

#[tokio::test]
async fn retention_prunes_sparse_parents_with_distinct_child_keys_in_another_collation()
-> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    let fixture = test_database().await?;
    let admin = &fixture.admin;
    SchemaManager::new(admin)
        .create_table(
            Table::create()
                .table(Alias::new(PARENT))
                .col(text(Alias::new("id")).extra("COLLATE NOCASE").primary_key())
                .col(timestamp_with_time_zone(Alias::new("ended_at")))
                .take(),
        )
        .await?;
    create_child(admin, CHILD, false).await?;
    insert_parent(admin, "expired", Utc::now() - TimeDelta::days(2)).await?;
    let now = Utc::now();
    let number = Expr::col(Alias::new("number"));
    // Distinct keys in unsorted order expose the cost of building the full child-key set.
    let key = Func::cust(Alias::new("printf"))
        .args([Expr::val("%032x"), number.mul(1_000_003).modulo(1_500_007)]);
    let parents = Query::select()
        .expr(key)
        .expr(Expr::val(now))
        .from(Alias::new("sequence"))
        .take();
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new(PARENT))
        .columns([Alias::new("id"), Alias::new("ended_at")])
        .select_from(parents)?
        .with_cte(row_numbers(1_500_000));
    admin.execute(&insert).await?;
    let current = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new(PARENT))
        .and_where(Expr::col(Alias::new("ended_at")).eq(now))
        .take();
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new(CHILD))
        .columns([Alias::new("parent_id")])
        .select_from(current)?;
    admin.execute(&insert).await?;
    prepare_sparse_indexes(admin).await?;

    let completion = sweep_until_parent_removed(&fixture, rule(CHILDREN), "expired").await;
    assert!(
        !has_row(admin, PARENT, Expr::val("expired")).await?,
        "a sparse expired parent can be removed among many distinct current child keys"
    );
    for table in [PARENT, CHILD] {
        assert_eq!(
            row_count(admin, table).await?,
            1_500_000,
            "all current parent and child pairs survive sparse expiry"
        );
    }
    completion
}

#[tokio::test]
async fn retention_prunes_children_of_implicit_rowid_keys() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    const LINKS: &[RetentionChild] = &[
        RetentionChild {
            table: CHILD,
            foreign_key: "parent_id",
            parent_key: "RoWiD",
        },
        RetentionChild {
            table: CHILD,
            foreign_key: "parent_id",
            parent_key: "_rowid_",
        },
        RetentionChild {
            table: CHILD,
            foreign_key: "parent_id",
            parent_key: "oid",
        },
    ];
    let fixture = test_database().await?;
    let admin = &fixture.admin;
    seed_children_of_rowid(admin).await?;

    let completion = sweep_until_parent_removed(&fixture, rule(LINKS), "expired").await;
    assert!(
        !has_row(admin, PARENT, Expr::val("expired")).await?,
        "the indexed child of an expired implicit rowid can be removed within bounded writes"
    );
    assert_eq!(
        row_count(admin, CHILD).await?,
        5_000_000,
        "children of the current rowid survive expiry"
    );
    completion
}

async fn seed_children_of_rowid(admin: &DatabaseConnection) -> Result<()> {
    create_parent(admin, false).await?;
    insert_parent(admin, "current", Utc::now()).await?;
    insert_parent(admin, "expired", Utc::now() - TimeDelta::days(2)).await?;
    SchemaManager::new(admin)
        .create_table(
            Table::create()
                .table(Alias::new(CHILD))
                .col(integer(Alias::new("parent_id")))
                .take(),
        )
        .await?;
    let rows = Query::select()
        .expr(Expr::val(1))
        .from(Alias::new("sequence"))
        .from_values(0..10, Alias::new("slots"))
        .take();
    let mut children = Query::insert();
    children
        .into_table(Alias::new(CHILD))
        .columns([Alias::new("parent_id")])
        .select_from(rows)?
        .with_cte(row_numbers(500_000));
    admin.execute(&children).await?;
    admin
        .execute(
            Query::insert()
                .into_table(Alias::new(CHILD))
                .columns([Alias::new("parent_id")])
                .values_panic([2.into()]),
        )
        .await?;
    prepare_sparse_indexes(admin).await?;
    Ok(())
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
        jobs(vec![rule(CHILDREN)], Arc::new(SystemClock)),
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
    drain_expired_key(seed_shared_keys, "shared", &["shared"], ("1", -1)).await
}

#[tokio::test]
async fn retention_drains_children_of_last_expired_key() -> Result<()> {
    let expired = ["other-expired", "matched"];
    drain_expired_key(seed_last_expired_key, "matched", &expired, ("current", 901)).await
}

async fn drain_expired_key(
    seed: impl AsyncFnOnce(&DatabaseConnection) -> Result<()>,
    key: &str,
    expired: &[&str],
    (current_parent, current_child): (&str, i32),
) -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    let fixture = test_database().await?;
    create_logical_link(&fixture.admin).await?;
    seed(&fixture.admin).await?;
    prepare_sparse_indexes(&fixture.admin).await?;

    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule(CHILDREN)], Arc::new(SystemClock)),
    )
    .await?;
    let connection = fixture.database.connection();
    let completion = timeout(Duration::from_secs(60), async {
        while has_row(connection, PARENT, Expr::val(key)).await? {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), DbErr>(())
    })
    .await;
    runner.stop().await;

    let children = Query::select()
        .expr(Expr::val(1))
        .from(Alias::new(CHILD))
        .and_where(Expr::col(Alias::new("parent_id")).eq(key))
        .limit(1)
        .take();
    assert!(
        connection.query_one(&children).await?.is_none(),
        "every child of the expired key qualifies once and is removed"
    );
    for parent in expired {
        assert!(
            !has_row(connection, PARENT, Expr::val(*parent)).await?,
            "expiry continues through every expired parent"
        );
    }
    assert!(
        has_row(connection, PARENT, Expr::val(current_parent)).await?
            && has_row(connection, CHILD, Expr::val(current_child)).await?,
        "current parents and unrelated children survive expiry"
    );
    completion??;
    Ok(())
}

async fn seed_last_expired_key(admin: &DatabaseConnection) -> Result<()> {
    const EXPIRED_PARENTS: i32 = 5_000;
    let now = Utc::now();
    let expired = now - TimeDelta::days(2);
    let number = Expr::col(Alias::new("number"));
    let sequence = Alias::new("sequence");
    let rows = Query::select()
        .expr(
            Expr::case(number.clone().eq(EXPIRED_PARENTS), "matched")
                .case(number.clone().lt(EXPIRED_PARENTS), "other-expired")
                .finally("current"),
        )
        .expr(Expr::case(number.clone().lte(EXPIRED_PARENTS), expired).finally(now))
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
async fn retention_drains_expiry_beside_many_children_in_another_collation() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    const EXPIRED_PARENTS: i32 = 4_000;
    const EXPIRED_CHILDREN: i32 = 5_000;
    const CURRENT_PARENTS: i32 = 200_000;
    let fixture = test_database().await?;
    let admin = &fixture.admin;
    create_parent(admin, false).await?;
    seed_current_and_expired_keys(admin, EXPIRED_PARENTS, EXPIRED_CHILDREN, CURRENT_PARENTS)
        .await?;
    prepare_sparse_indexes(admin).await?;

    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule(CHILDREN)], Arc::new(SystemClock)),
    )
    .await?;
    let completion = timeout(
        Duration::from_secs(60),
        wait_for_rows_at_most(
            admin,
            PARENT,
            i64::from(CURRENT_PARENTS),
            Duration::from_millis(100),
        ),
    )
    .await;
    runner.stop().await;

    let expired_children = Expr::col(Alias::new("id")).lte(EXPIRED_CHILDREN);
    assert_eq!(
        count_where(admin, CHILD, expired_children).await?,
        0,
        "expiry removes every expired child across several committed batches"
    );
    let expired_parents = Expr::col(Alias::new("ended_at")).lt(Utc::now() - TimeDelta::days(1));
    assert_eq!(
        count_where(admin, PARENT, expired_parents).await?,
        0,
        "all expired parents are removed after the child batches finish"
    );
    assert!(
        row_count(admin, PARENT).await? == i64::from(CURRENT_PARENTS)
            && row_count(admin, CHILD).await? == i64::from(CURRENT_PARENTS),
        "the current parents and their children survive expiry"
    );
    completion??;
    Ok(())
}

async fn seed_current_and_expired_keys(
    admin: &DatabaseConnection,
    expired_parents: i32,
    expired_children: i32,
    current_parents: i32,
) -> Result<()> {
    // A declared key would make SQLite's own check scan every child for each deleted parent.
    create_nocase_child(admin, Link::Logical).await?;
    let number = Expr::col(Alias::new("number"));
    let now = Utc::now();
    let parents = Query::select()
        .expr(numbered_key(number.clone()))
        .expr(
            Expr::case(
                number.clone().lte(expired_parents),
                now - TimeDelta::days(2),
            )
            .finally(now),
        )
        .from(Alias::new("sequence"))
        .take();
    let parent_number = Expr::case(
        number.clone().lte(expired_children),
        number.clone().sub(1).modulo(expired_parents).add(1),
    )
    .finally(number.clone().sub(expired_children).add(expired_parents));
    let children = Query::select()
        .expr(number)
        .expr(numbered_key(parent_number.into()))
        .from(Alias::new("sequence"))
        .take();
    let seed = admin.begin().await?;
    let parent_count = expired_parents + current_parents;
    insert_numbered(&seed, PARENT, "ended_at", parent_count, parents).await?;
    let child_count = expired_children + current_parents;
    insert_numbered(&seed, CHILD, "parent_id", child_count, children).await?;
    seed.commit().await?;
    Ok(())
}

#[tokio::test]
async fn retention_prunes_parents_when_a_full_batch_exceeds_the_write_bound() -> Result<()> {
    if backend() != Backend::Sqlite {
        return Ok(());
    }
    const CURRENT_CHILDREN: i32 = 20_000;
    let expired_parents = i32::try_from(JobLimits::default().clean_up)?;
    let fixture = test_database().await?;
    let admin = &fixture.admin;
    create_parent(admin, false).await?;
    // SQLite scans every child for each deleted parent when the child key's collation differs.
    create_nocase_child(admin, Link::ForeignKey).await?;
    let number = Expr::col(Alias::new("number"));
    let parents = Query::select()
        .expr(numbered_key(number.clone()))
        .expr(Expr::val(Utc::now() - TimeDelta::days(2)))
        .from(Alias::new("sequence"))
        .take();
    let children = Query::select()
        .expr(number)
        .expr(Expr::val("current"))
        .from(Alias::new("sequence"))
        .take();
    insert_numbered(admin, PARENT, "ended_at", expired_parents, parents).await?;
    insert_parent(admin, "current", Utc::now()).await?;
    insert_numbered(admin, CHILD, "parent_id", CURRENT_CHILDREN, children).await?;
    prepare_sparse_indexes(admin).await?;

    let runner = JobRunner::start(
        fixture.settings(Arc::new(InProcessLeases::default())),
        jobs(vec![rule(CHILDREN)], Arc::new(SystemClock)),
    )
    .await?;
    let connection = fixture.database.connection();
    let completion = timeout(Duration::from_secs(60), async {
        while row_count(connection, PARENT).await? > 1 {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await;
    runner.stop().await;
    completion.context("retention did not prune expired parents in smaller batches")??;

    assert_eq!(
        row_count(connection, PARENT).await?,
        1,
        "expiry continues in smaller batches when a full batch cannot finish in time"
    );
    assert!(
        has_row(connection, PARENT, Expr::val("current")).await?
            && row_count(connection, CHILD).await? == i64::from(CURRENT_CHILDREN),
        "the current parent and its children survive"
    );
    Ok(())
}

async fn create_nocase_child(admin: &DatabaseConnection, link: Link) -> Result<(), DbErr> {
    let mut table = Table::create();
    table
        .table(Alias::new(CHILD))
        .col(integer(Alias::new("id")).primary_key())
        .col(text(Alias::new("parent_id")).extra("COLLATE NOCASE"));
    if let Link::ForeignKey = link {
        table.foreign_key(
            ForeignKey::create()
                .name("retention_child_parent_id_fkey")
                .from(Alias::new(CHILD), Alias::new("parent_id"))
                .to(Alias::new(PARENT), Alias::new("id"))
                .on_delete(ForeignKeyAction::NoAction),
        );
    }
    SchemaManager::new(admin).create_table(table).await
}

fn numbered_key(number: Expr) -> Expr {
    Func::cust(Alias::new("printf"))
        .args([Expr::val("k-%d"), number])
        .into()
}

async fn insert_numbered(
    admin: &impl ConnectionTrait,
    table: &str,
    column: &str,
    count: i32,
    rows: SelectStatement,
) -> Result<()> {
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new(table))
        .columns([Alias::new("id"), Alias::new(column)]);
    insert.select_from(rows)?.with_cte(row_numbers(count));
    admin.execute(&insert).await?;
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

    wait_for_failed_sweep(&fixture, vec![rule(TWO_CHILDREN)]).await?;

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

async fn wait_for_failed_sweep(fixture: &TestDatabase, rules: Vec<RetentionRule>) -> Result<()> {
    wait_for_failed_sweep_with_limits(fixture, rules, JobLimits::default()).await
}

async fn wait_for_failed_sweep_with_limits(
    fixture: &TestDatabase,
    rules: Vec<RetentionRule>,
    limits: JobLimits,
) -> Result<()> {
    let (report, mut failures) = unbounded_channel();
    let observed: Vec<Arc<dyn Job>> = jobs(rules, Arc::new(SystemClock))
        .into_iter()
        .map(|job| -> Arc<dyn Job> {
            Arc::new(ObservedJob {
                job,
                report: report.clone(),
            })
        })
        .collect();
    let runner = JobRunner::start(
        {
            let mut settings = fixture.settings(Arc::new(InProcessLeases::default()));
            settings.limits = limits;
            settings
        },
        observed,
    )
    .await?;
    let failure = timeout(Duration::from_secs(60), failures.recv()).await;
    runner.stop().await;
    failure
        .context("timed out waiting for a failed retention rule to report its error")?
        .context("a failed retention rule reports its error to the runner")?;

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
    const EXPIRED_PARENTS_SHARING_KEY: i32 = 5_000;
    const CURRENT_PARENTS: i32 = 250_000;
    const CHILDREN_WITH_SHARED_KEY: i32 = 900;
    let sequence = Alias::new("sequence");
    let number = Expr::col(Alias::new("number"));
    let now = Utc::now();
    let seed = admin.begin().await?;
    for (key, time, count) in [
        (
            Expr::val("shared"),
            now - TimeDelta::days(2),
            EXPIRED_PARENTS_SHARING_KEY,
        ),
        (
            number.clone().cast_as(Alias::new("text")),
            now,
            CURRENT_PARENTS,
        ),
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
        insert.select_from(rows)?.with_cte(row_numbers(count));
        seed.execute(&insert).await?;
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
    seed.execute(&insert).await?;
    seed.commit().await?;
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
        .execute_raw(Statement::from_string(
            admin.get_database_backend(),
            "ANALYZE",
        ))
        .await?;
    Ok(())
}

async fn wait_for_rows_at_most(
    connection: &DatabaseConnection,
    table: &str,
    rows: i64,
    interval: Duration,
) -> Result<()> {
    loop {
        match row_count(connection, table).await {
            Ok(count) if count <= rows => return Ok(()),
            // SQLite can refuse another connection's read for a whole busy timeout while retention commits back to back.
            Err(error) if !is_database_timeout(error.as_ref()) => return Err(error),
            _ => sleep(interval).await,
        }
    }
}

async fn count_where(connection: &DatabaseConnection, table: &str, condition: Expr) -> Result<i64> {
    count_rows(
        connection,
        Query::select()
            .from(Alias::new(table))
            .and_where(condition)
            .take(),
    )
    .await
}

async fn row_count(connection: &DatabaseConnection, table: &str) -> Result<i64> {
    count_rows(connection, Query::select().from(Alias::new(table)).take()).await
}

async fn count_rows(connection: &DatabaseConnection, mut rows: SelectStatement) -> Result<i64> {
    rows.expr(Func::count(Expr::col(Asterisk)));
    Ok(connection
        .query_one(&rows)
        .await?
        .context("a row count requires an aggregate result")?
        .try_get_by_index(0)?)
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
