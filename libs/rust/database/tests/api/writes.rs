use std::error::Error as StdError;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lorebay_database::{
    Database, DatabaseOptions, SLOW_WRITE, WRITE_BOUND, WriteError, is_database_timeout,
};
use sea_orm::sea_query::error::Error as QueryBuildError;
use sea_orm::sea_query::{
    Alias, CommonTableExpression, Expr, ExprTrait, Func, InsertStatement, Query, UnionType,
    WithClause,
};
use sea_orm::{
    ActiveValue::Set, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, EntityTrait,
    SqliteTransactionMode, Statement, TransactionOptions, TransactionTrait,
};
use thiserror::Error;
use tokio::time::{Instant, sleep, timeout};
use tracing::subscriber::{DefaultGuard, set_default};
use uuid::Uuid;

use crate::helpers::{Backend, backend, child, parent, test_database};

#[tokio::test]
async fn commit_write_rolls_back_small_write_after_idle_deadline() {
    let test = test_database().await;
    let id = Uuid::now_v7();
    let transaction = test.database.begin_write().await.unwrap();
    parent::Entity::insert(parent::ActiveModel { id: Set(id) })
        .exec(&transaction)
        .await
        .unwrap();
    sleep(WRITE_BOUND + Duration::from_millis(100)).await;
    let error = test.database.commit_write(transaction).await.unwrap_err();
    assert!(is_database_timeout(&error), "{error:?}");
    assert!(
        parent::Entity::find_by_id(id)
            .one(&test.admin)
            .await
            .unwrap()
            .is_none()
    );
    test.database
        .write(async |transaction| {
            parent::Entity::insert(parent::ActiveModel { id: Set(id) })
                .exec(transaction)
                .await
        })
        .await
        .unwrap();
    assert!(
        parent::Entity::find_by_id(id)
            .one(&test.admin)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn every_slow_write_is_reported_once_however_it_ends() {
    let test = test_database().await;
    let log = Log::capture();
    let slow = SLOW_WRITE + Duration::from_millis(100);

    test.database
        .write(async |transaction| {
            insert_parent(transaction).await?;
            sleep(slow).await;
            Ok::<_, DbErr>(())
        })
        .await
        .unwrap();
    let committed = test.database.begin_write().await.unwrap();
    insert_parent(&committed).await.unwrap();
    sleep(slow).await;
    test.database.commit_write(committed).await.unwrap();
    let dropped = test.database.begin_write().await.unwrap();
    insert_parent(&dropped).await.unwrap();
    sleep(slow).await;
    drop(dropped);
    let expired = test.database.begin_write().await.unwrap();
    insert_parent(&expired).await.unwrap();
    sleep(WRITE_BOUND + Duration::from_millis(100)).await;
    test.database.commit_write(expired).await.unwrap_err();
    test.database.write(insert_parent).await.unwrap();

    let warnings = log.slow_writes();
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    assert!(
        warnings
            .iter()
            .all(|line| line.contains("table=\"parent\"")),
        "{warnings:?}"
    );
}

#[tokio::test]
async fn write_refused_waiting_for_the_sqlite_lock_is_reported() {
    if backend() != Backend::Sqlite {
        return;
    }
    let test = test_database().await;
    let _held = test
        .admin
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .unwrap();
    let log = Log::capture();

    let error = test.database.begin_write().await.unwrap_err();

    assert!(is_database_timeout(&error), "{error:?}");
    let warnings = log.slow_writes();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("open_ms=0 begin_ms="), "{warnings:?}");
}

async fn insert_parent(transaction: &DatabaseTransaction) -> Result<(), DbErr> {
    parent::Entity::insert(parent::ActiveModel {
        id: Set(Uuid::now_v7()),
    })
    .exec(transaction)
    .await?;
    Ok(())
}

/// What this thread logs while the capture lives.
struct Log {
    lines: Arc<Mutex<Vec<u8>>>,
    _subscriber: DefaultGuard,
}

impl Log {
    fn capture() -> Self {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let writer = LogWriter(Arc::clone(&lines));
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        Self {
            lines,
            _subscriber: set_default(subscriber),
        }
    }

    fn slow_writes(&self) -> Vec<String> {
        String::from_utf8_lossy(&self.lines.lock().unwrap())
            .lines()
            .filter(|line| line.contains("slow write transaction"))
            .map(str::to_owned)
            .collect()
    }
}

#[derive(Clone)]
struct LogWriter(Arc<Mutex<Vec<u8>>>);

impl io::Write for LogWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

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
        is_database_timeout(result.as_ref().unwrap_err()),
        "bounded-write timeouts remain recognizable through their sources"
    );
    assert!(
        matches!(result, Err(WriteError::Timeout(_))),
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
        matches!(result, Err(WriteError::Timeout(_))),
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
        matches!(result, Err(WriteError::Timeout(_))),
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
async fn write_ends_sqlite_work_after_statement_future_is_dropped() {
    if backend() != Backend::Sqlite {
        return;
    }
    let test = test_database().await;
    let statement = slow_parent_insert(Uuid::now_v7())
        .expect("the recursive statement inserts one UUID after consuming the entire sequence");

    let result = test
        .database
        .write(async |transaction| {
            parent::Entity::insert(parent::ActiveModel {
                id: Set(Uuid::now_v7()),
            })
            .exec(transaction)
            .await?;
            let pending = timeout(Duration::from_millis(100), transaction.execute(&statement));
            assert!(
                pending.await.is_err(),
                "dropping the SQL future leaves a statement running on the SQLite worker"
            );
            Ok::<_, DbErr>(())
        })
        .await;

    assert!(
        matches!(result, Err(WriteError::Timeout(_))),
        "commit needs every statement on the transaction to finish within the deadline"
    );
    let rows = parent::Entity::find()
        .all(test.database.connection())
        .await
        .expect("reads remain available after the interrupted write");
    assert!(
        rows.is_empty(),
        "interrupting the running statement rolls back the whole write"
    );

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
        .expect("the interrupted write leaves the pool ready for another write");
}

#[tokio::test]
async fn write_commits_postgres_when_deferred_trigger_runs_past_bound() {
    if backend() != Backend::Postgres {
        return;
    }
    let test = test_database().await;
    install_deferred_commit_trigger(&test.admin)
        .await
        .expect("the commit needs a deferred trigger that runs beyond the work deadline");
    let id = Uuid::now_v7();

    test.database
        .write(async |transaction| {
            parent::Entity::insert(parent::ActiveModel { id: Set(id) })
                .exec(transaction)
                .await
        })
        .await
        .expect("a commit started before the deadline can finish its deferred trigger");

    let child = child::Entity::find_by_id(id)
        .one(test.database.connection())
        .await
        .expect("committed trigger effects are visible through the read pool");
    assert!(
        child.is_some_and(|child| child.parent_id == id),
        "the deferred trigger and parent insert commit together"
    );

    let bounded_id = Uuid::now_v7();
    let result = test
        .database
        .write_with_transaction_timeout(async |transaction| {
            parent::Entity::insert(parent::ActiveModel {
                id: Set(bounded_id),
            })
            .exec(transaction)
            .await
        })
        .await;
    assert!(matches!(result, Err(WriteError::Timeout(_))));
    assert!(
        parent::Entity::find_by_id(bounded_id)
            .one(test.database.connection())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn write_answers_timeout_when_postgres_timeout_setup_stalls() {
    if backend() != Backend::Postgres {
        return;
    }
    let test = test_database().await;
    install_slow_timeout_setup(&test.admin)
        .await
        .expect("the fixture must delay the initial timeout statement on the server");
    let url = format!(
        "{}?options[search_path]=public,pg_catalog",
        test.url.expose()
    );
    let options = DatabaseOptions::from_url(url.into()).expect("the fixture uses Postgres");
    let database = Database::connect(&options)
        .await
        .expect("the runtime can connect before setting a transaction timeout");
    let mut work_started = false;

    let result = database
        .write(async |_| {
            work_started = true;
            Ok::<_, DbErr>(())
        })
        .await;

    assert!(
        !work_started,
        "the callback cannot run when transaction setup fails"
    );
    assert!(
        matches!(result, Err(WriteError::Timeout(_))),
        "the work deadline expires before Postgres reports the setup error"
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

#[tokio::test]
async fn write_exposes_operation_and_database_error_sources() {
    let test = test_database().await;
    let operation = test
        .database
        .write(async |transaction| {
            child::Entity::insert(child::ActiveModel {
                id: Set(Uuid::now_v7()),
                parent_id: Set(Uuid::now_v7()),
            })
            .exec(transaction)
            .await?;
            Ok::<_, QueryError>(())
        })
        .await
        .unwrap_err();
    test.database.connection().clone().close().await.unwrap();
    let database = test
        .database
        .write(async |_| Ok::<_, QueryError>(()))
        .await
        .unwrap_err();

    assert!(
        matches!(operation, WriteError::Operation(_))
            && matches!(database, WriteError::Database(_)),
        "an operation violation and a failure before beginning retain their distinct variants"
    );
    assert_eq!(
        (
            operation
                .source()
                .is_some_and(|cause| cause.is::<QueryError>()),
            database.source().is_some_and(|cause| cause.is::<DbErr>()),
        ),
        (true, true),
        "the error chain retains both operation and database causes"
    );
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

fn slow_parent_insert(id: Uuid) -> Result<InsertStatement, QueryBuildError> {
    let steps = Alias::new("steps");
    let step = Alias::new("step");
    let increment = Query::select()
        .expr(Expr::col(step.clone()).add(1))
        .from(steps.clone())
        .and_where(Expr::col(step.clone()).lt(12_000_000))
        .to_owned();
    let sequence = Query::select()
        .expr(Expr::val(1))
        .union(UnionType::All, increment)
        .to_owned();
    let cte = CommonTableExpression::new()
        .table_name(steps.clone())
        .column(step.clone())
        .query(sequence)
        .to_owned();
    let sum = Query::select()
        .expr(Func::sum(Expr::col(step)))
        .from(steps)
        .to_owned();
    let row = Query::select()
        .expr(Expr::val(id))
        .and_where(Expr::SubQuery(None, Box::new(sum.into())).gt(0))
        .to_owned();
    let mut statement = Query::insert();
    statement
        .into_table(parent::Entity)
        .columns([parent::Column::Id])
        .select_from(row)?
        .with_cte(WithClause::new().recursive(true).cte(cte).to_owned());
    Ok(statement)
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no builder for Postgres functions or deferred constraint triggers"
)]
async fn install_deferred_commit_trigger(admin: &impl ConnectionTrait) -> Result<(), DbErr> {
    for sql in [
        "CREATE FUNCTION insert_child_at_commit() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             PERFORM pg_sleep(1.25);
             INSERT INTO child (id, parent_id) VALUES (NEW.id, NEW.id);
             RETURN NEW;
         END
         $$",
        "CREATE CONSTRAINT TRIGGER insert_child_at_commit AFTER INSERT ON parent
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION insert_child_at_commit()",
    ] {
        admin
            .execute_raw(Statement::from_string(DbBackend::Postgres, sql.to_owned()))
            .await?;
    }
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no builder for Postgres functions"
)]
async fn install_slow_timeout_setup(admin: &impl ConnectionTrait) -> Result<(), DbErr> {
    let sql = "CREATE FUNCTION public.set_config(text, text, boolean) RETURNS text
               LANGUAGE plpgsql AS $$
               BEGIN
                   PERFORM pg_catalog.pg_sleep(1.5);
                   RAISE EXCEPTION 'fixture delayed transaction timeout setup';
               END
               $$";
    admin
        .execute_raw(Statement::from_string(DbBackend::Postgres, sql.to_owned()))
        .await?;
    Ok(())
}
