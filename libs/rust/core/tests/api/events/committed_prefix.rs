use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::Utc;
use lorebay_core::{
    Event, EventLog, EventScopes, EventWake, Position, backfill_position, event_scopes,
    head_position, read_events,
};
use lorebay_database::Backend;
use sea_orm::DbErr;
use tokio::sync::oneshot::channel;
use uuid::Uuid;

use super::harness::{
    EventsDatabase, KIND, Recorder, WAIT, append, enqueue_outbox, event, eventually,
    on_both_backends,
};

#[tokio::test(flavor = "multi_thread")]
async fn event_log_resumes_from_committed_prefix() {
    on_both_backends(async |db| {
        let earlier = event(KIND, Utc::now());
        let mut later = event(KIND, Utc::now());
        later.tenant_id = Some(Uuid::from_u128(2));
        later.refs.space_id = Some(Uuid::now_v7());
        let log = EventLog::new(
            vec![Arc::new(Recorder::new("committed_prefix", 916))],
            EventWake::default(),
        );

        let saved = match db.database.backend() {
            Backend::Postgres => read_during_earlier_write(db, &log, &earlier, &later).await,
            Backend::Sqlite => {
                append(&db.database, &log, from_ref(&earlier))
                    .await
                    .unwrap();
                let saved = head_position(db.database.connection()).await.unwrap();
                append(&db.database, &log, from_ref(&later)).await.unwrap();
                saved
            }
        };
        assert_resume(db, &earlier, &later, saved).await;
    })
    .await;
}

async fn read_during_earlier_write(
    db: &EventsDatabase,
    log: &EventLog,
    earlier: &Event,
    later: &Event,
) -> Position {
    let writer = db.connect().await.unwrap();
    let (wrote_host_row, wait_host_row) = channel();
    let (later_committed, wait_later_commit) = channel();
    let (earlier_appended, wait_earlier_append) = channel();
    let (release, wait_release) = channel();
    let held = writer.write(async |transaction| {
        let result = async {
            // A host write gets its transaction ID before the two appends acquire their sequences.
            enqueue_outbox(transaction, earlier.id).await?;
            let _ = wrote_host_row.send(());
            wait_later_commit.await?;
            log.append(transaction, from_ref(earlier)).await?;
            let _ = earlier_appended.send(());
            let _ = wait_release.await;
            Ok::<_, anyhow::Error>(())
        }
        .await;
        result.map_err(|error| DbErr::Custom(format!("{error:#}")))
    });
    let observe = async {
        let observation = async {
            wait_host_row.await?;
            append(&db.database, log, from_ref(later)).await?;
            let _ = later_committed.send(());
            wait_earlier_append.await?;
            observe_committed_prefix(db, later).await
        }
        .await;
        let _ = release.send(());
        observation
    };
    let (earlier_write, observation) = tokio::join!(held, observe);
    earlier_write.unwrap();
    let (events, head, backfill, scopes) = observation.unwrap();
    assert!(events.is_empty(), "log reads stop at the open transaction");
    assert_eq!(
        head,
        Position::START,
        "a saved head cannot skip an open write"
    );
    assert_eq!(
        backfill,
        Position::START,
        "backfill starts before an open write"
    );
    assert!(
        matches!(scopes, EventScopes::Named(scopes) if scopes.is_empty()),
        "scope reads stop at the same committed prefix as log reads"
    );
    head
}

async fn observe_committed_prefix(
    db: &EventsDatabase,
    later: &Event,
) -> Result<(Vec<Event>, Position, Position, EventScopes)> {
    let later_position = db
        .effects("in_write")
        .await?
        .into_iter()
        .find(|effect| effect.event_id == later.id)
        .context("the later append commits its in-write effect before the earlier write ends")?
        .position;
    let connection = db.database.connection();
    Ok((
        read_events(connection, Position::START, 2).await?,
        head_position(connection).await?,
        backfill_position(connection).await?,
        event_scopes(connection, Position::START, later_position, 2).await?,
    ))
}

async fn assert_resume(db: &EventsDatabase, earlier: &Event, later: &Event, saved: Position) {
    let connection = db.database.connection();
    // Another scenario's Postgres transaction can still hold back the snapshot cut.
    assert!(
        eventually(WAIT, async || {
            read_events(connection, Position::START, 2)
                .await
                .is_ok_and(|events| events.len() == 2)
        })
        .await,
        "both appends become visible once every earlier transaction has ended"
    );
    let backfill = backfill_position(connection).await.unwrap();
    let stored = read_events(connection, backfill, 2).await.unwrap();
    assert!(
        matches!(stored.as_slice(), [first, second]
            if first.id == earlier.id && second.id == later.id),
        "the oldest retained position lets backfill read both events in transaction order"
    );
    let [first, second]: &[Event; 2] = stored.as_slice().try_into().unwrap();
    assert!(
        match db.database.backend() {
            Backend::Postgres =>
                first.position.xid > 0
                    && first.position.xid < second.position.xid
                    && first.position.seq > second.position.seq,
            Backend::Sqlite =>
                first.position.xid == 0
                    && second.position.xid == 0
                    && first.position.seq < second.position.seq
                    && saved == first.position,
        },
        "transaction order can reverse sequence order on Postgres, while SQLite serializes both appends"
    );
    let resumed = read_events(connection, saved, 2).await.unwrap();
    let expected = match db.database.backend() {
        Backend::Postgres => stored.as_slice(),
        Backend::Sqlite => from_ref(second),
    };
    assert!(
        resumed == expected,
        "resuming after the saved head reads every newly exposed event"
    );
    let next = read_events(connection, first.position, 1).await.unwrap();
    assert!(
        next == from_ref(second),
        "a resumed page starts after the saved event"
    );
    assert_eq!(
        head_position(connection).await.unwrap(),
        second.position,
        "the last committed event becomes the new head"
    );
}
