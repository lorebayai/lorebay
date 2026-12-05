use std::future::Future;
use std::slice;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use anyhow::{Result, bail};
use chrono::{TimeDelta, Utc};
use futures_util::{FutureExt, StreamExt};
use lorebay_core::{Hint, LiveBus, LiveMessage, Presence, RESYNC_KIND, Resync, Scope};
use lorebay_database::{Backend, Database, WriteError};
use lorebay_jobs::JobRunner;
use lorebay_live::{InProcessLiveBus, LiveOutboxJob};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, DbErr};
use tokio::sync::oneshot;
use tokio::time::timeout;
use uuid::Uuid;

use crate::helpers::{PublishError, WAIT, commit, message, test_database};
#[cfg(feature = "postgres")]
use crate::postgres::{PostgresCommitGate, hold_trigger};

#[tokio::test]
async fn drain_delivers_committed_hints_when_publisher_rolls_back_another() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let mut stream = bus.subscribe().await?;
    bus.wake().await?;
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Wake,
        "an open subscriber receives a direct wake"
    );

    let tenant_id = Uuid::now_v7();
    let discarded = [hint(Scope::Tenant { tenant_id }, "file")];
    let rollback = db
        .database
        .write(async |transaction| {
            bus.publish(transaction, &discarded).await?;
            assert!(
                stream.next().now_or_never().is_none(),
                "a publisher's open transaction cannot send a hint"
            );
            Err::<(), _>(PublishError::Rollback)
        })
        .await;
    assert!(
        matches!(rollback, Err(WriteError::Operation(PublishError::Rollback))),
        "the publisher reaches its deliberate rollback after writing the hint"
    );

    let wildcard = [hint(Scope::All, "file")];
    let rejected = commit(&db.database, &*bus, &wildcard).await;
    assert!(
        rejected.is_err(),
        "only a resync kind may target every stream"
    );

    let target = hint(Scope::Tenant { tenant_id }, "task");
    commit(&db.database, &*bus, slice::from_ref(&target)).await?;
    bus.drain(&db.database, Duration::ZERO).await?;
    bus.wake().await?;
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Hints(vec![target]),
        "drain delivers the committed hint alone before the next direct wake"
    );
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Wake,
        "the rolled-back transaction sent no separate hint"
    );
    Ok(())
}

#[tokio::test]
async fn drain_delivers_committing_claim_when_caller_cancels() -> Result<()> {
    let db = test_database().await?;
    cancellation_keeps_claim(&db.database, &InProcessLiveBus::default()).await
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn drain_delivers_postgres_claim_when_caller_cancels() -> Result<()> {
    let db = test_database().await?;
    if db.database.backend() == Backend::Postgres {
        cancellation_keeps_claim(&db.database, &*db.bus()).await?;
    }
    Ok(())
}

async fn cancellation_keeps_claim(database: &Database, bus: &dyn LiveBus) -> Result<()> {
    let mut stream = bus.subscribe().await?;
    let target = hint(
        Scope::Tenant {
            tenant_id: Uuid::now_v7(),
        },
        "task",
    );
    commit(database, bus, slice::from_ref(&target)).await?;
    bus.wake().await?;
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Wake,
        "an open subscriber receives a direct wake before the drain"
    );

    match database.backend() {
        #[cfg(feature = "postgres")]
        Backend::Postgres => cancel_postgres_commit(database, bus).await?,
        #[cfg(not(feature = "postgres"))]
        Backend::Postgres => bail!("the PostgreSQL scenario requires its backend feature"),
        Backend::Sqlite => cancel_sqlite_commit(database, bus).await?,
    }

    timeout(WAIT, bus.drain(database, Duration::ZERO)).await??;
    bus.wake().await?;
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Hints(vec![target]),
        "after a cancelled claim starts committing, a later successful drain accounts for its hint"
    );
    assert_eq!(
        message(&mut stream).await?,
        LiveMessage::Wake,
        "a cancelled caller's commit leads to one handoff"
    );
    Ok(())
}

#[tokio::test]
async fn drain_hands_off_every_eligible_row_when_claims_span_batches() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let mut stream = bus.subscribe().await?;
    let tenant_id = Uuid::now_v7();
    let space = Scope::Space {
        tenant_id,
        space_id: Uuid::now_v7(),
    };
    let background: Vec<_> = (0..250)
        .flat_map(|_| [hint(space, "task"), hint(space, "goal")])
        .collect();
    commit(&db.database, &*bus, &background).await?;
    let target = hint(
        Scope::Account {
            account_id: Uuid::now_v7(),
        },
        "person",
    );
    commit(&db.database, &*bus, slice::from_ref(&target)).await?;

    bus.drain(&db.database, Duration::ZERO).await?;
    bus.wake().await?;
    let mut seen = Vec::new();
    loop {
        match message(&mut stream).await? {
            LiveMessage::Hints(hints) => seen.extend(hints),
            LiveMessage::Wake => break,
            other => panic!("a drained outbox carries hints before the wake: {other:?}"),
        }
    }

    assert_eq!(
        seen,
        vec![
            Hint::builder()
                .scope(space)
                .kinds(["goal".to_owned(), "task".to_owned()])
                .build(),
            target,
        ],
        "one drain hands off the second claim even when the first collapses to one scope"
    );
    Ok(())
}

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
    Ok(())
}

#[tokio::test]
async fn subscribe_yields_resync_when_receiver_lags() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let mut slow = bus.subscribe().await?;
    let mut current = bus.subscribe().await?;
    for _ in 0..1_025 {
        bus.wake().await?;
        assert_eq!(
            message(&mut current).await?,
            LiveMessage::Wake,
            "a subscriber keeping up continues receiving wakes"
        );
    }
    assert_eq!(
        message(&mut slow).await?,
        LiveMessage::Resync(Resync::All),
        "a subscriber that missed messages refetches all its scopes"
    );
    assert_eq!(
        message(&mut slow).await?,
        LiveMessage::Wake,
        "a lagged subscriber continues receiving new messages"
    );
    Ok(())
}

async fn backdate_outbox(database: &Database) -> Result<()> {
    database
        .write(async |transaction| {
            let old = (Utc::now() - TimeDelta::seconds(10)).fixed_offset();
            let update = Query::update()
                .table(Alias::new("live_outbox"))
                .value(Alias::new("created_at"), Expr::val(old))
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

async fn cancel_at_commit(
    database: &Database,
    bus: &dyn LiveBus,
    committing: impl Future<Output = Result<()>>,
) -> Result<()> {
    tokio::select! {
        result = timeout(WAIT, committing) => result?,
        result = bus.drain(database, Duration::ZERO) => {
            result?;
            bail!("the commit barrier holds the drain open")
        }
    }
}

async fn cancel_sqlite_commit(database: &Database, bus: &dyn LiveBus) -> Result<()> {
    let (at_commit, committing) = oneshot::channel();
    let (release, released) = mpsc::channel();
    let mut connection = database
        .connection()
        .get_sqlite_connection_pool()
        .acquire()
        .await?;
    let mut at_commit = Some(at_commit);
    connection.lock_handle().await?.set_commit_hook(move || {
        at_commit
            .take()
            .is_none_or(|signal| signal.send(()).is_ok() && released.recv_timeout(WAIT).is_ok())
    });
    drop(connection);

    let cancelled = cancel_at_commit(database, bus, async {
        committing.await?;
        Ok(())
    })
    .await;
    release.send(())?;
    cancelled
}

#[cfg(feature = "postgres")]
async fn cancel_postgres_commit(database: &Database, bus: &dyn LiveBus) -> Result<()> {
    hold_trigger(database).await?;
    let gate = PostgresCommitGate::hold(database).await?;
    let cancelled = cancel_at_commit(database, bus, gate.wait(database)).await;
    gate.release().await?;
    cancelled
}

fn hint(scope: Scope, kind: &str) -> Hint {
    Hint::builder()
        .scope(scope)
        .kinds([kind.to_owned()])
        .build()
}
