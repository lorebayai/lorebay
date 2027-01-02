use std::collections::{BTreeSet, VecDeque};
use std::io;
use std::iter::once;
use std::mem::take;
use std::slice::from_ref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::yield_now;
use tokio::time::timeout;

use anyhow::{Result, anyhow};
use chrono::{DateTime, TimeDelta, Timelike, Utc};
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::BoxStream;
use lorebay_config::Checks;
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallOperation, CallTarget, Caller, CallerPolicy,
    DisplayNameChange, Event, FeedError, FeedFilters, FeedPosition, Hint, KnowledgeChanges,
    KnowledgeTarget, LibraryState, LiveBus, LiveBusCapabilities, LiveMessage, LogHandler,
    NewKnowledgeEntry, NewTask, Position, Presence, RESYNC_KIND, RecordRef, Refs, Refusal,
    RefusalKind, Scope, SeenMark, SeenMutes, SeenObject, SeenRead, SpaceAccessError, States,
    TargetKind, TaskError, VersionedKnowledgeTarget, WriteOperation, catch_up_purge_functions,
    change_index_consumer, change_knowledge_entry, check_live_scopes, create_knowledge_entry,
    create_task, delete_task, finish_task, get_since_you_looked, list_feed, mark_seen, read_events,
    resolve_live_open, resolve_task_viewer, resolve_viewer_scopes_in_namespace, space_of_target,
};

use lorebay_core::{
    FeedLine, Goal, GoalHealthValue, GoalState, GoalVerdict, LinkAddress, NewAgentFileLink,
    NewFinding, NewGoal, NewGoalUpdate, NewPlanItem, NewPlanRevision, NewRound, NewRoundFinding,
    PursuitTarget, TaskTarget, add_finding, add_goal_update, add_round, claim_task, get_goal,
    link_agent_file, pursue_goal, release_goal, revise_plan, set_goal,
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
use sea_orm::sea_query::{Alias, Asterisk, Expr, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction};
use serde_json::json;
use uuid::Uuid;

use super::agent_file_stores::support::FixedClock;
use super::events::harness::{WAIT, event, eventually, on_both_backends};
use super::helpers::{
    Fixture, Gates, RefuseRead, SPACE, TestCallerResolver, mk_space, new_task, new_task_in_space,
    org_member, target, uid, wait_for_events, with_postgres, with_sqlite,
};
use super::isolation::other_tenant;
use super::person_requests::{approve, submit_change};

const GROUPED_WITHIN: Duration = Duration::from_secs(30 * 60);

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
    assert_eq!(handler.versions("knowledge.version_erased"), None);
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

pub(crate) async fn mark(
    fixture: &Fixture,
    event: &Event,
    scope: ErasureScope,
    cause: ErasureCause,
) {
    let registry = lorebay_storage::ErasureRegistry::new(
        [purge_functions(), catch_up_purge_functions()].concat(),
        Vec::new(),
    )
    .unwrap();
    let erasure = Erasure {
        covers_record: None,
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
async fn feed_merges_bridged_cards_and_resolves_requested_ids() {
    with_postgres(check_feed).await;
    with_sqlite(async |fixture, _| check_feed(fixture).await).await;
}

#[tokio::test]
async fn feed_merges_arrivals_in_any_order() {
    let scenario = async |fixture: &Fixture| {
        let (_, events) = seed_purge_events(fixture).await;
        let result = events.iter().find(|e| e.kind == "task.finished").unwrap();
        let knowledge = events
            .iter()
            .find(|e| e.kind == "knowledge.written")
            .unwrap();
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        let base = Utc::now();
        let mut group = [
            base,
            base + TimeDelta::minutes(20),
            base + TimeDelta::minutes(40),
        ]
        .map(|at| {
            let mut event = feed_event(result, at);
            event.kind = "task.started".into();
            event
        });
        group[1].actor = knowledge.actor.clone();
        check_arrival_orders(fixture, consumer.after_commit().unwrap(), &group).await;
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

async fn check_feed(fixture: &Fixture) {
    let (task, events) = seed_purge_events(fixture).await;
    let result = events.iter().find(|e| e.kind == "task.finished").unwrap();
    let knowledge = events
        .iter()
        .find(|e| e.kind == "knowledge.written")
        .unwrap();
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    let base = Utc::now();
    let mut group = [
        base,
        base + TimeDelta::minutes(20),
        base + TimeDelta::minutes(40),
    ]
    .map(|at| {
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
    let before = read_feed(fixture, &fixture.state, FeedFilters::default()).await;
    assert_eq!(
        before.items.iter().map(|c| c.id).collect::<Vec<_>>(),
        [group[2].id, group[0].id]
    );
    apply_batch(&fixture.runtime, handler, from_ref(&group[1]))
        .await
        .unwrap();
    let selected = FeedFilters {
        cards: Some(BTreeSet::from([group[2].id, group[0].id])),
        ..FeedFilters::default()
    };
    let merged = read_feed(fixture, &fixture.state, selected).await;
    let card = &merged.items[0];
    assert_eq!(merged.total, 1);
    assert_eq!(card.id, group[0].id);
    assert_eq!(card.record.id, task.task_id.expose().as_str());
    assert_eq!(card.lines[0].folded[0].records[0].id, card.record.id);
    assert_eq!(
        card.requested_ids.iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([group[0].id, group[2].id])
    );
    assert_eq!(card.lines[0].actor.as_ref().unwrap().kind, "agent");
    let folded_ids: Vec<_> = card.lines[0]
        .folded
        .iter()
        .flat_map(|l| l.changes.iter().copied())
        .collect();
    assert_eq!(folded_ids, [group[2].id, group[0].id]);
    assert_eq!(card.lines[1].changes, [group[1].id]);
}

#[tokio::test]
async fn feed_pages_across_spaces_with_cursor_and_before() {
    with_postgres(check_feed_pages).await;
    with_sqlite(async |fixture, _| check_feed_pages(fixture).await).await;
}

#[tokio::test]
async fn feed_refuses_before_card_combined_with_cursor() {
    let scenario = async |fixture: &Fixture| {
        let (_, events) = seed_purge_events(fixture).await;
        let knowledge = events
            .iter()
            .find(|e| e.kind == "knowledge.written")
            .unwrap();
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        let handler = consumer.after_commit().unwrap();
        let remote = seed_feed_space(fixture).await;
        let at =
            DateTime::from_timestamp_millis((Utc::now() + TimeDelta::hours(2)).timestamp_millis())
                .unwrap();
        apply_batch(
            &fixture.runtime,
            handler,
            &[feed_event(&remote, at), feed_event(knowledge, at)],
        )
        .await
        .unwrap();
        let filters = FeedFilters {
            kinds: BTreeSet::from(["knowledge".into(), "results".into()]),
            ..FeedFilters::default()
        };
        let first = list_feed(
            &fixture.state,
            &fixture.person,
            "team",
            filters.clone(),
            FeedPosition {
                limit: Some(1),
                ..FeedPosition::default()
            },
        )
        .await
        .unwrap();
        let pos = FeedPosition {
            cursor: first.next_cursor,
            before_card: first.next_before.unwrap().card,
            ..FeedPosition::default()
        };
        let orphan = list_feed(&fixture.state, &fixture.person, "team", filters, pos).await;
        assert!(matches!(orphan, Err(FeedError::Invalid("before_card", _))));
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

#[tokio::test]
async fn feed_hides_removed_remote_knowledge_entry_title() {
    with_postgres(check_removed_remote_knowledge).await;
    with_sqlite(async |fixture, _| check_removed_remote_knowledge(fixture).await).await;
}

async fn check_removed_remote_knowledge(fixture: &Fixture) {
    let _ = seed_purge_events(fixture).await;
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    let remote = seed_feed_space(fixture).await;
    let at = DateTime::from_timestamp_millis((Utc::now() + TimeDelta::hours(2)).timestamp_millis())
        .unwrap();
    let top = feed_event(&remote, at + TimeDelta::microseconds(101));
    apply_batch(&fixture.runtime, handler, from_ref(&top))
        .await
        .unwrap();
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
    let filters = FeedFilters {
        kinds: BTreeSet::from(["knowledge".into(), "results".into()]),
        ..FeedFilters::default()
    };
    let page = read_feed(fixture, &fixture.state, filters).await;
    let remote_card = page.items.iter().find(|c| c.id == top.id).unwrap();
    assert_eq!(
        remote_card.newest_at,
        at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    );
    assert_eq!(remote_card.lines[0].records[0].path, None);
    assert_eq!(remote_card.lines[0].text, "Wrote a removed Knowledge entry");
}

#[tokio::test]
async fn feed_erases_result_version_and_rewinds_card() {
    with_postgres(check_erased_result_version).await;
    with_sqlite(async |fixture, _| check_erased_result_version(fixture).await).await;
}

async fn check_erased_result_version(fixture: &Fixture) {
    let (_, events) = seed_purge_events(fixture).await;
    let result = events.iter().find(|e| e.kind == "task.finished").unwrap();
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    let erased = feed_event(result, Utc::now() - TimeDelta::hours(8));
    let starter = Event {
        states: Some(States {
            before: Some("working".into()),
            after: Some("failed".into()),
        }),
        ..feed_event(result, erased.occurred_at - TimeDelta::minutes(5))
    };
    apply_batch(&fixture.runtime, handler, &[erased, starter.clone()])
        .await
        .unwrap();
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
    let filters = FeedFilters {
        kinds: BTreeSet::from(["results".into()]),
        ..FeedFilters::default()
    };
    let page = read_feed(fixture, &fixture.state, filters).await;
    assert_eq!(page.items.len(), 1);
    let later = &page.items[0];
    assert_eq!(later.id, starter.id);
    assert_eq!(later.count, 1);
    assert_eq!(later.lines[0].changes, [starter.id]);
    assert_eq!(
        later.newest_at,
        starter
            .occurred_at
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    );
}

#[tokio::test]
async fn feed_hides_removed_task_results_and_reviews() {
    let scenario = async |fixture: &Fixture| {
        let (task, events) = seed_purge_events(fixture).await;
        let result = events
            .iter()
            .find(|event| event.kind == "task.finished")
            .unwrap();
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        let handler = consumer.after_commit().unwrap();
        let erased = feed_event(result, Utc::now() - TimeDelta::hours(8));
        let starter = Event {
            states: Some(States {
                before: Some("working".into()),
                after: Some("failed".into()),
            }),
            ..feed_event(result, erased.occurred_at - TimeDelta::minutes(5))
        };
        apply_batch(
            &fixture.runtime,
            handler,
            &[erased.clone(), starter.clone()],
        )
        .await
        .unwrap();
        check_result_card(fixture, handler, &task, &starter, &erased).await;
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

#[tokio::test]
async fn feed_filters_knowledge_history_and_membership_events() {
    let scenario = async |fixture: &Fixture| {
        let (_, events) = seed_purge_events(fixture).await;
        let knowledge = events
            .iter()
            .find(|event| event.kind == "knowledge.written")
            .unwrap();
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        check_feed_history(fixture, consumer.after_commit().unwrap(), knowledge).await;
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

#[tokio::test]
async fn feed_question_cards_respect_since_and_request_policy() {
    let scenario = async |fixture: &Fixture| {
        let (task, events) = seed_purge_events(fixture).await;
        let result = events
            .iter()
            .find(|event| event.kind == "task.finished")
            .unwrap();
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        check_question_cards(
            fixture,
            consumer.after_commit().unwrap(),
            &task,
            result,
            Utc::now() - TimeDelta::days(30),
        )
        .await;
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

#[tokio::test]
async fn feed_renders_approved_knowledge_and_removes_identities() {
    let scenario = async |fixture: &Fixture| {
        let _ = seed_purge_events(fixture).await;
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        let handler = consumer.after_commit().unwrap();
        check_knowledge_answer(fixture, handler).await;
        check_feed_identities(fixture, handler).await;
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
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

async fn check_feed_pages(fixture: &Fixture) {
    let (_, events) = seed_purge_events(fixture).await;
    let knowledge = events
        .iter()
        .find(|e| e.kind == "knowledge.written")
        .unwrap();
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    let remote = seed_feed_space(fixture).await;
    let at = DateTime::from_timestamp_millis((Utc::now() + TimeDelta::hours(2)).timestamp_millis())
        .unwrap();
    let top = feed_event(&remote, at + TimeDelta::microseconds(101));
    let tied = feed_event(knowledge, at + TimeDelta::microseconds(900));
    let mut batch: Vec<_> = (1..=130)
        .flat_map(|o| {
            let t = at - TimeDelta::hours(2 * o);
            [feed_event(knowledge, t), feed_event(&remote, t)]
        })
        .collect();
    batch.extend([top.clone(), tied.clone()]);
    apply_batch(&fixture.runtime, handler, &batch)
        .await
        .unwrap();
    let filters = FeedFilters {
        kinds: BTreeSet::from(["knowledge".into(), "results".into()]),
        ..FeedFilters::default()
    };
    let p1 = FeedPosition::builder().limit(Some(1)).build();
    let first = list_feed(&fixture.state, &fixture.person, "team", filters.clone(), p1)
        .await
        .unwrap();
    let before = first.next_before.unwrap();
    assert_eq!(first.total, 262);
    assert_eq!(first.items[0].id, top.id.max(tied.id));
    assert_eq!(before.card, Some(first.items[0].id));
    let before_at = Some(before.at.parse().unwrap());
    let p2 = FeedPosition::builder()
        .before(before_at)
        .before_card(before.card)
        .build();
    let printed = list_feed(&fixture.state, &fixture.person, "team", filters.clone(), p2)
        .await
        .unwrap();
    let p3 = FeedPosition::builder().cursor(first.next_cursor).build();
    let cursor = list_feed(&fixture.state, &fixture.person, "team", filters, p3)
        .await
        .unwrap();
    assert_eq!(printed.total, first.total);
    assert_eq!(cursor.total, first.total);
    assert_eq!(printed.items[0].id, top.id.min(tied.id));
    let ids = |p: &lorebay_core::FeedPage| p.items.iter().map(|c| c.id).collect::<Vec<_>>();
    assert_eq!(ids(&printed), ids(&cursor));
}

#[tokio::test]
async fn feed_merges_acceptance_and_review_request_resolution() {
    with_sqlite(async |fixture, _| assert_single_acceptance(fixture).await).await;
    with_postgres(assert_single_acceptance).await;
}

async fn assert_single_acceptance(fixture: &Fixture) {
    use lorebay_core::{AcceptTaskInput, ReviewTaskInput, ReviewerRef, accept_task, review_task};

    fixture.space().await;
    let task = fixture.task("Deliver the checklist").await;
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
            review_task(
                write,
                &fixture.agent,
                target(&task),
                ReviewTaskInput {
                    reviewer: Some(ReviewerRef::Id(fixture.person.person_id().to_owned())),
                },
            )
            .await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            accept_task(
                write,
                &fixture.person,
                target(&task),
                AcceptTaskInput::builder().version(1).build(),
            )
            .await
        })
        .await
        .unwrap();

    let wanted =
        |event: &Event| matches!(event.kind.as_str(), "task.accepted" | "request.resolved");
    let events = wait_for_events(&fixture.database, 2, wanted).await.unwrap();
    let indexed: Vec<_> = events.into_iter().filter(wanted).collect();
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    apply_batch(&fixture.runtime, consumer.after_commit().unwrap(), &indexed)
        .await
        .unwrap();
    let feed = read_feed(fixture, &fixture.state, FeedFilters::default()).await;
    let lines: Vec<_> = feed.items.iter().flat_map(|card| &card.lines).collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].changes.len(), 2);
    assert!(lines[0].text.starts_with("Accepted "));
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
    assert_removed_result_lines(&card);
    assert_review_request(fixture, filters, opened).await;
}

fn assert_removed_result_lines(card: &lorebay_core::FeedCard) {
    assert_result_line(
        &card.lines[0],
        "Returned a removed result",
        None,
        true,
        None,
    );
    assert_result_line(
        &card.lines[1],
        "Delivered a removed result",
        None,
        true,
        None,
    );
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
    let headline = "a removed result";
    let (other, file_id, replacement) =
        deliver_replacement_with_files(fixture, handler, task, delivered, headline).await;
    let read = async || read_result_feed(fixture, filters.clone()).await;
    let page = read().await;
    let line = &page.items[0].lines[0];
    assert_result_line(
        &line.folded[0],
        "Delivered a removed result",
        Some(headline),
        false,
        Some((&file_id, 1)),
    );
    assert_refused_result_file(fixture, filters, headline).await;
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
    assert_result_line(
        &line.folded[0],
        "Delivered a removed result",
        None,
        true,
        None,
    );
    mark(fixture, &replacement, scope, ErasureCause::Erasure).await;
}

async fn deliver_replacement_with_files(
    fixture: &Fixture,
    handler: &dyn LogHandler,
    task: &lorebay_core::CreatedTask,
    delivered: &Event,
    headline: &str,
) -> (Caller, String, Event) {
    use lorebay_core::claim_task;
    let other = fixture.agent_named(&fixture.agent, "Next Worker").await;
    fixture
        .state
        .run_write(async |write| claim_task(write, &other, target(task)).await)
        .await
        .unwrap();
    let link = NewAgentFileLink::builder()
        .address(LinkAddress::try_from("https://example.com/deliverable".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |write| link_agent_file(write, &other, target(task), link).await)
        .await
        .unwrap();
    let uploaded = super::helpers::register(&fixture.state, &fixture.streams, &other, task).await;
    super::helpers::complete_registered_file(&fixture.state, &fixture.streams, &other, &uploaded)
        .await;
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
    (other, uploaded.file_id, replacement)
}

async fn assert_refused_result_file(fixture: &Fixture, filters: &FeedFilters, headline: &str) {
    let refused = list_feed(
        &refused_read(fixture, "get_file", None),
        &browser_caller(&fixture.person),
        "team",
        filters.clone(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    assert_result_line(
        &refused.items[0].lines[0].folded[0],
        "Delivered a removed result",
        Some(headline),
        false,
        None,
    );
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

fn assert_result_line(
    line: &FeedLine,
    text: &str,
    headline: Option<&str>,
    removed: bool,
    file: Option<(&str, i64)>,
) {
    assert_eq!(line.text, text);
    let wire = serde_json::to_value(line).unwrap();
    let file = file.map(|(id, version)| {
        json!({
            "kind": "file",
            "id": id,
            "version": version,
            "key": null,
            "path": null,
            "short_link": null
        })
    });
    assert_eq!(
        wire["result"],
        json!({ "headline": headline, "removed": removed, "file": file })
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
        super::helpers::remove_space_member_confirmed(state, owner, SPACE, "former")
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

pub(crate) fn seen_at(fixture: &Fixture, at: DateTime<Utc>) -> LibraryState {
    fixture.state_with(Gates {
        clock: Some(Arc::new(FixedClock(at.into()))),
        seen_state: true,
        hash_key: Some(seen_key()),
        ..Gates::default()
    })
}

pub(crate) async fn index_change_at(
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

pub(crate) async fn read_seen(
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

pub(crate) async fn send_mark(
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

pub(super) struct SharedChannelResolver;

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
    super::helpers::remove_space_member_confirmed(&fixture.state, owner, &left, "sam")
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
async fn shared_channel_omits_requests_and_reasons_and_keeps_failure_words() {
    with_postgres(check_shared_channel_feed).await;
    with_sqlite(async |fixture, _| check_shared_channel_feed(fixture).await).await;
}

#[tokio::test]
async fn list_feed_marks_cards_of_returned_and_declined_tasks() {
    with_postgres(check_sent_back_cards).await;
    with_sqlite(async |fixture, _| check_sent_back_cards(fixture).await).await;
}

async fn check_sent_back_cards(fixture: &Fixture) {
    let cards = seeded_task_cards(fixture).await;
    let review = |title: &str| {
        let card = cards.iter().find(|card| card.record.title == title);
        serde_json::to_value(&card.unwrap().record).unwrap()["review"].clone()
    };
    assert_eq!(review("Returned work"), "changes_requested");
    assert_eq!(review("Declined work"), "declined");
}

#[tokio::test]
async fn list_feed_quotes_failure_reason_on_its_own_line() {
    with_postgres(check_failed_card).await;
    with_sqlite(async |fixture, _| check_failed_card(fixture).await).await;
}

async fn check_failed_card(fixture: &Fixture) {
    let cards = seeded_task_cards(fixture).await;
    let card = cards.iter().find(|card| card.record.title == "Failed work");
    let texts: Vec<_> = card.unwrap().lines.iter().map(|line| &line.text).collect();
    assert!(
        texts.iter().any(|text| *text == "Failed · Failed step"),
        "{texts:?}"
    );
    assert_web_failed_line(fixture, Some("Failed step")).await;
    let is_failed = |e: &Event| {
        e.kind == "task.finished"
            && e.states.as_ref().and_then(|s| s.after.as_deref()) == Some("failed")
    };
    let ev = wait_for_events(&fixture.database, 1, is_failed)
        .await
        .unwrap()
        .into_iter()
        .find(is_failed)
        .unwrap();
    let scope = ErasureScope {
        kind: ScopeKind::Record,
        id: ev.refs.record.as_ref().unwrap().id,
    };
    mark(fixture, &ev, scope, ErasureCause::Removal).await;
    assert_web_failed_line(fixture, None).await;
}

async fn assert_web_failed_line(fixture: &Fixture, expected: Option<&str>) {
    let web = list_feed(
        &fixture.state,
        &browser_caller(&fixture.person),
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let line = web
        .items
        .iter()
        .flat_map(|c| &c.lines)
        .find(|l| l.counts.get("task_failed") == Some(&1))
        .unwrap();
    assert_eq!(line.failure_reason.as_deref(), expected);
    assert_eq!(line.actor.is_some(), expected.is_some());
}

async fn seeded_task_cards(fixture: &Fixture) -> Vec<lorebay_core::FeedCard> {
    fixture.space().await;
    fixture.join_agent(&fixture.agent, SPACE).await;
    let count = seed_shared_channel_events(fixture).await;
    index_feed(fixture, count, |record| {
        matches!(record.kind.as_str(), "task" | "request")
    })
    .await;
    read_feed(fixture, &fixture.state, FeedFilters::default())
        .await
        .items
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
        "Failed · Failed step",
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
async fn feed_names_move_and_hides_removed_or_erased_entry() {
    for erase_entry in [false, true] {
        with_postgres(async |fixture| check_moved_knowledge(fixture, erase_entry).await).await;
        with_sqlite(async |fixture, _| check_moved_knowledge(fixture, erase_entry).await).await;
    }
}

async fn check_moved_knowledge(fixture: &Fixture, erase_entry: bool) {
    fixture.space().await;
    fixture.join_agent(&fixture.agent, SPACE).await;
    let id = create_moved_guide(fixture).await;
    let moved = wait_for_events(&fixture.database, 1, |event| {
        event.kind == "knowledge.moved"
    })
    .await
    .unwrap()
    .into_iter()
    .find(|event| event.kind == "knowledge.moved")
    .unwrap();
    index_feed(fixture, 2, |record| record.kind == "knowledge").await;
    let line = moved_knowledge_line(&fixture.state, &fixture.person).await;
    assert_eq!(line.text, "Moved Guide");
    assert_eq!(line.records[0].path.as_deref(), Some("docs/guide"));
    assert!(line.records[0].short_link.is_some());
    if erase_entry {
        let scope = ErasureScope {
            kind: ScopeKind::Record,
            id: moved.refs.record.as_ref().unwrap().id,
        };
        mark(fixture, &moved, scope, ErasureCause::Erasure).await;
        let feed = read_feed_json(&fixture.state, &fixture.person).await;
        for hidden in ["Moved", "Guide", "docs/guide"] {
            assert!(!feed.contains(hidden), "{feed}");
        }
        return;
    }
    fixture
        .state
        .run_write(async |write| {
            lorebay_core::delete_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(id)?, 2)?,
            )
            .await
        })
        .await
        .unwrap();
    assert_moved_entry_hidden(&fixture.state, &fixture.person).await;
    let shared = shared_channel_state(fixture);
    assert_moved_entry_hidden(&shared, &fixture.agent).await;
}

async fn create_moved_guide(fixture: &Fixture) -> String {
    let entry =
        super::knowledge::create(&fixture.state, &fixture.person, "guide", "Guide", "# Guide")
            .await
            .unwrap();
    fixture
        .state
        .run_write(async |write| {
            lorebay_core::move_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                VersionedKnowledgeTarget::new(
                    KnowledgeTarget::from_reference(entry.id.clone())?,
                    1,
                )?,
                "docs/guide".to_owned(),
            )
            .await
        })
        .await
        .unwrap();
    entry.id
}

async fn assert_moved_entry_hidden(state: &LibraryState, caller: &Caller) {
    let line = moved_knowledge_line(state, caller).await;
    assert_eq!(line.text, "Moved a removed Knowledge entry");
    assert!(line.records[0].path.is_none() && line.records[0].short_link.is_none());
}

async fn moved_knowledge_line(state: &LibraryState, caller: &Caller) -> FeedLine {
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
        .find(|line| line.text.starts_with("Moved"))
        .unwrap()
        .clone()
}

#[tokio::test]
async fn agent_reads_removed_knowledge_title_unless_shared_channel() {
    with_postgres(check_removed_knowledge_title).await;
    with_sqlite(async |fixture, _| check_removed_knowledge_title(fixture).await).await;
}

#[tokio::test]
async fn list_feed_names_approved_change_by_folder_and_approved_title() {
    with_postgres(check_approved_change_line).await;
    with_sqlite(async |fixture, _| check_approved_change_line(fixture).await).await;
}

async fn check_approved_change_line(fixture: &Fixture) {
    fixture.space().await;
    approve_date_change(fixture).await;
    rename_date_entry(fixture).await;
    index_feed(fixture, 3, |record| record.kind == "knowledge").await;
    index_feed(fixture, 3, |record| record.kind == "request").await;

    for kinds in [vec![], vec!["knowledge".to_owned()]] {
        let filters = FeedFilters {
            kinds: kinds.into_iter().collect(),
            ..FeedFilters::default()
        };
        let cards = read_feed(fixture, &fixture.state, filters).await.items;
        let lines = cards.iter().flat_map(|card| flat_lines(&card.lines));
        let texts: Vec<_> = lines.map(|line| line.text.as_str()).collect();
        assert!(
            texts.contains(&"Approved a change to Launch › Date"),
            "{texts:?}"
        );
    }
}

async fn approve_date_change(fixture: &Fixture) {
    let entry = NewKnowledgeEntry::new("launch/date".into(), None, "When".into(), "June 3".into());
    fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(write, &fixture.person, SPACE, entry.unwrap()).await
        })
        .await
        .unwrap();
    let submitted = submit_change(&fixture.state, &fixture.person)
        .await
        .unwrap();
    let proposal = &submitted.person_request.details.proposals[0];
    let hash = proposal.hash.clone();
    approve(&fixture.state, &fixture.person, &proposal.id, hash)
        .await
        .unwrap();
}

async fn rename_date_entry(fixture: &Fixture) {
    let changes = KnowledgeChanges::new(
        None,
        DisplayNameChange::Set("Launch day".to_owned()),
        None,
        None,
        None,
    )
    .unwrap();
    let entry = KnowledgeTarget::new(None, Some("K-1".into())).unwrap();
    let target = VersionedKnowledgeTarget::new(entry, 2).unwrap();
    fixture
        .state
        .run_write(async |write| {
            change_knowledge_entry(write, &fixture.person, SPACE, target, changes).await
        })
        .await
        .unwrap();
}

async fn check_removed_knowledge_title(fixture: &Fixture) {
    fixture.space().await;
    fixture.join_agent(&fixture.agent, SPACE).await;
    let id = create_and_remove_guide(fixture).await;
    let entry = lorebay_core::read_knowledge_entry_by_id(&fixture.state, &fixture.agent, &id)
        .await
        .unwrap();
    assert_eq!(entry.state, lorebay_core::KnowledgeEntryState::Removed);
    assert!(entry.summary.is_none() && entry.content.is_none());
    let removal = entry.removed.unwrap();
    assert_eq!(removal.by.id, fixture.person.person_id());
    assert!(removal.at > 0);
    let other_org = other_tenant(fixture).await;
    assert!(matches!(
        lorebay_core::read_knowledge_entry_by_id(&fixture.state, &other_org, &id).await,
        Err(lorebay_core::KnowledgeError::NotFound)
    ));
    index_feed(fixture, 2, |record| record.kind == "knowledge").await;
    let page = read_feed(fixture, &fixture.state, FeedFilters::default()).await;
    assert!(
        page.items
            .iter()
            .flat_map(|card| flat_lines(&card.lines))
            .any(|line| { line.text == "Wrote Prices include VAT" })
    );
    let person_line = removed_knowledge_line(&fixture.state, &fixture.person).await;
    assert_eq!(person_line.text, "Removed Prices include VAT");
    assert_eq!(
        person_line.records[0].path.as_deref(),
        Some("prices-include-vat")
    );
    assert!(person_line.records[0].short_link.is_none());
    assert_removed_knowledge_line(&fixture.state, &fixture.agent, "Removed Prices include VAT")
        .await;
    let shared = shared_channel_state(fixture);
    assert_removed_knowledge_line(&shared, &fixture.agent, "Removed a Knowledge entry").await;
}

async fn create_and_remove_guide(fixture: &Fixture) -> String {
    let outcome = fixture
        .state
        .run_write(async |write| {
            let entry = NewKnowledgeEntry::new(
                "prices-include-vat".into(),
                None,
                "Summary".into(),
                "# Prices include VAT\nAll prices include tax.".into(),
            )?;
            create_knowledge_entry(write, &fixture.person, SPACE, entry).await
        })
        .await
        .unwrap();
    let entry = match outcome {
        lorebay_core::KnowledgeWriteOutcome::Direct(entry) => Some(entry),
        _ => None,
    }
    .unwrap();
    let id = entry.entry.id;
    let target =
        VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(id.clone()).unwrap(), 1)
            .unwrap();
    fixture
        .state
        .run_write(async |write| {
            lorebay_core::delete_knowledge_entry(write, &fixture.person, SPACE, target).await
        })
        .await
        .unwrap();
    id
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
async fn feed_goal_filter_reads_one_goals_changes_and_task_results() {
    with_postgres(check_goal_feed).await;
    with_sqlite(async |f, _| check_goal_feed(f).await).await;
}

async fn check_goal_feed(f: &Fixture) {
    use lorebay_core::{ReviewTaskInput, ReviewerRef, review_task};

    f.space().await;
    let mut terms = super::goals::input();
    terms.checks.push(terms.checks[0].clone());
    let goal = feed_goal(f, terms).await;
    let other = feed_goal(f, super::goals::input()).await;
    feed_finding(f, &goal.key, "C-1", GoalVerdict::Fail).await;
    pass_check(f, &goal.key, "C-2").await;
    let task = feed_plan_result(f, &goal.key).await;
    let target = TaskTarget {
        path_space: Some(SPACE),
        task_id: &task,
    };
    let review = ReviewTaskInput {
        reviewer: Some(ReviewerRef::Id(f.person.person_id().to_owned())),
    };
    f.state
        .run_write(async |w| review_task(w, &f.agent, target, review).await)
        .await
        .unwrap();
    feed_finding(f, &other.key, "C-1", GoalVerdict::Pass).await;
    index_goal_events(f, "finding.added", 3).await;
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
    assert_goal_anchor(&card.record, &goal);
    let lines = flat_lines(&card.lines);
    assert!(
        lines
            .iter()
            .any(|line| line.text == "Asked for review of v1 of Release")
    );
    assert_goal_task_lines(&lines, &task);
    let all = read_feed(f, &f.state, FeedFilters::default()).await;
    assert!(
        all.items
            .iter()
            .any(|card| card.record.id == goal.id.to_string())
    );
}

fn assert_goal_anchor(record: &lorebay_core::FeedAnchor, goal: &Goal) {
    assert_eq!(record.kind, "goal");
    assert_eq!(record.id, goal.id.to_string());
    assert_eq!(record.key.as_deref(), Some("G-1"));
    assert!(record.short_link.as_deref().unwrap().contains("/g/"));
    assert_eq!(
        record.goal.as_ref().map(|facts| (
            facts.state,
            facts.health,
            facts.checks_passed,
            facts.checks_total
        )),
        Some((GoalState::Active, Some(GoalHealthValue::OffTrack), 1, 2))
    );
}

fn assert_goal_task_lines(lines: &[&FeedLine], task: &str) {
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

pub(crate) fn goal_filter(key: &str) -> FeedFilters {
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

async fn pass_check(f: &Fixture, goal: &str, check: &str) {
    let input = NewFinding {
        verdict: Some(GoalVerdict::Pass),
        wording_version: Some(1),
        evidence: Some("https://ci.example.com/run/4822".into()),
        ..Default::default()
    };
    f.state
        .run_write(async |w| add_finding(w, &f.person, feed_goal_at(goal), check, input).await)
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

pub(crate) async fn index_goal_events(f: &Fixture, last_kind: &str, minimum: usize) {
    wait_for_events(&f.database, minimum, |event| event.kind == last_kind)
        .await
        .unwrap();
    index_feed(f, 1, |record| {
        matches!(record.kind.as_str(), "goal" | "task" | "request")
    })
    .await;
}

pub(crate) fn flat_lines(lines: &[FeedLine]) -> Vec<&FeedLine> {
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

async fn feed_open_goal(f: &Fixture) -> Goal {
    let mut terms = super::goals::input();
    let mut outstanding = terms.checks[0].clone();
    outstanding.wording = Some("The release announcement is published".into());
    terms.checks.push(outstanding);
    feed_goal(f, terms).await
}

pub(crate) fn goal_live(key: &str) -> SeenRead {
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
async fn resolve_viewer_scopes_omits_task_denied_by_host_policy() {
    let scenario = async |fixture: &Fixture| {
        fixture.space().await;
        let visible = fixture.task("Visible").await;
        let hidden = fixture.task("Hidden").await;
        let visible = visible.task_id.expose();
        let hidden = hidden.task_id.expose();
        let denied = deny_task_view(fixture, hidden);
        let ids = format!("{visible},{hidden}");

        let items =
            resolve_viewer_scopes_in_namespace(&denied, &fixture.person, "team", SPACE, Some(&ids))
                .await
                .unwrap()
                .unwrap();

        assert_eq!(
            items.into_iter().map(|(id, _)| id).collect::<Vec<_>>(),
            from_ref(visible)
        );
    };
    with_postgres(scenario).await;
    with_sqlite(async |fixture, _| scenario(fixture).await).await;
}

#[tokio::test]
async fn declined_proposal_and_take_back_show_on_feed() {
    with_sqlite(async |f, _| {
        f.space().await;
        let (state, juno) = super::person_requests::relays::relay_state(f, Gates::default());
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
        void_relayed_decision(f, &state, &req_id, decision).await;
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
            after.items[0].lines.iter().any(|l| {
                l.kind == "decision_voided" && l.text == "Took back decline on Launch plan (Not me)"
            }),
            "{:?}",
            after.items[0].lines
        );
    })
    .await;
}

#[tokio::test]
async fn goal_proposal_and_change_feed_omit_prompt_when_goal_title_withheld() {
    with_sqlite(async |f, _| {
        f.space().await;
        let (state, juno) = super::person_requests::relays::relay_state(f, Gates::default());
        let (_key, created_ev, resolved_ev) = propose_and_decline(f, &state, &juno).await;
        let voided_ev = withhold_and_void(f, &state, &created_ev, &resolved_ev).await;
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        let base = Utc::now();
        let batch = [
            feed_event(&created_ev, base),
            feed_event(&resolved_ev, base + TimeDelta::seconds(1)),
            feed_event(&voided_ev, base + TimeDelta::minutes(1)),
        ];
        apply_batch(&f.runtime, consumer.after_commit().unwrap(), &batch)
            .await
            .unwrap();
        let page = list_feed(
            &state,
            &f.person,
            "team",
            FeedFilters {
                space: Some(SPACE.into()),
                ..Default::default()
            },
            FeedPosition::default(),
        )
        .await
        .unwrap();
        let texts: Vec<_> = page
            .items
            .iter()
            .flat_map(|i| i.lines.iter().map(|l| l.text.as_str()))
            .collect();
        assert!(
            texts.iter().all(|t| !t.contains("Secret prompt")),
            "{texts:?}"
        );
        assert!(texts.contains(&"Took back decline (Not me)"), "{texts:?}");
    })
    .await;
}

async fn withhold_and_void(
    f: &Fixture,
    state: &LibraryState,
    created: &Event,
    resolved: &Event,
) -> Event {
    use sea_orm::ExprTrait;
    let req_id = resolved.refs.record.as_ref().unwrap().id;
    let decision = resolved.metadata["decision"].as_str().unwrap().to_owned();
    let goal_id = Uuid::parse_str(created.metadata["goal_id"].as_str().unwrap()).unwrap();
    f.database
        .execute(
            Query::update()
                .table(Alias::new("space_person_request"))
                .value(Alias::new("prompt"), "Secret prompt")
                .and_where(Expr::col(Alias::new("id")).eq(req_id)),
        )
        .await
        .unwrap();
    mark(
        f,
        created,
        ErasureScope::builder()
            .kind(ScopeKind::Record)
            .id(goal_id)
            .build(),
        ErasureCause::Erasure,
    )
    .await;
    void_relayed_decision(f, state, &req_id.to_string(), decision).await;
    latest_event(&f.database, "request.decision_voided").await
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
        version: Some(1),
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
        let (state, juno) = super::person_requests::relays::relay_state(f, Gates::default());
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

async fn void_relayed_decision(
    fixture: &Fixture,
    state: &LibraryState,
    req_uuid: &str,
    decision: String,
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
        held: None,
        confirm,
        preview,
    };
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

async fn latest_event(database: &sea_orm::DatabaseConnection, kind: &str) -> Event {
    wait_for_events(database, 1, |event| event.kind == kind)
        .await
        .unwrap()
        .into_iter()
        .rfind(|event| event.kind == kind)
        .unwrap()
}

fn find_line(cards: &[lorebay_core::FeedCard], pred: impl Fn(&FeedLine) -> bool) -> &FeedLine {
    fn walk<'a>(lines: &'a [FeedLine], pred: &impl Fn(&FeedLine) -> bool) -> Option<&'a FeedLine> {
        for line in lines {
            if pred(line) {
                return Some(line);
            }
            if let Some(found) = walk(&line.folded, pred) {
                return Some(found);
            }
        }
        None
    }
    cards
        .iter()
        .find_map(|card| walk(&card.lines, &pred))
        .unwrap()
}

#[tokio::test]
async fn departure_feed_marks_leaving_and_credits_no_owner() {
    with_sqlite(async |fixture, _| {
        let task = NewTask::builder()
            .title(super::helpers::title("Sam working task"))
            .goal(Some("G-1".into()))
            .build();
        let canceled_key = seed_departure_feed(fixture, task).await;
        assert_departure_feed(fixture, &canceled_key).await;
    })
    .await;
}

async fn seed_departure_feed(fixture: &Fixture, task: NewTask) -> String {
    fixture.space().await;
    let resolver = TestCallerResolver::default();
    let owner = &fixture.person;
    let (sam, _) = org_member(&fixture.state, &resolver, owner, "sam", &[SPACE]).await;
    let (pat, _) = org_member(&fixture.state, &resolver, owner, "pat", &[SPACE]).await;
    let (bob, _) = org_member(&fixture.state, &resolver, owner, "bob", &[SPACE]).await;
    let harbor = fixture.agent_named(&sam, "Harbor").await;
    let beacon = fixture.agent_named(&bob, "Beacon").await;
    for agent in [&harbor, &beacon] {
        let goal = fixture
            .state
            .run_write(async |w| set_goal(w, owner, SPACE, super::goals::input()).await)
            .await
            .unwrap();
        fixture
            .state
            .run_write(async |w| pursue_goal(w, agent, feed_goal_at(&goal.key)).await)
            .await
            .unwrap();
    }
    let canceled = fixture
        .state
        .run_write(async |w| create_task(w, &harbor, SPACE, task).await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |w| release_goal(w, owner, feed_goal_at("G-2"), "Manual stop").await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |w| lorebay_core::leave_person(w, &owner.tenant_id, pat.person_id()).await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |w| lorebay_core::remove_person_as(w, owner, sam.person_id()).await)
        .await
        .unwrap();
    let is_departure = |e: &Event| {
        matches!(
            e.kind.as_str(),
            "member.left" | "member.removed" | "goal.pursuit_released" | "task.canceled"
        )
    };
    let events: Vec<_> = wait_for_events(&fixture.database, 4, is_departure)
        .await
        .unwrap()
        .into_iter()
        .filter(is_departure)
        .collect();
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    apply_batch(&fixture.runtime, consumer.after_commit().unwrap(), &events)
        .await
        .unwrap();
    canceled.key
}

async fn assert_departure_feed(fixture: &Fixture, canceled_key: &str) {
    let owner = &fixture.person;
    let page = list_feed(
        &fixture.state,
        owner,
        SPACE,
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        find_line(&page.items, |l| l.text.contains("pat")).text,
        "pat · former member left"
    );
    assert_eq!(
        find_line(&page.items, |l| l.kind == "people"
            && l.text.contains("sam"))
        .text,
        "sam · former member was removed"
    );
    let goal_dep = find_line(&page.items, |l| l.text.contains("G-1"));
    let dep_actor = goal_dep.actor.as_ref().unwrap();
    assert_eq!(dep_actor.kind, "agent");
    assert_eq!(dep_actor.name, "Harbor");
    assert!(dep_actor.sponsor.as_ref().unwrap().former);
    assert_eq!(goal_dep.text, "Stopped working on G-1");
    let goal_manual = find_line(&page.items, |l| l.text.contains("G-2"));
    let manual_actor = goal_manual.actor.as_ref().unwrap();
    assert_eq!(manual_actor.kind, "agent");
    assert_eq!(manual_actor.name, "Beacon");
    assert!(!manual_actor.sponsor.as_ref().unwrap().former);
    assert_eq!(goal_manual.text, "Stopped working on G-2");
    let task_cancel = find_line(&page.items, |l| {
        l.records
            .iter()
            .any(|r| r.key.as_deref() == Some(canceled_key))
    });
    assert!(task_cancel.actor.is_none(), "{task_cancel:?}");
    assert_eq!(
        task_cancel.text,
        "Canceled Sam working task · sam was removed from Team by alice"
    );
    let filtered = list_feed(
        &fixture.state,
        owner,
        SPACE,
        FeedFilters {
            person: Some(uid(owner.person_id())),
            ..FeedFilters::default()
        },
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let dep_filtered = find_line(&filtered.items, |l| l.text.contains("G-1"));
    assert_eq!(dep_filtered.changes, goal_dep.changes);
}

async fn mute_databases(run: impl AsyncFn(&Fixture)) {
    with_postgres(async |fixture| run(fixture).await).await;
    with_sqlite(async |fixture, _| run(fixture).await).await;
}

fn mutes_state(f: &Fixture, feed_mutes: usize) -> LibraryState {
    let mut core = lorebay_core::Settings::default();
    core.spaces.feed_mutes = feed_mutes;
    f.state_with(Gates {
        seen_state: true,
        surfaces: vec![lorebay_core::MUTES_SURFACE],
        core: Some(core),
        ..Gates::default()
    })
}

fn mute_person(f: &Fixture) -> Caller {
    Caller {
        account_id: Some(Uuid::now_v7().to_string()),
        ..f.person.clone()
    }
}

async fn add_mute_row(
    state: &LibraryState,
    caller: &Caller,
    agent: Option<Uuid>,
    goal: Option<Uuid>,
) -> Result<(bool, lorebay_core::FeedMute), FeedError> {
    state
        .run_write(async |w| {
            lorebay_core::add_mute(w, caller, SPACE, lorebay_core::MuteInput { agent, goal }).await
        })
        .await
}

#[tokio::test]
async fn mutes_add_repeat_limit_cursor_validation_and_tombstone_exclusion() {
    mute_databases(async |f| {
        let state = mutes_state(f, 3);
        let person = mute_person(f);
        let (agents, goals) = seed_mute_limit_fixture(f).await;
        assert_mute_validation_and_surface(f, &state, &person, &agents[0], goals[0].id).await;
        let ids = assert_mute_add_repeat_and_limit(&person, &state, &agents, &goals).await;
        assert_mute_paging_tombstone_and_remove(
            f,
            &state,
            &person,
            &agents,
            (goals[0].space.id, &ids),
        )
        .await;
    })
    .await;
}

async fn seed_mute_limit_fixture(f: &Fixture) -> ([Caller; 3], [lorebay_core::Goal; 2]) {
    f.space().await;
    let a1 = f.agent_named(&f.person, "agent-a").await;
    let a2 = f.agent_named(&f.person, "agent-b").await;
    let a3 = f.agent_named(&f.person, "agent-c").await;
    f.state
        .run_write(async |w| super::helpers::new_space(w, &f.person, "sales").await)
        .await
        .unwrap();
    let g1 = f
        .state
        .run_write(async |w| set_goal(w, &f.person, SPACE, super::goals::input()).await)
        .await
        .unwrap();
    let g2 = f
        .state
        .run_write(async |w| set_goal(w, &f.person, "sales", super::goals::input()).await)
        .await
        .unwrap();
    ([a1, a2, a3], [g1, g2])
}

async fn assert_mute_validation_and_surface(
    f: &Fixture,
    state: &LibraryState,
    person: &Caller,
    agent: &Caller,
    goal_id: Uuid,
) {
    let err = lorebay_core::list_mutes(&f.state, person, SPACE, FeedPosition::default())
        .await
        .unwrap_err();
    assert!(matches!(err, FeedError::MutesUnsupported));
    let person_only = lorebay_core::list_mutes(state, agent, SPACE, FeedPosition::default())
        .await
        .unwrap_err();
    assert!(matches!(
        person_only,
        FeedError::PersonOnly(Some(ref sponsor)) if sponsor == "alice"
    ));
    assert_eq!(
        person_only.message().english(),
        "lorebay feed runs only as a person. Ask alice to run it from their own CLI sign-in."
    );
    let both = add_mute_row(state, person, agent.agent_id(), Some(goal_id))
        .await
        .unwrap_err();
    assert!(matches!(both, FeedError::Invalid("target", _)));
    let missing = add_mute_row(state, person, Some(Uuid::now_v7()), None)
        .await
        .unwrap_err();
    assert!(matches!(missing, FeedError::NotFound));

    let (outsider, _) = org_member(
        &f.state,
        &TestCallerResolver::default(),
        &f.person,
        "outsider",
        &[],
    )
    .await;
    f.state
        .run_write(async |w| super::helpers::new_space(w, &outsider, "hidden").await)
        .await
        .unwrap();
    let hidden_goal = f
        .state
        .run_write(async |w| set_goal(w, &outsider, "hidden", super::goals::input()).await)
        .await
        .unwrap();
    let hidden_agent = Caller {
        account_id: None,
        agent: Some(lorebay_core::AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "hidden-agent".into(),
        }),
        ..outsider.clone()
    };
    f.join_agent(&hidden_agent, "hidden").await;
    assert!(matches!(
        add_mute_row(state, person, None, Some(hidden_goal.id)).await,
        Err(FeedError::NotFound)
    ));
    assert!(matches!(
        add_mute_row(state, person, hidden_agent.agent_id(), None).await,
        Err(FeedError::NotFound)
    ));
}

async fn assert_mute_add_repeat_and_limit(
    person: &Caller,
    state: &LibraryState,
    agents: &[Caller; 3],
    goals: &[lorebay_core::Goal; 2],
) -> [Uuid; 3] {
    let (created_a, mute_a) = add_mute_row(state, person, agents[0].agent_id(), None)
        .await
        .unwrap();
    assert!(created_a);
    let (_, mute_team) = add_mute_row(state, person, None, Some(goals[0].id))
        .await
        .unwrap();
    let (_, mute_sales) = add_mute_row(state, person, None, Some(goals[1].id))
        .await
        .unwrap();
    let (repeat_at_cap, mute_a_repeat) = add_mute_row(state, person, agents[0].agent_id(), None)
        .await
        .unwrap();
    assert!(!repeat_at_cap);
    assert_eq!(mute_a_repeat.id, mute_a.id);
    let too_many = add_mute_row(state, person, agents[1].agent_id(), None)
        .await
        .unwrap_err();
    assert!(matches!(
        &too_many,
        FeedError::TooManyMutes { count: 3, namespace } if namespace == "Team"
    ));
    assert!(too_many.message().english().contains("Team"));
    [mute_a.id, mute_team.id, mute_sales.id]
}

async fn assert_mute_paging_tombstone_and_remove(
    f: &Fixture,
    state: &LibraryState,
    person: &Caller,
    agents: &[Caller; 3],
    (team_space_id, ids): (Uuid, &[Uuid; 3]),
) {
    let p1 = lorebay_core::list_mutes(
        state,
        person,
        SPACE,
        FeedPosition {
            limit: Some(2),
            ..FeedPosition::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(p1.items.len(), 2);
    let p2 = lorebay_core::list_mutes(
        state,
        person,
        SPACE,
        FeedPosition {
            limit: Some(2),
            cursor: p1.next_cursor,
            ..FeedPosition::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(p2.items.len(), 1);
    assert!(p2.next_cursor.is_none());
    assert_eq!(
        lorebay_core::replay_mute(state, person, SPACE, ids[1])
            .await
            .unwrap()
            .id,
        ids[1]
    );
    assert_mute_tombstone_exclusion(
        f,
        state,
        person,
        agents[0].agent_id().unwrap(),
        agents[2].agent_id(),
    )
    .await;
    assert_mute_removal(f, state, person, team_space_id, (ids[1], ids[2])).await;
}

async fn assert_mute_tombstone_exclusion(
    f: &Fixture,
    state: &LibraryState,
    person: &Caller,
    erased_agent: Uuid,
    replacement_agent: Option<Uuid>,
) {
    let base_only = lorebay_storage::ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
    let tombstone = Erasure {
        scope: ErasureScope {
            kind: ScopeKind::Record,
            id: erased_agent,
        },
        covers_record: None,
        tenant_id: Some(uid(&person.tenant_id)),
        space_id: None,
        cause: ErasureCause::Erasure,
        class: PurgeClass::Hour,
    };
    f.runtime
        .write(async |tx| erase(tx, &base_only, &[tombstone], &ErasureParts::new()).await)
        .await
        .unwrap();
    assert_eq!(
        lorebay_core::list_mutes(state, person, SPACE, FeedPosition::default())
            .await
            .unwrap()
            .items
            .len(),
        2
    );
    assert!(
        add_mute_row(state, person, replacement_agent, None)
            .await
            .unwrap()
            .0
    );
}

async fn assert_mute_removal(
    f: &Fixture,
    state: &LibraryState,
    person: &Caller,
    team_space_id: Uuid,
    (team_mute_id, sales_mute_id): (Uuid, Uuid),
) {
    let mut space_token = person.clone();
    space_token.token = Some(
        lorebay_core::TokenIdentity::builder()
            .id(Uuid::now_v7().to_string())
            .name("team-bot")
            .space(Some(team_space_id))
            .can(lorebay_core::TokenGrant::ReadWrite)
            .build(),
    );
    let sales_id = sales_mute_id.to_string();
    let wrong_space = state
        .run_write(async |w| lorebay_core::remove_mute(w, &space_token, SPACE, &sales_id).await)
        .await
        .unwrap_err();
    assert!(matches!(
        wrong_space,
        FeedError::Caller(lorebay_core::CallerError::Refused(ref r)) if r.code == "token.space_only"
    ));
    let team_id = team_mute_id.to_string();
    state
        .run_write(async |w| lorebay_core::remove_mute(w, &space_token, SPACE, &team_id).await)
        .await
        .unwrap();

    let mut other = other_tenant(f).await;
    other.account_id = Some(Uuid::now_v7().to_string());
    let wrong_person = state
        .run_write(async |w| {
            lorebay_core::remove_mute(w, &other, &other.tenant_id, &sales_id).await
        })
        .await
        .unwrap_err();
    assert!(matches!(wrong_person, FeedError::NotFound));
    state
        .run_write(async |w| lorebay_core::remove_mute(w, person, SPACE, &sales_id).await)
        .await
        .unwrap();
    let again = state
        .run_write(async |w| lorebay_core::remove_mute(w, person, SPACE, &sales_id).await)
        .await
        .unwrap_err();
    assert!(matches!(again, FeedError::NotFound));
}

#[tokio::test]
async fn postgres_concurrent_mutes_serialize_per_person_limit() {
    use sea_orm::sea_query::{Func, Query};
    use sea_orm::{ConnectionTrait, TransactionTrait};

    with_postgres(async |f| {
        f.space().await;
        let agent_a = f.agent_named(&f.person, "conc-a").await;
        let agent_b = f.agent_named(&f.person, "conc-b").await;
        let state = mutes_state(f, 1);

        let hash =
            lorebay_types::sha256_hex(&format!("{}/{}", f.person.tenant_id, f.person.person_id));
        let key = i32::from_be_bytes(u32::from_str_radix(&hash[..8], 16).unwrap().to_be_bytes());
        let held = f.database.begin().await.unwrap();
        held.execute(
            Query::select().expr(
                Func::cust(Alias::new("pg_advisory_xact_lock"))
                    .arg(0x6375_6d74_i32)
                    .arg(key),
            ),
        )
        .await
        .unwrap();

        let person = mute_person(f);
        let add_a = add_mute_row(&state, &person, agent_a.agent_id(), None);
        let add_b = add_mute_row(&state, &person, agent_b.agent_id(), None);
        let both = async { tokio::join!(add_a, add_b) };
        tokio::pin!(both);
        use crate::helpers::wait_for_database_lock_waiters;

        let result = tokio::select! {
            done = &mut both => panic!("concurrent mutes bypassed advisory lock: {done:?}"),
            waiting = wait_for_database_lock_waiters(&f.database, 2, |queries| {
                queries.iter().all(|q| q.contains("pg_advisory_xact_lock"))
            }) => {
                waiting.unwrap();
                held.commit().await.unwrap();
                both.await
            }
        };
        assert!(matches!(
            result,
            (Ok((true, _)), Err(FeedError::TooManyMutes { count: 1, .. }))
                | (Err(FeedError::TooManyMutes { count: 1, .. }), Ok((true, _)))
        ));
        assert_eq!(
            lorebay_core::list_mutes(&state, &f.person, SPACE, FeedPosition::default())
                .await
                .unwrap()
                .items
                .len(),
            1
        );
    })
    .await;
}

struct SeededFeedMutes {
    muted_agent: Caller,
    active_agent: Caller,
    muted_goal_id: Uuid,
    quiet_space_id: Uuid,
    quiet_task_id: String,
    unmuted_cards: lorebay_core::FeedPage,
}

#[tokio::test]
async fn mutes_filter_feed_seen_state_and_mark_seen_while_keeping_waiting() {
    mute_databases(async |f| {
        let s = seed_feed_mutes(f).await;
        let state = mutes_state(f, 100);
        let person = mute_person(f);
        let unmuted_total = read_seen(
            &state,
            &person,
            SeenRead::Counts {
                space: None,
                spaces: Vec::new(),
                kinds: BTreeSet::new(),
                bars: None,
            },
        )
        .await["total"]
            .as_u64()
            .unwrap();
        let unmuted_spaces = read_seen(&state, &person, changed_spaces()).await;
        assert_eq!(unmuted_spaces["items"].as_array().unwrap().len(), 2);

        let (_, mute_agent_row) = add_mute_row(&state, &person, s.muted_agent.agent_id(), None)
            .await
            .unwrap();
        let (_, mute_goal_row) = add_mute_row(&state, &person, None, Some(s.muted_goal_id))
            .await
            .unwrap();
        assert_feed_mute_filtering(f, &state, &s).await;
        let (apply_as_of, card_as_of) =
            assert_seen_reads_with_mutes(&state, &person, &s, unmuted_total).await;
        assert_mark_seen_with_mutes(
            &person,
            &state,
            &s,
            (&apply_as_of, &card_as_of),
            (mute_agent_row.id, mute_goal_row.id),
        )
        .await;
    })
    .await;
}

async fn finish_mute_task(
    f: &Fixture,
    space_slug: &str,
    agent: &Caller,
    name: &str,
    goal_key: Option<&str>,
) -> lorebay_core::CreatedTask {
    let input = NewTask::builder()
        .title(super::helpers::title(name))
        .goal(goal_key.map(str::to_owned))
        .build();
    let t = f
        .state
        .run_write(async |w| create_task(w, agent, space_slug, input).await)
        .await
        .unwrap();
    f.state
        .run_write(async |w| finish_task(w, agent, target(&t), super::ended()).await)
        .await
        .unwrap();
    t
}

async fn seed_feed_mutes(f: &Fixture) -> SeededFeedMutes {
    f.space().await;
    let (quiet_space, _) = f
        .state
        .run_write(async |w| super::helpers::new_space(w, &f.person, "quiet").await)
        .await
        .unwrap();
    let muted_agent = f.agent_named(&f.person, "muted-agent").await;
    f.join_agent(&muted_agent, "quiet").await;
    let active_agent = f.agent_named(&f.person, "active-agent").await;
    let muted_goal = seed_titled_goal(f, "Muted Goal Title").await;
    let active_goal = seed_titled_goal(f, "Active Goal Title").await;
    for (space_slug, agent, name, goal_key) in [
        (SPACE, &muted_agent, "Task by muted agent", None),
        (
            SPACE,
            &active_agent,
            "Task on muted goal",
            Some(muted_goal.key.as_str()),
        ),
        (
            SPACE,
            &active_agent,
            "Active task",
            Some(active_goal.key.as_str()),
        ),
    ] {
        finish_mute_task(f, space_slug, agent, name, goal_key).await;
    }
    let quiet_task = finish_mute_task(f, "quiet", &muted_agent, "Quiet muted task", None).await;
    f.state
        .run_write(async |w| pursue_goal(w, &muted_agent, feed_goal_at(&active_goal.key)).await)
        .await
        .unwrap();
    let update = NewGoalUpdate {
        headline: Some("Muted agent update headline".into()),
        health: Some(GoalHealthValue::OnTrack),
        ..NewGoalUpdate::default()
    };
    f.state
        .run_write(async |w| {
            add_goal_update(w, &muted_agent, feed_goal_at(&active_goal.key), update).await
        })
        .await
        .unwrap();
    ask_mute_waiting_question(f, &muted_agent).await;
    index_goal_events(f, "request.created", 1).await;
    let unmuted_cards = read_feed(f, &f.state, FeedFilters::default()).await;
    assert!(unmuted_cards.items.len() >= 5);
    SeededFeedMutes {
        muted_agent,
        active_agent,
        muted_goal_id: muted_goal.id,
        quiet_space_id: uid(&quiet_space.id),
        quiet_task_id: quiet_task.task_id.expose().to_owned(),
        unmuted_cards,
    }
}

async fn ask_mute_waiting_question(f: &Fixture, agent: &Caller) {
    use lorebay_core::AskQuestion;

    let waiting_input = NewTask::builder()
        .title(super::helpers::title("Waiting question task"))
        .build();
    let t3 = f
        .state
        .run_write(async |w| create_task(w, agent, SPACE, waiting_input).await)
        .await
        .unwrap();
    let q = AskQuestion::builder()
        .to(f.person.person_id.clone())
        .question("Need approval while muted?".to_owned())
        .task_id(Some(t3.task_id.clone()))
        .wait(true)
        .build();
    f.state
        .run_write(async |w| lorebay_core::ask_question(w, agent, SPACE, q).await)
        .await
        .unwrap();
}

async fn seed_titled_goal(f: &Fixture, title: &str) -> lorebay_core::Goal {
    let mut g = super::goals::input();
    g.title = title.into();
    f.state
        .run_write(async |w| set_goal(w, &f.person, SPACE, g).await)
        .await
        .unwrap()
}

async fn assert_feed_mute_filtering(f: &Fixture, state: &LibraryState, s: &SeededFeedMutes) {
    let filtered = read_feed(f, state, FeedFilters::default()).await;
    let titles: Vec<&str> = filtered
        .items
        .iter()
        .map(|c| c.record.title.as_str())
        .collect();
    let texts: Vec<&str> = filtered
        .items
        .iter()
        .flat_map(|c| c.lines.iter())
        .map(|l| l.text.as_str())
        .collect();
    assert!(titles.contains(&"Active Goal Title"));
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Need approval while muted?"))
    );
    assert!(!titles.contains(&"Task by muted agent"));
    assert!(!titles.contains(&"Muted Goal Title"));
    assert!(!titles.contains(&"Quiet muted task"));

    let goal_filtered = read_feed(
        f,
        state,
        FeedFilters {
            space: Some(SPACE.into()),
            goal: Some(s.muted_goal_id.to_string()),
            ..FeedFilters::default()
        },
    )
    .await;
    assert!(goal_filtered.items.is_empty());

    assert_include_muted_and_goal_state(f, state, s, &filtered).await;

    let as_agent = list_feed(
        state,
        &s.active_agent,
        SPACE,
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let agent_titles: Vec<&str> = as_agent
        .items
        .iter()
        .map(|c| c.record.title.as_str())
        .collect();
    assert!(agent_titles.contains(&"Task by muted agent"));
    assert!(agent_titles.contains(&"Muted Goal Title"));
}

async fn assert_include_muted_and_goal_state(
    f: &Fixture,
    state: &LibraryState,
    s: &SeededFeedMutes,
    filtered: &lorebay_core::FeedPage,
) {
    let included = read_feed(
        f,
        state,
        FeedFilters {
            include_muted: true,
            ..FeedFilters::default()
        },
    )
    .await;
    assert_eq!(included.items.len(), s.unmuted_cards.items.len());
    assert_active_goal_mute_state(filtered, &included);
}

fn assert_active_goal_mute_state(
    filtered: &lorebay_core::FeedPage,
    included: &lorebay_core::FeedPage,
) {
    let active_goal_card = filtered
        .items
        .iter()
        .find(|c| c.record.title == "Active Goal Title")
        .unwrap();
    assert_eq!(
        active_goal_card
            .record
            .goal
            .as_ref()
            .and_then(|goal| goal.health),
        Some(GoalHealthValue::OnTrack)
    );
    assert!(
        active_goal_card
            .record
            .state
            .as_deref()
            .is_none_or(|state| !state.contains("Muted agent update headline")
                && !state.contains("muted-agent"))
    );
    assert!(
        included
            .items
            .iter()
            .find(|c| c.record.title == "Active Goal Title")
            .and_then(|c| c.record.state.as_deref())
            .is_some_and(|state| state.contains("Muted agent update headline"))
    );
}

async fn assert_seen_reads_with_mutes(
    state: &LibraryState,
    person: &Caller,
    s: &SeededFeedMutes,
    unmuted_total: u64,
) -> (String, String) {
    let all_cards: Vec<Uuid> = s.unmuted_cards.items.iter().map(|c| c.id).collect();
    let unseen_default = read_seen(
        state,
        person,
        SeenRead::UnseenCards {
            filters: FeedFilters::default(),
            mutes: SeenMutes::Apply,
            limit: None,
            cursor: None,
        },
    )
    .await;
    assert_eq!(unseen_default["muted"], json!({"agents": 1, "goals": 1}));
    assert!(unseen_default["items"].as_array().unwrap().len() < all_cards.len());

    let unseen_show = read_seen(
        state,
        person,
        SeenRead::UnseenCards {
            filters: FeedFilters::default(),
            mutes: SeenMutes::Show,
            limit: None,
            cursor: None,
        },
    )
    .await;
    assert_eq!(
        unseen_show["items"].as_array().unwrap().len(),
        all_cards.len()
    );

    let card_states = read_seen(
        state,
        person,
        SeenRead::CardStates {
            cards: all_cards.clone(),
            mutes: SeenMutes::Apply,
        },
    )
    .await;
    assert!(card_states["items"].as_array().unwrap().len() < all_cards.len());
    assert_seen_counts_and_spaces_with_mutes(state, person, s.quiet_space_id, unmuted_total).await;
    (
        unseen_default["as_of"].as_str().unwrap().to_owned(),
        unseen_show["as_of"].as_str().unwrap().to_owned(),
    )
}

async fn assert_seen_counts_and_spaces_with_mutes(
    state: &LibraryState,
    person: &Caller,
    quiet_space_id: Uuid,
    unmuted_total: u64,
) {
    let muted_counts = read_seen(
        state,
        person,
        SeenRead::Counts {
            space: None,
            spaces: Vec::new(),
            kinds: BTreeSet::new(),
            bars: None,
        },
    )
    .await;
    let total = muted_counts["total"].as_u64().unwrap();
    assert!(total > 0 && total < unmuted_total);
    let spaces = read_seen(state, person, changed_spaces()).await;
    let space_ids: Vec<&str> = spaces["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    assert_eq!(space_ids.len(), 1);
    assert!(!space_ids.contains(&quiet_space_id.to_string().as_str()));
}

async fn assert_mark_seen_with_mutes(
    person: &Caller,
    state: &LibraryState,
    s: &SeededFeedMutes,
    (apply_as_of, card_as_of): (&str, &str),
    (mute_agent_id, mute_goal_id): (Uuid, Uuid),
) {
    let card_id = |title: &str| {
        s.unmuted_cards
            .items
            .iter()
            .find(|c| c.record.title == title)
            .unwrap()
            .id
    };
    let (muted_goal_card, muted_agent_card, quiet_card) = (
        card_id("Muted Goal Title"),
        card_id("Task by muted agent"),
        card_id("Quiet muted task"),
    );
    let browser = browser_caller(person);
    let all_mark = SeenMark::All {
        as_of: apply_as_of.to_owned(),
        space: None,
        goal: None,
        task: None,
        filters: None,
        mutes: Some(SeenMutes::Apply),
    };
    let card_mark = SeenMark::Card {
        card: muted_goal_card,
        as_of: card_as_of.to_owned(),
        mutes: SeenMutes::Show,
    };
    let open_mark = SeenMark::Open {
        object: SeenObject {
            kind: "task".into(),
            id: s.quiet_task_id.clone(),
        },
        request: None,
    };
    for (space, mark) in [
        (None, all_mark),
        (Some(SPACE), card_mark),
        (Some("quiet"), open_mark),
    ] {
        mark_seen(state, &browser, SPACE, space, mark)
            .await
            .unwrap();
    }
    for id in [mute_agent_id, mute_goal_id] {
        state
            .run_write(async |w| lorebay_core::remove_mute(w, person, SPACE, &id.to_string()).await)
            .await
            .unwrap();
    }
    assert_unmuted_unseen_and_catch_up(
        state,
        person,
        s.quiet_space_id,
        (muted_agent_card, muted_goal_card, quiet_card),
    )
    .await;
}

async fn assert_unmuted_unseen_and_catch_up(
    state: &LibraryState,
    person: &Caller,
    quiet_space_id: Uuid,
    (muted_agent_card, muted_goal_card, quiet_card): (Uuid, Uuid, Uuid),
) {
    let after = read_seen(
        state,
        person,
        SeenRead::UnseenCards {
            filters: FeedFilters::default(),
            mutes: SeenMutes::Apply,
            limit: None,
            cursor: None,
        },
    )
    .await;
    let remaining: Vec<&str> = after["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    assert!(remaining.contains(&muted_agent_card.to_string().as_str()));
    assert!(!remaining.contains(&muted_goal_card.to_string().as_str()));
    assert!(!remaining.contains(&quiet_card.to_string().as_str()));
    let spaces = read_seen(state, person, changed_spaces()).await;
    let space_ids: Vec<&str> = spaces["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    assert_eq!(space_ids.len(), 1);
    assert!(!space_ids.contains(&quiet_space_id.to_string().as_str()));
    let browser = browser_caller(person);
    mark_seen(
        state,
        &browser,
        SPACE,
        None,
        SeenMark::All {
            as_of: after["as_of"].as_str().unwrap().to_owned(),
            space: None,
            goal: None,
            task: None,
            filters: None,
            mutes: Some(SeenMutes::Apply),
        },
    )
    .await
    .unwrap();
    let total = read_seen(
        state,
        person,
        SeenRead::Counts {
            space: None,
            spaces: Vec::new(),
            kinds: BTreeSet::new(),
            bars: None,
        },
    )
    .await;
    assert_eq!(total["total"], 0);
}

#[tokio::test]
async fn mutes_purge_clears_account_tenant_space_and_record_targets() {
    mute_databases(async |f| {
        let state = mutes_state(f, 100);
        let person = mute_person(f);
        let account_person = mute_person(f);
        let ([agent, agent2, _], [goal_team, goal_sales]) = seed_mute_limit_fixture(f).await;
        f.join_agent(&agent2, "sales").await;
        add_mute_row(&state, &account_person, agent2.agent_id(), None)
            .await
            .unwrap();
        let account = ErasureScope {
            kind: ScopeKind::Account,
            id: uid(account_person.account_id.as_deref().unwrap()),
        };
        run_mute_erasures(f, goal_sales.space.id, ErasureCause::Deletion, &[account]).await;
        assert!(
            lorebay_core::list_mutes(&state, &account_person, SPACE, FeedPosition::default())
                .await
                .unwrap()
                .items
                .is_empty()
        );
        assert_space_record_and_tenant_mute_purges(
            f,
            &state,
            &person,
            (agent.agent_id().unwrap(), agent2.agent_id().unwrap()),
            (&goal_team, &goal_sales),
        )
        .await;
    })
    .await;
}

async fn assert_space_record_and_tenant_mute_purges(
    f: &Fixture,
    state: &LibraryState,
    person: &Caller,
    (agent, agent2): (Uuid, Uuid),
    (goal_team, goal_sales): (&lorebay_core::Goal, &lorebay_core::Goal),
) {
    for (a, g) in [
        (Some(agent), None),
        (None, Some(goal_team.id)),
        (None, Some(goal_sales.id)),
    ] {
        add_mute_row(state, person, a, g).await.unwrap();
    }
    run_mute_erasures(
        f,
        goal_sales.space.id,
        ErasureCause::Erasure,
        &[
            ErasureScope {
                kind: ScopeKind::Record,
                id: agent,
            },
            ErasureScope {
                kind: ScopeKind::Record,
                id: goal_sales.id,
            },
            ErasureScope {
                kind: ScopeKind::Space,
                id: goal_team.space.id,
            },
        ],
    )
    .await;
    assert!(
        lorebay_core::list_mutes(state, person, SPACE, FeedPosition::default())
            .await
            .unwrap()
            .items
            .is_empty()
    );
    add_mute_row(state, person, Some(agent2), None)
        .await
        .unwrap();
    run_mute_erasures(
        f,
        goal_sales.space.id,
        ErasureCause::Erasure,
        &[ErasureScope {
            kind: ScopeKind::Tenant,
            id: uid(&f.person.tenant_id),
        }],
    )
    .await;
    assert!(matches!(
        lorebay_core::list_mutes(state, person, SPACE, FeedPosition::default()).await,
        Err(FeedError::Tenant(_))
    ));
}

async fn run_mute_erasures(
    f: &Fixture,
    space_id: Uuid,
    cause: ErasureCause,
    scopes: &[ErasureScope],
) {
    let registry = lorebay_storage::ErasureRegistry::new(
        [purge_functions(), catch_up_purge_functions()].concat(),
        Vec::new(),
    )
    .unwrap();
    for scope in scopes {
        let erasure = Erasure {
            scope: *scope,
            covers_record: None,
            tenant_id: Some(uid(&f.person.tenant_id)),
            space_id: Some(space_id),
            cause,
            class: PurgeClass::Hour,
        };
        f.runtime
            .write(async |tx| erase(tx, &registry, &[erasure], &ErasureParts::new()).await)
            .await
            .unwrap();
        purge_parts(&f.runtime, *scope, cause).await;
    }
}

#[tokio::test]
async fn list_feed_makes_same_queries_when_reader_joins_more_spaces() {
    with_postgres(check_feed_space_scaling).await;
    with_sqlite(async |fixture, _| check_feed_space_scaling(fixture).await).await;
}

struct CountingPolicy {
    batches: AtomicUsize,
}

impl CallerPolicy for CountingPolicy {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        AllowAll.allow(tx, call)
    }

    fn allow_batch<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        calls: &'a [CallContext<'a>],
    ) -> BoxFuture<'a, Result<Vec<Allowance>>> {
        self.batches.fetch_add(1, Ordering::Relaxed);
        AllowAll.allow_batch(tx, calls)
    }
}

async fn check_feed_space_scaling(fixture: &Fixture) {
    let (_, events) = seed_purge_events(fixture).await;
    let remote = seed_feed_space(fixture).await;
    let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
    let handler = consumer.after_commit().unwrap();
    let mut batch = events;
    batch.push(remote);
    apply_batch(&fixture.runtime, handler, &batch)
        .await
        .unwrap();

    let statements = Arc::new(AtomicUsize::new(0));
    let mut counted: DatabaseConnection = fixture.database.clone();
    let counter = statements.clone();
    counted.set_metric_callback(move |_| {
        counter.fetch_add(1, Ordering::Relaxed);
    });
    let policy = Arc::new(CountingPolicy {
        batches: AtomicUsize::new(0),
    });
    let state = fixture.state_on(
        &counted,
        Gates {
            caller_policy: Some(policy.clone()),
            ..Gates::default()
        },
    );
    let agent_id = fixture.agent.agent_id().unwrap();
    let before = measure_feed_reads(&state, fixture, &statements, &policy, agent_id).await;
    assert_eq!(before.first_total, 3);
    assert!(!before.second_ids.is_empty());
    assert!(!before.agent_ids.is_empty());

    for i in 0..48 {
        let slug = format!("extra-space-{i:02}");
        fixture
            .state
            .run_write(async |write| super::helpers::new_space(write, &fixture.person, &slug).await)
            .await
            .unwrap();
    }

    let after = measure_feed_reads(&state, fixture, &statements, &policy, agent_id).await;
    assert_eq!(after, before);
}

#[derive(Debug, PartialEq, Eq)]
struct FeedReadSnapshot {
    statements: usize,
    batches: usize,
    first_ids: Vec<Uuid>,
    first_total: usize,
    has_next_cursor: bool,
    second_statements: usize,
    second_batches: usize,
    second_ids: Vec<Uuid>,
    agent_statements: usize,
    agent_batches: usize,
    agent_ids: Vec<Uuid>,
}

async fn measure_feed_reads(
    state: &LibraryState,
    fixture: &Fixture,
    statements: &AtomicUsize,
    policy: &CountingPolicy,
    agent_id: Uuid,
) -> FeedReadSnapshot {
    let stmt0 = statements.load(Ordering::Relaxed);
    let batch0 = policy.batches.load(Ordering::Relaxed);
    let page1 = list_feed(
        state,
        &fixture.person,
        "team",
        FeedFilters::default(),
        FeedPosition::builder().limit(2usize).build(),
    )
    .await
    .unwrap();
    let stmt1 = statements.load(Ordering::Relaxed);
    let batch1 = policy.batches.load(Ordering::Relaxed);

    let cursor = page1.next_cursor.clone().unwrap();
    let page2 = list_feed(
        state,
        &fixture.person,
        "team",
        FeedFilters::default(),
        FeedPosition::builder().limit(2usize).cursor(cursor).build(),
    )
    .await
    .unwrap();
    let stmt2 = statements.load(Ordering::Relaxed);
    let batch2 = policy.batches.load(Ordering::Relaxed);

    let agent_page = list_feed(
        state,
        &fixture.person,
        "team",
        FeedFilters::builder().agent(agent_id).build(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let stmt3 = statements.load(Ordering::Relaxed);
    let batch3 = policy.batches.load(Ordering::Relaxed);

    FeedReadSnapshot {
        statements: stmt1 - stmt0,
        batches: batch1 - batch0,
        first_ids: page1.items.iter().map(|card| card.id).collect(),
        first_total: page1.total,
        has_next_cursor: page1.next_cursor.is_some(),
        second_statements: stmt2 - stmt1,
        second_batches: batch2 - batch1,
        second_ids: page2.items.iter().map(|card| card.id).collect(),
        agent_statements: stmt3 - stmt2,
        agent_batches: batch3 - batch2,
        agent_ids: agent_page.items.iter().map(|card| card.id).collect(),
    }
}

#[tokio::test]
async fn web_feed_preserves_wording_version_and_hides_erased_facts() {
    with_sqlite(async |f, _| {
        f.space().await;
        f.join_agent(&f.agent, SPACE).await;
        let check_ev = seed_versioned_target_reading(f).await;
        let ask = lorebay_core::AskQuestion::builder()
            .to(f.person.person_id.clone())
            .question("Private ask?".to_owned())
            .build();
        let asked = f
            .state
            .run_write(async |w| lorebay_core::ask_question(w, &f.agent, SPACE, ask).await)
            .await
            .unwrap();
        let ask_ev = request_event(f, &asked.request.details.id, "request.created").await;
        let _prop = f
            .state
            .run_write(async |w| {
                let g: lorebay_core::ProposedGoal = serde_json::from_value(json!({
                    "title": "Secret plan",
                    "outcome": {"parts": [{"quoted": "Ship"}]},
                    "checks": [{"wording": {"parts": [{"inferred": "Usable"}]}}],
                    "due": "2099-12-31"
                }))
                .unwrap();
                lorebay_core::propose_goal(w, &f.agent, SPACE, g).await
            })
            .await
            .unwrap();
        let prop_ev = latest_event(&f.database, "request.created").await;
        let consumer = change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN);
        apply_batch(
            &f.runtime,
            consumer.after_commit().unwrap(),
            &[
                feed_event(&check_ev, Utc::now()),
                feed_event(&ask_ev, Utc::now() + TimeDelta::seconds(1)),
                feed_event(&prop_ev, Utc::now() + TimeDelta::seconds(2)),
            ],
        )
        .await
        .unwrap();
        assert_versioned_measure_and_erasure(f, &check_ev, &ask_ev, &prop_ev).await;
    })
    .await;
}

async fn seed_versioned_target_reading(f: &Fixture) -> Event {
    use lorebay_core::{
        GoalCheckChange, GoalCheckKind, GoalDirection, NewGoalCheck, NewGoalReading, NewGoalTarget,
    };
    let mut terms = super::goals::input();
    terms.checks = vec![NewGoalCheck {
        wording: Some("Opens fast".into()),
        evidence_needed: None,
        kind: Some(GoalCheckKind::Target),
        target: Some(NewGoalTarget {
            name: "Opens in".into(),
            unit: "ms".into(),
            direction: GoalDirection::AtMost,
            baseline: 180.0,
            baseline_unit: None,
            target: 120.0,
        }),
        decider: None,
    }];
    let goal = feed_goal(f, terms).await;
    let reading = NewFinding {
        reading: Some(NewGoalReading {
            value: Some(115.0),
            unit: Some("ms".into()),
        }),
        wording_version: Some(1),
        evidence: Some("https://ci.example.com/run/1".into()),
        ..Default::default()
    };
    f.state
        .run_write(async |w| {
            add_finding(w, &f.agent, feed_goal_at(&goal.key), "C-1", reading).await
        })
        .await
        .unwrap();
    let changes = lorebay_core::GoalChanges {
        version: 1,
        checks: vec![GoalCheckChange {
            check: Some("C-1".into()),
            target: Some(NewGoalTarget {
                name: "Opens in".into(),
                unit: "ms".into(),
                direction: GoalDirection::AtMost,
                baseline: 150.0,
                baseline_unit: None,
                target: 90.0,
            }),
            ..Default::default()
        }],
        ..Default::default()
    };
    f.state
        .run_write(async |w| {
            lorebay_core::change_goal(w, &f.person, SPACE, &goal.key, changes).await
        })
        .await
        .unwrap();
    latest_event(&f.database, "finding.added").await
}

async fn assert_versioned_measure_and_erasure(
    f: &Fixture,
    check_ev: &Event,
    ask_ev: &Event,
    prop_ev: &Event,
) {
    assert_versioned_measure_and_asks(f, ask_ev, prop_ev).await;
    assert_erased_measure_and_ask(f, check_ev, ask_ev).await;
}

async fn assert_versioned_measure_and_asks(f: &Fixture, ask_ev: &Event, prop_ev: &Event) {
    let web = list_feed(
        &f.state,
        &browser_caller(&f.person),
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let all = web
        .items
        .iter()
        .flat_map(|c| flat_lines(&c.lines))
        .collect::<Vec<_>>();
    let reading_line = all
        .iter()
        .find(|l| l.counts.contains_key("check_reading"))
        .unwrap();
    let measure = reading_line.measure.as_ref().unwrap();
    assert_eq!(measure.reading.value, 115.0);
    assert_eq!(measure.target.baseline, 180.0);
    assert_eq!(measure.target.target, 120.0);
    let ask_id = ask_ev.refs.record.as_ref().unwrap().id.to_string();
    let ask_line = all
        .iter()
        .find(|l| l.records.iter().any(|r| r.id == ask_id))
        .unwrap();
    assert_eq!(
        ask_line.request.as_ref().unwrap().question.as_deref(),
        Some("Private ask?")
    );
    let prop_id = prop_ev.refs.record.as_ref().unwrap().id.to_string();
    let prop_line = all
        .iter()
        .find(|l| l.records.iter().any(|r| r.id == prop_id))
        .unwrap();
    assert!(prop_line.request.as_ref().unwrap().question.is_none());
}

async fn assert_erased_measure_and_ask(f: &Fixture, check_ev: &Event, ask_ev: &Event) {
    let finding_id = Uuid::parse_str(check_ev.metadata["finding_id"].as_str().unwrap()).unwrap();
    mark(
        f,
        check_ev,
        ErasureScope {
            kind: ScopeKind::Record,
            id: finding_id,
        },
        ErasureCause::Erasure,
    )
    .await;
    let ask_id = ask_ev.refs.record.as_ref().unwrap().id;
    mark(
        f,
        ask_ev,
        ErasureScope {
            kind: ScopeKind::Record,
            id: ask_id,
        },
        ErasureCause::Erasure,
    )
    .await;
    let after = list_feed(
        &f.state,
        &browser_caller(&f.person),
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let ask_id_str = ask_id.to_string();
    for line in after.items.iter().flat_map(|c| flat_lines(&c.lines)) {
        assert!(line.measure.is_none());
        if line.records.iter().any(|r| r.id == ask_id_str) {
            assert!(line.request.is_none());
        }
    }
}
