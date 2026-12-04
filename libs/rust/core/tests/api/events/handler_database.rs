use std::future::pending;
use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::Utc;
use lorebay_core::{Event, HandlerFailure, parked_events};
use lorebay_database::{Database, DatabaseTimeout, WriteError};
use sea_orm::sea_query::{Alias, Expr, Func, Query};
use sea_orm::{
    ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, RuntimeErr, SqlxPostgresError,
};
use thiserror::Error;
use tokio::time::timeout;
use uuid::Uuid;

use super::harness::{
    EventsDatabase, KIND, Recorder, WAIT, append, event, eventually, on_both_backends, register,
    start, start_observed, wait_effects,
};
use super::{applied, empty_log};

#[tokio::test(flavor = "multi_thread")]
async fn handler_database_errors_park_and_keep_later_work_moving() {
    on_both_backends(async |db| {
        let events: Vec<_> = (0..5).map(|_| event(KIND, Utc::now())).collect();
        let plain = events[1].id;
        let typed = events[2].id;
        let query = events[3].id;
        let consumer = Arc::new(Recorder {
            check_write: Some(Arc::new(move |tx, event, _| {
                Box::pin(check_constraint(tx, event, [plain, typed]))
            })),
            check_read: Some(Arc::new(move |database, events| {
                Box::pin(check_query(database, events, query))
            })),
            ..Recorder::new("handler_database_errors", 917)
        });
        register(db, consumer.clone()).await;
        append(&db.database, &empty_log(), &events).await.unwrap();
        let (running, finished) = start_observed(db, consumer.clone()).await;
        let continued = tokio::select! {
            () = finished.notified() => false,
            applied = wait_effects(db, consumer.observer, 2) => applied,
        };
        running.stop().await;
        assert!(
            continued && applied(db, consumer.observer).await == [events[0].id, events[4].id],
            "handler-owned database errors roll back the batch and leave later events consumable"
        );
        let expected = [
            (plain, "apply_failed"),
            (typed, "invalid_event:write"),
            (query, "invalid_event:query"),
        ];
        assert_parks(db, consumer.name, expected, 3).await;

        let sentinel = event(KIND, Utc::now());
        append(&db.database, &empty_log(), from_ref(&sentinel)).await.unwrap();
        let (replacement, finished) = start_observed(db, consumer.clone()).await;
        let continued = tokio::select! {
            () = finished.notified() => false,
            applied = wait_effects(db, consumer.observer, 3) => applied,
        };
        replacement.stop().await;
        assert!(
            continued && applied(db, consumer.observer).await == [events[0].id, events[4].id, sentinel.id],
            "a replay that still encounters database errors leaves each failure parked and continues"
        );
        assert_parks(db, consumer.name, expected, 4).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn handler_database_outage_leaves_event_pending_until_recovery() {
    on_both_backends(async |db| {
        for (name, lease, time_out) in [
            ("read_pool_closed", 918, false),
            ("read_timed_out", 919, true),
        ] {
            let closed = db.connect().await.unwrap();
            closed.connection().clone().close().await.unwrap();
            let consumer = Arc::new(Recorder {
                check_read: Some(Arc::new(move |_, _| {
                    Box::pin(unavailable(closed.clone(), time_out))
                })),
                ..Recorder::new(name, lease)
            });
            register(db, consumer.clone()).await;
            let pending = event(KIND, Utc::now());
            append(&db.database, &empty_log(), from_ref(&pending))
                .await
                .unwrap();
            let (running, finished) = start_observed(db, consumer).await;
            let stopped = timeout(WAIT, finished.notified()).await.is_ok();
            running.stop().await;
            assert!(
                stopped
                    && applied(db, name).await.is_empty()
                    && parked_events(db.database.connection(), name)
                        .await
                        .unwrap()
                        .is_empty(),
                "a database outage ends the attempt without applying or parking the event"
            );

            let healthy = start(db, Arc::new(Recorder::new(name, lease))).await;
            let resumed = wait_effects(db, name, 1).await;
            healthy.stop().await;
            assert!(
                resumed && applied(db, name).await == [pending.id],
                "a healthy successor still applies the event at the unchanged checkpoint"
            );
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn handler_write_error_exposes_infrastructure_from_custom_operations() {
    on_both_backends(async |db| {
        for (name, lease, outage) in [
            ("host_operation_closed", 928, WriteOutage::Operation),
            ("host_begin_closed", 929, WriteOutage::Begin),
            ("host_write_timeout", 930, WriteOutage::Timeout),
        ] {
            check_write_outage(db, name, lease, outage).await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn aborted_handler_transaction_parks_event_and_continues() {
    on_both_backends(async |db| {
        let rejected = event(KIND, Utc::now());
        let next = event(KIND, Utc::now());
        let invalid = rejected.id;
        let consumer = Arc::new(Recorder {
            check_write: Some(Arc::new(move |tx, event, _| {
                Box::pin(check_after_rejection(tx, event.id == invalid))
            })),
            ..Recorder::new("aborted_handler_transaction", 931)
        });
        register(db, consumer.clone()).await;
        append(&db.database, &empty_log(), &[rejected, next.clone()])
            .await
            .unwrap();
        let (running, finished) = start_observed(db, consumer.clone()).await;
        let continued = tokio::select! {
            () = finished.notified() => false,
            applied = wait_effects(db, consumer.observer, 1) => applied,
        };
        running.stop().await;
        assert!(
            continued && applied(db, consumer.observer).await == [next.id],
            "a data-rejected transaction parks the event and leaves later events consumable"
        );
        assert_parks(
            db,
            consumer.name,
            [(invalid, "invalid_event:after_constraint")],
            3,
        )
        .await;
    })
    .await;
}

#[derive(Clone, Copy)]
enum WriteOutage {
    Begin,
    Operation,
    Timeout,
}

#[derive(Debug, Error)]
#[error("handler query failed: {0}")]
struct HostWriteFailure(#[from] DbErr);

async fn check_write_outage(
    db: &EventsDatabase,
    name: &'static str,
    lease: i32,
    outage: WriteOutage,
) {
    let closed = db.connect().await.unwrap();
    closed.connection().clone().close().await.unwrap();
    let consumer = Arc::new(Recorder {
        check_read: Some(Arc::new(move |database, _| {
            Box::pin(host_write_outage(database, closed.clone(), outage))
        })),
        ..Recorder::new(name, lease)
    });
    register(db, consumer.clone()).await;
    let input = event(KIND, Utc::now());
    append(&db.database, &empty_log(), from_ref(&input))
        .await
        .unwrap();
    let (running, finished) = start_observed(db, consumer).await;
    let connection = db.database.connection();
    let stopped = tokio::select! {
        result = timeout(WAIT, finished.notified()) => result.is_ok(),
        _ = eventually(WAIT, async || parked_events(connection, name).await.is_ok_and(|rows| !rows.is_empty())) => false,
    };
    running.stop().await;
    assert!(
        stopped
            && applied(db, name).await.is_empty()
            && parked_events(connection, name).await.unwrap().is_empty(),
        "a typed handler error cannot turn an infrastructure failure in a custom write into a parked event"
    );

    let healthy = start(db, Arc::new(Recorder::new(name, lease))).await;
    let resumed = wait_effects(db, name, 1).await;
    healthy.stop().await;
    assert!(
        resumed && applied(db, name).await == [input.id],
        "the checkpoint remains available to a recovered handler"
    );
}

async fn host_write_outage(
    database: &Database,
    closed: Database,
    outage: WriteOutage,
) -> Result<()> {
    let result = match outage {
        WriteOutage::Begin => closed.write(async |_| Ok::<_, HostWriteFailure>(())).await,
        WriteOutage::Operation => {
            database
                .write(async |_| {
                    closed.connection().ping().await?;
                    Ok::<_, HostWriteFailure>(())
                })
                .await
        }
        WriteOutage::Timeout => {
            database
                .write(async |_| pending::<Result<(), HostWriteFailure>>().await)
                .await
        }
    };
    result.context(HandlerFailure {
        code: "read_failed",
        step: None,
    })
}

async fn check_after_rejection(tx: &DatabaseTransaction, reject: bool) -> Result<()> {
    if !reject {
        return Ok(());
    }

    let original = constraint_insert(tx).await.unwrap_err();
    let select = Query::select().expr(Expr::val(1)).to_owned();
    let next = tx.query_one(&select).await;
    let error = if tx.get_database_backend() == DbBackend::Postgres {
        let error = next.unwrap_err();
        assert!(
            matches!(&error, DbErr::Query(RuntimeErr::SqlxError(driver))
                if driver.as_database_error().and_then(|error| error.try_downcast_ref::<SqlxPostgresError>())
                    .is_some_and(|error| error.code() == "25P02")),
            "a rejected handler statement makes the next PostgreSQL query report the aborted transaction"
        );
        error
    } else {
        assert!(
            next.is_ok(),
            "SQLite leaves the transaction usable after the failed statement"
        );
        original
    };
    Err(error).context(HandlerFailure {
        code: "invalid_event",
        step: Some("after_constraint"),
    })
}

async fn constraint_insert(tx: &DatabaseTransaction) -> Result<(), DbErr> {
    let invalid = Query::insert()
        .into_table(Alias::new("fixture_outbox"))
        .columns([Alias::new("key")])
        .values([Expr::val(Option::<Uuid>::None)])
        .unwrap()
        .to_owned();
    tx.execute(&invalid).await?;
    Ok(())
}

async fn assert_parks<const N: usize>(
    db: &EventsDatabase,
    consumer: &str,
    expected: [(Uuid, &str); N],
    attempts: i32,
) {
    let rows = parked_events(db.database.connection(), consumer)
        .await
        .unwrap();
    assert!(
        rows.iter()
            .map(|row| (
                row.event_id,
                row.error.as_str(),
                row.attempts,
                row.applied_at
            ))
            .eq(expected
                .into_iter()
                .map(|(id, code)| (id, code, attempts, None))),
        "parking preserves typed diagnostics and tracks attempts without marking the failures applied"
    );
}

async fn check_constraint(
    tx: &DatabaseTransaction,
    event: &Event,
    [plain, typed]: [Uuid; 2],
) -> Result<()> {
    if event.id == plain || event.id == typed {
        let write = constraint_insert(tx).await;
        if event.id == typed {
            write.context(HandlerFailure {
                code: "invalid_event",
                step: Some("write"),
            })?;
        } else {
            write?;
        }
    }
    Ok(())
}

async fn check_query(database: &Database, events: &[Event], query: Uuid) -> Result<()> {
    if events.iter().any(|event| event.id == query) {
        let invalid = Query::select()
            .expr(Func::cust(Alias::new("missing_event_function")).arg(1_i32))
            .to_owned();
        database
            .write(async |tx| {
                tx.query_one(&invalid).await?;
                Ok::<_, HostWriteFailure>(())
            })
            .await
            .context(HandlerFailure {
                code: "invalid_event",
                step: Some("query"),
            })?;
    }
    Ok(())
}

async fn unavailable(closed: Database, time_out: bool) -> Result<()> {
    let read = if time_out {
        Err(WriteError::Timeout(DatabaseTimeout))
    } else {
        let query = Query::select().expr(Expr::val(1)).to_owned();
        closed
            .connection()
            .query_one(&query)
            .await
            .map(|_| ())
            .map_err(WriteError::Operation)
    };
    read.context(HandlerFailure {
        code: "read_failed",
        step: None,
    })
}
