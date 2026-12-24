use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{
    Event, HandlerFailure, Position, applied_event_ids_in, event_positions_in, parked_events,
    read_events,
};
use lorebay_database::Backend;
use sea_orm::{SqliteTransactionMode, TransactionOptions, TransactionTrait};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::harness::{
    CommitPause, CommitResult, EventsDatabase, KIND, RECOVERY_WAIT, Recorder, Scope, WAIT, append,
    await_committed_events, backlog_event, event, eventually, on_both_backends, register, start,
    start_at, start_observed_at, start_retention_at, wait_effects,
};
use super::{empty_log, ids, park_unsupported, replay_recorder};

#[tokio::test(flavor = "multi_thread")]
async fn retention_keeps_source_until_live_publication_recovers() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let aged = now - TimeDelta::days(100);
        let floor = append_background(db, aged).await;
        let target = scoped_event(aged);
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
        let aged = now - TimeDelta::days(100);
        append_background(db, aged).await;
        let mut target = scoped_event(aged);
        target.schema_version = 2;
        let fresh = event(KIND, now);
        let first = Arc::new(Recorder::new("parked_replay", 907));
        register(db, first.clone()).await;
        append(&db.database, &empty_log(), &[target.clone(), fresh.clone()])
            .await
            .unwrap();
        let positions = positions_without_consumer(db, target.id).await;
        let original = start_at(db, first, aged).await;
        assert!(
            wait_effects(db, "parked_replay", 1).await,
            "the consumer parks the old event and applies the later event"
        );
        original.stop().await;

        assert_replay_applied(db, &positions, None).await;

        let pause = Arc::new(CommitPause::new(CommitResult::Fail));
        let replay = Arc::new(Recorder {
            pause: Some(pause.clone()),
            ..replay_recorder()
        });
        let runner = start_at(db, replay, aged).await;
        let reached = pause.reached().await;
        pause.stop(runner).await;
        assert!(
            reached && applied_park(db, target.id, aged).await,
            "parked completion is old enough for cleanup and its publication is interrupted"
        );
        assert_replay_applied(db, &positions, Some(target.id)).await;
        assert!(
            retained(db, now, &[target.id, fresh.id]).await
                && applied_park(db, target.id, aged).await,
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
        assert!(
            event_positions_in(db.database.connection(), &[target.id])
                .await
                .unwrap()
                .is_empty()
        );
        assert_replay_applied(db, &positions, Some(target.id)).await;
    })
    .await;
}

async fn positions_without_consumer(db: &EventsDatabase, event: Uuid) -> BTreeMap<Uuid, Position> {
    let positions = event_positions_in(db.database.connection(), &[event, event])
        .await
        .unwrap();
    assert_eq!(positions.len(), 1);
    assert!(
        applied_event_ids_in(db.database.connection(), "not_registered", &positions)
            .await
            .unwrap()
            .is_empty()
    );
    positions
}

async fn assert_replay_applied(
    db: &EventsDatabase,
    positions: &BTreeMap<Uuid, Position>,
    expected: Option<Uuid>,
) {
    assert_eq!(
        applied_event_ids_in(db.database.connection(), "parked_replay", positions)
            .await
            .unwrap(),
        expected.into_iter().collect(),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn live_publication_retries_without_restarting_or_blocking_later_work() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let aged = now - TimeDelta::days(100);
        let floor = append_background(db, aged).await;
        let mut target = scoped_event(aged);
        target.recipients = vec![Uuid::from_u128(10), Uuid::from_u128(20)];
        let recent = event(KIND, now);
        let pause = Arc::new(CommitPause::new(CommitResult::FailFirst));
        let (resyncs, mut received) = unbounded_channel();
        let consumer = Arc::new(Recorder {
            outbox: true,
            pause: Some(pause.clone()),
            resyncs: Some(resyncs),
            ..Recorder::new("recover_live", 925)
        });
        register(db, consumer.clone()).await;
        let (runner, finished) = start_observed_at(db, consumer, aged).await;
        append(&db.database, &empty_log(), from_ref(&target))
            .await
            .unwrap();
        drain_while_publishing(db, &pause).await;
        assert!(
            pause.resync_failed().await,
            "the idle lease holder tries to resync after the failed drain"
        );

        assert_live_drain(db, &target, &recent).await;
        assert!(
            retained(db, now, &[floor, target.id, recent.id]).await,
            "a later successful drain cannot release the source of the earlier gap"
        );
        pause.allow_resync();
        assert!(
            timeout(RECOVERY_WAIT, received.recv())
                .await
                .is_ok_and(|value| {
                    value.is_some_and(|scopes| scopes.contains(&scope(&target)))
                })
                && retained(db, now, &[recent.id]).await,
            "resync reconstructs the lost scope and its durable acknowledgement releases retention"
        );
        assert_sqlite_lock_recovery(db, now).await;
        let stopped = timeout(Duration::ZERO, finished.notified()).await.is_ok();
        runner.stop().await;
        assert!(
            !stopped,
            "publication recovers in the original job run and epoch"
        );
    })
    .await;
}

async fn assert_sqlite_lock_recovery(db: &EventsDatabase, now: DateTime<Utc>) {
    if db.database.backend() != Backend::Sqlite {
        return;
    }
    let locker = db.connect().await.unwrap();
    let lock_target = scoped_event(now);
    append(&db.database, &empty_log(), from_ref(&lock_target))
        .await
        .unwrap();
    let holder = locker
        .connection()
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .unwrap();
    sleep(Duration::from_millis(1600)).await;
    holder.rollback().await.unwrap();
    locker.connection().clone().close().await.unwrap();
    assert!(
        wait_effects(db, "recover_live", 4).await,
        "consumer catches up after SQLite write lock clears"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn live_publication_recovers_skipped_scopes_without_takeover() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let mut skipped = scoped_event(now - TimeDelta::seconds(2));
        skipped.kind = "task.unhandled".into();
        let pause = Arc::new(CommitPause::new(CommitResult::FailFirst));
        let (resyncs, mut received) = unbounded_channel();
        let consumer = Arc::new(Recorder {
            outbox: true,
            pause: Some(pause.clone()),
            skip_after: Some(Duration::from_secs(1)),
            resyncs: Some(resyncs),
            ..Recorder::new("recover_skip", 926)
        });
        register(db, consumer.clone()).await;
        let (runner, finished) = start_observed_at(db, consumer, now).await;
        append(&db.database, &empty_log(), from_ref(&skipped))
            .await
            .unwrap();
        drain_while_publishing(db, &pause).await;
        assert!(
            pause.resync_failed().await,
            "a failed skip publication schedules recovery in the active lease"
        );
        pause.allow_resync();
        let reconstructed = timeout(RECOVERY_WAIT, received.recv())
            .await
            .is_ok_and(|value| value == Some(vec![scope(&skipped)]));
        let restarted = timeout(Duration::ZERO, finished.notified()).await.is_ok();
        runner.stop().await;
        assert!(
            reconstructed && !restarted,
            "recovery reconstructs skipped scopes even for unhandled kinds in the original job run"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn takeover_retries_publication_before_applying_fresh_work() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let target = scoped_event(now);
        let fresh = scoped_event(now);
        let pause = Arc::new(CommitPause::new(CommitResult::FailFirst));
        let original = Arc::new(Recorder {
            pause: Some(pause.clone()),
            ..Recorder::new("recover_takeover", 927)
        });
        register(db, original.clone()).await;
        append(&db.database, &empty_log(), from_ref(&target)).await.unwrap();
        let runner = start_at(db, original, now).await;
        let reached = pause.reached().await;
        pause.stop(runner).await;
        assert!(reached, "the old holder stops between applying and acknowledging publication");

        append(&db.database, &empty_log(), from_ref(&fresh)).await.unwrap();
        await_committed_events(db, &[target.id, fresh.id]).await;
        let (resyncs, mut received) = unbounded_channel();
        let successor = Arc::new(Recorder {
            observer: "recover_successor",
            pause: Some(pause.clone()),
            resyncs: Some(resyncs),
            ..Recorder::new("recover_takeover", 927)
        });
        let (runner, finished) = start_observed_at(db, successor, now).await;
        let failed_twice = pause.resync_failed().await && pause.resync_failed().await;
        let no_fresh_effect = db.effects("recover_successor").await.unwrap().is_empty();
        pause.allow_resync();
        let prior_scope = timeout(RECOVERY_WAIT, received.recv()).await
            .is_ok_and(|value| value == Some(vec![scope(&target)]));
        let continued = wait_effects(db, "recover_successor", 1).await;
        let restarted = timeout(Duration::ZERO, finished.notified()).await.is_ok();
        runner.stop().await;
        assert!(
            failed_twice && no_fresh_effect && prior_scope && continued && !restarted,
            "the successor retries under one epoch and resyncs the inherited scope before applying the committed fresh event"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn takeover_recovers_inherited_park_before_replay_or_fresh_effects() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let target = replay_input(now, true);
        let fresh = scoped_event(now);
        park_unsupported(db, &target).await;
        let pause = Arc::new(CommitPause::new(CommitResult::FailFirst));
        leave_partial_park_unpublished(db, &target, &pause).await;

        append(&db.database, &empty_log(), from_ref(&fresh)).await.unwrap();
        await_committed_events(db, &[target.id, fresh.id]).await;
        let (resyncs, mut received) = unbounded_channel();
        let successor = Arc::new(Recorder {
            observer: "park_takeover_successor",
            pause: Some(pause.clone()),
            resyncs: Some(resyncs),
            ..replay_recorder()
        });
        let (runner, finished) = start_observed_at(db, successor, now).await;
        let failed_twice = pause.resync_failed().await && pause.resync_failed().await;
        let no_later_effects = db.effects("park_takeover_successor").await.unwrap().is_empty();
        let pending = parked_events(db.database.connection(), "parked_replay").await.unwrap();
        pause.allow_resync();
        let prior_scope = timeout(RECOVERY_WAIT, received.recv()).await
            .is_ok_and(|value| value == Some(vec![scope(&target)]));
        let continued = wait_effects(db, "park_takeover_successor", 2).await;
        let restarted = timeout(Duration::ZERO, finished.notified()).await.is_ok();
        runner.stop().await;
        let effects = db.effects("park_takeover_successor").await.unwrap();
        assert!(
            failed_twice && no_later_effects && prior_scope && !restarted
                && matches!(pending.as_slice(), [row] if row.attempts == 0 && row.applied_at.is_none()),
            "inherited replay publication gates all new effects without restarting the successor or counting a failed application"
        );
        assert!(
            continued && effects.iter().map(|effect| (effect.event_id, effect.recipient_id))
                .eq([(target.id, target.recipients.last().copied()), (fresh.id, None)]),
            "after resync the successor resumes at the next recipient before applying fresh work"
        );
    })
    .await;
}

async fn leave_partial_park_unpublished(
    db: &EventsDatabase,
    target: &Event,
    pause: &Arc<CommitPause>,
) {
    let predecessor = Arc::new(Recorder {
        observer: "park_takeover_predecessor",
        pause: Some(pause.clone()),
        ..replay_recorder()
    });
    let runner = start(db, predecessor).await;
    let reached = pause.reached().await;
    pause.stop(runner).await;
    assert!(
        reached
            && matches!(db.effects("park_takeover_predecessor").await.unwrap().as_slice(),
            [effect] if effect.event_id == target.id && effect.recipient_id == target.recipients.first().copied()),
        "the predecessor commits one parked recipient and stops before acknowledging it"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn parked_publication_recovers_partial_and_final_gaps_in_one_lease() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let aged = now - TimeDelta::days(100);
        let complete = replay_input(aged, false);
        let partial = replay_input(aged, true);
        let fresh = event(KIND, now);
        park_both(db, [&complete, &partial], &fresh).await;

        let (resyncs, mut received) = unbounded_channel();
        let pause = Arc::new(CommitPause::new(CommitResult::Fail));
        let consumer = blocked_replay(&partial, pause.clone(), resyncs);
        let (runner, finished) = start_observed_at(db, Arc::new(consumer), aged).await;
        drain_while_publishing(db, &pause).await;
        assert!(
            pause.resync_failed().await,
            "the same holder tries to repair failed parked publication"
        );
        assert!(
            retained(db, now, &[complete.id, partial.id, fresh.id]).await,
            "retention holds the completed replay until its publication is acknowledged"
        );
        pause.allow_resync();
        let recovered = timeout(RECOVERY_WAIT, async {
            let mut observed = BTreeSet::new();
            while !observed.contains(&scope(&complete)) || !observed.contains(&scope(&partial)) {
                observed.extend(received.recv().await.unwrap());
            }
        })
        .await
        .is_ok();
        assert!(
            recovered && retained(db, now, &[partial.id, fresh.id]).await,
            "the holder reconstructs both scopes, releasing only the completed replay"
        );
        assert!(
            timeout(Duration::ZERO, finished.notified()).await.is_err(),
            "publication recovers under the original epoch"
        );
        runner.stop().await;
        assert_partial_replay_remains_pending(db, &partial).await;
    })
    .await;
}

async fn assert_live_drain(db: &EventsDatabase, target: &Event, recent: &Event) {
    append(&db.database, &empty_log(), from_ref(recent))
        .await
        .unwrap();
    assert!(
        wait_effects(db, "recover_live", 3).await
            && db
                .effects("recover_live")
                .await
                .unwrap()
                .iter()
                .map(|effect| (effect.event_id, effect.recipient_id))
                .eq([
                    (target.id, Some(target.recipients[0])),
                    (target.id, Some(target.recipients[1])),
                    (recent.id, None),
                ])
            && eventually(WAIT, async || db.outbox_is_empty().await.unwrap()).await,
        "a further event commits and publishes while resync remains unavailable"
    );
}

async fn drain_while_publishing(db: &EventsDatabase, pause: &CommitPause) {
    let reached = pause.reached().await;
    let drained = reached && db.drain_outbox().await.is_ok_and(|count| count == 1);
    pause.release();
    assert!(
        drained,
        "an independent drain removes the hint after its effect commits and before publication resumes"
    );
}

async fn park_both(db: &EventsDatabase, parked: [&Event; 2], fresh: &Event) {
    let events = [parked[0].clone(), parked[1].clone(), fresh.clone()];
    let original = Arc::new(Recorder::new("parked_replay", 907));
    register(db, original.clone()).await;
    append(&db.database, &empty_log(), &events).await.unwrap();
    let runner = start(db, original).await;
    let applied = wait_effects(db, "parked_replay", 1).await;
    runner.stop().await;
    assert!(
        applied,
        "the unsupported versions park before the later event applies"
    );
}

fn replay_input(aged: DateTime<Utc>, fan_out: bool) -> Event {
    let mut event = scoped_event(aged);
    event.schema_version = 2;
    if fan_out {
        event.recipients = vec![Uuid::from_u128(10), Uuid::from_u128(20)];
    }
    event
}

fn blocked_replay(
    partial: &Event,
    pause: Arc<CommitPause>,
    resyncs: UnboundedSender<Vec<Scope>>,
) -> Recorder {
    let id = partial.id;
    Recorder {
        observer: "park_recovery",
        pause: Some(pause),
        outbox: true,
        resyncs: Some(resyncs),
        check_write: Some(Arc::new(move |_, event, after| {
            Box::pin(async move {
                if event.id == id && after.is_some() {
                    return Err(HandlerFailure {
                        code: "recipient_unavailable",
                        step: None,
                    }
                    .into());
                }
                Ok(())
            })
        })),
        ..replay_recorder()
    }
}

async fn assert_partial_replay_remains_pending(db: &EventsDatabase, partial: &Event) {
    let rows = parked_events(db.database.connection(), "parked_replay")
        .await
        .unwrap();
    assert!(
        matches!(rows.as_slice(), [row] if row.event_id == partial.id
            && row.applied_at.is_none() && row.attempts == 1),
        "publication recovery never retries the still-failing application"
    );
    let (resyncs, mut received) = unbounded_channel();
    let successor = start(
        db,
        Arc::new(Recorder {
            observer: "park_recovery_successor",
            resyncs: Some(resyncs),
            ..replay_recorder()
        }),
    )
    .await;
    let applied = wait_effects(db, "park_recovery_successor", 1).await;
    successor.stop().await;
    assert!(
        applied
            && received.try_recv().is_err()
            && matches!(db.effects("park_recovery_successor").await.unwrap().as_slice(),
                [effect] if effect.event_id == partial.id && effect.recipient_id == partial.recipients.last().copied()),
        "the successor resumes the missing recipient without re-publishing the acknowledged first part"
    );
}

fn scope(event: &Event) -> Scope {
    (event.tenant_id.unwrap(), event.refs.space_id)
}

async fn append_background(db: &EventsDatabase, aged: DateTime<Utc>) -> Uuid {
    let background: Vec<_> = (0..150).map(|_| event(KIND, aged)).collect();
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
    let mut target = backlog_event(KIND, at);
    target.refs.space_id = Some(Uuid::now_v7());
    target
}
