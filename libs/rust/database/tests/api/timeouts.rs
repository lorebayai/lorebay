use std::io;
use std::time::Duration;

use anyhow::Context;
use lorebay_database::is_database_timeout;
use sea_orm::sea_query::{Alias, Expr, Func, Query};
use sea_orm::{
    ActiveValue::Set, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, RuntimeErr,
    SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

#[cfg(feature = "postgres")]
use crate::helpers::backend;
use crate::helpers::{Backend, parent, test_database};

#[tokio::test]
async fn pool_waits_past_startup_bound_and_reports_retryable_timeout() {
    let test = test_database().await;
    let connections = match test.database.backend() {
        Backend::Postgres => 10,
        Backend::Sqlite => 1,
    };
    let mut held = Vec::new();
    for _ in 0..connections {
        held.push(test.database.connection().begin().await.unwrap());
    }
    let release = held.pop().unwrap();
    let query = Query::select().expr(Expr::val(1)).to_owned();
    let (result, ()) = tokio::join!(test.database.connection().query_one(&query), async {
        sleep(Duration::from_secs(6)).await;
        release.rollback().await.unwrap();
    });
    assert!(
        result.unwrap().is_some(),
        "pool waits outlive startup's five seconds"
    );
    held.push(test.database.connection().begin().await.unwrap());

    let error = timeout(
        Duration::from_secs(35),
        test.database.connection().query_one(&query),
    )
    .await
    .expect("pool acquisition has a finite bound")
    .context("reading through a saturated runtime pool")
    .unwrap_err();
    assert!(is_database_timeout(error.as_ref()));
    for transaction in held {
        transaction.rollback().await.unwrap();
    }
    assert!(
        test.database
            .connection()
            .query_one(&query)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn is_database_timeout_recognizes_backend_write_deadline_through_context() {
    let test = test_database().await;
    let error = match test.database.backend() {
        Backend::Postgres => {
            let transaction = test.admin.begin().await.unwrap();
            set_short_postgres_bound(&transaction).await.unwrap();
            let result = transaction
                .query_one(
                    &Query::select()
                        .expr(Func::cust(Alias::new("pg_sleep")).arg(0.1))
                        .to_owned(),
                )
                .await;
            let _ = transaction.rollback().await;
            result.unwrap_err()
        }
        Backend::Sqlite => {
            let lock = test
                .admin
                .begin_with_options(TransactionOptions {
                    sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                    ..Default::default()
                })
                .await
                .unwrap();
            let result = parent::Entity::insert(parent::ActiveModel {
                id: Set(Uuid::now_v7()),
            })
            .exec(test.database.connection())
            .await;
            lock.rollback().await.unwrap();
            result.unwrap_err()
        }
    };
    let error = Err::<(), _>(error)
        .context("the database write exceeded its bound")
        .unwrap_err();
    assert!(is_database_timeout(error.as_ref()));
    assert!(
        test.database
            .connection()
            .query_one(&Query::select().expr(Expr::val(1)).to_owned())
            .await
            .unwrap()
            .is_some()
    );
}

async fn set_short_postgres_bound(transaction: &DatabaseTransaction) -> Result<(), DbErr> {
    transaction
        .execute(
            &Query::select()
                .expr(Func::cust(Alias::new("set_config")).args([
                    "transaction_timeout".into(),
                    "20ms".into(),
                    true.into(),
                ]))
                .to_owned(),
        )
        .await?;
    Ok(())
}

#[test]
fn database_connection_failures_keep_retryable_classification_through_context() {
    for failure in [
        sqlx::Error::PoolClosed,
        sqlx::Error::Io(io::Error::from(io::ErrorKind::ConnectionReset)),
        sqlx::Error::Io(io::Error::from(io::ErrorKind::BrokenPipe)),
    ] {
        let error = DbErr::Query(RuntimeErr::SqlxError(failure.into()));
        let error = anyhow::Error::new(error).context("database operation interrupted");
        assert!(is_database_timeout(error.as_ref()), "{error:#}");
    }
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn postgres_transient_failure_codes_remain_retryable_through_context() {
    if backend() != Backend::Postgres {
        return;
    }
    let test = test_database().await;
    for statement in [
        "DO $$ BEGIN RAISE EXCEPTION USING ERRCODE = '57014'; END; $$",
        "DO $$ BEGIN RAISE EXCEPTION USING ERRCODE = '55P03'; END; $$",
        "DO $$ BEGIN RAISE EXCEPTION USING ERRCODE = '40P01'; END; $$",
        "DO $$ BEGIN RAISE EXCEPTION USING ERRCODE = '08006'; END; $$",
        "DO $$ BEGIN RAISE EXCEPTION USING ERRCODE = '57P01'; END; $$",
        "DO $$ BEGIN RAISE EXCEPTION USING ERRCODE = '57P02'; END; $$",
        "DO $$ BEGIN RAISE EXCEPTION USING ERRCODE = '57P03'; END; $$",
    ] {
        let error = sqlx::query(statement)
            .execute(test.admin.get_postgres_connection_pool())
            .await
            .unwrap_err();
        let error = anyhow::Error::new(DbErr::Exec(RuntimeErr::SqlxError(error.into())))
            .context("backend interrupted the operation");
        assert!(is_database_timeout(error.as_ref()), "{error:#}");
    }
}
