use std::time::Duration;

use lorebay_database::{WriteError, is_database_timeout};
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{
    ActiveValue::Set, ConnectionTrait, DbErr, EntityTrait, SqliteTransactionMode,
    TransactionOptions, TransactionTrait,
};
use thiserror::Error;
use tokio::time::timeout;
use uuid::Uuid;

use crate::helpers::{Backend, child, parent, test_database};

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
            let write = test.database.write(async |transaction| {
                work_started = true;
                parent::Entity::insert(parent::ActiveModel {
                    id: Set(Uuid::now_v7()),
                })
                .exec(transaction)
                .await?;
                Ok::<_, QueryError>(())
            });
            // SQLite's own busy wait is 5s, so only the configured 1s bound answers in time.
            let result = timeout(Duration::from_secs(4), write)
                .await
                .expect("the write answers while the lock is held");
            lock.rollback()
                .await
                .expect("the first writer can release the lock");
            assert!(
                !work_started,
                "SQLite claims the write lock before invoking work"
            );
            result
        }
    };
    assert!(
        is_database_timeout(result.as_ref().unwrap_err()),
        "bounded-write timeouts remain recognizable through their sources"
    );
    assert!(
        matches!(result, Err(WriteError::Timeout(_))),
        "callers can retry a database timeout"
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
    if let Err(WriteError::Operation(error)) = &result {
        assert!(
            !is_database_timeout(error),
            "constraint failures retain their non-timeout classification"
        );
    }
    let child = child::Entity::find_by_id(id)
        .one(test.database.connection())
        .await
        .expect("reads remain available after the failed write");
    assert!(child.is_none(), "a child needs an existing parent");
}

#[derive(Debug, Error)]
#[error("the operation could not run its query")]
struct QueryError(#[from] DbErr);
