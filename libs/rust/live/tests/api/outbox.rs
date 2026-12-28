use std::slice;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{TimeDelta, Utc};
use lorebay_core::{Hint, LiveBus, LiveMessage, Presence, RESYNC_KIND, Scope};
use lorebay_database::{Backend, Database};
use lorebay_jobs::JobRunner;
use lorebay_live::LiveOutboxJob;
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{
    ConnectionTrait, DbErr, SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{TestDatabase, commit, message, test_database};
#[tokio::test]
async fn outbox_job_recovers_aged_hints_when_writer_stops() -> Result<()> {
    let db = test_database().await?;
    let writer = db.bus();
    let target = hint(Scope::All, RESYNC_KIND);
    commit(&db.database, &*writer, slice::from_ref(&target)).await?;
    drop(writer);
    backdate_outbox(&db.database).await?;
    let bus = db.bus();
    let mut stream = bus.subscribe().await?;
    let presence = Presence::builder()
        .stream_id(Uuid::now_v7())
        .person_id(Uuid::now_v7())
        .live_view(Uuid::now_v7())
        .build();
    bus.announce(presence.clone()).await?;
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Presence(presence),
        "a new subscriber receives presence before the job starts"
    );

    let running = JobRunner::start(
        db.runner_settings(),
        vec![Arc::new(LiveOutboxJob::new(bus.clone()))],
    )
    .await?;
    let delivered = message(&mut stream).await;
    running.stop().await;
    assert_eq!(
        delivered.expect("the work runner recovers an aged hint after the writer stops"),
        LiveMessage::Hints(vec![target]),
        "the recovery job preserves the global resync scope and kind"
    );
    bus.drain(&db.database, Duration::ZERO).await?;
    bus.wake().await?;
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Wake,
        "a drain after recovery carries no already-delivered hint"
    );
    assert_idle_drain_skips_sqlite_lock(&db, &bus).await?;
    Ok(())
}

async fn assert_idle_drain_skips_sqlite_lock(
    db: &TestDatabase,
    bus: &Arc<dyn LiveBus>,
) -> Result<()> {
    if db.database.backend() != Backend::Sqlite {
        return Ok(());
    }
    let observer = db.connect_observer().await?;
    let holder = observer
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await?;
    let idle = JobRunner::start(
        db.runner_settings(),
        vec![Arc::new(LiveOutboxJob::new(bus.clone()))],
    )
    .await?;
    sleep(Duration::from_millis(50)).await;
    let idle_drain = timeout(
        Duration::from_millis(200),
        db.bus().drain(&db.database, Duration::ZERO),
    )
    .await;
    let query = Query::select().expr(Expr::val(1)).to_owned();
    let read = timeout(
        Duration::from_millis(200),
        db.database.connection().query_one(&query),
    )
    .await;
    holder.rollback().await?;
    idle.stop().await;
    observer.close().await?;
    idle_drain
        .context("idle InProcessLiveBus::drain blocked SQLite pool while write lock was held")??;
    read.context("idle LiveOutboxJob blocked SQLite pool while write lock was held")??;
    Ok(())
}

async fn backdate_outbox(database: &Database) -> Result<()> {
    database
        .write(async |transaction| {
            let aged = (Utc::now() - TimeDelta::seconds(10)).fixed_offset();
            let update = Query::update()
                .table(Alias::new("live_outbox"))
                .value(Alias::new("created_at"), Expr::val(aged))
                .to_owned();
            let updated = transaction.execute(&update).await?;
            assert_eq!(
                updated.rows_affected(),
                1,
                "the stopped writer left one durable outbox row"
            );
            Ok::<_, DbErr>(())
        })
        .await?;
    Ok(())
}

fn hint(scope: Scope, kind: &str) -> Hint {
    Hint::builder()
        .scope(scope)
        .kinds([kind.to_owned()])
        .build()
}
