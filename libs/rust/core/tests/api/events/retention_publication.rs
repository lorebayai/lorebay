use std::slice::from_ref;
use std::sync::Arc;

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{Event, Position, parked_events, read_events};
use tokio::sync::mpsc::unbounded_channel;
use tokio::time::timeout;
use uuid::Uuid;

use super::harness::{
    CommitPause, CommitResult, EventsDatabase, KIND, Recorder, WAIT, append,
    await_committed_events, event, eventually, on_both_backends, register, start, start_at,
    start_retention_at, wait_effects,
};
use super::{empty_log, ids, replay_recorder};

#[tokio::test(flavor = "multi_thread")]
async fn retention_keeps_source_until_live_publication_recovers() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let old = now - TimeDelta::days(100);
        let floor = append_background(db, old).await;
        let target = scoped_event(old);
        let fresh = event(KIND, now);
        let pause = Arc::new(CommitPause::new(CommitResult::Fail));
        let first = Arc::new(Recorder {
            pause: Some(pause.clone()),
            ..Recorder::new("retention_live", 914)
        });
        register(db, first.clone()).await;
        append(&db.database, &empty_log(), from_ref(&target))
            .await
            .unwrap();
        let runner = start_at(db, first, now).await;
        let reached = pause.reached().await;
        append(&db.database, &empty_log(), from_ref(&fresh))
            .await
            .unwrap();
        pause.release();
        let advanced = wait_effects(db, "retention_live", 2).await;
        runner.stop().await;
        assert!(
            reached && advanced,
            "applied progress moves past the old event while its publication is failing"
        );

        assert!(
            retained(db, now, &[floor, target.id, fresh.id]).await,
            "retention deletes old history before the published checkpoint and holds the unpublished source"
        );
        let sentinel = recover(db, Recorder::new("retention_live", 914), &target).await;
        assert!(
            retained(db, now, &[fresh.id, sentinel]).await,
            "retention removes the old source after publication catches up"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retention_keeps_source_until_final_parked_publication_recovers() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let old = now - TimeDelta::days(100);
        append_background(db, old).await;
        let mut target = scoped_event(old);
        target.schema_version = 2;
        let fresh = event(KIND, now);
        let first = Arc::new(Recorder::new("parked_replay", 907));
        register(db, first.clone()).await;
        append(&db.database, &empty_log(), &[target.clone(), fresh.clone()])
            .await
            .unwrap();
        let original = start_at(db, first, old).await;
        assert!(
            wait_effects(db, "parked_replay", 1).await,
            "the consumer parks the old event and applies the later event"
        );
        original.stop().await;

        let pause = Arc::new(CommitPause::new(CommitResult::Fail));
        let replay = Arc::new(Recorder {
            pause: Some(pause.clone()),
            ..replay_recorder()
        });
        let runner = start_at(db, replay, old).await;
        let reached = pause.reached().await;
        pause.stop(runner).await;
        assert!(
            reached && applied_park(db, target.id, old).await,
            "parked completion is old enough for cleanup and its publication is interrupted"
        );
        assert!(
            retained(db, now, &[target.id, fresh.id]).await
                && applied_park(db, target.id, old).await,
            "retention holds both the source and completed park while final publication is pending"
        );
        let sentinel = recover(db, replay_recorder(), &target).await;
        assert!(
            retained(db, now, &[fresh.id, sentinel]).await
                && parked_events(db.database.connection(), "parked_replay")
                    .await
                    .is_ok_and(|rows| rows.is_empty()),
            "retention removes the old source and completed park after final publication recovers"
        );
    })
    .await;
}

async fn append_background(db: &EventsDatabase, old: DateTime<Utc>) -> Uuid {
    let background: Vec<_> = (0..150).map(|_| event(KIND, old)).collect();
    append(&db.database, &empty_log(), &background)
        .await
        .unwrap();
    await_committed_events(db, &ids(&background)).await;
    background.last().unwrap().id
}

async fn applied_park(db: &EventsDatabase, id: Uuid, at: DateTime<Utc>) -> bool {
    parked_events(db.database.connection(), "parked_replay")
        .await
        .is_ok_and(|rows| {
            matches!(rows.as_slice(), [row] if row.event_id == id
                && row.applied_at.is_some_and(|applied| applied.timestamp() == at.timestamp()))
        })
}

async fn retained(db: &EventsDatabase, now: DateTime<Utc>, expected: &[Uuid]) -> bool {
    let runner = start_retention_at(db, now).await;
    let complete = eventually(WAIT, async || {
        read_events(db.database.connection(), Position::START, 1_000)
            .await
            .is_ok_and(|stored| ids(&stored) == expected)
    })
    .await;
    runner.stop().await;
    complete
}

async fn recover(db: &EventsDatabase, consumer: Recorder, target: &Event) -> Uuid {
    let (resyncs, mut received) = unbounded_channel();
    let runner = start(
        db,
        Arc::new(Recorder {
            observer: "retention_successor",
            resyncs: Some(resyncs),
            ..consumer
        }),
    )
    .await;
    let scopes = timeout(WAIT, received.recv()).await;
    let sentinel = event(KIND, Utc::now());
    append(&db.database, &empty_log(), from_ref(&sentinel))
        .await
        .unwrap();
    let continued = wait_effects(db, "retention_successor", 1).await;
    runner.stop().await;
    assert!(
        continued
            && scopes.is_ok_and(|scopes| scopes.is_some_and(|scopes| {
                scopes.contains(&(target.tenant_id.unwrap(), target.refs.space_id))
            })),
        "takeover reconstructs the old source's scope before applying the next event"
    );
    sentinel.id
}

fn scoped_event(at: DateTime<Utc>) -> Event {
    let mut target = event(KIND, at);
    target.refs.space_id = Some(Uuid::now_v7());
    target
}
