use std::time::Duration;

use lorebay_database::{Database, DatabaseOptions, WRITE_BOUND, WriteError};
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{
    ActiveValue::Set, ConnectionTrait, DbErr, EntityTrait, SqliteTransactionMode,
    TransactionOptions, TransactionTrait,
};
use thiserror::Error;
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

use crate::helpers::{Backend, backend, child, parent, test_database};

#[tokio::test]
async fn write_past_bound_answers_timeout() {
    let test = test_database().await;
    let result = match test.database.backend() {
        Backend::Postgres => {
            test.database
                .write(async |transaction| {
                    transaction
                        .query_one(
                            &Query::select()
                                .expr(Func::cust(Alias::new("pg_sleep")).arg(1.5))
                                .to_owned(),
                        )
                        .await?;
                    Ok::<_, QueryError>(())
                })
                .await
        }
        Backend::Sqlite => {
            let lock = test
                .admin
                .begin_with_options(TransactionOptions {
                    sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                    ..Default::default()
                })
                .await
                .expect("a second writer needs an existing write lock");
            let mut work_started = false;
            let (_, result) = tokio::join!(
                async {
                    sleep(Duration::from_millis(1500)).await;
                    lock.rollback()
                        .await
                        .expect("the first writer can release the lock");
                },
                test.database.write(async |transaction| {
                    work_started = true;
                    parent::Entity::insert(parent::ActiveModel {
                        id: Set(Uuid::now_v7()),
                    })
                    .exec(transaction)
                    .await?;
                    Ok::<_, QueryError>(())
                })
            );
            assert!(
                !work_started,
                "SQLite claims the write lock before invoking work"
            );
            result
        }
    };
    assert!(
        matches!(result, Err(WriteError::Timeout)),
        "callers can retry a database timeout"
    );
}

#[tokio::test]
async fn write_ends_work_running_past_bound() {
    let test = test_database().await;
    let result = test
        .database
        .write(async |transaction| {
            let end = Instant::now() + Duration::from_millis(1250);
            while Instant::now() < end {
                parent::Entity::insert(parent::ActiveModel {
                    id: Set(Uuid::now_v7()),
                })
                .exec(transaction)
                .await?;
            }
            Ok::<_, DbErr>(())
        })
        .await;

    assert!(
        matches!(result, Err(WriteError::Timeout)),
        "running statements cannot keep a write open past its bound"
    );
    let rows = parent::Entity::find()
        .all(test.database.connection())
        .await
        .expect("reads remain available after the timed-out write");
    assert!(rows.is_empty(), "a timed-out write rolls back all its rows");

    let retry = test.database.write(async |transaction| {
        parent::Entity::insert(parent::ActiveModel {
            id: Set(Uuid::now_v7()),
        })
        .exec(transaction)
        .await
    });
    timeout(WRITE_BOUND, retry)
        .await
        .expect("the next write can acquire the released lock within the bound")
        .expect("a timed-out write leaves the pool ready for another write");
}

#[tokio::test]
async fn write_ends_work_waiting_past_bound() {
    let test = test_database().await;
    let mut wait_finished = false;
    let result = test
        .database
        .write(async |transaction| {
            parent::Entity::insert(parent::ActiveModel {
                id: Set(Uuid::now_v7()),
            })
            .exec(transaction)
            .await?;
            sleep(Duration::from_millis(1250)).await;
            wait_finished = true;
            Ok::<_, DbErr>(())
        })
        .await;

    assert!(
        matches!(result, Err(WriteError::Timeout)),
        "the write deadline also applies between database statements"
    );
    assert!(
        !wait_finished,
        "the deadline cancels waiting work before it can continue"
    );
    let rows = parent::Entity::find()
        .all(test.database.connection())
        .await
        .expect("reads remain available after the timed-out write");
    assert!(
        rows.is_empty(),
        "waiting past the deadline rolls back earlier rows"
    );
}

#[tokio::test]
async fn write_refuses_row_naming_missing_parent() {
    let test = test_database().await;
    let id = Uuid::now_v7();

    let result = test
        .database
        .write(async |transaction| {
            child::Entity::insert(child::ActiveModel {
                id: Set(id),
                parent_id: Set(Uuid::now_v7()),
            })
            .exec(transaction)
            .await
        })
        .await;

    assert!(
        matches!(result, Err(WriteError::Operation(_))),
        "the foreign key is checked while inserting the child, before commit"
    );
    let child = child::Entity::find_by_id(id)
        .one(test.database.connection())
        .await
        .expect("reads remain available after the failed write");
    assert!(child.is_none(), "a child needs an existing parent");
}

#[tokio::test]
async fn pool_refuses_write_outside_write_on_postgres() {
    if backend() != Backend::Postgres {
        return;
    }
    let test = test_database().await;
    let id = Uuid::now_v7();
    let parent = parent::ActiveModel { id: Set(id) };

    let direct = parent::Entity::insert(parent.clone())
        .exec(test.database.connection())
        .await;
    assert!(
        direct.is_err(),
        "Postgres pool sessions default to read-only"
    );

    test.database
        .write(async |transaction| parent::Entity::insert(parent).exec(transaction).await)
        .await
        .expect("the bounded transaction enables writes");

    let url = test
        .url
        .expose()
        .replacen("postgres://", "postgresql://", 1);
    let options = DatabaseOptions::from_url(url.into()).expect("Postgres accepts both URL schemes");
    let reader = Database::connect(&options)
        .await
        .expect("committed writes are visible from independent pools");
    let row = parent::Entity::find_by_id(id)
        .one(reader.connection())
        .await
        .expect("the runtime pool supports reads");
    assert!(row.is_some(), "a successful write commits its inserted row");
}

#[derive(Debug, Error)]
#[error("the operation could not run its query")]
struct QueryError(#[from] DbErr);
