use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use chrono::Utc;
use lorebay_core::{
    EventLog, EventWake, FactName, Position, cancel_task, keep_moment_facts, read_events,
};
use lorebay_database::is_database_timeout;
use sea_orm::{ConnectionTrait, DatabaseConnection, TransactionTrait};
use uuid::Uuid;

use super::super::helpers::{Fixture, Gates, target, with_postgres, with_sqlite};
use super::harness::{KIND, append, event, on_both_backends};
use super::writer_parity::{plan, stop};

#[tokio::test(flavor = "multi_thread")]
async fn cancel_task_reads_as_often_for_many_planned_tasks_as_for_few() {
    with_sqlite(async |fixture, _| assert_reads(fixture).await).await;
    with_postgres(assert_reads).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn append_keeps_order_of_more_events_than_one_statement_binds() {
    on_both_backends(async |db| {
        let events: Vec<_> = (0..2_500).map(|_| event(KIND, Utc::now())).collect();
        let log = EventLog::new(Vec::new(), EventWake::default());

        append(&db.database, &log, &events).await.unwrap();

        let stored = read_events(db.database.connection(), Position::START, 3_000).await;
        assert!(
            stored
                .unwrap()
                .iter()
                .map(|event| event.id)
                .eq(events.iter().map(|event| event.id))
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn keep_moment_facts_reports_database_timeout_of_tombstone_read() {
    with_postgres(assert_tombstone_timeout).await;
}

#[expect(clippy::disallowed_methods, reason = "no query builder locks a table")]
async fn assert_tombstone_timeout(fixture: &Fixture) {
    let lock = fixture.database.begin().await.unwrap();
    lock.execute_unprepared("LOCK TABLE erasure_tombstones")
        .await
        .unwrap();
    let write = fixture.runtime.begin_write().await.unwrap();
    let moment = event(KIND, Utc::now());
    let name = FactName {
        name: "Team".to_owned(),
        scopes: Vec::new(),
    };
    let names = BTreeMap::from([(Uuid::now_v7(), name)]);

    let error = keep_moment_facts(&write, &moment, &names).await;

    assert!(is_database_timeout(&error.unwrap_err()));
    lock.rollback().await.unwrap();
}

async fn assert_reads(fixture: &Fixture) {
    fixture.space().await;

    let few = cancel_reads(fixture, 2).await;
    let many = cancel_reads(fixture, 20).await;

    assert_eq!(many, few, "reads for 20 planned tasks and for 2");
}

async fn cancel_reads(fixture: &Fixture, planned: usize) -> usize {
    let root = fixture.task("Root").await;
    for _ in 0..planned {
        plan(fixture, &fixture.agent, &root, "Step").await;
    }
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    let mut connection: DatabaseConnection = fixture.database.clone();
    connection.set_metric_callback(move |info| {
        if info.statement.sql.starts_with("SELECT") {
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    let state = fixture.state_on(&connection, Gates::default());
    state
        .run_write(async |write| cancel_task(write, &fixture.agent, target(&root), stop()).await)
        .await
        .unwrap();
    reads.load(Ordering::Relaxed)
}
