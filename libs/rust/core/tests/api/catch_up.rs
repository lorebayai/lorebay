use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io;
use std::iter::once;
use std::mem::take;
use std::slice::from_ref;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tokio::task::yield_now;
use tokio::time::timeout;

use anyhow::{Result, anyhow};
use chrono::{DateTime, TimeDelta, Timelike, Utc};
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::BoxStream;
use lorebay_config::Checks;
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallOperation, CallTarget, Caller, CallerPolicy,
    DisplayNameChange, Event, EventLog, EventWake, FeedError, FeedFilters, FeedPosition, Hint,
    KnowledgeChanges, KnowledgeTarget, LibraryState, LiveBus, LiveBusCapabilities, LiveMessage,
    LogConsumerJob, LogHandler, NewKnowledgeEntry, Position, Presence, RESYNC_KIND, RecordRef,
    Refs, Refusal, RefusalKind, RemovalConfirmation, Scope, SeenMark, SeenMutes, SeenRead,
    SpaceAccessError, SpaceChanges, States, TargetKind, TaskError, VersionedKnowledgeTarget,
    WriteOperation, applied_position, catch_up_purge_functions, change_index_consumer,
    change_knowledge_entry, change_space, check_live_scopes, create_knowledge_entry, delete_task,
    event_kinds, finish_task, get_since_you_looked, list_feed, mark_seen, parked_events,
    read_events, register_positions, remove_space_member, resolve_live_open, resolve_task_viewer,
    resolve_viewer_scopes_in_namespace, space_of_target,
};

use crate::goals::tick_goal_health;
use crate::task_claims::StepClock;
use http::{Extensions, HeaderMap};
use lorebay_core::{
    ActorChannel, AgentVendorMark, CallerResolver, CreateStepUpInput, DecisionPages, FeedLine,
    Goal, GoalCheckKind, GoalConfirm, GoalDirection, GoalVerdict, NewFinding, NewGoal,
    NewGoalCheck, NewGoalReading, NewGoalTarget, NewPlanItem, NewPlanRevision, NewRound,
    NewRoundFinding, PursuitTarget, StepUpTarget, TaskTarget, add_finding, add_round, claim_task,
    confirm_goal, create_step_up, get_goal, join_goal, pursue_goal, revise_plan, set_goal,
};
use lorebay_database::Database;
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, ProcessRole, RetentionJob, RunnerSettings,
};
use lorebay_messages::Message;
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, PurgeClass, PurgeFunction, PurgeRequest,
    Scope as ErasureScope, ScopeKind, erase, purge_functions,
};
use lorebay_types::SystemClock;
use sea_orm::sea_query::{Alias, Asterisk, Expr, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::json;
use uuid::Uuid;

use super::agent_file_stores::support::FixedClock;
use super::events::harness::{
    EventsDatabase, WAIT, append, event, eventually, on_both_backends, run_job, start_retention_at,
};
use super::helpers::{
    Fixture, Gates, RefuseRead, SPACE, TestCallerResolver, mk_space, new_task, new_task_in_space,
    org_member, target, uid, wait_for_events, with_postgres, with_sqlite,
};
use super::isolation::other_tenant;

const GROUPED_WITHIN: Duration = Duration::from_secs(30 * 60);

#[tokio::test]
async fn registered_change_index_advances_past_foreign_history_and_parks_core_versions() {
    on_both_backends(async |db| {
        let bus = Arc::new(Hints::default());
        let consumer = change_index_consumer(
            bus.clone(),
            [BTreeMap::from([("agent.disconnected".into(), vec![1])])],
            GROUPED_WITHIN,
        );
        assert_registered_versions(consumer.after_commit().unwrap());
        let now = Utc::now();
        let events = mixed_history(now - TimeDelta::days(100));
        let [
            ..,
            started,
            unsupported,
            unknown,
            removed,
            unsupported_removal,
            checkpoint,
        ] = &events;
        let wake = EventWake::default();
        append(
            &db.database,
            &EventLog::new(Vec::new(), wake.clone()),
            &events,
        )
        .await
        .unwrap();
        register_positions(&db.database, from_ref(&consumer))
            .await
            .unwrap();
        let job = LogConsumerJob::new(consumer.clone(), wake, Arc::new(SystemClock)).unwrap();
        let runner = run_job(db, Arc::new(job)).await;
        await_consumer(&db.database, consumer.name(), checkpoint.id).await;
        runner.stop().await;
        let parked = parked_events(db.database.connection(), consumer.name())
            .await
            .unwrap();
        assert_eq!(
            parked.iter().map(|row| row.event_id).collect::<Vec<_>>(),
            [unsupported.id, unknown.id, unsupported_removal.id]
        );
        assert_eq!(
            bus.take(),
            expected_scopes(started).collect::<BTreeSet<_>>()
        );
        verify_retention(
            db,
            now,
            [
                started.id,
                unsupported.id,
                unknown.id,
                removed.id,
                unsupported_removal.id,
                checkpoint.id,
            ],
        )
        .await;
    })
    .await;
}

fn assert_registered_versions(handler: &dyn LogHandler) {
    for (kind, registered) in event_kinds() {
        let versions = handler.versions(&kind);
        if matches!(
            kind.as_str(),
            "pin.added" | "pin.moved" | "pin.removed" | "space.hold_changed"
        ) {
            assert_eq!(versions, None, "{kind}");
        }
        if kind == "file.text_added" {
            assert_eq!(versions, Some(&[1][..]));
        }
        if let Some(versions) = versions {
            assert_eq!(versions, registered, "{kind}");
        }
    }
}

fn mixed_history(past: chrono::DateTime<Utc>) -> [Event; 10] {
    let mut sign_in = event("account.signed_in", past);
    sign_in.account_id = sign_in.tenant_id.take();
    let mut unsupported = space_event("task.started");
    unsupported.schema_version = 2;
    let mut removed = space_event("comment.removed");
    removed.refs.record.as_mut().unwrap().kind = "task".into();
    let unsupported_removal = Event {
        id: Uuid::now_v7(),
        schema_version: 2,
        ..removed.clone()
    };
    [
        sign_in,
        event("request.created", past),
        event("knowledge.host.updated", past),
        event("agent.disconnected", past),
        space_event("task.started"),
        unsupported,
        space_event("knowledge.moved"),
        removed,
        unsupported_removal,
        space_event("task.checkpoint_added"),
    ]
}

async fn await_consumer(database: &Database, consumer: &str, last_event: Uuid) {
    assert!(
        eventually(WAIT, async || {
            let at = applied_position(database.connection(), consumer)
                .await
                .unwrap();
            let log = read_events(database.connection(), Position::START, 10)
                .await
                .unwrap();
            log.last()
                .is_some_and(|last| last.id == last_event && Some(last.position) == at)
        })
        .await
    );
}

async fn verify_retention(db: &EventsDatabase, now: chrono::DateTime<Utc>, survivors: [Uuid; 6]) {
    let retention = start_retention_at(db, now).await;
    assert!(
        eventually(WAIT, async || {
            let log = read_events(db.database.connection(), Position::START, 10)
                .await
                .unwrap();
            log.iter().map(|event| event.id).eq(survivors)
        })
        .await
    );
    retention.stop().await;
}

#[tokio::test]
async fn claim_and_membership_transitions_publish_only_counted_changes() {
    on_both_backends(async |db| {
        let bus = Arc::new(Hints::default());
        let consumer = change_index_consumer(bus.clone(), [], GROUPED_WITHIN);
        let handler = consumer.after_commit().unwrap();
        let mut batch = Vec::new();
        let mut expected = BTreeSet::new();
        for (kind, before, after, indexed) in [
            ("task.claimed", "planned", "working", true),
            ("task.claimed", "done", "working", true),
            ("task.claimed", "working", "working", false),
            ("task.unclaimed", "waiting", "planned", true),
            ("task.finished", "working", "failed", true),
            ("task.finished", "working", "done", false),
            ("member.changed", "pending", "active", true),
            ("member.changed", "active", "active", false),
            ("member.removed", "pending", "declined", false),
            ("member.left", "active", "removed", true),
            ("agent.removed_from_space", "pending", "removed", false),
            ("agent.removed_from_space", "active", "removed", true),
            ("agent.removed_from_space", "", "", false),
            ("member.removed", "", "", true),
        ] {
            let event = transition(kind, before, after);
            if indexed {
                expected.extend(expected_scopes(&event));
            }
            batch.push(event);
        }
        for (request_kind, indexed) in [("result", false), ("question", true)] {
            let mut event = space_event("request.created");
            event.refs.record.as_mut().unwrap().kind = "request".into();
            event.metadata.insert("kind".into(), json!(request_kind));
            if indexed {
                expected.extend(expected_scopes(&event));
            }
            batch.push(event);
        }
        apply_batch(&db.database, handler, &batch).await.unwrap();
        assert_eq!(bus.take(), expected);
        apply_batch(&db.database, handler, &batch).await.unwrap();
        assert!(
            bus.take().is_empty(),
            "replaying committed events emits no fresh hints"
        );
    })
    .await;
}

fn transition(kind: &str, before: &str, after: &str) -> Event {
    let mut event = space_event(kind);
    if kind.starts_with("task.") {
        event.states = Some(States {
            before: Some(before.into()),
            after: Some(after.into()),
        });
        event.refs.version = Some(41);
    } else if kind == "agent.removed_from_space" && !before.is_empty() {
        event.metadata.insert("before_state".into(), json!(before));
    } else if !before.is_empty() {
        event.metadata.extend([
            ("before".into(), json!({"state": before})),
            ("after".into(), json!({"state": after})),
        ]);
    } else if kind == "member.removed" {
        event.operation = "RemoveMember".into();
    }
    if kind == "member.left" || event.operation == "RemoveMember" {
        event.refs.record.as_mut().unwrap().kind = "person".into();
    }
    event
}

#[tokio::test]
async fn overlapping_postgres_batches_consume_anchors_that_share_a_lock() {
    on_both_backends(async |db| {
        if db.database.backend() != lorebay_database::Backend::Postgres {
            return;
        }
        let bus = Arc::new(Hints::default());
        let consumer = change_index_consumer(bus.clone(), [], GROUPED_WITHIN);
        let handler = consumer.after_commit().unwrap();
        // These distinct task UUIDs share the same 32-bit advisory key.
        let first = anchored_task(76_505);
        let middle = anchored_task(77_000);
        let last = anchored_task(77_253);
        let mut overlap = middle.clone();
        overlap.id = Uuid::now_v7();
        let left = [first, middle];
        let right = [overlap, last];
        let expected = left
            .iter()
            .chain(&right)
            .flat_map(expected_scopes)
            .collect();
        tokio::try_join!(
            apply_batch(&db.database, handler, &left),
            apply_batch(&db.database, handler, &right),
        )
        .unwrap();
        assert_eq!(bus.take(), expected);
    })
    .await;
}

#[tokio::test]
async fn delivered_result_and_knowledge_versions_respect_deletion_and_removal() {
    with_postgres(check_purge).await;
    with_sqlite(async |fixture, _| check_purge(fixture).await).await;
}

async fn check_purge(fixture: &Fixture) {
    let (task, events) = seed_purge_events(fixture).await;
    let result = events
        .iter()
        .find(|event| event.kind == "task.finished")
        .unwrap();
    let knowledge = events
        .iter()
        .find(|event| event.kind == "knowledge.written")
        .unwrap();
    let knowledge_version = version(knowledge);
    assert_eq!(version(result).get_version_num(), 7);
    let version = ErasureScope {
        kind: ScopeKind::Version,
        id: knowledge_version,
    };
    let record = ErasureScope {
        kind: ScopeKind::Record,
        id: result.refs.record.as_ref().unwrap().id,
    };
    mark(fixture, knowledge, version, ErasureCause::Removal).await;
    let bus = Arc::new(Hints::default());
    let consumer = change_index_consumer(bus.clone(), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    let mut approval = knowledge.clone();
    approval.kind = "knowledge.approved".into();
    approval.metadata.extend([
        ("action".into(), json!("change")),
        ("request".into(), json!(Uuid::now_v7())),
    ]);
    let batch = [result.clone(), approval];
    apply_batch(&fixture.runtime, handler, &batch)
        .await
        .unwrap();
    assert_eq!(bus.take(), batch.iter().flat_map(expected_scopes).collect());
    for event in &batch {
        let events = from_ref(event);
        handler.resync(&fixture.runtime, events).await.unwrap();
        assert_eq!(bus.take_kind(RESYNC_KIND), expected_scopes(event).collect());
    }
    delete_and_purge(fixture, &task, knowledge, record, version).await;
    handler.resync(&fixture.runtime, &batch).await.unwrap();
    assert!(bus.take_kind(RESYNC_KIND).is_empty());
    apply_batch(&fixture.runtime, handler, &batch)
        .await
        .unwrap();
    assert!(
        bus.take().is_empty(),
        "deletion and version erasure block re-indexing"
    );
}

async fn seed_purge_events(fixture: &Fixture) -> (lorebay_core::CreatedTask, Vec<Event>) {
    fixture.space().await;
    let task = fixture.task("Delivered").await;
    fixture
        .state
        .run_write(async |write| {
            finish_task(write, &fixture.agent, target(&task), super::ended()).await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                NewKnowledgeEntry::new(
                    "Delivery notes".into(),
                    None,
                    "Summary".into(),
                    "Body".into(),
                )?,
            )
            .await
        })
        .await
        .unwrap();
    let events = wait_for_events(&fixture.database, 2, |event| {
        matches!(event.kind.as_str(), "task.finished" | "knowledge.written")
    })
    .await
    .unwrap();
    (task, events)
}

async fn delete_and_purge(
    fixture: &Fixture,
    task: &lorebay_core::CreatedTask,
    knowledge: &Event,
    record: ErasureScope,
    version: ErasureScope,
) {
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(task)).await)
        .await
        .unwrap();
    mark(fixture, knowledge, version, ErasureCause::Erasure).await;
    assert_eq!(
        purge_parts(&fixture.runtime, record, ErasureCause::Deletion).await,
        1
    );
    assert_eq!(
        purge_parts(&fixture.runtime, version, ErasureCause::Erasure).await,
        1
    );
}

#[tokio::test]
async fn record_purge_resumes_past_a_full_part() {
    on_both_backends(async |db| {
        let bus = Arc::new(Hints::default());
        let consumer = change_index_consumer(bus, [], GROUPED_WITHIN);
        let handler = consumer.after_commit().unwrap();
        let event = anchored_task(19);
        let batch: Vec<_> = (0..251)
            .map(|_| Event {
                id: Uuid::now_v7(),
                ..event.clone()
            })
            .collect();
        for part in batch.chunks(64) {
            apply_batch(&db.database, handler, part).await.unwrap();
        }
        let scope = ErasureScope {
            kind: ScopeKind::Record,
            id: event.refs.record.unwrap().id,
        };
        let functions = matching_purges(scope, ErasureCause::Deletion);
        let changes = functions.last().unwrap();
        let [first] = split_changes(&db.database, changes.as_ref(), &scope, None).await;
        assert!(first.from.is_none() && first.to.is_some());
        let [last] =
            split_changes(&db.database, changes.as_ref(), &scope, first.to.as_deref()).await;
        assert_eq!(last.from, first.to);
        assert!(last.to.is_none());
        for range in [last, first] {
            let request = PurgeRequest::builder()
                .step_rows(250_u64)
                .scope(&scope)
                .from(range.from.as_deref())
                .to(range.to.as_deref())
                .class(PurgeClass::Hour)
                .build();
            assert_eq!(
                purge_range(&db.database, changes.as_ref(), request).await,
                1
            );
        }
        assert_eq!(
            purge_parts(&db.database, scope, ErasureCause::Deletion).await,
            0
        );
    })
    .await;
}

async fn split_changes(
    db: &Database,
    function: &dyn PurgeFunction,
    scope: &ErasureScope,
    after: Option<&str>,
) -> [lorebay_storage::KeyRange; 1] {
    db.write(async |tx| function.split(tx, scope, after, 250).await)
        .await
        .unwrap()
        .try_into()
        .unwrap()
}

fn version(event: &Event) -> Uuid {
    event.metadata["version_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

async fn mark(fixture: &Fixture, event: &Event, scope: ErasureScope, cause: ErasureCause) {
    let registry = lorebay_storage::ErasureRegistry::new(
        [purge_functions(), catch_up_purge_functions()].concat(),
        Vec::new(),
    )
    .unwrap();
    let erasure = Erasure {
        scope,
        tenant_id: event.tenant_id,
        space_id: event.refs.space_id,
        cause,
        class: PurgeClass::Hour,
    };
    fixture
        .runtime
        .write(async |tx| erase(tx, &registry, &[erasure], &ErasureParts::new()).await)
        .await
        .unwrap();
}

async fn purge_parts(db: &Database, scope: ErasureScope, cause: ErasureCause) -> usize {
    let mut parts = 0;
    for function in matching_purges(scope, cause) {
        let request = PurgeRequest::builder()
            .step_rows(250_u64)
            .scope(&scope)
            .from(None)
            .to(None)
            .class(PurgeClass::Hour)
            .build();
        parts += purge_range(db, function.as_ref(), request).await;
    }
    parts
}

fn matching_purges(scope: ErasureScope, cause: ErasureCause) -> Vec<Arc<dyn PurgeFunction>> {
    catch_up_purge_functions()
        .into_iter()
        .filter(|f| f.scope_kind() == scope.kind && f.cause() == cause)
        .collect()
}

async fn purge_range(
    db: &Database,
    function: &dyn PurgeFunction,
    request: PurgeRequest<'_>,
) -> usize {
    let mut key = request.from.map(str::to_owned);
    for parts in 0..3 {
        let request = PurgeRequest::builder()
            .step_rows(request.step_rows)
            .scope(request.scope)
            .from(key.as_deref())
            .to(request.to)
            .class(request.class)
            .build();
        let step = db
            .write(async |tx| function.purge(tx, &request).await)
            .await
            .unwrap();
        if step.done {
            return parts;
        }
        assert!(step.last_key.is_some() && step.last_key > key);
        key = step.last_key;
    }
    3
}

async fn apply_batch(db: &Database, handler: &dyn LogHandler, events: &[Event]) -> Result<()> {
    let data = handler.read(db, events).await?;
    db.write(async |tx| {
        for event in events {
            handler
                .apply(tx, event, &data, None)
                .await
                .map_err(io::Error::other)?;
        }
        Ok::<_, io::Error>(())
    })
    .await?;
    handler.committed(db, events).await
}

fn space_event(kind: &str) -> Event {
    let mut event = event(kind, Utc::now());
    let object = if kind.starts_with("task.") {
        "task"
    } else {
        "agent"
    };
    event.refs = Refs::builder()
        .space_id(Some(Uuid::now_v7()))
        .record(Some(
            RecordRef::builder().kind(object).id(Uuid::now_v7()).build(),
        ))
        .build();
    event
}

fn anchored_task(anchor: u128) -> Event {
    let mut event = space_event("task.started");
    event.refs.record.as_mut().unwrap().id = Uuid::from_u128(anchor);
    event
}

fn expected_scopes(event: &Event) -> impl Iterator<Item = Scope> {
    let tenant_id = event.tenant_id.unwrap();
    let space_id = event.refs.space_id.unwrap();
    let record = event.refs.record.as_ref().unwrap();
    once(Scope::Space {
        tenant_id,
        space_id,
    })
    .chain((record.kind == "task").then_some(Scope::LiveView {
        tenant_id,
        object_id: record.id,
    }))
}

#[derive(Default)]
pub(super) struct Hints(Mutex<Vec<Hint>>);

impl Hints {
    fn take(&self) -> BTreeSet<Scope> {
        self.take_kind("feed")
    }

    fn take_kind(&self, kind: &str) -> BTreeSet<Scope> {
        take(&mut *self.0.lock().unwrap())
            .into_iter()
            .map(|hint| {
                assert_eq!(hint.kinds, BTreeSet::from([kind.into()]));
                hint.scope
            })
            .collect()
    }
}

impl LiveBus for Hints {
    fn capabilities(&self) -> LiveBusCapabilities {
        LiveBusCapabilities::builder().multi_replica(false).build()
    }

    fn publish<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        hints: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        self.0.lock().unwrap().extend_from_slice(hints);
        Box::pin(ready(Ok(())))
    }

    fn drain<'a>(&'a self, _: &'a Database, _: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(ready(Ok(())))
    }

    fn announce(&self, _: Presence) -> BoxFuture<'_, Result<()>> {
        Box::pin(ready(Err(anyhow!("the change index publishes hints"))))
    }

    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(ready(Ok(())))
    }

    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        Box::pin(ready(Err(anyhow!("the change index publishes hints"))))
    }
}

#[tokio::test]
async fn feed_pages_matching_cards_across_spaces_and_resolves_bridged_ids() {
    with_postgres(check_feed).await;
    with_sqlite(async |fixture, _| check_feed(fixture).await).await;
}

#[expect(
    clippy::too_many_lines,
    reason = "the scenario compares both sides of the same card merge"
)]
async fn check_feed(fixture: &Fixture) {
    let (task, events) = seed_purge_events(fixture).await;
    let result = events
        .iter()
        .find(|event| event.kind == "task.finished")
        .unwrap();
    let knowledge = events
        .iter()
        .find(|event| event.kind == "knowledge.written")
        .unwrap();
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();

    let base = Utc::now();
    let times = [
        base,
        base + TimeDelta::minutes(20),
        base + TimeDelta::minutes(40),
    ];
    let mut group = times.map(|at| {
        let mut event = feed_event(result, at);
        event.kind = "task.started".into();
        event
    });
    group[1].actor = knowledge.actor.clone();
    apply_batch(
        &fixture.runtime,
        handler,
        &[group[2].clone(), group[0].clone()],
    )
    .await
    .unwrap();
    let before = list_feed(
        &fixture.state,
        &fixture.person,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        before.items.iter().map(|card| card.id).collect::<Vec<_>>(),
        [group[2].id, group[0].id]
    );
    apply_batch(&fixture.runtime, handler, from_ref(&group[1]))
        .await
        .unwrap();

    let selected = FeedFilters {
        cards: Some(BTreeSet::from([group[2].id, group[0].id])),
        ..FeedFilters::default()
    };
    let merged = list_feed(
        &fixture.state,
        &fixture.person,
        "team",
        selected,
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let card = &merged.items[0];
    assert_eq!(merged.total, 1);
    assert_eq!(card.id, group[0].id);
    assert_eq!(card.record.id, task.task_id.expose().as_str());
    assert_eq!(card.lines[0].folded[0].records[0].id, card.record.id);
    assert_eq!(
        card.requested_ids.iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([group[0].id, group[2].id])
    );
    let folded = &card.lines[0];
    assert_eq!(folded.actor.as_ref().unwrap().kind, "agent");
    assert_eq!(
        folded
            .folded
            .iter()
            .flat_map(|line| line.changes.iter().copied())
            .collect::<Vec<_>>(),
        [group[2].id, group[0].id]
    );
    assert_eq!(card.lines[1].changes, [group[1].id]);

    check_arrival_orders(fixture, handler, &group).await;
    check_feed_pages(fixture, handler, knowledge, (&task, result), base).await;
    check_feed_history(fixture, handler, knowledge).await;
    check_question_cards(fixture, handler, &task, result, base - TimeDelta::days(30)).await;
    check_knowledge_answer(fixture, handler).await;
    check_feed_identities(fixture, handler).await;
}

async fn check_arrival_orders(fixture: &Fixture, handler: &dyn LogHandler, events: &[Event; 3]) {
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for (index, order) in (1..).zip(orders) {
        let changes = events
            .each_ref()
            .map(|event| feed_event(event, event.occurred_at + TimeDelta::hours(2 * index)));
        for i in order {
            apply_batch(&fixture.runtime, handler, from_ref(&changes[i]))
                .await
                .unwrap();
        }
        let filters = FeedFilters {
            since: Some(changes[0].occurred_at),
            ..FeedFilters::default()
        };
        let page = list_feed(
            &fixture.state,
            &fixture.person,
            "team",
            filters,
            FeedPosition::default(),
        )
        .await
        .unwrap();
        assert_eq!(page.total, 1);
        assert_eq!((page.items[0].id, page.items[0].count), (changes[0].id, 3));
    }
}

fn feed_event(event: &Event, at: chrono::DateTime<Utc>) -> Event {
    let mut event = event.clone();
    event.id = Uuid::now_v7();
    event.occurred_at = at;
    event
}

#[expect(
    clippy::too_many_lines,
    reason = "both paging forms read the same two-space selection"
)]
async fn check_feed_pages(
    fixture: &Fixture,
    handler: &dyn LogHandler,
    knowledge: &Event,
    (task, result): (&lorebay_core::CreatedTask, &Event),
    base: chrono::DateTime<Utc>,
) {
    let remote = seed_feed_space(fixture).await;
    let at =
        chrono::DateTime::from_timestamp_millis((base + TimeDelta::hours(2)).timestamp_millis())
            .unwrap();
    let top = feed_event(&remote, at + TimeDelta::microseconds(101));
    let tied = feed_event(knowledge, at + TimeDelta::microseconds(900));
    let erased = feed_event(result, base - TimeDelta::hours(8));
    let starter = Event {
        states: Some(States {
            before: Some("working".into()),
            after: Some("failed".into()),
        }),
        ..feed_event(result, erased.occurred_at - TimeDelta::minutes(5))
    };
    let earlier = (1..=130)
        .flat_map(|offset| {
            let at = at - TimeDelta::hours(2 * offset);
            [feed_event(knowledge, at), feed_event(&remote, at)]
        })
        .collect::<Vec<_>>();
    apply_batch(&fixture.runtime, handler, &earlier)
        .await
        .unwrap();
    apply_batch(
        &fixture.runtime,
        handler,
        &[top.clone(), tied.clone(), erased.clone(), starter.clone()],
    )
    .await
    .unwrap();
    check_result_card(fixture, handler, task, &starter, &erased).await;
    mark(
        fixture,
        result,
        ErasureScope {
            kind: ScopeKind::Version,
            id: version(result),
        },
        ErasureCause::Erasure,
    )
    .await;
    mark(
        fixture,
        &remote,
        ErasureScope {
            kind: ScopeKind::Version,
            id: version(&remote),
        },
        ErasureCause::Removal,
    )
    .await;

    let read = async |filters, position| {
        list_feed(&fixture.state, &fixture.person, "team", filters, position)
            .await
            .unwrap()
    };
    let filters = FeedFilters {
        kinds: BTreeSet::from(["knowledge".into(), "results".into()]),
        ..FeedFilters::default()
    };
    let first = read(
        filters.clone(),
        FeedPosition {
            limit: Some(1),
            ..FeedPosition::default()
        },
    )
    .await;
    let before = first.next_before.unwrap();
    assert_eq!(first.total, 263);
    assert_eq!(first.items[0].id, top.id.max(tied.id));
    assert_eq!(before.card, Some(first.items[0].id));
    let printed = read(
        filters.clone(),
        FeedPosition {
            before: Some(before.at.parse().unwrap()),
            before_card: before.card,
            ..FeedPosition::default()
        },
    )
    .await;
    let orphan = list_feed(
        &fixture.state,
        &fixture.person,
        "team",
        filters.clone(),
        FeedPosition {
            cursor: first.next_cursor.clone(),
            before_card: before.card,
            ..FeedPosition::default()
        },
    )
    .await;
    assert!(matches!(orphan, Err(FeedError::Invalid("before_card", _))));
    let cursor = read(
        filters.clone(),
        FeedPosition {
            cursor: first.next_cursor,
            ..FeedPosition::default()
        },
    )
    .await;
    assert_eq!(printed.total, first.total);
    assert_eq!(cursor.total, first.total);
    assert_eq!(printed.items[0].id, top.id.min(tied.id));
    assert_eq!(
        printed.items.iter().map(|card| card.id).collect::<Vec<_>>(),
        cursor.items.iter().map(|card| card.id).collect::<Vec<_>>()
    );
    let remote_card = [&first.items[0], &printed.items[0]]
        .into_iter()
        .find(|card| card.id == top.id)
        .unwrap();
    assert_eq!(
        remote_card.newest_at,
        at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    );
    let later = printed
        .items
        .iter()
        .find(|card| card.id == starter.id)
        .unwrap();
    assert_eq!(later.count, 1);
    assert_eq!(later.lines[0].changes, [starter.id]);
    assert_eq!(
        later.newest_at,
        starter
            .occurred_at
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    );
    assert_eq!(remote_card.lines[0].records[0].path, None);
    assert!(
        remote_card.lines[0].text == "Wrote a removed Knowledge entry",
        "{}",
        remote_card.lines[0].text
    );
}

async fn check_result_card(
    fixture: &Fixture,
    handler: &dyn LogHandler,
    task: &lorebay_core::CreatedTask,
    starter: &Event,
    delivered: &Event,
) {
    use lorebay_core::{ReturnTaskInput, TaskReason, return_task};
    let opened = index_result_request(fixture, handler, task, delivered).await;
    fixture
        .state
        .run_write(async |write| {
            return_task(
                write,
                &fixture.person,
                target(task),
                ReturnTaskInput::builder()
                    .version(1)
                    .reason(TaskReason::try_from("Check the totals".to_owned()).unwrap())
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let returned = wait_for_events(&fixture.database, 1, |event| event.kind == "task.returned")
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.kind == "task.returned")
        .unwrap();
    let returned = feed_event(&returned, delivered.occurred_at + TimeDelta::minutes(1));
    apply_batch(&fixture.runtime, handler, from_ref(&returned))
        .await
        .unwrap();
    let filters = FeedFilters {
        cards: Some(BTreeSet::from([starter.id])),
        kinds: BTreeSet::from(["results".into()]),
        ..FeedFilters::default()
    };
    let read = async || {
        read_result_feed(fixture, filters.clone())
            .await
            .items
            .remove(0)
    };
    let card = read().await;
    assert_eq!(card.lines[0].actor.as_ref().unwrap().kind, "person");
    assert_eq!(card.lines[0].text, "Returned v1 · Check the totals");
    assert_eq!(card.lines[1].actor.as_ref().unwrap().kind, "agent");
    assert_eq!(card.lines[1].folded[0].changes, [delivered.id]);
    check_replaced_result(fixture, handler, task, delivered, &filters).await;
    remove_feed_words(fixture, delivered, ScopeKind::Version, version(delivered)).await;
    let card = read().await;
    assert_eq!(card.count, 3);
    assert_result_line(&card.lines[0], "Returned a removed result", None, true);
    assert_result_line(&card.lines[1], "Delivered a removed result", None, true);
    assert_review_request(fixture, filters, opened).await;
}

async fn assert_review_request(fixture: &Fixture, filters: FeedFilters, opened: Uuid) {
    let answers = read_feed(
        fixture,
        &fixture.state,
        FeedFilters {
            kinds: BTreeSet::from(["answers".into()]),
            ..filters
        },
    )
    .await;
    assert_eq!(answers.items[0].lines[0].changes, [opened]);
    assert_eq!(answers.items[0].lines[0].text, "Asked for review of v1");
}

async fn index_result_request(
    fixture: &Fixture,
    handler: &dyn LogHandler,
    task: &lorebay_core::CreatedTask,
    delivered: &Event,
) -> Uuid {
    use lorebay_core::{ReviewTaskInput, ReviewerRef, review_task};
    let reviewer = super::add_space_admin(fixture, "feed-reviewer", "Feed Reviewer").await;
    fixture
        .state
        .run_write(async |write| {
            review_task(
                write,
                &fixture.agent,
                target(task),
                ReviewTaskInput {
                    reviewer: Some(ReviewerRef::IdOrUsername(reviewer)),
                },
            )
            .await
        })
        .await
        .unwrap();
    let opened = wait_for_events(&fixture.database, 1, |event| {
        event.kind == "request.created" && event.metadata["kind"] == "result"
    })
    .await
    .unwrap()
    .into_iter()
    .find(|event| event.kind == "request.created" && event.metadata["kind"] == "result")
    .unwrap();
    let opened = feed_event(&opened, delivered.occurred_at);
    apply_batch(&fixture.runtime, handler, from_ref(&opened))
        .await
        .unwrap();
    opened.id
}

async fn check_replaced_result(
    fixture: &Fixture,
    handler: &dyn LogHandler,
    task: &lorebay_core::CreatedTask,
    delivered: &Event,
    filters: &FeedFilters,
) {
    use lorebay_core::claim_task;
    let other = fixture.agent_named(&fixture.agent, "Next Worker").await;
    fixture
        .state
        .run_write(async |write| claim_task(write, &other, target(task)).await)
        .await
        .unwrap();
    let headline = "a removed result";
    let input = super::finish_done_input(headline);
    fixture
        .state
        .run_write(async |write| finish_task(write, &other, target(task), input).await)
        .await
        .unwrap();
    let events = wait_for_events(&fixture.database, 2, |event| event.kind == "task.finished")
        .await
        .unwrap();
    let replacement = events
        .iter()
        .find(|event| event.kind == "task.finished" && event.refs.version == Some(2))
        .unwrap();
    let replacement = feed_event(replacement, delivered.occurred_at + TimeDelta::minutes(2));
    apply_batch(&fixture.runtime, handler, from_ref(&replacement))
        .await
        .unwrap();
    let read = async || read_result_feed(fixture, filters.clone()).await;
    let page = read().await;
    let line = &page.items[0].lines[0];
    assert_result_line(
        &line.folded[0],
        "Delivered a removed result",
        Some(headline),
        false,
    );
    assert!(line.actor.is_none());
    assert_eq!(
        line.folded[0].actor.as_ref().unwrap().id,
        other.agent_id().unwrap()
    );
    assert_eq!(
        line.folded[1].actor.as_ref().unwrap().id,
        fixture.agent.agent_id().unwrap()
    );
    let scope = ErasureScope {
        kind: ScopeKind::Version,
        id: version(&replacement),
    };
    mark(fixture, &replacement, scope, ErasureCause::Removal).await;
    let page = read().await;
    let line = &page.items[0].lines[0];
    assert_eq!(
        line.text,
        "Delivered a removed result · replaced an earlier version"
    );
    assert_eq!(line.folded[0].records[0].version, Some(2));
    assert_eq!(line.folded[1].records[0].version, Some(1));
    assert_result_line(&line.folded[0], "Delivered a removed result", None, true);
    mark(fixture, &replacement, scope, ErasureCause::Erasure).await;
}

async fn read_result_feed(fixture: &Fixture, filters: FeedFilters) -> lorebay_core::FeedPage {
    list_feed(
        &fixture.state,
        &browser_caller(&fixture.person),
        "team",
        filters,
        FeedPosition::default(),
    )
    .await
    .unwrap()
}

fn assert_result_line(line: &FeedLine, text: &str, headline: Option<&str>, removed: bool) {
    assert_eq!(line.text, text);
    let wire = serde_json::to_value(line).unwrap();
    assert_eq!(
        wire["result"],
        json!({ "headline": headline, "removed": removed })
    );
}

async fn check_feed_history(fixture: &Fixture, handler: &dyn LogHandler, first: &Event) {
    fixture
        .state
        .run_write(async |write| {
            change_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                VersionedKnowledgeTarget::new(KnowledgeTarget::new(None, Some("K-1".into()))?, 1)?,
                KnowledgeChanges::new(
                    None,
                    DisplayNameChange::Keep,
                    None,
                    Some("Revised body".into()),
                    None,
                )?,
            )
            .await
        })
        .await
        .unwrap();
    let edited = wait_for_events(&fixture.database, 1, |event| {
        event.kind == "knowledge.edited"
    })
    .await
    .unwrap()
    .pop()
    .unwrap();
    let older = feed_event(first, first.occurred_at + TimeDelta::days(90));
    let current = feed_event(&edited, older.occurred_at + TimeDelta::minutes(1));
    apply_batch(&fixture.runtime, handler, &[older.clone(), current.clone()])
        .await
        .unwrap();
    let filters = FeedFilters {
        cards: Some(BTreeSet::from([older.id])),
        ..FeedFilters::default()
    };
    let read = async |state| read_feed(fixture, state, filters.clone()).await;
    assert_eq!(read(&fixture.state).await.items[0].lines[0].folded.len(), 2);
    let space_id = first.refs.space_id;
    let history = refused_read(fixture, "get_knowledge_history", space_id);
    let page = read(&history).await;
    assert_eq!(page.items[0].count, 1);
    assert_eq!(page.items[0].lines[0].changes, [current.id]);
    assert_seen_history(fixture, &history, older.id, current.id).await;
    check_membership_visibility(fixture, handler, &current, filters.clone()).await;
    let hidden_space = refused_read(fixture, "get_space", space_id);
    assert_eq!(read(&hidden_space).await.total, 0);
    let explicit = list_feed(
        &hidden_space,
        &fixture.person,
        "team",
        FeedFilters::builder().space(SPACE.to_owned()).build(),
        FeedPosition::default(),
    )
    .await;
    assert!(matches!(explicit, Err(FeedError::NotFound)));
}

async fn assert_seen_history(
    fixture: &Fixture,
    history: &LibraryState,
    older: Uuid,
    current: Uuid,
) {
    let (reader, _) = org_member(
        &fixture.state,
        &TestCallerResolver::default(),
        &fixture.person,
        "history-reader",
        &[SPACE],
    )
    .await;
    let states = read_seen(
        history,
        &reader,
        SeenRead::CardStates {
            cards: vec![older],
            mutes: SeenMutes::Apply,
        },
    )
    .await;
    assert_eq!(states["items"][0]["unseen_changes"], json!([current]));
}

async fn check_membership_visibility(
    fixture: &Fixture,
    handler: &dyn LogHandler,
    knowledge: &Event,
    mut filters: FeedFilters,
) {
    let mut joined = feed_event(knowledge, knowledge.occurred_at + TimeDelta::minutes(10));
    joined.kind = "member.joined".into();
    joined.refs.record = Some(RecordRef {
        kind: "agent".into(),
        id: fixture.agent.agent_id().unwrap(),
        key: None,
        token: None,
    });
    joined.refs.version = None;
    joined.metadata.clear();
    let mut alone = feed_event(&joined, joined.occurred_at + TimeDelta::hours(2));
    alone.actor = None;
    apply_batch(&fixture.runtime, handler, &[joined.clone(), alone.clone()])
        .await
        .unwrap();
    filters.cards.as_mut().unwrap().insert(alone.id);
    let allowed = read_feed(fixture, &fixture.state, filters.clone()).await;
    assert_eq!(allowed.total, 2);
    let denied = refused_read(fixture, "list_members", knowledge.refs.space_id);
    let states = read_seen(
        &denied,
        &fixture.person,
        SeenRead::CardStates {
            cards: vec![alone.id],
            mutes: SeenMutes::Apply,
        },
    )
    .await;
    assert_eq!(states["items"], json!([]));
    let page = read_feed(fixture, &denied, filters.clone()).await;
    assert_eq!(page.total, 1);
    assert_eq!(
        page.items[0].newest_at,
        knowledge
            .occurred_at
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    );
    filters.since = Some(joined.occurred_at);
    assert_eq!(read_feed(fixture, &denied, filters).await.total, 0);
}

async fn check_feed_identities(fixture: &Fixture, handler: &dyn LogHandler) {
    use lorebay_core::{AskQuestion, ask_question};
    let task = fixture.task("Continue after a removal").await;
    let input = AskQuestion::builder()
        .to(fixture.person.person_id.clone())
        .question("Which route?".to_owned())
        .task_id(Some(task.task_id))
        .wait(true)
        .build();
    let asked = fixture
        .state
        .run_write(async |write| ask_question(write, &fixture.agent, SPACE, input).await)
        .await
        .unwrap();
    let event = request_event(fixture, &asked.request.details.id, "request.created").await;
    apply_batch(&fixture.runtime, handler, from_ref(&event))
        .await
        .unwrap();
    let filters = FeedFilters {
        cards: Some(BTreeSet::from([event.id])),
        space: Some(SPACE.into()),
        ..FeedFilters::default()
    };
    let read = async || read_feed(fixture, &fixture.state, filters.clone()).await;
    assert_eq!(
        read().await.items[0].lines[0].text,
        "Asked “Which route?” · Blocking"
    );
    let sponsor = Uuid::parse_str(fixture.agent.person_id()).unwrap();
    remove_feed_words(fixture, &event, ScopeKind::Record, sponsor).await;
    let page = read().await;
    assert!(
        page.items[0].lines[0]
            .actor
            .as_ref()
            .unwrap()
            .sponsor
            .is_none()
    );
    let agent = fixture.agent.agent_id().unwrap();
    remove_feed_words(fixture, &event, ScopeKind::Record, agent).await;
    let page = read().await;
    assert_eq!(page.items[0].lines[0].changes, [event.id]);
    assert!(page.items[0].lines[0].actor.is_none());
    check_removed_header(fixture, &event, filters).await;
}

async fn check_removed_header(fixture: &Fixture, event: &Event, filters: FeedFilters) {
    remove_feed_words(
        fixture,
        event,
        ScopeKind::Space,
        event.refs.space_id.unwrap(),
    )
    .await;
    let page = read_feed(fixture, &fixture.state, filters.clone()).await;
    assert_eq!(page.space.unwrap().name, "Removed");
    assert_eq!(page.items[0].space.name, "Removed");
    let empty = read_feed(
        fixture,
        &fixture.state,
        FeedFilters {
            cards: Some(BTreeSet::from([Uuid::now_v7()])),
            ..filters
        },
    )
    .await;
    assert!(empty.items.is_empty());
    assert_eq!(empty.space.unwrap().name, "Removed");
}

async fn remove_feed_words(fixture: &Fixture, event: &Event, kind: ScopeKind, id: Uuid) {
    mark(
        fixture,
        event,
        ErasureScope { kind, id },
        ErasureCause::Removal,
    )
    .await;
}

pub(super) async fn request_event(fixture: &Fixture, request: &str, kind: &str) -> Event {
    let id = Uuid::parse_str(request).unwrap();
    let matches = |event: &Event| {
        event.kind == kind
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == id)
    };
    wait_for_events(&fixture.database, 1, matches)
        .await
        .unwrap()
        .into_iter()
        .find(matches)
        .unwrap()
}

async fn check_knowledge_answer(fixture: &Fixture, handler: &dyn LogHandler) {
    use lorebay_core::{
        PersonRequestContent, PersonRequestSource, approve_person_request, submit_person_request,
    };
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.person,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "Reviewed entry".into(),
                        None,
                        "Summary".into(),
                        "Body".into(),
                    )?,
                    rationale: None,
                },
            )
            .await
        })
        .await
        .unwrap();
    let proposal = &submitted.person_request.details.proposals[0];
    fixture
        .state
        .run_write(async |write| {
            approve_person_request(
                write,
                &fixture.person,
                SPACE,
                &proposal.id,
                (proposal.hash.clone(), None),
            )
            .await
        })
        .await
        .unwrap();
    let request_id = &submitted.person_request.details.id;
    let resolved = request_event(fixture, request_id, "request.resolved").await;
    let answered = feed_event(&resolved, resolved.occurred_at + TimeDelta::days(180));
    apply_batch(&fixture.runtime, handler, from_ref(&answered))
        .await
        .unwrap();
    let page = read_feed(
        fixture,
        &fixture.state,
        FeedFilters {
            cards: Some(BTreeSet::from([answered.id])),
            ..FeedFilters::default()
        },
    )
    .await;
    assert_eq!(page.items[0].lines[0].text, "Approved Reviewed entry");
}

fn refused_read(
    fixture: &Fixture,
    operation: &'static str,
    space_id: Option<Uuid>,
) -> lorebay_core::LibraryState {
    fixture.state_with(Gates {
        seen_state: true,
        caller_policy: Some(Arc::new(RefuseRead {
            operation,
            space_id: space_id.map(|id| id.to_string()),
        })),
        ..Gates::default()
    })
}

#[tokio::test]
async fn resolve_task_viewer_hides_policy_refused_task() {
    let scenario = async |fixture: &Fixture| {
        fixture.space().await;
        let task = fixture.task("Private task").await;
        let denied = deny_task_view(fixture, task.task_id.expose());
        for reference in [&task.key, task.task_id.expose()] {
            assert!(matches!(
                resolve_task_viewer(&denied, &fixture.person, ("team", SPACE), reference, |_| {
                    Vec::new()
                })
                .await,
                Err(TaskError::NotFound)
            ));
        }
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

#[tokio::test]
async fn resolve_task_viewer_names_only_space_members() {
    let scenario = async |fixture: &Fixture| {
        fixture.space().await;
        let key = fixture.task("Shared task").await.key;
        let (state, owner) = (&fixture.state, &fixture.person);
        let resolver = TestCallerResolver::default();
        let (_, member) = org_member(state, &resolver, owner, "member", &[SPACE]).await;
        let other = mk_space(state, owner, "other").await;
        let (_, outsider) = org_member(state, &resolver, owner, "outsider", &[&other]).await;
        let (_, former) = org_member(state, &resolver, owner, "former", &[SPACE]).await;
        let confirmation = RemovalConfirmation::Confirmed;
        remove_space_member(state, owner, SPACE, "former", confirmation)
            .await
            .unwrap();
        let foreign = other_tenant(fixture).await.person_id;
        let present = [&member, &outsider, &former, &foreign].map(|id| uid(id));
        let name = async |state: &LibraryState| {
            let scope = ("team", SPACE);
            let (_, people) = resolve_task_viewer(state, owner, scope, &key, |_| present.to_vec())
                .await
                .unwrap();
            people
                .into_iter()
                .map(|person| person.id)
                .collect::<Vec<_>>()
        };

        assert_eq!(name(state).await, [uid(&member)]);
        let refused = refused_read(fixture, "list_members", None);
        assert_eq!(name(&refused).await, Vec::<Uuid>::new());
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

#[tokio::test]
async fn resolve_viewer_scopes_omits_refused_tasks_and_preserves_input_order() {
    let scenario = async |fixture: &Fixture| {
        fixture.space().await;
        let [first, hidden, last] = [
            fixture.task("First").await,
            fixture.task("Hidden").await,
            fixture.task("Last").await,
        ]
        .map(|task| task.task_id.expose().clone());
        let denied = deny_task_view(fixture, &hidden);
        let ids = format!("{last},{hidden},{first},{last}");
        let items =
            resolve_viewer_scopes_in_namespace(&denied, &fixture.person, "team", SPACE, Some(&ids))
                .await
                .unwrap()
                .unwrap();
        assert_eq!(
            items.into_iter().map(|(id, _)| id).collect::<Vec<_>>(),
            [last.clone(), first, last]
        );
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

#[tokio::test]
async fn viewer_reads_hide_erased_task() {
    let scenario = async |fixture: &Fixture| {
        fixture.space().await;
        let task = fixture.task("Erased task").await;
        let started = |event: &Event| event.kind == "task.started";
        let event = wait_for_events(&fixture.database, 1, started)
            .await
            .unwrap()
            .into_iter()
            .find(started)
            .unwrap();
        let scope = ErasureScope {
            kind: ScopeKind::Record,
            id: event.refs.record.as_ref().unwrap().id,
        };
        mark(fixture, &event, scope, ErasureCause::Erasure).await;

        let (state, caller, id) = (&fixture.state, &fixture.person, task.task_id.expose());
        assert!(matches!(
            resolve_task_viewer(state, caller, ("team", SPACE), id, |_| Vec::new()).await,
            Err(TaskError::NotFound)
        ));
        let items = resolve_viewer_scopes_in_namespace(state, caller, "team", SPACE, Some(id))
            .await
            .unwrap()
            .unwrap();
        assert!(items.is_empty());
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

#[tokio::test]
async fn check_live_scopes_drops_only_view_when_task_read_is_revoked() {
    let scenario = async |fixture: &Fixture| {
        fixture.space().await;
        let task = fixture.task("Visible task").await;
        let view = resolve_live_open(
            &fixture.state,
            &fixture.person,
            "team",
            Some(SPACE),
            Some(&task.key),
        )
        .await
        .unwrap();
        let tenant_id = fixture.person.tenant_id.parse().unwrap();
        let scopes = [
            Scope::LiveView {
                tenant_id,
                object_id: view.live_view_id.unwrap(),
            },
            Scope::Space {
                tenant_id,
                space_id: view.space_id.unwrap(),
            },
        ];
        assert_eq!(
            check_live_scopes(&fixture.state, &fixture.person, &scopes)
                .await
                .unwrap(),
            [true, true]
        );
        let denied = deny_task_view(fixture, task.task_id.expose());
        assert_eq!(
            check_live_scopes(&denied, &fixture.person, &scopes)
                .await
                .unwrap(),
            [false, true]
        );
        assert!(matches!(
            resolve_live_open(
                &denied,
                &fixture.person,
                "team",
                Some(SPACE),
                Some(&task.key)
            )
            .await,
            Err(TaskError::NotFound)
        ));
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

fn deny_task_view(fixture: &Fixture, id: &str) -> LibraryState {
    fixture.state_with(Gates {
        caller_policy: Some(Arc::new(DenyTaskView(id.to_owned()))),
        ..Gates::default()
    })
}

struct DenyTaskView(String);

impl CallerPolicy for DenyTaskView {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async move {
            if matches!(call.target, CallTarget::Object(TargetKind::Task, id) if id == self.0) {
                RefuseRead {
                    operation: "get_task",
                    space_id: None,
                }
                .allow(transaction, call)
                .await
            } else {
                Ok(Allowance::Allowed)
            }
        })
    }
}

async fn check_question_cards(
    fixture: &Fixture,
    handler: &dyn LogHandler,
    task: &lorebay_core::CreatedTask,
    result: &Event,
    at: chrono::DateTime<Utc>,
) {
    let [opened, answered]: [Event; 2] = ask_and_answer(fixture, task).await.try_into().unwrap();
    let recent = feed_event(&opened, Utc::now());
    let opened = feed_event(&opened, at);
    let answered = feed_event(&answered, at + TimeDelta::minutes(10));
    let starter = Event {
        kind: "task.started".into(),
        ..feed_event(result, at - TimeDelta::minutes(10))
    };
    apply_batch(
        &fixture.runtime,
        handler,
        &[opened, answered.clone(), starter.clone()],
    )
    .await
    .unwrap();
    let filters = FeedFilters {
        cards: Some(BTreeSet::from([starter.id])),
        since: Some(answered.occurred_at),
        ..FeedFilters::default()
    };
    let read = async |state, filters| read_feed(fixture, state, filters).await;
    let page = read(&fixture.state, filters.clone()).await;
    assert_eq!(page.total, 1);
    assert_eq!(
        page.items[0].count, 3,
        "since retains earlier readable changes on a qualifying card"
    );
    assert!(
        page.items[0]
            .lines
            .iter()
            .any(|line| line.text == "Answered “Which route?” · Proceed")
    );
    let denied = refused_read(fixture, "get_request", None);
    let page = read(&denied, filters.clone()).await;
    assert_eq!(page.total, 0);
    assert!(page.items.is_empty());
    let page = read(
        &denied,
        FeedFilters {
            since: None,
            ..filters.clone()
        },
    )
    .await;
    assert_eq!(page.items[0].count, 1);
    assert_eq!(page.items[0].lines[0].changes, [starter.id]);
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(task)).await)
        .await
        .unwrap();
    let page = read(&fixture.state, filters).await;
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].id, starter.id);
    assert_eq!(page.items[0].record.kind, "space");

    assert_seen_request_policy(fixture, &denied, handler, &recent).await;
}

async fn assert_seen_request_policy(
    fixture: &Fixture,
    denied: &LibraryState,
    handler: &dyn LogHandler,
    recent: &Event,
) {
    apply_batch(&fixture.runtime, handler, from_ref(recent))
        .await
        .unwrap();
    let counts = |kinds| SeenRead::Counts {
        space: Some(SPACE.into()),
        spaces: Vec::new(),
        kinds,
        bars: None,
    };
    let kinds = BTreeSet::from(["answers".into()]);
    let state = fixture.state_with(Gates {
        seen_state: true,
        ..Gates::default()
    });
    assert!(
        read_seen(&state, &fixture.person, counts(kinds.clone())).await["total"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(
        read_seen(denied, &fixture.person, counts(kinds)).await["total"],
        0
    );
}

async fn read_feed(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
    filters: FeedFilters,
) -> lorebay_core::FeedPage {
    list_feed(
        state,
        &fixture.person,
        "team",
        filters,
        FeedPosition::default(),
    )
    .await
    .unwrap()
}

async fn ask_and_answer(fixture: &Fixture, task: &lorebay_core::CreatedTask) -> Vec<Event> {
    use lorebay_core::{
        AskQuestion, AskQuestionOption, RequestAnswer, answer_request, ask_question,
    };
    let option = AskQuestionOption::builder()
        .label("Proceed".to_owned())
        .build();
    let input = AskQuestion::builder()
        .to(fixture.person.person_id.clone())
        .question("Which route?".to_owned())
        .options(vec![option])
        .task_id(Some(task.task_id.clone()))
        .build();
    let question = fixture
        .state
        .run_write(async |write| ask_question(write, &fixture.agent, SPACE, input).await)
        .await
        .unwrap();
    let question_id = &question.request.details.id;
    let id = Uuid::parse_str(question_id).unwrap();
    let option = match &question.request.details.words {
        Some(lorebay_core::RequestWords::Question(words)) => words.options.first(),
        _ => None,
    }
    .unwrap();
    fixture
        .state
        .run_write(async |write| {
            answer_request(
                write,
                &fixture.person,
                SPACE,
                question_id,
                RequestAnswer {
                    option: Some(option.id.clone()),
                    ..RequestAnswer::default()
                },
            )
            .await
        })
        .await
        .unwrap();
    let matches = |event: &Event| {
        matches!(event.kind.as_str(), "request.created" | "request.resolved")
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == id)
    };
    wait_for_events(&fixture.database, 2, matches)
        .await
        .unwrap()
        .into_iter()
        .filter(matches)
        .collect()
}

async fn seed_feed_space(fixture: &Fixture) -> Event {
    fixture
        .state
        .run_write(async |write| {
            super::helpers::new_space(write, &fixture.person, "research").await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                &fixture.person,
                "research",
                NewKnowledgeEntry::new(
                    "Research notes".into(),
                    None,
                    "Summary".into(),
                    "Body".into(),
                )?,
            )
            .await
        })
        .await
        .unwrap();
    wait_for_events(&fixture.database, 2, |event| {
        event.kind == "knowledge.written"
    })
    .await
    .unwrap()
    .pop()
    .unwrap()
}

#[tokio::test]
async fn seen_reads_agree_on_visible_changes_and_card_aliases() {
    with_postgres(check_seen_reads).await;
    with_sqlite(async |fixture, _| check_seen_reads(fixture).await).await;
}

async fn check_seen_reads(fixture: &Fixture) {
    assert_seen_entry_checks(fixture).await;
    let (task, events) = seed_purge_events(fixture).await;
    let [first, bridge, tail, old, note] = seed_seen_cards(fixture, &events).await;
    let state = seen_at(fixture, note.occurred_at);
    let read = async |query| read_seen(&state, &fixture.person, query).await;
    assert_seen_page(read, [&note, &first, &tail]).await;
    let states = read(SeenRead::CardStates {
        cards: vec![tail.id, old.id],
        mutes: SeenMutes::Apply,
    })
    .await;
    let items = states["items"].as_array().unwrap();
    assert!(items.contains(
        &json!({"id": tail.id, "unseen": true, "unseen_changes": [tail.id, bridge.id, first.id]})
    ));
    assert!(items.contains(&json!({"id": old.id, "unseen": false, "unseen_changes": []})));
    let claims = seen_claims(&states["as_of"]);
    let spans = claims["cards"].as_array().unwrap();
    for (id, first, last) in [
        (old.id, old.occurred_at, old.occurred_at),
        (tail.id, first.occurred_at, tail.occurred_at),
    ] {
        let span = spans.iter().find(|span| span["id"] == json!(id)).unwrap();
        assert_eq!(span["first"], json!(first));
        assert_eq!(span["last"], json!(last));
    }
    assert_seen_objects(read, task.task_id.expose(), &note).await;
    assert_counts_space_filters(fixture, &state).await;

    let denied = refused_read(fixture, "get_task", note.refs.space_id);
    let counts = read_seen(&denied, &fixture.person, space_counts()).await;
    assert_eq!(counts["total"], 1);
    let states = read_seen(
        &denied,
        &fixture.person,
        SeenRead::CardStates {
            cards: vec![tail.id],
            mutes: SeenMutes::Apply,
        },
    )
    .await;
    assert_eq!(states["items"], json!([]));
    check_seen_tombstones(fixture, &state, &task, &note).await;
}

async fn assert_seen_entry_checks(fixture: &Fixture) {
    let caller = browser_caller(&fixture.person);
    assert!(matches!(
        get_since_you_looked(&fixture.state, &caller, "team", space_counts()).await,
        Err(FeedError::SeenStateUnsupported)
    ));
    let denied = refused_read(fixture, "get_since_you_looked", None);
    assert!(matches!(
        get_since_you_looked(&denied, &caller, "missing-namespace", space_counts()).await,
        Err(FeedError::Caller(lorebay_core::CallerError::Refused(_)))
    ));
    let denied = refused_read(fixture, "list_feed", None);
    assert!(matches!(
        list_feed(
            &denied,
            &caller,
            "missing-namespace",
            FeedFilters {
                space: Some(SPACE.into()),
                ..Default::default()
            },
            FeedPosition::default()
        )
        .await,
        Err(FeedError::Caller(lorebay_core::CallerError::Refused(_)))
    ));
}

async fn seed_seen_cards(fixture: &Fixture, events: &[Event]) -> [Event; 5] {
    let result = events
        .iter()
        .find(|event| event.kind == "task.finished")
        .unwrap();
    let knowledge = events
        .iter()
        .find(|event| event.kind == "knowledge.written")
        .unwrap();
    let old_at = (Utc::now() + TimeDelta::seconds(1))
        .with_nanosecond(123_456_000)
        .unwrap();
    let old = feed_event(result, old_at);
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    apply_batch(&fixture.runtime, handler, from_ref(&old))
        .await
        .unwrap();
    assert_aged_card(fixture, &old).await;

    let start = old_at + TimeDelta::days(15);
    let [first, bridge, tail] =
        [0, 20, 40].map(|minutes| feed_event(result, start + TimeDelta::minutes(minutes)));
    let mut note = feed_event(knowledge, start + TimeDelta::minutes(45));
    let mut own = feed_event(result, start + TimeDelta::minutes(25));
    own.actor = knowledge.actor.clone();
    note.actor = result.actor.clone();
    apply_batch(&fixture.runtime, handler, &[first.clone(), tail.clone()])
        .await
        .unwrap();
    apply_batch(
        &fixture.runtime,
        handler,
        &[bridge.clone(), own, note.clone()],
    )
    .await
    .unwrap();

    [first, bridge, tail, old, note]
}

async fn assert_aged_card(fixture: &Fixture, old: &Event) {
    for (days, unseen) in [(0, true), (15, false)] {
        let state = seen_at(fixture, old.occurred_at + TimeDelta::days(days));
        let read = async |query| read_seen(&state, &fixture.person, query).await;
        let reply = read(SeenRead::CardStates {
            cards: vec![old.id],
            mutes: SeenMutes::Apply,
        })
        .await;
        let changes = if unseen { vec![old.id] } else { Vec::new() };
        assert_eq!(
            reply["items"],
            json!([{"id": old.id, "unseen": unseen, "unseen_changes": changes}])
        );
        let dots = if unseen {
            json!([{"id": old.refs.space_id}])
        } else {
            json!([])
        };
        assert_eq!(read(changed_spaces()).await["items"], dots);
        let counts = read(space_counts()).await;
        assert_eq!(counts["total"], usize::from(unseen));
        assert!(counts["current_goals"].is_null());
        if !unseen {
            let card = json!({"kind":"card","card":old.id,"as_of":reply["as_of"],"mutes":"apply"});
            assert_eq!(
                send_mark(&state, &mark_caller(fixture), Some(SPACE), card)
                    .await
                    .unwrap(),
                0
            );
        }
    }
}

fn seen_key() -> lorebay_types::HashKey {
    lorebay_types::HashKey::from_hex(&"a".repeat(64)).unwrap()
}

pub(super) fn seen_at(fixture: &Fixture, at: DateTime<Utc>) -> LibraryState {
    fixture.state_with(Gates {
        clock: Some(Arc::new(FixedClock(at.into()))),
        seen_state: true,
        hash_key: Some(seen_key()),
        ..Gates::default()
    })
}

pub(super) async fn index_change_at(
    fixture: &Fixture,
    event: &Event,
    at: DateTime<Utc>,
) -> Result<()> {
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    apply_batch(&fixture.runtime, handler, &[feed_event(event, at)]).await
}

fn seen_claims(as_of: &serde_json::Value) -> serde_json::Value {
    use aws_lc_rs::aead::{AES_256_GCM, Aad, Nonce, RandomizedNonceKey};
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let mut token = URL_SAFE_NO_PAD.decode(as_of.as_str().unwrap()).unwrap();
    let nonce_offset = token.len() - AES_256_GCM.nonce_len();
    let (ciphertext, nonce) = token.split_at_mut(nonce_offset);
    let nonce = Nonce::try_assume_unique_for_key(nonce).unwrap();
    let key = seen_key().keyed_digest("catch_up_as_of", "v1");
    let cipher = RandomizedNonceKey::new(&AES_256_GCM, &key).unwrap();
    serde_json::from_slice(
        cipher
            .open_in_place(nonce, Aad::empty(), ciphertext)
            .unwrap(),
    )
    .unwrap()
}

async fn assert_seen_page(
    read: impl AsyncFn(SeenRead) -> serde_json::Value,
    [note, first, tail]: [&Event; 3],
) {
    let page = async |cursor| {
        read(SeenRead::UnseenCards {
            filters: FeedFilters::default(),
            mutes: SeenMutes::Show,
            limit: Some(1),
            cursor,
        })
        .await
    };
    let top = page(None).await;
    assert_eq!(top["items"][0]["id"], json!(note.id));
    assert_eq!(top["more"], json!([{"id": note.refs.space_id, "count": 1}]));
    assert_eq!(top["muted"], json!({"agents": 0, "goals": 0}));
    let second = page(Some(top["next_cursor"].as_str().unwrap().into())).await;
    assert_eq!(second["items"][0]["id"], json!(first.id));
    assert!(second.get("more").is_none());
    assert!(second["next_cursor"].is_null());
    let claims = seen_claims(&second["as_of"]);
    assert_eq!(claims["v"], 4);
    assert_eq!(claims["read_kind"], "unseen_cards");
    assert_eq!(claims["mutes"], "show");
    let span = &claims["cards"][0];
    assert_eq!(span["id"], json!(first.id));
    assert_eq!(span["first"], json!(first.occurred_at));
    assert_eq!(span["last"], json!(tail.occurred_at));
}

async fn assert_seen_objects(
    read: impl AsyncFn(SeenRead) -> serde_json::Value,
    task: &str,
    note: &Event,
) {
    let entry = note.refs.record.as_ref().unwrap().id.to_string();
    let counts = read(space_counts()).await;
    assert_eq!(counts["total"], 4);
    assert_eq!(
        counts["by_kind"],
        json!({
            "goal_updates":0, "results":3, "answers":0, "knowledge":1, "people_and_live_views":0
        })
    );
    assert_eq!(
        counts["bars"],
        json!([{
            "goal":null, "count":4, "by_kind":counts["by_kind"], "update":null
        }])
    );
    assert!(counts["current_goals"].is_null());
    assert_eq!(
        read(changed_spaces()).await["items"],
        json!([{"id": note.refs.space_id}])
    );
    let halos = read(SeenRead::Halos {
        ids: vec![task.into(), entry.clone()],
    })
    .await;
    let items = halos["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.contains(&json!({"id": task, "count": 3})));
    assert!(items.contains(&json!({"id": entry, "count": 1})));
    let live = read(SeenRead::LiveView {
        space: SPACE.into(),
        task: Some(task.into()),
        goal: None,
    })
    .await;
    assert_eq!(live["total"], 3);
    assert_eq!(live["by_subkind"], json!({"result_delivered": 3}));
    assert_eq!(live["objects"], json!([task]));
    assert!(live["last_looked_at"].is_null());
}

async fn assert_counts_space_filters(fixture: &Fixture, state: &LibraryState) {
    fixture
        .state
        .run_write(async |write| {
            let changes = SpaceChanges::new(None, None, Some("operations".into()), None, None)?;
            change_space(write, &fixture.person, SPACE, changes).await
        })
        .await
        .unwrap();
    let counts = |spaces| SeenRead::Counts {
        space: None,
        spaces,
        kinds: BTreeSet::new(),
        bars: None,
    };
    let reply = read_seen(
        state,
        &fixture.person,
        counts(vec![SPACE.into(), "operations".into()]),
    )
    .await;
    assert_eq!(reply["total"], 4);
    assert_eq!(reply["bars"].as_array().unwrap().len(), 1);
    assert!(matches!(
        get_since_you_looked(
            state,
            &browser_caller(&fixture.person),
            "team",
            counts(vec![SPACE.into(), "missing-space".into()])
        )
        .await,
        Err(FeedError::NotFound)
    ));
}

async fn check_seen_tombstones(
    fixture: &Fixture,
    state: &LibraryState,
    task: &lorebay_core::CreatedTask,
    note: &Event,
) {
    let read = async || read_seen(state, &fixture.person, space_counts()).await;
    mark(
        fixture,
        note,
        ErasureScope {
            kind: ScopeKind::Version,
            id: version(note),
        },
        ErasureCause::Removal,
    )
    .await;
    assert_eq!(read().await["total"], 4);
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(task)).await)
        .await
        .unwrap();
    assert_eq!(read().await["total"], 1);
    mark(
        fixture,
        note,
        ErasureScope {
            kind: ScopeKind::Record,
            id: note.refs.record.as_ref().unwrap().id,
        },
        ErasureCause::Erasure,
    )
    .await;
    assert_eq!(read().await["total"], 0);
    assert_eq!(
        read_seen(state, &fixture.person, changed_spaces()).await["items"],
        json!([])
    );
    check_erased_space(fixture, state, note).await;
}

async fn check_erased_space(fixture: &Fixture, state: &LibraryState, note: &Event) {
    let space_id = note.refs.space_id.unwrap();
    mark(
        fixture,
        note,
        ErasureScope {
            kind: ScopeKind::Space,
            id: space_id,
        },
        ErasureCause::Deletion,
    )
    .await;
    assert!(matches!(
        get_since_you_looked(
            state,
            &browser_caller(&fixture.person),
            "team",
            space_counts()
        )
        .await,
        Err(FeedError::NotFound)
    ));
    assert!(matches!(
        list_feed(
            state,
            &fixture.person,
            "team",
            FeedFilters {
                space: Some(SPACE.into()),
                ..Default::default()
            },
            FeedPosition::default()
        )
        .await,
        Err(FeedError::NotFound)
    ));
}

#[tokio::test]
async fn card_states_reads_past_many_refused_requests_when_feed_batch_is_thousand() {
    with_sqlite(async |fixture, _| {
        let base = (Utc::now() + TimeDelta::seconds(1))
            .with_nanosecond(0)
            .unwrap();
        let card_id = seed_crowded_request_card(fixture, base).await;
        let mut core = lorebay_core::Settings::default();
        core.feed_batch = 1_000;
        let denied = fixture.state_with(Gates {
            seen_state: true,
            hash_key: Some(seen_key()),
            clock: Some(Arc::new(FixedClock((base + TimeDelta::days(15)).into()))),
            core: Some(core),
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_request",
                space_id: None,
            })),
            ..Gates::default()
        });
        let states = read_seen(
            &denied,
            &fixture.person,
            SeenRead::CardStates {
                cards: vec![card_id],
                mutes: SeenMutes::Apply,
            },
        )
        .await;
        assert_eq!(
            states["items"],
            json!([{"id": card_id, "unseen": false, "unseen_changes": []}])
        );
    })
    .await;
}

async fn seed_crowded_request_card(fixture: &Fixture, base: DateTime<Utc>) -> Uuid {
    use lorebay_core::{AGENT_WRITE_WINDOW, AskQuestion, ask_question};

    fixture.space().await;
    let task = fixture.task("Crowded card").await;
    let rate_clock = Arc::new(StepClock::at(SystemTime::now()));
    let write_state = fixture.state_with(Gates {
        rate_limits: Some(Arc::new(lorebay_http::MemoryRateLimitStore::new(
            rate_clock.clone(),
        ))),
        ..Gates::default()
    });
    for _ in 0..1_000 {
        let input = AskQuestion::builder()
            .to(fixture.person.person_id.clone())
            .question("Which route?".to_owned())
            .task_id(Some(task.task_id.clone()))
            .build();
        write_state
            .run_write(async |write| ask_question(write, &fixture.agent, SPACE, input).await)
            .await
            .unwrap();
        rate_clock.advance(AGENT_WRITE_WINDOW.as_secs());
    }
    let mut requests: Vec<_> = read_events(&fixture.database, Position::START, 2_000)
        .await
        .unwrap()
        .into_iter()
        .filter(|event| event.kind == "request.created")
        .collect();
    assert_eq!(requests.len(), 1_000);
    let task_id: Uuid = requests[0].metadata["task_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let mut readable = feed_event(&requests[0], base);
    readable.kind = "task.started".into();
    readable.refs.record = Some(RecordRef::builder().kind("task").id(task_id).build());
    readable.metadata.clear();
    for (offset, event) in requests.iter_mut().enumerate() {
        event.occurred_at = base + TimeDelta::milliseconds(offset as i64 + 1);
    }
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    apply_batch(&fixture.runtime, handler, from_ref(&readable))
        .await
        .unwrap();
    for chunk in requests.chunks(250) {
        apply_batch(&fixture.runtime, handler, chunk).await.unwrap();
    }
    readable.id
}

#[tokio::test]
async fn seen_point_follows_join_leave_and_rejoin() {
    with_postgres(check_seen_point).await;
    with_sqlite(async |fixture, _| check_seen_point(fixture).await).await;
}

async fn check_seen_point(fixture: &Fixture) {
    use lorebay_core::{SpaceRole, add_space_member};

    let (_, events) = seed_purge_events(fixture).await;
    let result = events
        .iter()
        .find(|event| event.kind == "task.finished")
        .unwrap();
    let earlier = feed_event(result, Utc::now() - TimeDelta::minutes(1));
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    apply_batch(&fixture.runtime, handler, from_ref(&earlier))
        .await
        .unwrap();
    let join_at = (Utc::now() + TimeDelta::seconds(1))
        .with_nanosecond(123_800_000)
        .unwrap();
    let state = &seen_at(fixture, join_at);
    let owner = &fixture.person;
    let (reader, _) = org_member(
        state,
        &TestCallerResolver::default(),
        owner,
        "reader",
        &[SPACE],
    )
    .await;
    let read = async |query| read_seen(state, &reader, query).await;
    assert_eq!(
        read(space_counts()).await["current_goals"],
        json!(result.refs.space_id)
    );
    let recent = feed_event(result, join_at + TimeDelta::microseconds(400));
    apply_batch(&fixture.runtime, handler, from_ref(&recent))
        .await
        .unwrap();
    assert_eq!(
        read(changed_spaces()).await["items"],
        json!([{"id":result.refs.space_id}])
    );
    assert_eq!(read(space_counts()).await["total"], 1);
    remove_space_member(
        state,
        owner,
        SPACE,
        "reader",
        RemovalConfirmation::Confirmed,
    )
    .await
    .unwrap();
    assert_eq!(read(changed_spaces()).await["items"], json!([]));
    let rejoined = &seen_at(fixture, recent.occurred_at + TimeDelta::microseconds(600));
    add_space_member(rejoined, owner, SPACE, "reader", SpaceRole::Contributor)
        .await
        .unwrap();
    assert_eq!(read(changed_spaces()).await["items"], json!([]));
    assert_eq!(
        read(space_counts()).await["current_goals"],
        json!(result.refs.space_id)
    );
}

pub(super) fn space_counts() -> SeenRead {
    SeenRead::Counts {
        space: Some(SPACE.into()),
        spaces: Vec::new(),
        kinds: BTreeSet::new(),
        bars: None,
    }
}

fn changed_spaces() -> SeenRead {
    SeenRead::ChangedSpaces {
        spaces: Vec::new(),
        limit: None,
        cursor: None,
    }
}

pub(super) async fn read_seen(
    state: &lorebay_core::LibraryState,
    caller: &lorebay_core::Caller,
    read: SeenRead,
) -> serde_json::Value {
    serde_json::to_value(
        get_since_you_looked(state, &browser_caller(caller), "team", read)
            .await
            .unwrap(),
    )
    .unwrap()
}

fn browser_caller(caller: &lorebay_core::Caller) -> lorebay_core::Caller {
    lorebay_core::Caller {
        channel: Some(lorebay_core::ActorChannel::Web),
        ..caller.clone()
    }
}

#[tokio::test]
async fn mark_seen_matches_the_read_and_records_last_look() {
    with_postgres(check_marks).await;
    with_sqlite(async |fixture, _| check_marks(fixture).await).await;
}

async fn check_marks(fixture: &Fixture) {
    let (task, events) = seed_purge_events(fixture).await;
    let [_, _, _, _, note] = seed_seen_cards(fixture, &events).await;
    let caller = mark_caller(fixture);
    let state = seen_at(fixture, note.occurred_at);
    check_denied_marks(fixture, note.occurred_at, &caller, task.task_id.expose()).await;
    check_snapshot_marks(fixture, &state, &caller, &note).await;
    let read = async |query| read_seen(&state, &caller, query).await;
    let mark = async |space, value| send_mark(&state, &caller, space, value).await;
    let task_id = task.task_id.expose();
    let records = json!({"kind":"records","records":[note.refs.record.as_ref().unwrap().id]});
    assert_eq!(mark(Some(SPACE), records).await.unwrap(), 1);
    let open = json!({"kind":"open","object":{"kind":"task","id":task_id},"request":null});
    assert_eq!(mark(Some(SPACE), open).await.unwrap(), 0);
    let header = read(SeenRead::LiveView {
        space: SPACE.into(),
        goal: None,
        task: Some(task_id.into()),
    })
    .await;
    assert!(header["last_looked_at"].is_string());
    assert_eq!(header["total"], 0);
    assert_eq!(
        mark(
            Some(SPACE),
            json!({"kind":"all","as_of":header["as_of"],"task":task_id})
        )
        .await
        .unwrap(),
        0
    );
}

async fn check_denied_marks(
    fixture: &Fixture,
    at: DateTime<Utc>,
    caller: &lorebay_core::Caller,
    task: &str,
) {
    let state = seen_at(fixture, at);
    let read = fixture.state_with(Gates {
        clock: Some(Arc::new(FixedClock(at.into()))),
        seen_state: true,
        hash_key: Some(seen_key()),
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_space",
            space_id: None,
        })),
        ..Gates::default()
    });
    let sealed = read_seen(&read, caller, seen_cards(None, None)).await;
    assert_eq!(
        send_mark(
            &state,
            caller,
            None,
            json!({"kind":"all", "as_of":sealed["as_of"], "mutes":"apply"})
        )
        .await
        .unwrap(),
        0
    );
    let denied = refused_read(fixture, "get_since_you_looked", None);
    let records = json!({"kind":"records", "records":[task]});
    assert!(matches!(
        send_mark(&denied, caller, Some(SPACE), records).await,
        Err(FeedError::Caller(_))
    ));
    let unknown = Uuid::now_v7();
    let records = json!({"kind":"records", "records":[task, unknown]});
    assert!(matches!(
        send_mark(&state, caller, Some(SPACE), records).await,
        Err(FeedError::NotFound)
    ));
}

async fn check_snapshot_marks(
    fixture: &Fixture,
    state: &LibraryState,
    caller: &lorebay_core::Caller,
    note: &Event,
) {
    let read = async |query| read_seen(state, caller, query).await;
    let mark = async |space, value| send_mark(state, caller, space, value).await;
    let states = read(SeenRead::CardStates {
        cards: vec![note.id],
        mutes: SeenMutes::Apply,
    })
    .await;
    let snapshot = read(seen_cards(Some(SPACE), Some(1))).await;
    for (space, token) in [(None, &snapshot["as_of"]), (Some(SPACE), &states["as_of"])] {
        assert!(matches!(
            mark(space, json!({"kind":"all","as_of":token,"mutes":"apply"})).await,
            Err(FeedError::Invalid("as_of", _))
        ));
    }
    index_change_at(fixture, note, note.occurred_at)
        .await
        .unwrap();
    assert!(matches!(
        mark(Some(SPACE), json!({"kind":"all","as_of":snapshot["as_of"],"mutes":"apply","filters":{"kind":["answers"]}})).await,
        Err(FeedError::Invalid("as_of", _))
    ));
    let card = json!({"kind":"card","card":note.id,"as_of":states["as_of"],"mutes":"apply"});
    assert_eq!(mark(Some(SPACE), card.clone()).await.unwrap(), 1);
    assert_eq!(mark(Some(SPACE), card).await.unwrap(), 0);
    assert_eq!(
        mark(
            Some(SPACE),
            json!({"kind":"all","as_of":snapshot["as_of"],"mutes":"apply"})
        )
        .await
        .unwrap(),
        3
    );
    assert_eq!(read(space_counts()).await["total"], 1);
    let fresh = read_late_note(fixture, caller, note).await;
    assert_missing_position(fixture, state, caller, &fresh).await;
}

async fn read_late_note(
    fixture: &Fixture,
    caller: &lorebay_core::Caller,
    note: &Event,
) -> serde_json::Value {
    let policy = Arc::new(MarkPolicy::default());
    let state = fixture.state_with(Gates {
        clock: Some(Arc::new(FixedClock(note.occurred_at.into()))),
        seen_state: true,
        hash_key: Some(seen_key()),
        caller_policy: Some(policy.clone()),
        ..Gates::default()
    });
    let fresh = read_seen(&state, caller, seen_cards(Some(SPACE), Some(1))).await;
    assert_eq!(fresh["items"].as_array().unwrap().len(), 1);
    assert_eq!(fresh["items"][0]["id"], json!(note.id));
    assert_eq!(
        *policy.task_reads.lock().unwrap(),
        0,
        "Fully seen cards need no record policy check"
    );
    fresh
}

async fn assert_missing_position(
    fixture: &Fixture,
    state: &LibraryState,
    caller: &Caller,
    snapshot: &serde_json::Value,
) {
    use sea_orm::ExprTrait;

    let position: Uuid =
        serde_json::from_value(seen_claims(&snapshot["as_of"])["position"].clone()).unwrap();
    fixture
        .runtime
        .write(async |tx| {
            tx.execute(
                Query::delete()
                    .from_table(Alias::new("seen_position"))
                    .and_where(Expr::col(Alias::new("position_id")).eq(position)),
            )
            .await
        })
        .await
        .unwrap();
    let all = json!({"kind":"all","as_of":snapshot["as_of"],"mutes":"apply"});
    assert!(matches!(
        send_mark(state, caller, Some(SPACE), all).await,
        Err(FeedError::Invalid("as_of", _))
    ));
    assert_eq!(read_seen(state, caller, space_counts()).await["total"], 1);
}

#[tokio::test]
async fn mark_seen_open_marks_answers_without_marking_knowledge_approval() {
    with_postgres(check_open_answer).await;
    with_sqlite(async |fixture, _| check_open_answer(fixture).await).await;
}

async fn check_open_answer(fixture: &Fixture) {
    let (task, events) = seed_purge_events(fixture).await;
    let requests = ask_and_answer(fixture, &task).await;
    let answer = requests
        .iter()
        .find(|event| event.kind == "request.resolved")
        .unwrap();
    let request_id = answer.refs.record.as_ref().unwrap().id;
    let at = answer.occurred_at + TimeDelta::seconds(1);
    let mut approval = events
        .into_iter()
        .find(|event| event.kind == "knowledge.written")
        .unwrap();
    approval.kind = "knowledge.approved".into();
    approval.metadata.extend([
        ("action".into(), json!("change")),
        ("request".into(), json!(request_id)),
    ]);
    approval.actor = requests[0].actor.clone();
    let mut answer = feed_event(answer, at);
    answer.actor = approval.actor.clone();
    index_change_at(fixture, &approval, at).await.unwrap();
    index_change_at(fixture, &answer, at).await.unwrap();
    let state = seen_at(fixture, at);
    let caller = mark_caller(fixture);
    let open = json!({"kind":"open","object":{"kind":"task","id":task.task_id.expose()},"request":request_id});
    let mut missing = open.clone();
    missing.as_object_mut().unwrap().remove("request");
    assert!(serde_json::from_value::<SeenMark>(missing).is_err());
    let mut unrelated = open.clone();
    unrelated["object"] =
        json!({"kind":"knowledge","id":approval.refs.record.as_ref().unwrap().id});
    assert!(matches!(
        send_mark(&state, &caller, Some(SPACE), unrelated).await,
        Err(FeedError::NotFound)
    ));

    assert_eq!(
        send_mark(&state, &caller, Some(SPACE), open).await.unwrap(),
        1
    );
    let counts = read_seen(&state, &caller, space_counts()).await;
    assert_eq!(counts["total"], 1);
    assert_eq!(counts["by_kind"]["answers"], 0);
    assert_eq!(counts["by_kind"]["knowledge"], 1);
    index_change_at(fixture, &answer, at).await.unwrap();
    check_deleted_live_view(fixture, &state, &caller, &task).await;
}

async fn check_deleted_live_view(
    fixture: &Fixture,
    state: &LibraryState,
    caller: &lorebay_core::Caller,
    task: &lorebay_core::CreatedTask,
) {
    let task_id = task.task_id.expose();
    let header = read_seen(
        state,
        caller,
        SeenRead::LiveView {
            space: SPACE.into(),
            goal: None,
            task: Some(task_id.into()),
        },
    )
    .await;
    assert_eq!(header["by_subkind"]["answer"], 1);
    let all = json!({"kind":"all","as_of":header["as_of"],"task":task_id});
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(task)).await)
        .await
        .unwrap();
    assert!(matches!(
        send_mark(state, caller, Some(SPACE), all).await,
        Err(FeedError::NotFound)
    ));
    assert_eq!(
        read_seen(state, caller, space_counts()).await["by_kind"]["answers"],
        1
    );
}

#[tokio::test]
async fn mark_seen_commits_multiple_parts_and_refuses_deleted_accounts() {
    with_postgres(check_mark_parts).await;
    with_sqlite(async |fixture, _| check_mark_parts(fixture).await).await;
}

async fn check_mark_parts(fixture: &Fixture) {
    let (task, events) = seed_purge_events(fixture).await;
    let event = events
        .iter()
        .find(|event| event.kind == "task.finished")
        .unwrap();
    let at = event.occurred_at + TimeDelta::seconds(1);
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    let actor = &events
        .iter()
        .find(|event| event.kind == "knowledge.written")
        .unwrap()
        .actor;
    let changes = (0..1_001)
        .flat_map(|_| {
            let mut own = feed_event(event, at);
            own.actor = actor.clone();
            [feed_event(event, at), own]
        })
        .collect::<Vec<_>>();
    for part in changes.chunks(100) {
        apply_batch(&fixture.runtime, handler, part).await.unwrap();
    }
    let state = seen_at(fixture, at);
    let caller = mark_caller(fixture);
    let records = json!({"kind":"records","records":[task.task_id.expose()]});
    let read = read_seen(&state, &caller, seen_cards(None, None)).await;
    assert!(
        read["as_of"].as_str().unwrap().len() < 2_000,
        "Fragmented coverage must fit in the mark request"
    );
    assert_eq!(
        read_seen(&state, &caller, space_counts()).await["total"],
        1_001
    );
    check_mark_authorizations(fixture, &caller, event, at, &read).await;
    assert_eq!(read_seen(&state, &caller, space_counts()).await["total"], 0);
    index_change_at(fixture, event, at).await.unwrap();
    assert_eq!(
        send_mark(&state, &caller, Some(SPACE), records.clone())
            .await
            .unwrap(),
        1
    );
    let account = ErasureScope {
        kind: ScopeKind::Account,
        id: caller.account_id.as_ref().unwrap().parse().unwrap(),
    };
    let mut account_event = event.clone();
    account_event.tenant_id = None;
    account_event.refs.space_id = None;
    mark(fixture, &account_event, account, ErasureCause::Deletion).await;
    assert!(matches!(
        send_mark(&state, &caller, Some(SPACE), records).await,
        Err(FeedError::Caller(lorebay_core::CallerError::AccountDeleted))
    ));
}

#[derive(Default)]
struct MarkPolicy {
    spaces: Mutex<Vec<Option<Uuid>>>,
    deny: Mutex<VecDeque<RefusalKind>>,
    task_reads: Mutex<usize>,
}

impl CallerPolicy for MarkPolicy {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async move {
            if call.operation == CallOperation::Read("get_task") {
                *self.task_reads.lock().unwrap() += 1;
            }
            if call.operation != CallOperation::Write(WriteOperation::MarkSeen) {
                return Ok(Allowance::Allowed);
            }
            assert!(matches!(
                call.target,
                CallTarget::None | CallTarget::Space(_)
            ));
            let target = space_of_target(tx, call.caller, call.target).await?;
            assert_eq!(
                target.as_ref().map(|space| &space.id),
                call.space.map(|space| &space.id)
            );
            let space = target.map(|space| space.id.parse().unwrap());
            self.spaces.lock().unwrap().push(space);
            let mut deny = self.deny.lock().unwrap();
            if space.is_some()
                && let Some(kind) = deny.pop_front()
            {
                return Ok(Allowance::Refused(Refusal {
                    kind,
                    code: "test.mark_refused",
                    sentence: Message::verbatim("Mark refused."),
                    members: Default::default(),
                }));
            }
            Ok(Allowance::Allowed)
        })
    }
}

async fn check_mark_authorizations(
    fixture: &Fixture,
    caller: &Caller,
    event: &Event,
    at: DateTime<Utc>,
    read: &serde_json::Value,
) {
    let policy = Arc::new(MarkPolicy::default());
    let state = fixture.state_with(Gates {
        clock: Some(Arc::new(FixedClock(at.into()))),
        seen_state: true,
        hash_key: Some(seen_key()),
        caller_policy: Some(policy.clone()),
        ..Gates::default()
    });
    let all = json!({"kind":"all","as_of":read["as_of"],"mutes":"apply"});
    policy
        .deny
        .lock()
        .unwrap()
        .extend([RefusalKind::Rule, RefusalKind::Conflict]);
    assert!(matches!(
        send_mark(&state, caller, None, all.clone()).await,
        Err(FeedError::Caller(lorebay_core::CallerError::Refused(
            Refusal {
                kind: RefusalKind::Conflict,
                ..
            }
        )))
    ));
    assert_eq!(
        send_mark(&state, caller, None, all.clone()).await.unwrap(),
        1,
        "A retry commits the tail after a refusal interrupted the first attempt"
    );
    assert_eq!(send_mark(&state, caller, None, all).await.unwrap(), 0);
    assert_eq!(
        *policy.spaces.lock().unwrap(),
        [
            None,
            event.refs.space_id,
            event.refs.space_id,
            None,
            event.refs.space_id,
            None
        ],
        "Retry must resume past the denied part"
    );
    let fresh = read_seen(&state, caller, seen_cards(None, None)).await;
    let all = json!({"kind":"all","as_of":fresh["as_of"],"mutes":"apply"});
    assert_eq!(send_mark(&state, caller, None, all).await.unwrap(), 1_000);
}

fn mark_caller(fixture: &Fixture) -> lorebay_core::Caller {
    let mut caller = browser_caller(&fixture.person);
    caller.account_id = Some(Uuid::now_v7().to_string());
    caller
}

fn seen_cards(space: Option<&str>, limit: Option<usize>) -> SeenRead {
    SeenRead::UnseenCards {
        filters: FeedFilters {
            space: space.map(str::to_owned),
            ..Default::default()
        },
        mutes: SeenMutes::Apply,
        limit,
        cursor: None,
    }
}

async fn send_mark(
    state: &LibraryState,
    caller: &lorebay_core::Caller,
    space: Option<&str>,
    value: serde_json::Value,
) -> Result<u64, FeedError> {
    mark_seen(
        state,
        caller,
        "team",
        space,
        serde_json::from_value::<SeenMark>(value).unwrap(),
    )
    .await
}

#[tokio::test]
async fn catch_up_expiry_and_version_purge_remove_only_covered_marks() {
    with_postgres(check_mark_retention).await;
    with_sqlite(async |fixture, _| check_mark_retention(fixture).await).await;
}

async fn check_mark_retention(fixture: &Fixture) {
    let (_, events) = seed_purge_events(fixture).await;
    let note = events
        .iter()
        .find(|event| event.kind == "knowledge.written")
        .unwrap();
    let now = DateTime::from_timestamp_millis(note.occurred_at.timestamp_millis()).unwrap()
        + TimeDelta::microseconds(900);
    index_change_at(fixture, note, now).await.unwrap();
    let index = Query::select()
        .column(Alias::new("change_id"))
        .from(Alias::new("indexed_change"))
        .limit(1)
        .to_owned();
    let change: Uuid = fixture
        .database
        .query_one(&index)
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap();
    seed_display_rows(fixture, note, "seen_change", [(change, now); 251]).await;
    let expired = now - TimeDelta::days(14) - TimeDelta::microseconds(1);
    let at_cutoff = now - TimeDelta::days(14);
    for table in ["seen_change", "last_look"] {
        seed_display_rows(
            fixture,
            note,
            table,
            [(Uuid::now_v7(), expired), (Uuid::now_v7(), at_cutoff)],
        )
        .await;
    }
    let scope = ErasureScope {
        kind: ScopeKind::Version,
        id: version(note),
    };
    mark(fixture, note, scope, ErasureCause::Erasure).await;
    assert_eq!(
        purge_parts(&fixture.runtime, scope, ErasureCause::Erasure).await,
        3
    );
    assert_eq!(display_rows(fixture, "seen_change").await, 2);

    assert_display_retention(fixture, now, at_cutoff).await;
}

async fn assert_display_retention(fixture: &Fixture, now: DateTime<Utc>, at_cutoff: DateTime<Utc>) {
    // `history.changes` alone leaves `catch_up` at 14 days.
    let mut kept = lorebay_core::Settings::default();
    let mut checks = Checks::new(Vec::new());
    lorebay_core::HistoryConfig::builder()
        .changes(Some("30d".into()))
        .build()
        .check(&mut checks.root().group("history"), &mut kept);
    checks.finish().unwrap();
    let retention = RetentionJob::new(Vec::new(), Arc::new(FixedClock(now.into())))
        .with_precise_rules(lorebay_core::retention_rules(&kept));
    let settings = RunnerSettings::builder()
        .parts(Arc::default())
        .database(fixture.runtime.clone())
        .leases(Arc::new(InProcessLeases::default()) as Arc<dyn JobLeases>)
        .roles(vec![ProcessRole::Work])
        .build();
    let runner = JobRunner::start(settings, vec![Arc::new(retention)])
        .await
        .unwrap();
    assert!(
        eventually(WAIT, async || {
            display_rows(fixture, "seen_change").await == 1
                && display_rows(fixture, "last_look").await == 1
        })
        .await
    );
    runner.stop().await;
    for (table, age) in [("seen_change", "event_time"), ("last_look", "looked_at")] {
        let survivor = Query::select()
            .column(Alias::new(age))
            .from(Alias::new(table))
            .to_owned();
        let actual: DateTime<Utc> = fixture
            .database
            .query_one(&survivor)
            .await
            .unwrap()
            .unwrap()
            .try_get_by_index(0)
            .unwrap();
        assert_eq!(actual, at_cutoff);
    }
}

async fn seed_display_rows<const N: usize>(
    fixture: &Fixture,
    event: &Event,
    table: &str,
    rows: [(Uuid, DateTime<Utc>); N],
) {
    let (record, age, extra) = if table == "seen_change" {
        ("change_id", "event_time", "seen_at")
    } else {
        ("object_id", "looked_at", "outermost_id")
    };
    let mut insert = Query::insert();
    insert.into_table(Alias::new(table)).columns(
        [
            "tenant_id",
            "space_id",
            "person_id",
            "account_id",
            record,
            age,
            extra,
        ]
        .map(Alias::new),
    );
    for (record, at) in rows {
        let age = at.fixed_offset();
        let other = if table == "seen_change" {
            event.occurred_at.fixed_offset().into()
        } else {
            record.into()
        };
        insert
            .values([
                event.tenant_id.unwrap().into(),
                event.refs.space_id.unwrap().into(),
                Uuid::now_v7().into(),
                Uuid::now_v7().into(),
                record.into(),
                age.into(),
                other,
            ])
            .unwrap();
    }
    let insert = insert.to_owned();
    fixture
        .runtime
        .write(async |tx| tx.execute(&insert).await)
        .await
        .unwrap();
}

async fn display_rows(fixture: &Fixture, table: &str) -> i64 {
    let rows = Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .from(Alias::new(table))
        .to_owned();
    fixture
        .database
        .query_one(&rows)
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

#[tokio::test]
async fn list_feed_bounds_later_part_reads_by_limit() {
    with_postgres(check_bounded_later_parts).await;
    with_sqlite(async |fixture, _| check_bounded_later_parts(fixture).await).await;
}

async fn check_bounded_later_parts(fixture: &Fixture) {
    let (_, events) = seed_purge_events(fixture).await;
    let finished = events
        .iter()
        .find(|event| event.kind == "task.finished")
        .unwrap();
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    let base = Utc::now();
    let batch: Vec<_> = (0..1_000)
        .map(|offset| feed_event(finished, base - TimeDelta::hours(offset)))
        .collect();
    for part in batch.chunks(100) {
        apply_batch(&fixture.runtime, handler, part).await.unwrap();
    }
    let first = list_feed(
        &fixture.state,
        &fixture.person,
        "team",
        FeedFilters::default(),
        FeedPosition {
            limit: Some(1),
            ..FeedPosition::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(first.total, 1_000);
    let policy = Arc::new(MarkPolicy::default());
    let metered = fixture.state_with(Gates {
        caller_policy: Some(policy.clone()),
        ..Gates::default()
    });
    let second = list_feed(
        &metered,
        &fixture.person,
        "team",
        FeedFilters::default(),
        FeedPosition {
            limit: Some(1),
            cursor: first.next_cursor,
            ..FeedPosition::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(second.total, 1_000);
    assert!(*policy.task_reads.lock().unwrap() <= 2);
    assert_bounded_feed_pages(fixture).await;
}

async fn assert_bounded_feed_pages(fixture: &Fixture) {
    let mut cursor = None;
    let mut seen = Vec::new();
    loop {
        let page = list_feed(
            &fixture.state,
            &fixture.person,
            "team",
            FeedFilters::default(),
            FeedPosition {
                limit: Some(100),
                cursor,
                ..FeedPosition::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(page.total, 1_000);
        seen.extend(page.items.into_iter().map(|card| card.id));
        if page.next_cursor.is_none() {
            break;
        }
        cursor = page.next_cursor;
    }
    assert_eq!(seen.len(), 1_000);
    assert_eq!(seen.into_iter().collect::<BTreeSet<_>>().len(), 1_000);
}

#[tokio::test]
async fn feed_wording_keeps_relayed_goal_decisions_after_not_me() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (state, juno) = super::person_requests::relay_state(fixture, Gates::default());
        let first = ready_goal(fixture, &state, "G-1").await;
        let second = ready_goal(fixture, &state, "G-2").await;
        let (ev1, ev2) = relay_and_void_goal_decisions(fixture, &state, &juno, first, second).await;
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        let handler = consumer.after_commit().unwrap();
        let base = Utc::now();
        let (f1, f2) = (
            feed_event(&ev1, base),
            feed_event(&ev2, base + TimeDelta::days(2)),
        );
        apply_batch(&fixture.runtime, handler, &[f1.clone(), f2.clone()])
            .await
            .unwrap();
        let page = read_feed(
            fixture,
            &state,
            FeedFilters {
                cards: Some(BTreeSet::from([f1.id, f2.id])),
                ..FeedFilters::default()
            },
        )
        .await;
        let texts: Vec<_> = page
            .items
            .iter()
            .map(|c| c.lines[0].text.as_str())
            .collect();
        assert_eq!(texts, ["Confirmed Launch plan", "Not yet · Launch plan"]);
    })
    .await;
}

async fn ready_goal<'a>(
    fixture: &Fixture,
    state: &LibraryState,
    goal_id: &'a str,
) -> lorebay_core::PursuitTarget<'a> {
    use lorebay_core::{GoalVerdict, NewFinding, PursuitTarget, add_finding, set_goal};
    let goal_at = PursuitTarget {
        path_space: Some(SPACE),
        goal_id,
    };
    state
        .run_write(async |w| set_goal(w, &fixture.person, SPACE, super::goals::input()).await)
        .await
        .unwrap();
    let pass = NewFinding {
        verdict: Some(GoalVerdict::Pass),
        evidence: Some("https://ci.example.com/1".into()),
        wording_version: Some(1),
        ..NewFinding::default()
    };
    state
        .run_write(async |w| add_finding(w, &fixture.person, goal_at, "C-1", pass).await)
        .await
        .unwrap();
    goal_at
}

async fn relay_and_void_goal_decisions(
    fixture: &Fixture,
    state: &LibraryState,
    juno: &Caller,
    first: lorebay_core::PursuitTarget<'_>,
    second: lorebay_core::PursuitTarget<'_>,
) -> (Event, Event) {
    use lorebay_core::{GoalNotYetAnswer, not_yet_goal};
    let ny = GoalNotYetAnswer {
        from_step_up_page: false,
        request: None,
        reason: "Wait".into(),
        quote: Some("Hold on".into()),
    };
    state
        .run_write(async |w| not_yet_goal(w, juno, first, ny.clone()).await)
        .await
        .unwrap();
    let ev1 = wait_for_events(&fixture.database, 1, |e| e.kind == "request.resolved")
        .await
        .unwrap()
        .into_iter()
        .find(|e| e.kind == "request.resolved")
        .unwrap();
    let req1 = ev1.refs.record.as_ref().unwrap().id.to_string();
    let d1 = ev1.metadata["decision"].as_str().unwrap().to_owned();
    void_relayed_decision(fixture, state, &req1, d1, false).await;
    confirm_relayed_goal(state, juno, second).await;
    let ev2 = wait_for_events(&fixture.database, 2, |e| e.kind == "request.resolved")
        .await
        .unwrap()
        .into_iter()
        .rfind(|e| e.kind == "request.resolved")
        .unwrap();
    let req2 = ev2.refs.record.as_ref().unwrap().id.to_string();
    let d2 = ev2.metadata["decision"].as_str().unwrap().to_owned();
    void_relayed_decision(fixture, state, &req2, d2, true).await;
    (ev1, ev2)
}

async fn confirm_relayed_goal(
    state: &LibraryState,
    juno: &Caller,
    goal_at: lorebay_core::PursuitTarget<'_>,
) {
    use lorebay_core::{GoalConfirm, GoalError, confirm_goal};
    let err = state
        .run_write(async |w| confirm_goal(w, juno, goal_at, GoalConfirm::default()).await)
        .await
        .unwrap_err();
    let rev = match err {
        GoalError::ConfirmPreview { preview, .. } => preview["revision"].as_i64(),
        _ => None,
    }
    .unwrap();
    state
        .run_write(async |w| {
            let input = GoalConfirm {
                revision: Some(rev),
                confirm: true,
                quote: Some("Confirm it".into()),
                ..GoalConfirm::default()
            };
            confirm_goal(w, juno, goal_at, input).await
        })
        .await
        .unwrap();
}

async fn void_relayed_decision(
    fixture: &Fixture,
    state: &LibraryState,
    req_uuid: &str,
    decision: String,
    with_confirm: bool,
) {
    use lorebay_core::{
        NotMeRequestInput, PersonRequestError, PersonRequestTarget, not_me_request,
    };
    let target = PersonRequestTarget::Id(req_uuid);
    let void = |confirm: Option<bool>, preview: Option<Vec<String>>| NotMeRequestInput {
        decision: Some(decision.clone()),
        quote: None,
        hold: None,
        undo: None,
        confirm,
        preview,
    };
    if !with_confirm {
        state
            .run_write(async |w| not_me_request(w, &fixture.person, target, void(None, None)).await)
            .await
            .unwrap();
        return;
    }
    let err = state
        .run_write(async |w| not_me_request(w, &fixture.person, target, void(None, None)).await)
        .await
        .unwrap_err();
    let preview = match err {
        PersonRequestError::ConfirmRequired { preview, .. } => {
            Some(preview.iter().map(Message::english).collect())
        }
        _ => None,
    }
    .unwrap();
    state
        .run_write(async |w| {
            not_me_request(w, &fixture.person, target, void(Some(true), Some(preview))).await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn feed_names_joined_agent_with_its_person_to_others() {
    with_postgres(check_joined_agent_line).await;
    with_sqlite(async |fixture, _| check_joined_agent_line(fixture).await).await;
}

async fn check_joined_agent_line(fixture: &Fixture) {
    let (sam, harbor) = sams_harbor(fixture).await;
    let agent = harbor.agent_id().unwrap();
    index_feed(fixture, 1, |record| record.id == agent).await;

    let others = feed_actor_texts(fixture, &fixture.person).await;
    let own = feed_actor_texts(fixture, &sam).await;

    let named = "sam's Harbor joined".to_owned();
    assert!(others.contains(&named), "{others:?}");
    assert!(own.contains(&"Harbor joined".to_owned()), "{own:?}");
}

#[tokio::test]
async fn feed_folded_line_names_other_persons_agent_with_its_person() {
    with_postgres(check_folded_agent_line).await;
    with_sqlite(async |fixture, _| check_folded_agent_line(fixture).await).await;
}

async fn check_folded_agent_line(fixture: &Fixture) {
    let (sam, harbor) = sams_harbor(fixture).await;
    let task = new_task(&fixture.state, &harbor, "Suppliers").await;
    fixture
        .state
        .run_write(async |write| finish_task(write, &harbor, target(&task), super::ended()).await)
        .await
        .unwrap();
    index_feed(fixture, 2, |record| record.kind == "task").await;

    let others = feed_actor_texts(fixture, &fixture.person).await;
    let own = feed_actor_texts(fixture, &sam).await;

    let named = "sam's Harbor · 2 changes".to_owned();
    assert!(others.contains(&named), "{others:?}");
    assert!(own.contains(&"Harbor · 2 changes".to_owned()), "{own:?}");
}

/// Sam, a member of the space, with a tool named Harbor in it.
async fn sams_harbor(fixture: &Fixture) -> (Caller, Caller) {
    fixture.space().await;
    let resolver = TestCallerResolver::default();
    let owner = &fixture.person;
    let (sam, _) = org_member(&fixture.state, &resolver, owner, "sam", &[SPACE]).await;
    let harbor = fixture.agent_named(&sam, "Harbor").await;
    (sam, harbor)
}

pub(crate) async fn index_feed(
    fixture: &Fixture,
    minimum: usize,
    wanted: impl Fn(&RecordRef) -> bool,
) {
    let matches = |event: &Event| event.refs.record.as_ref().is_some_and(&wanted);
    let events = wait_for_events(&fixture.database, minimum, matches)
        .await
        .unwrap();
    let events: Vec<_> = events.into_iter().filter(matches).collect();
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    apply_batch(&fixture.runtime, handler, &events)
        .await
        .unwrap();
}

async fn feed_actor_texts(fixture: &Fixture, reader: &Caller) -> Vec<String> {
    let filters = FeedFilters::default();
    let position = FeedPosition::default();
    let page = list_feed(
        &fixture.state,
        &browser_caller(reader),
        "team",
        filters,
        position,
    )
    .await
    .unwrap();
    let lines = page.items.into_iter().flat_map(|card| card.lines);
    lines
        .filter(|line| line.text_names_actor == Some(true))
        .map(|line| line.text)
        .collect()
}

struct SharedChannelResolver;

impl lorebay_core::CallerResolver for SharedChannelResolver {
    fn resolve<'a>(
        &'a self,
        _headers: &'a http::HeaderMap,
        _extensions: &'a http::Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }

    fn request_audience_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
    ) -> BoxFuture<'a, Result<lorebay_core::RequestAudience>> {
        Box::pin(async { Ok(lorebay_core::RequestAudience::SharedChannel) })
    }
}

pub(super) fn shared_channel_state(fixture: &Fixture) -> LibraryState {
    fixture.state_with(Gates {
        caller: Some(Arc::new(SharedChannelResolver)),
        ..Gates::default()
    })
}

async fn space_named(fixture: &Fixture, name: &str) -> String {
    let input =
        lorebay_core::NewSpace::new(name.to_owned(), Some(name.to_ascii_lowercase())).unwrap();
    let created = fixture
        .state
        .run_write(async |write| lorebay_core::create_space(write, &fixture.person, input).await)
        .await
        .unwrap();
    created.0.id
}

#[tokio::test]
async fn agent_reads_only_spaces_both_it_and_person_are_in() {
    with_postgres(check_agent_space_intersection).await;
    with_sqlite(async |fixture, _| check_agent_space_intersection(fixture).await).await;
}

async fn check_agent_space_intersection(fixture: &Fixture) {
    let (sam, harbor) = sams_harbor(fixture).await;
    let unjoined = space_named(fixture, "unjoined").await;
    let left = space_named(fixture, "left").await;
    let owner = &fixture.person;
    fixture.join_agent(&harbor, &left).await;
    add_contributor(fixture, &left, "sam").await;
    add_contributor(fixture, &unjoined, "sam").await;
    let sam_other = fixture.agent_named(&sam, "Other").await;
    fixture.join_agent(&sam_other, &left).await;
    fixture.join_agent(&sam_other, &unjoined).await;
    let _ = new_task_in_space(&fixture.state, &harbor, SPACE, "Shared task").await;
    let _ = new_task_in_space(&fixture.state, &sam_other, &left, "Left task").await;
    let _ = new_task_in_space(&fixture.state, &sam_other, &unjoined, "Unjoined task").await;
    remove_space_member(
        &fixture.state,
        owner,
        &left,
        "sam",
        RemovalConfirmation::Confirmed,
    )
    .await
    .unwrap();
    index_feed(fixture, 3, |record| record.kind == "task").await;
    let page = list_feed(
        &fixture.state,
        &harbor,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let spaces: BTreeSet<_> = page.items.into_iter().map(|card| card.space.slug).collect();
    assert_eq!(spaces, BTreeSet::from([SPACE.to_owned()]));
    let sam_page = list_feed(
        &fixture.state,
        &sam,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    assert!(
        sam_page
            .items
            .iter()
            .any(|card| card.space.slug == "unjoined"),
        "expected unjoined space task to be indexed"
    );
}

async fn add_contributor(fixture: &Fixture, space: &str, username: &str) {
    lorebay_core::add_space_member(
        &fixture.state,
        &fixture.person,
        space,
        username,
        lorebay_core::SpaceRole::Contributor,
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn agent_space_filter_refuses_unjoined_open_space() {
    with_postgres(check_agent_unjoined_open_space).await;
    with_sqlite(async |fixture, _| check_agent_unjoined_open_space(fixture).await).await;
}

async fn check_agent_unjoined_open_space(fixture: &Fixture) {
    let (_, harbor) = sams_harbor(fixture).await;
    let open = space_named(fixture, "open").await;
    let filters = FeedFilters {
        space: Some(open),
        ..FeedFilters::default()
    };
    let error = list_feed(
        &fixture.state,
        &harbor,
        "team",
        filters,
        FeedPosition::default(),
    )
    .await
    .unwrap_err();
    assert!(matches!(error, FeedError::NotFound), "{error:?}");
}

#[tokio::test]
async fn feed_within_filters_changes_inside_a_card() {
    with_postgres(check_feed_within).await;
    with_sqlite(async |fixture, _| check_feed_within(fixture).await).await;
}

async fn check_feed_within(fixture: &Fixture) {
    let (_, harbor) = sams_harbor(fixture).await;
    let task = new_task(&fixture.state, &harbor, "Report").await;
    fixture
        .state
        .run_write(async |write| finish_task(write, &harbor, target(&task), super::ended()).await)
        .await
        .unwrap();
    let events = wait_for_events(&fixture.database, 2, |event| {
        event.refs.record.as_ref().is_some_and(|r| r.kind == "task")
    })
    .await
    .unwrap();
    let mut task_events: Vec<_> = events
        .into_iter()
        .filter(|event| event.refs.record.as_ref().is_some_and(|r| r.kind == "task"))
        .collect();
    let base = DateTime::parse_from_rfc3339("2026-12-21T10:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    task_events[0] = feed_event(&task_events[0], base);
    task_events[1] = feed_event(&task_events[1], base + TimeDelta::minutes(10));
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    apply_batch(&fixture.runtime, handler, &task_events)
        .await
        .unwrap();

    let filters = FeedFilters {
        within: Some((base + TimeDelta::minutes(5), base + TimeDelta::minutes(15))),
        ..FeedFilters::default()
    };
    let page = list_feed(
        &fixture.state,
        &fixture.person,
        "team",
        filters,
        FeedPosition::default(),
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].count, 1);
    let kept = &page.items[0].lines[0];
    let kept_at = DateTime::parse_from_rfc3339(&kept.at)
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(kept_at, base + TimeDelta::minutes(10));
}

#[tokio::test]
async fn shared_channel_omits_requests_and_reasons_and_keeps_failure_words() {
    with_postgres(check_shared_channel_feed).await;
    with_sqlite(async |fixture, _| check_shared_channel_feed(fixture).await).await;
}

async fn check_shared_channel_feed(fixture: &Fixture) {
    fixture.space().await;
    fixture.join_agent(&fixture.agent, SPACE).await;
    let count = seed_shared_channel_events(fixture).await;
    // Wait for every task and request event (not just a prefix) before indexing.
    index_feed(fixture, count, |record| {
        matches!(record.kind.as_str(), "task" | "request")
    })
    .await;
    assert_shared_channel_redaction(fixture).await;
}

async fn seed_shared_channel_events(fixture: &Fixture) -> usize {
    let returned = new_task(&fixture.state, &fixture.agent, "Returned work").await;
    let declined = new_task(&fixture.state, &fixture.agent, "Declined work").await;
    let canceled = new_task(&fixture.state, &fixture.agent, "Canceled work").await;
    let failed = new_task(&fixture.state, &fixture.agent, "Failed work").await;
    seed_verdict_tasks(fixture, &returned, &declined).await;
    seed_canceled_and_failed(fixture, &canceled, &failed).await;
    seed_private_question(fixture).await;
    // 4 created + 2 finished + 1 returned + 1 declined + 1 canceled + 1 failed + 1 question.
    11
}

async fn seed_verdict_tasks(
    fixture: &Fixture,
    returned: &lorebay_core::CreatedTask,
    declined: &lorebay_core::CreatedTask,
) {
    use lorebay_core::{
        DeclineTaskInput, ReturnTaskInput, TaskDeclineReason, TaskReason, decline_task, return_task,
    };
    let (state, agent, owner) = (&fixture.state, &fixture.agent, &fixture.person);
    for task in [returned, declined] {
        state
            .run_write(async |write| finish_task(write, agent, target(task), super::ended()).await)
            .await
            .unwrap();
    }
    let reason = TaskReason::try_from("PRIVATE-RETURN-REASON".to_owned()).unwrap();
    let ret = ReturnTaskInput::builder().version(1).reason(reason).build();
    state
        .run_write(async |write| return_task(write, owner, target(returned), ret).await)
        .await
        .unwrap();
    let dec = DeclineTaskInput::builder()
        .version(1)
        .reason(TaskDeclineReason::NotNeeded)
        .build();
    state
        .run_write(async |write| decline_task(write, owner, target(declined), dec).await)
        .await
        .unwrap();
}

async fn seed_canceled_and_failed(
    fixture: &Fixture,
    canceled: &lorebay_core::CreatedTask,
    failed: &lorebay_core::CreatedTask,
) {
    use lorebay_core::{
        CancelTaskInput, TaskCancelCode, TaskCancelReason, TaskEnding, TaskFailureInput,
        TaskFinishInput, TaskNote, TaskReason, cancel_task,
    };
    let (state, agent) = (&fixture.state, &fixture.agent);
    let words = TaskReason::try_from("PRIVATE-CANCEL-REASON".to_owned()).unwrap();
    let cancel = CancelTaskInput::builder()
        .reason(TaskCancelReason::Agent {
            code: TaskCancelCode::Stopped,
            words,
            of: None,
        })
        .build();
    state
        .run_write(async |write| cancel_task(write, agent, target(canceled), cancel).await)
        .await
        .unwrap();
    let tried = TaskNote::try_from("KEEP-FAILURE-WORDS".to_owned()).unwrap();
    let fail = TaskFinishInput::builder()
        .ending(TaskEnding::Failed(
            TaskFailureInput::builder()
                .reason(TaskReason::try_from("Failed step".to_owned()).unwrap())
                .tried(Some(tried))
                .build(),
        ))
        .build();
    state
        .run_write(async |write| finish_task(write, agent, target(failed), fail).await)
        .await
        .unwrap();
}

async fn seed_private_question(fixture: &Fixture) {
    use lorebay_core::{AskQuestion, ask_question};
    let question = AskQuestion::builder()
        .to(fixture.person.person_id.clone())
        .question("PRIVATE-QUESTION".to_owned())
        .wait(false)
        .build();
    fixture
        .state
        .run_write(async |write| ask_question(write, &fixture.agent, SPACE, question).await)
        .await
        .unwrap();
}

async fn assert_shared_channel_redaction(fixture: &Fixture) {
    let shared = shared_channel_state(fixture);
    let one = FeedPosition {
        limit: Some(1),
        ..FeedPosition::default()
    };
    let direct = list_feed(
        &fixture.state,
        &fixture.agent,
        "team",
        FeedFilters::default(),
        one,
    )
    .await
    .unwrap();
    assert!(!direct.shared_channel);
    let full = read_feed_json(&fixture.state, &fixture.agent).await;
    assert!(
        full.contains("PRIVATE-QUESTION"),
        "question missing: {full}"
    );
    let shared_page = list_feed(
        &shared,
        &fixture.agent,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    assert!(shared_page.shared_channel);
    let dumped = serde_json::to_string(&shared_page).unwrap();
    for secret in [
        "PRIVATE-QUESTION",
        "PRIVATE-RETURN-REASON",
        "PRIVATE-CANCEL-REASON",
        "not needed",
    ] {
        assert!(!dumped.contains(secret), "{dumped}");
    }
    for kept in [
        "KEEP-FAILURE-WORDS",
        "Returned v1",
        "Declined v1",
        "Canceled",
    ] {
        assert!(dumped.contains(kept), "{dumped}");
    }
    let replay = FeedPosition {
        limit: Some(1),
        cursor: direct.next_cursor,
        ..FeedPosition::default()
    };
    assert_shared_rejects_direct_cursor(&shared, &fixture.agent, replay).await;
}

async fn assert_shared_rejects_direct_cursor(
    shared: &LibraryState,
    agent: &Caller,
    replay: FeedPosition,
) {
    let err = list_feed(shared, agent, "team", FeedFilters::default(), replay)
        .await
        .unwrap_err();
    assert!(matches!(err, FeedError::Invalid("cursor", _)), "{err:?}");
}

#[tokio::test]
async fn shared_channel_omits_goal_confirmation_label_and_keeps_check() {
    let scenario = async |f: &Fixture| {
        f.space().await;
        let agent = f.agent_named(&f.person, "Harbor").await;
        let goal = feed_goal(f, super::goals::input()).await;
        feed_finding(f, &goal.key, "C-1", GoalVerdict::Pass).await;
        index_goal_events(f, "finding.added", 1).await;
        let direct = list_feed(
            &f.state,
            &agent,
            "team",
            goal_filter(&goal.key),
            FeedPosition::default(),
        )
        .await
        .unwrap();
        let direct_state = direct.items[0].record.state.as_deref().unwrap_or("");
        assert!(
            direct_state.contains("confirm"),
            "direct reader should keep confirmation label: {direct_state:?}"
        );
        let shared = shared_channel_state(f);
        let page = list_feed(
            &shared,
            &agent,
            "team",
            goal_filter(&goal.key),
            FeedPosition::default(),
        )
        .await
        .unwrap();
        assert_eq!(page.items[0].record.state, None);
        let lines = flat_lines(&page.items[0].lines);
        assert!(
            lines
                .iter()
                .any(|line| line.counts.contains_key("check_changed"))
        );
    };
    with_postgres(scenario).await;
    with_sqlite(async |f, _| scenario(f).await).await;
}

async fn read_feed_json(state: &LibraryState, caller: &Caller) -> String {
    let page = list_feed(
        state,
        caller,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    serde_json::to_string(&page).unwrap()
}

#[tokio::test]
async fn agent_reads_removed_knowledge_title_unless_shared_channel() {
    with_postgres(check_removed_knowledge_title).await;
    with_sqlite(async |fixture, _| check_removed_knowledge_title(fixture).await).await;
}

async fn check_removed_knowledge_title(fixture: &Fixture) {
    fixture.space().await;
    fixture.join_agent(&fixture.agent, SPACE).await;
    create_and_remove_guide(fixture).await;
    index_feed(fixture, 2, |record| record.kind == "knowledge").await;
    let person_line = removed_knowledge_line(&fixture.state, &fixture.person).await;
    assert_eq!(person_line.text, "Removed Launch guide");
    assert_eq!(person_line.records[0].path.as_deref(), Some("Launch guide"));
    assert!(person_line.records[0].short_link.is_none());
    assert_removed_knowledge_line(&fixture.state, &fixture.agent, "Removed Launch guide").await;
    let shared = shared_channel_state(fixture);
    assert_removed_knowledge_line(&shared, &fixture.agent, "Removed a Knowledge entry").await;
}

async fn create_and_remove_guide(fixture: &Fixture) {
    let outcome = fixture
        .state
        .run_write(async |write| {
            let entry = NewKnowledgeEntry::new(
                "Launch guide".into(),
                None,
                "Summary".into(),
                "Details".into(),
            )?;
            create_knowledge_entry(write, &fixture.person, SPACE, entry).await
        })
        .await
        .unwrap();
    assert!(
        matches!(outcome, lorebay_core::KnowledgeWriteOutcome::Direct(_)),
        "expected direct knowledge write"
    );
    let lorebay_core::KnowledgeWriteOutcome::Direct(entry) = outcome else {
        return;
    };
    let target =
        VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(entry.entry.id).unwrap(), 1)
            .unwrap();
    fixture
        .state
        .run_write(async |write| {
            lorebay_core::delete_knowledge_entry(write, &fixture.person, SPACE, target).await
        })
        .await
        .unwrap();
}

async fn removed_knowledge_line(state: &LibraryState, caller: &Caller) -> lorebay_core::FeedLine {
    let page = list_feed(
        state,
        caller,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    page.items
        .iter()
        .flat_map(|card| flat_lines(&card.lines))
        .find(|line| line.text.contains("Removed"))
        .unwrap()
        .clone()
}

async fn assert_removed_knowledge_line(state: &LibraryState, caller: &Caller, expected: &str) {
    let line = removed_knowledge_line(state, caller).await;
    assert_eq!(line.text, expected);
    assert!(line.records[0].path.is_none());
    assert!(line.records[0].short_link.is_none());
}

#[tokio::test]
async fn archived_space_does_not_set_other_spaces() {
    with_postgres(check_other_spaces).await;
    with_sqlite(async |fixture, _| check_other_spaces(fixture).await).await;
}

async fn check_other_spaces(fixture: &Fixture) {
    fixture.space().await;
    fixture.join_agent(&fixture.agent, SPACE).await;
    assert!(
        !lorebay_core::has_other_spaces(&fixture.state, &fixture.agent)
            .await
            .unwrap()
    );
    let extra = space_named(fixture, "archived-extra").await;
    assert!(
        lorebay_core::has_other_spaces(&fixture.state, &fixture.agent)
            .await
            .unwrap()
    );
    lorebay_core::archive_space(&fixture.state, &fixture.person, &extra, true)
        .await
        .unwrap();
    assert!(
        !lorebay_core::has_other_spaces(&fixture.state, &fixture.agent)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn unseen_cards_refuses_within_filter() {
    with_sqlite(async |fixture, _| {
        let state = fixture.state_with(Gates {
            seen_state: true,
            ..Gates::default()
        });
        let caller = browser_caller(&fixture.person);
        let now = Utc::now();
        let read = SeenRead::UnseenCards {
            filters: FeedFilters {
                within: Some((now - TimeDelta::hours(1), now)),
                ..FeedFilters::default()
            },
            mutes: SeenMutes::Apply,
            limit: None,
            cursor: None,
        };
        let error = get_since_you_looked(&state, &caller, "team", read)
            .await
            .unwrap_err();
        assert!(matches!(error, FeedError::Invalid(_, _)), "{error:?}");
    })
    .await;
}

#[tokio::test]
async fn feed_goal_filter_reads_one_goals_changes_and_task_results() {
    with_postgres(check_goal_feed).await;
    with_sqlite(async |f, _| check_goal_feed(f).await).await;
}

async fn check_goal_feed(f: &Fixture) {
    f.space().await;
    let goal = feed_goal(f, super::goals::input()).await;
    let other = feed_goal(f, super::goals::input()).await;
    feed_finding(f, &goal.key, "C-1", GoalVerdict::Fail).await;
    let task = feed_plan_result(f, &goal.key).await;
    feed_finding(f, &other.key, "C-1", GoalVerdict::Pass).await;
    index_goal_events(f, "finding.added", 2).await;
    let page = list_feed(
        &f.state,
        &f.person,
        "team",
        goal_filter(&goal.key),
        FeedPosition::default(),
    )
    .await;
    assert!(page.is_ok(), "a readable goal must have a Feed: {page:?}");
    let page = page.unwrap();
    assert_eq!(page.items.len(), 1);
    let card = &page.items[0];
    assert_eq!(card.record.kind, "goal");
    assert_eq!(card.record.id, goal.id.to_string());
    assert_eq!(card.record.key.as_deref(), Some("G-1"));
    assert!(card.record.short_link.as_deref().unwrap().contains("/g/"));
    let lines = flat_lines(&card.lines);
    for subkind in [
        "goal_health_changed",
        "check_changed",
        "plan_revision",
        "result_delivered",
    ] {
        assert!(
            lines.iter().any(|line| line.counts.contains_key(subkind)),
            "{subkind}"
        );
    }
    assert!(lines.iter().any(|line| line.text == "Now Off track"));
    assert!(
        lines
            .iter()
            .any(|line| line.text.starts_with("Plan changed · +1"))
    );
    assert!(
        lines
            .iter()
            .any(|line| { line.records.iter().any(|record| record.id == task) })
    );
    let all = read_feed(f, &f.state, FeedFilters::default()).await;
    assert!(
        all.items
            .iter()
            .any(|card| card.record.id == goal.id.to_string())
    );
}

async fn feed_goal(f: &Fixture, terms: NewGoal) -> Goal {
    let goal = f
        .state
        .run_write(async |w| set_goal(w, &f.person, SPACE, terms).await)
        .await
        .unwrap();
    f.state
        .run_write(async |w| pursue_goal(w, &f.agent, feed_goal_at(&goal.key)).await)
        .await
        .unwrap();
    goal
}

fn feed_goal_at(key: &str) -> PursuitTarget<'_> {
    PursuitTarget {
        path_space: Some(SPACE),
        goal_id: key,
    }
}

fn goal_filter(key: &str) -> FeedFilters {
    FeedFilters {
        space: Some(SPACE.into()),
        goal: Some(key.into()),
        ..Default::default()
    }
}

async fn feed_finding(f: &Fixture, goal: &str, check: &str, verdict: GoalVerdict) {
    let input = NewFinding {
        verdict: Some(verdict),
        wording_version: Some(1),
        evidence: Some("https://ci.example.com/run/4821".into()),
        ..Default::default()
    };
    f.state
        .run_write(async |w| add_finding(w, &f.agent, feed_goal_at(goal), check, input).await)
        .await
        .unwrap();
}

async fn feed_plan_result(f: &Fixture, goal: &str) -> String {
    let revision = NewPlanRevision {
        reason: "Publish the release".into(),
        items: vec![NewPlanItem {
            title: Some("Release".into()),
            brief: Some("Publish the reviewed release".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    f.state
        .run_write(async |w| revise_plan(w, &f.agent, feed_goal_at(goal), revision).await)
        .await
        .unwrap();
    let task = f
        .state
        .run_write(async |w| {
            claim_task(
                w,
                &f.agent,
                TaskTarget {
                    path_space: Some(SPACE),
                    task_id: "T-1",
                },
            )
            .await
        })
        .await
        .unwrap();
    f.state
        .run_write(async |w| {
            finish_task(
                w,
                &f.agent,
                TaskTarget {
                    path_space: Some(SPACE),
                    task_id: task.task.task_id.expose(),
                },
                super::ended(),
            )
            .await
        })
        .await
        .unwrap();
    task.task.task_id.expose().clone()
}

async fn index_goal_events(f: &Fixture, last_kind: &str, minimum: usize) {
    wait_for_events(&f.database, minimum, |event| event.kind == last_kind)
        .await
        .unwrap();
    index_feed(f, 1, |record| {
        matches!(record.kind.as_str(), "goal" | "task" | "request")
    })
    .await;
}

fn flat_lines(lines: &[FeedLine]) -> Vec<&FeedLine> {
    lines
        .iter()
        .flat_map(|line| {
            if line.folded.is_empty() {
                vec![line]
            } else {
                flat_lines(&line.folded)
            }
        })
        .collect()
}

#[tokio::test]
async fn feed_goal_filter_hides_unknown_cross_space_and_cross_tenant_goals() {
    let scenario = async |f: &Fixture| {
        f.space().await;
        let goal = feed_goal(f, super::goals::input()).await;
        let elsewhere = mk_space(&f.state, &f.person, "elsewhere").await;
        let other = other_tenant(f).await;
        for (reader, namespace, space, key) in [
            (&f.person, "team", SPACE, "G-999".to_owned()),
            (&f.person, "team", elsewhere.as_str(), goal.id.to_string()),
            (&other, "other", SPACE, goal.id.to_string()),
        ] {
            let filters = FeedFilters {
                space: Some(space.into()),
                goal: Some(key),
                ..Default::default()
            };
            assert!(matches!(
                list_feed(
                    &f.state,
                    reader,
                    namespace,
                    filters,
                    FeedPosition::default()
                )
                .await,
                Err(FeedError::NotFound) | Err(FeedError::Space(SpaceAccessError::NotFound))
            ));
        }
    };
    with_postgres(scenario).await;
    with_sqlite(async |f, _| scenario(f).await).await;
}

#[tokio::test]
async fn feed_goal_readings_fold_by_check_beside_agent_changes_and_ignore_unchanged_findings() {
    let scenario = async |f: &Fixture| {
        f.space().await;
        let goal = feed_readings(f).await;
        index_goal_events(f, "round.added", 1).await;
        let page = read_feed(f, &f.state, goal_filter(&goal.key)).await;
        let lines = &page.items[0].lines;
        let reading = lines
            .iter()
            .find(|line| line.counts.contains_key("check_reading"))
            .unwrap();
        assert_eq!(reading.kind, "fold");
        assert_eq!(reading.counts["check_reading"], 3);
        assert!(reading.text.contains("3 readings · latest"));
        assert!(reading.text.contains("115 ms"));
        let latest = &reading.folded[0].text;
        assert!(latest.contains("checked this"));
        let day = latest.rsplit_once(" · ").unwrap().1;
        assert_eq!(reading.text.matches(day).count(), 1);
        assert_eq!(reading.folded.len(), 3);
        assert_eq!(
            flat_lines(lines)
                .iter()
                .filter(|line| line.counts.contains_key("check_changed"))
                .count(),
            1
        );
        assert!(
            lines
                .iter()
                .any(|line| line.counts.contains_key("goal_started")
                    && !line.counts.contains_key("check_reading"))
        );
        assert_eq!(page.items[0].count, 6);
    };
    with_postgres(scenario).await;
    with_sqlite(async |f, _| scenario(f).await).await;
}

async fn feed_readings(f: &Fixture) -> Goal {
    let mut terms = super::goals::input();
    terms.checks.push(feed_target_check());
    let goal = feed_goal(f, terms).await;
    for _ in 0..2 {
        feed_finding(f, &goal.key, "C-1", GoalVerdict::Pass).await;
    }
    for (caller, value) in [(&f.agent, 118.0), (&f.agent, 116.0), (&f.person, 115.0)] {
        let finding = NewFinding {
            wording_version: Some(1),
            evidence: Some("https://ci.example.com/latency".into()),
            reading: Some(NewGoalReading {
                value: Some(value),
                unit: Some("ms".into()),
            }),
            ..Default::default()
        };
        f.state
            .run_write(async |w| {
                add_finding(w, caller, feed_goal_at(&goal.key), "C-2", finding).await
            })
            .await
            .unwrap();
    }
    f.state
        .run_write(async |w| {
            add_round(
                w,
                &f.agent,
                feed_goal_at(&goal.key),
                NewRound::builder()
                    .headline("Measured latency".to_owned())
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    goal
}

async fn feed_open_goal(f: &Fixture) -> Goal {
    let mut terms = super::goals::input();
    let mut outstanding = terms.checks[0].clone();
    outstanding.wording = Some("The release announcement is published".into());
    terms.checks.push(outstanding);
    feed_goal(f, terms).await
}

fn goal_live(key: &str) -> SeenRead {
    SeenRead::LiveView {
        space: SPACE.into(),
        goal: Some(key.into()),
        task: None,
    }
}

#[tokio::test]
async fn feed_goal_open_marks_changes_and_records_last_look() {
    let scenario = async |f: &Fixture| {
        f.space().await;
        let goal = feed_open_goal(f).await;
        feed_finding(f, &goal.key, "C-1", GoalVerdict::Pass).await;
        index_goal_events(f, "finding.added", 1).await;
        let caller = mark_caller(f);
        let state = f.state_with(Gates {
            seen_state: true,
            ..Default::default()
        });
        let live = read_seen(&state, &caller, goal_live(&goal.key)).await;
        assert_eq!(live["total"], 2);
        assert!(live["last_looked_at"].is_null());
        assert_eq!(live["objects"], json!([goal.id]));
        send_mark(
            &state,
            &caller,
            Some(SPACE),
            json!({
                "kind":"open", "object":{"kind":"goal", "id": goal.key}, "request":null
            }),
        )
        .await
        .unwrap();
        let live = read_seen(&state, &caller, goal_live(&goal.id.to_string())).await;
        assert_eq!(live["total"], 0);
        assert!(live["last_looked_at"].is_string());
    };
    with_postgres(scenario).await;
    with_sqlite(async |f, _| scenario(f).await).await;
}

#[tokio::test]
async fn feed_goal_mark_all_preserves_other_goal_and_counts_each_goal() {
    let scenario = async |f: &Fixture| {
        f.space().await;
        let first = feed_open_goal(f).await;
        let second = feed_open_goal(f).await;
        feed_finding(f, &first.key, "C-1", GoalVerdict::Pass).await;
        feed_finding(f, &second.key, "C-1", GoalVerdict::Pass).await;
        index_goal_events(f, "finding.added", 2).await;
        let caller = mark_caller(f);
        let state = f.state_with(Gates {
            seen_state: true,
            ..Default::default()
        });
        let counts = read_seen(&state, &caller, space_counts()).await;
        let bars = counts["bars"].as_array().unwrap();
        assert_eq!(bars.len(), 2);
        for goal in [&first, &second] {
            assert!(
                bars.iter()
                    .any(|bar| bar["goal"] == json!(goal.id) && bar["count"] == 2)
            );
        }
        let live = read_seen(&state, &caller, goal_live(&first.key)).await;
        send_mark(
            &state,
            &caller,
            Some(SPACE),
            json!({
                "kind":"all", "as_of":live["as_of"], "space":SPACE, "goal":first.key,
            }),
        )
        .await
        .unwrap();
        assert_eq!(
            read_seen(&state, &caller, goal_live(&first.key)).await["total"],
            0
        );
        assert_eq!(
            read_seen(&state, &caller, goal_live(&second.key)).await["total"],
            2
        );
        let counts = read_seen(&state, &caller, space_counts()).await;
        assert_eq!(counts["total"], 2);
        assert_eq!(counts["bars"][0]["goal"], json!(second.id));
    };
    with_postgres(scenario).await;
    with_sqlite(async |f, _| scenario(f).await).await;
}

#[tokio::test]
async fn feed_goal_policy_refusal_keeps_task_result_without_goal_identity() {
    let scenario = async |f: &Fixture| {
        f.space().await;
        let goal = feed_goal(f, super::goals::input()).await;
        feed_finding(f, &goal.key, "C-1", GoalVerdict::Pass).await;
        let task = feed_plan_result(f, &goal.key).await;
        index_goal_events(f, "task.finished", 1).await;
        let state = refused_read(f, "get_goal", None);
        assert!(matches!(
            list_feed(
                &state,
                &f.person,
                "team",
                goal_filter(&goal.key),
                FeedPosition::default()
            )
            .await,
            Err(FeedError::NotFound)
        ));
        let page = read_feed(
            f,
            &state,
            FeedFilters {
                space: Some(SPACE.into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].record.kind, "space");
        let text = serde_json::to_string(&page).unwrap();
        assert!(!text.contains(&goal.title));
        assert!(!text.contains(&goal.key));
        assert!(
            flat_lines(&page.items[0].lines)
                .iter()
                .any(|line| { line.records.iter().any(|record| record.id == task) })
        );
        let counts = read_seen(&state, &f.person, space_counts()).await;
        assert_eq!(counts["bars"][0]["goal"], serde_json::Value::Null);
        assert_eq!(counts["bars"][0]["count"], counts["total"]);
    };
    with_postgres(scenario).await;
    with_sqlite(async |f, _| scenario(f).await).await;
}

struct FeedVendor {
    agent: Uuid,
    sponsor: Uuid,
}

impl CallerResolver for FeedVendor {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _extensions: &'a Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }

    fn agent_vendor_marks_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant: Uuid,
        agents: &'a [Uuid],
        _now: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AgentVendorMark>>> {
        Box::pin(async move {
            Ok(agents
                .iter()
                .filter(|&&id| id == self.agent)
                .map(|&id| {
                    (
                        id,
                        AgentVendorMark {
                            vendor_name: "Codex".into(),
                            vendor_code: None,
                            strength: None,
                            sponsor_id: self.sponsor,
                        },
                    )
                })
                .collect())
        })
    }
}

#[tokio::test]
async fn feed_goal_finding_names_verifier_agent_and_removed_agent() {
    let scenario = async |f: &Fixture| {
        let (goal, scout, state) = feed_verifier_finding(f).await;
        let reader = browser_caller(&f.person);
        let read = async || {
            list_feed(
                &state,
                &reader,
                "team",
                goal_filter(&goal.key),
                FeedPosition::default(),
            )
            .await
            .unwrap()
        };
        let page = read().await;
        let lines = flat_lines(&page.items[0].lines)
            .into_iter()
            .filter(|line| line.counts.contains_key("check_changed"))
            .collect::<Vec<_>>();
        assert_eq!(lines.len(), 1);
        let line = lines[0];
        assert!(
            line.text.contains("bob's Scout (Codex) checked this"),
            "{line:?}"
        );
        assert_eq!(line.text_names_actor, Some(true));
        let event = request_event(f, &goal.id.to_string(), "finding.added").await;
        remove_feed_words(f, &event, ScopeKind::Record, scout.agent_id().unwrap()).await;
        let page = read().await;
        let lines = flat_lines(&page.items[0].lines);
        let removed = lines
            .iter()
            .find(|line| line.counts.contains_key("check_changed"))
            .unwrap();
        assert!(
            removed.text.contains("Removed checked this"),
            "{}",
            removed.text
        );
        assert!(!removed.text.contains("bob"));
        assert_eq!(removed.text_names_actor, None);
    };
    with_postgres(scenario).await;
    with_sqlite(async |f, _| scenario(f).await).await;
}

async fn feed_verifier_finding(f: &Fixture) -> (Goal, Caller, LibraryState) {
    f.space().await;
    let goal = feed_goal(f, super::goals::input()).await;
    let (sponsor, _) = org_member(
        &f.state,
        &TestCallerResolver::default(),
        &f.person,
        "bob",
        &[SPACE],
    )
    .await;
    let scout = f.agent_named(&sponsor, "Scout").await;
    f.state
        .run_write(async |w| join_goal(w, &scout, feed_goal_at(&goal.key)).await)
        .await
        .unwrap();
    let input = NewFinding {
        verdict: Some(GoalVerdict::Pass),
        wording_version: Some(1),
        evidence: Some("https://ci.example.com/run/4821".into()),
        ..Default::default()
    };
    f.state
        .run_write(async |w| add_finding(w, &scout, feed_goal_at(&goal.key), "C-1", input).await)
        .await
        .unwrap();
    index_goal_events(f, "finding.added", 1).await;
    let state = f.state_with(Gates {
        caller: Some(Arc::new(FeedVendor {
            agent: scout.agent_id().unwrap(),
            sponsor: uid(sponsor.person_id()),
        })),
        ..Default::default()
    });
    (goal, scout, state)
}

#[tokio::test]
async fn feed_goal_confirmation_keeps_claimed_evidence_attribution() {
    let scenario = async |f: &Fixture| {
        f.space().await;
        let goal = feed_goal(f, super::goals::input()).await;
        feed_finding(f, &goal.key, "C-1", GoalVerdict::Pass).await;
        let state = feed_confirm_claim(f, &goal.key).await;
        let is_confirmation = |event: &Event| {
            event.kind == "finding.added"
                && event
                    .actor
                    .as_ref()
                    .is_some_and(|actor| actor.agent_id.is_none())
        };
        let confirmed = wait_for_events(&f.database, 1, is_confirmation)
            .await
            .unwrap()
            .into_iter()
            .find(is_confirmation)
            .unwrap();
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        apply_batch(
            &f.runtime,
            consumer.after_commit().unwrap(),
            from_ref(&confirmed),
        )
        .await
        .unwrap();
        let filters = FeedFilters {
            cards: Some(BTreeSet::from([confirmed.id])),
            ..goal_filter(&goal.key)
        };
        let page = read_feed(f, &state, filters.clone()).await;
        let line = &page.items[0].lines[0];
        assert_eq!(line.changes, [confirmed.id]);
        assert_eq!(line.actor.as_ref().unwrap().kind, "person");
        assert!(line.text.ends_with("research's evidence"), "{line:?}");
        remove_feed_words(
            f,
            &confirmed,
            ScopeKind::Record,
            f.agent.agent_id().unwrap(),
        )
        .await;
        let page = read_feed(f, &state, filters).await;
        let line = &page.items[0].lines[0];
        assert!(line.text.contains("checked this"), "{line:?}");
        assert!(!line.text.contains("research"), "{line:?}");
    };
    with_postgres(scenario).await;
    with_sqlite(async |f, _| scenario(f).await).await;
}

async fn feed_confirm_claim(f: &Fixture, key: &str) -> LibraryState {
    let state = f.state_with(Gates {
        decision_pages: DecisionPages {
            step_up: true,
            ..Default::default()
        },
        ..Default::default()
    });
    let owner = Caller {
        channel: Some(ActorChannel::Web),
        person_sign_in_id: Some(Uuid::now_v7().to_string()),
        ..f.person.clone()
    };
    let goal = get_goal(&state, &owner, SPACE, key, None)
        .await
        .unwrap()
        .goal;
    let request_id = goal.waiting[0].request.id;
    let step_up = CreateStepUpInput {
        request_id: Some(request_id),
        goal_id: None,
        target: StepUpTarget::Goal,
    };
    state
        .run_write(async |w| create_step_up(w, &owner, step_up).await)
        .await
        .unwrap();
    let input = GoalConfirm {
        confirm: true,
        revision: Some(goal.revision),
        request: Some(request_id.to_string()),
        passes: vec!["C-1".into()],
        ..Default::default()
    };
    state
        .run_write(async |w| confirm_goal(w, &owner, feed_goal_at(key), input).await)
        .await
        .unwrap();
    state
}

#[tokio::test]
async fn feed_goal_confirmed_readings_keep_evidence_and_one_date() {
    let scenario = async |f: &Fixture| {
        f.space().await;
        let mut terms = super::goals::input();
        terms.checks = vec![feed_target_check()];
        let goal = feed_goal(f, terms).await;
        let input = NewFinding {
            wording_version: Some(1),
            evidence: Some("https://ci.example.com/latency".into()),
            reading: Some(NewGoalReading {
                value: Some(95.0),
                unit: Some("ms".into()),
            }),
            ..Default::default()
        };
        f.state
            .run_write(async |w| {
                add_finding(w, &f.agent, feed_goal_at(&goal.key), "C-1", input).await
            })
            .await
            .unwrap();
        let state = feed_confirm_claim(f, &goal.key).await;
        index_goal_events(f, "finding.added", 2).await;
        let page = read_feed(f, &state, goal_filter(&goal.key)).await;
        let reading = page.items[0]
            .lines
            .iter()
            .find(|line| line.counts.contains_key("check_reading"))
            .unwrap();
        assert_eq!(reading.counts["check_reading"], 2);
        assert!(
            reading.text.contains("2 readings · latest 95 ms"),
            "{reading:?}"
        );
        assert!(reading.text.contains("research's evidence"), "{reading:?}");
        let day = DateTime::parse_from_rfc3339(&reading.at)
            .unwrap()
            .with_timezone(&Utc)
            .format("%b %-d")
            .to_string();
        assert_eq!(reading.text.matches(&day).count(), 1, "{reading:?}");
    };
    with_postgres(scenario).await;
    with_sqlite(async |f, _| scenario(f).await).await;
}

fn feed_target_check() -> NewGoalCheck {
    NewGoalCheck {
        kind: Some(GoalCheckKind::Target),
        wording: None,
        evidence_needed: None,
        decider: None,
        target: Some(NewGoalTarget {
            name: "Latency".into(),
            unit: "ms".into(),
            direction: GoalDirection::AtMost,
            baseline: 200.0,
            baseline_unit: None,
            target: 120.0,
        }),
    }
}

#[tokio::test]
async fn spend_passing_budget_adds_one_feed_line_and_later_reports_add_none() {
    with_postgres(check_spend_feed).await;
    with_sqlite(async |f, _| check_spend_feed(f).await).await;
}

async fn check_spend_feed(f: &Fixture) {
    f.space().await;
    let state = f.state_with(Gates {
        clock: Some(Arc::new(FixedClock(Utc::now().into()))),
        ..Gates::default()
    });
    for failed in [false, true] {
        let goal = spend_feed_goal(f, &state, failed).await;
        let report = feed_spend(f, &state, &goal.key, 410.0).await;
        index_goal_record(f, report).await;
        let expected = (1, usize::from(failed));
        assert_eq!(spend_feed_counts(f, &state, &goal.key).await, expected);
        let report = feed_spend(f, &state, &goal.key, 420.0).await;
        index_goal_record(f, report).await;
        assert_eq!(spend_feed_counts(f, &state, &goal.key).await, expected);
    }
    let goal = spend_feed_goal(f, &state, false).await;
    let round = feed_round_spend(f, &state, &goal.key).await;
    let read = get_goal(&state, &f.person, SPACE, &goal.key, None)
        .await
        .unwrap();
    assert_eq!(read.checks[0].state, "failed");
    index_goal_record(f, round).await;
    assert_eq!(spend_feed_counts(f, &state, &goal.key).await, (1, 0));
}

async fn spend_feed_goal(f: &Fixture, state: &LibraryState, failed: bool) -> Goal {
    let mut terms = super::goals::input();
    terms.budget = Some(lorebay_core::NewGoalBudget {
        amount: 400.0,
        unit: "usd".into(),
        words: None,
    });
    let goal = state
        .run_write(async |w| set_goal(w, &f.person, SPACE, terms).await)
        .await
        .unwrap();
    state
        .run_write(async |w| pursue_goal(w, &f.agent, feed_goal_at(&goal.key)).await)
        .await
        .unwrap();
    if failed {
        state
            .run_write(async |w| {
                add_finding(
                    w,
                    &f.person,
                    feed_goal_at(&goal.key),
                    "C-1",
                    NewFinding {
                        verdict: Some(GoalVerdict::Fail),
                        note: Some("The release is broken".into()),
                        wording_version: Some(1),
                        ..Default::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
    }
    goal
}

async fn spend_feed_counts(f: &Fixture, state: &LibraryState, goal: &str) -> (usize, usize) {
    let page = list_feed(
        state,
        &f.person,
        "team",
        goal_filter(goal),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let lines = flat_lines(&page.items[0].lines);
    let count = |subkind| {
        lines
            .iter()
            .filter_map(|line| line.counts.get(subkind))
            .sum()
    };
    (count("goal_health_changed"), count("spend_passed_budget"))
}

fn feed_spend_input(amount: f64) -> lorebay_core::SpendInput {
    lorebay_core::SpendInput::builder()
        .amount(Some(amount))
        .unit(Some("usd".to_owned()))
        .basis(Some("metered".to_owned()))
        .as_of(Some("2026-01-01T00:00:00Z".to_owned()))
        .build()
}

async fn feed_round_spend(f: &Fixture, state: &LibraryState, goal: &str) -> Uuid {
    state
        .run_write(async |w| {
            add_round(
                w,
                &f.agent,
                feed_goal_at(goal),
                NewRound {
                    headline: "Release check failed".into(),
                    spend: Some(feed_spend_input(410.0)),
                    findings: vec![NewRoundFinding {
                        check: "C-1".into(),
                        finding: NewFinding {
                            verdict: Some(GoalVerdict::Fail),
                            evidence: Some("https://example.com/broken".into()),
                            wording_version: Some(1),
                            ..Default::default()
                        },
                    }],
                    ..Default::default()
                },
            )
            .await
        })
        .await
        .unwrap()
        .id
}

async fn feed_spend(f: &Fixture, state: &LibraryState, goal: &str, amount: f64) -> Uuid {
    let input = feed_spend_input(amount);
    state
        .run_write(async |w| {
            lorebay_core::add_spend_report(w, &f.agent, feed_goal_at(goal), input).await
        })
        .await
        .unwrap()
        .id
}

async fn index_goal_record(f: &Fixture, record_id: Uuid) {
    let result = timeout(WAIT, async {
        loop {
            let events = read_events(&f.database, Position::START, 1_000)
                .await
                .unwrap();
            if events.iter().any(|event| {
                ["report_id", "round_id", "update_id"]
                    .iter()
                    .any(|key| event.metadata.get(*key) == Some(&json!(record_id)))
            }) {
                return events;
            }
            yield_now().await;
        }
    })
    .await;
    assert!(
        result.is_ok(),
        "timed out waiting for goal report event with report_id, round_id or update_id {record_id}"
    );
    let events = result.unwrap();
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    apply_batch(&f.runtime, consumer.after_commit().unwrap(), &events)
        .await
        .unwrap();
}

#[tokio::test]
async fn missing_goal_update_is_live_on_an_off_track_card_and_clears_after_an_update() {
    let scenario = async |f: &Fixture| {
        f.space().await;
        let clock = Arc::new(StepClock::at(Utc::now().into()));
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            ..Gates::default()
        });
        let goal = spend_feed_goal(f, &state, true).await;
        let report = feed_spend(f, &state, &goal.key, 12.0).await;
        index_goal_record(f, report).await;
        let before = goal_feed_page(f, &state, &goal.key).await;
        clock.advance(10 * 24 * 3600);
        tick_goal_health(&state).await;
        let missed = goal_feed_page(f, &state, &goal.key).await;
        assert_eq!(missed.total, before.total);
        assert_eq!(missed.items[0].count, before.items[0].count);
        assert!(
            missed.items[0]
                .lines
                .iter()
                .any(|line| line.text.starts_with("No goal update since "))
        );
        let update = state
            .run_write(async |w| {
                lorebay_core::add_goal_update(
                    w,
                    &f.agent,
                    feed_goal_at(&goal.key),
                    lorebay_core::NewGoalUpdate {
                        headline: Some("Review ready".into()),
                        health: Some(lorebay_core::GoalHealthValue::OnTrack),
                        ..Default::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
        index_goal_record(f, update.id).await;
        let after = goal_feed_page(f, &state, &goal.key).await;
        assert_eq!(after.items[0].lines[0].kind, "goal_update");
        assert!(after.items[0].lines[0].text.contains("Review ready"));
        assert!(after.items[0].lines[0].text.contains("goal Off track"));
        assert!(
            !after
                .items
                .iter()
                .flat_map(|card| &card.lines)
                .any(|line| line.text.starts_with("No goal update since "))
        );
    };
    with_postgres(scenario).await;
    with_sqlite(async |f, _| scenario(f).await).await;
}

async fn goal_feed_page(f: &Fixture, state: &LibraryState, key: &str) -> lorebay_core::FeedPage {
    list_feed(
        state,
        &f.person,
        "team",
        goal_filter(key),
        FeedPosition::default(),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn declined_proposal_and_take_back_show_on_feed() {
    with_sqlite(async |f, _| {
        f.space().await;
        let (state, juno) = super::person_requests::relay_state(f, Gates::default());
        let (key, created_ev, resolved_ev) = propose_and_decline(f, &state, &juno).await;
        let req_id = resolved_ev.refs.record.as_ref().unwrap().id.to_string();
        let decision = resolved_ev.metadata["decision"]
            .as_str()
            .unwrap()
            .to_owned();
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        let handler = consumer.after_commit().unwrap();
        let base = Utc::now();
        apply_batch(
            &f.runtime,
            handler,
            &[
                feed_event(&created_ev, base),
                feed_event(&resolved_ev, base + TimeDelta::seconds(1)),
            ],
        )
        .await
        .unwrap();
        let page = goal_feed_page(f, &state, &key).await;
        let texts: Vec<_> = page.items[0]
            .lines
            .iter()
            .map(|l| l.text.as_str())
            .collect();
        assert_eq!(page.items[0].record.state.as_deref(), Some("Declined"));
        assert!(
            texts.contains(&"Declined Launch plan · Too narrow"),
            "{texts:?}"
        );
        assert!(texts.contains(&"Proposed Launch plan"), "{texts:?}");
        assert!(page.items[0].lines.iter().all(|l| l.request.is_none()));
        void_relayed_decision(f, &state, &req_id, decision, true).await;
        let voided_ev = latest_event(&f.database, "request.decision_voided").await;
        apply_batch(
            &f.runtime,
            handler,
            &[feed_event(&voided_ev, base + TimeDelta::minutes(1))],
        )
        .await
        .unwrap();
        let after = goal_feed_page(f, &state, &key).await;
        assert!(
            after.items[0]
                .lines
                .iter()
                .any(|l| l.text == "Took back decline on Launch plan (Not me)"),
            "{:?}",
            after.items[0].lines
        );
    })
    .await;
}

async fn propose_and_decline(
    f: &Fixture,
    state: &LibraryState,
    juno: &Caller,
) -> (String, Event, Event) {
    let proposer = f.agent_named(&f.person, "Proposer").await;
    f.join_agent(&proposer, SPACE).await;
    let input: lorebay_core::ProposedGoal = serde_json::from_value(json!({
        "title": "Launch plan",
        "outcome": {"parts": [{"quoted": "Ship the release"}]},
        "checks": [{"wording": {"parts": [{"inferred": "The release is usable"}]}}],
        "due": "2099-12-31"
    }))
    .unwrap();
    let proposed = state
        .run_write(async |w| lorebay_core::propose_goal(w, &proposer, SPACE, input).await)
        .await
        .unwrap();
    let created_ev = latest_event(&f.database, "request.created").await;
    let decline = lorebay_core::GoalDecline {
        from_step_up_page: false,
        request: None,
        version: 1,
        reason: "Too narrow".into(),
        quote: Some("Too narrow".into()),
    };
    state
        .run_write(async |w| {
            lorebay_core::decline_goal(w, juno, feed_goal_at(&proposed.key), decline).await
        })
        .await
        .unwrap();
    let resolved_ev = latest_event(&f.database, "request.resolved").await;
    (proposed.key, created_ev, resolved_ev)
}

#[tokio::test]
async fn feed_shows_goal_terms_changed_line() {
    with_sqlite(async |f, _| {
        f.space().await;
        let goal = f
            .state
            .run_write(async |w| {
                lorebay_core::set_goal(w, &f.person, SPACE, super::goals::input()).await
            })
            .await
            .unwrap();
        let changes = lorebay_core::GoalChanges {
            version: 1,
            title: Some("Updated launch".into()),
            ..Default::default()
        };
        f.state
            .run_write(async |w| {
                lorebay_core::change_goal(w, &f.person, SPACE, &goal.key, changes).await
            })
            .await
            .unwrap();
        let ev = latest_event(&f.database, "goal.terms_changed").await;
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        let handler = consumer.after_commit().unwrap();
        apply_batch(&f.runtime, handler, &[feed_event(&ev, Utc::now())])
            .await
            .unwrap();
        let page = goal_feed_page(f, &f.state, &goal.key).await;
        assert_eq!(page.items[0].lines[0].text, "Changed terms to v2");
    })
    .await;
}

#[tokio::test]
async fn relayed_free_text_answer_keeps_its_words() {
    with_sqlite(async |f, _| {
        f.space().await;
        let (state, juno) = super::person_requests::relay_state(f, Gates::default());
        let input = lorebay_core::AskQuestion::builder()
            .to(f.person.person_id.clone())
            .question("Which way?".to_owned())
            .build();
        let asked = state
            .run_write(async |w| lorebay_core::ask_question(w, &f.agent, SPACE, input).await)
            .await
            .unwrap();
        let id = asked.request.details.id;
        let answer = lorebay_core::RequestAnswer {
            text: Some("East".into()),
            quote: Some("Go East.".into()),
            ..Default::default()
        };
        state
            .run_write(async |w| lorebay_core::answer_request(w, &juno, SPACE, &id, answer).await)
            .await
            .unwrap();
        let created = latest_event(&f.database, "request.created").await;
        let resolved = latest_event(&f.database, "request.resolved").await;
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        let handler = consumer.after_commit().unwrap();
        let base = Utc::now();
        let batch = [
            feed_event(&created, base),
            feed_event(&resolved, base + TimeDelta::seconds(1)),
        ];
        apply_batch(&f.runtime, handler, &batch).await.unwrap();
        let page = read_feed(f, &state, FeedFilters::default()).await;
        let texts: Vec<_> = page.items[0]
            .lines
            .iter()
            .flat_map(|l| {
                let folded = l.folded.iter().map(|child| child.text.as_str());
                [l.text.as_str()].into_iter().chain(folded)
            })
            .collect();
        assert!(texts.contains(&"Answered “Which way?” · East"), "{texts:?}");
    })
    .await;
}

async fn latest_event(database: &sea_orm::DatabaseConnection, kind: &str) -> Event {
    wait_for_events(database, 1, |event| event.kind == kind)
        .await
        .unwrap()
        .into_iter()
        .rfind(|event| event.kind == kind)
        .unwrap()
}
