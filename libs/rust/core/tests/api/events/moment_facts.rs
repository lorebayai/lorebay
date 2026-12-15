use std::collections::{BTreeMap, HashMap};
use std::env;
use std::io::Error as IoError;
use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_core::{
    Event, EventError, EventLog, EventWake, FactName, FactsReader, Position, RecordRef, Refs,
    hold_moment_facts, keep_moment_facts, moment_fact_purge_functions, moment_facts, read_events,
};
use lorebay_database::Database;
use lorebay_storage::{
    Config as StorageConfig, Erasure, ErasureCause, ErasureParts, ErasureRegistry, KeyRange,
    PurgeClass, PurgeFunction, PurgeRequest, PurgeStep, Root, Scope, ScopeKind, StorageError,
    default_blob_store, erase, jobs, purge_functions,
};
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr};
use serde_json::Value;
use tokio::sync::{Notify, mpsc};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::super::agent_file_stores::support::Directory;
use super::super::helpers::{Gate, Pause, next_pid, wait_for_lock};
use super::harness::{
    EventsDatabase, FixedClock, KIND, Recorder, WAIT, append, event, eventually, on_both_backends,
    register, run_job, start_at, start_retention_at, wait_effects,
};

mod races;

type Names = BTreeMap<Uuid, String>;

const TENANT: Uuid = Uuid::from_u128(1);

#[tokio::test(flavor = "multi_thread")]
async fn moment_facts_answers_recipients_and_audit_readers() {
    on_both_backends(async |db| {
        let person = Uuid::from_u128(10);
        let account = Uuid::from_u128(100);
        let mut removed = event("member.removed", Utc::now());
        removed.recipients = vec![person];
        let removed_names = named(&[(Uuid::from_u128(7), "Annual plans"), (person, "Sam")]);
        keep_and_append(db, &removed, &record_names(&removed, &removed_names)).await;
        let mut changed = event("account.email_changed", Utc::now());
        (changed.tenant_id, changed.account_id) = (None, Some(account));
        let changed_names = named(&[(account, "Sam")]);
        keep_and_append(db, &changed, &record_names(&changed, &changed_names)).await;

        let recipient = FactsReader::Recipient {
            account_id: account,
            person_ids: vec![person],
        };
        let other_recipient = FactsReader::Recipient {
            account_id: Uuid::from_u128(200),
            person_ids: vec![Uuid::from_u128(20)],
        };
        let other_audit = FactsReader::Audit {
            tenant_id: Uuid::from_u128(2),
        };
        let ids = [removed.id, changed.id];
        let tenant_moment = HashMap::from([(removed.id, removed_names.clone())]);
        assert_eq!(
            read(db, &recipient, &ids).await,
            HashMap::from([(removed.id, removed_names), (changed.id, changed_names)]),
            "a recipient reads the names of its tenant moment and of its account's own moment"
        );
        assert!(
            read(db, &other_recipient, &ids).await.is_empty(),
            "a person of another account who is not a recipient reads no names"
        );
        assert_eq!(
            read(db, &tenant_audit(), &ids).await,
            tenant_moment,
            "an audit reader of the tenant reads the tenant moment's names and no account's"
        );
        assert!(
            read(db, &other_audit, &ids).await.is_empty(),
            "an audit reader of another tenant reads no names"
        );
        assert!(
            read(db, &tenant_audit(), &[]).await.is_empty(),
            "no requested moments answer an empty map"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn event_retention_keeps_facts_when_held() {
    on_both_backends(async |db| {
        let now = Utc::now();
        let aged = now - TimeDelta::days(91);
        let consumer = Arc::new(Recorder::new("facts_retention", 935));
        register(db, consumer.clone()).await;
        let [released, held, recent, newest] = [aged, aged, now, now].map(|at| event(KIND, at));
        for moment in [&released, &held, &recent] {
            keep_and_append(db, moment, &record_names(moment, &annual_plans())).await;
        }
        hold(db, &[held.id, recent.id], now + TimeDelta::days(1)).await;
        let runner = start_at(db, consumer, now).await;
        let first_batch = wait_effects(db, "facts_retention", 3).await;
        // Retention keeps the event at the consumer's position, so `recent` needs a later one, and
        // the consumer saves the first batch's published position before it applies that one.
        let log = EventLog::new(Vec::new(), EventWake::default());
        append(&db.database, &log, from_ref(&newest)).await.unwrap();
        let applied = first_batch && wait_effects(db, "facts_retention", 4).await;
        runner.stop().await;
        assert!(applied, "the consumer's position moves past every appended event");

        let ids = [released.id, held.id, recent.id];
        let first = sweep_until(db, now, async || {
            event_ids(db)
                .await
                .is_ok_and(|stored| stored == [recent.id, newest.id])
                && kept(db, &ids).await == sorted_ids(&[held.id, recent.id])
        })
        .await;
        assert!(
            first,
            "retention releases unheld facts with their event and keeps held ones"
        );

        let second = sweep_until(db, now + TimeDelta::days(2), async || {
            kept(db, &ids).await == [recent.id]
        })
        .await;
        assert!(
            second,
            "a hold's end releases facts whose event is gone, and an event inside 90 days keeps its facts whatever the hold"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moment_facts_filters_erased_and_removed_scopes_with_ancestors() {
    on_both_backends(async |db| {
        let [space_a, space_b, task_a, file_a, person] = [(); 5].map(|()| Uuid::now_v7());
        let now = Utc::now();
        let aged = now - TimeDelta::days(91);
        let (mut ev_a, mut ev_b) = (event(KIND, aged), event(KIND, aged));
        ev_a.refs = Refs::builder()
            .space_id(Some(space_a))
            .record(Some(RecordRef::builder().kind("file").id(file_a).build()))
            .build();
        ev_a.refs.outermost = Some(RecordRef::builder().kind("task").id(task_a).build());
        ev_b.refs = Refs::builder().space_id(Some(space_b)).build();
        let space = Scope { kind: ScopeKind::Space, id: space_a };
        let task = Scope { kind: ScopeKind::Record, id: task_a };
        let [task_b, file_b, knowledge] = [(); 3].map(|()| Uuid::now_v7());
        let sibling = Scope { kind: ScopeKind::Record, id: task_b };
        let names = [
            (space_a, "Secret Space", vec![space]),
            (task_a, "Removed Task", vec![space, task]),
            (file_a, "Hidden File", vec![space, task, Scope { kind: ScopeKind::File, id: file_a }]),
            (task_b, "Sibling", vec![space, sibling]),
            (file_b, "Sibling File", vec![space, sibling, Scope { kind: ScopeKind::File, id: file_b }]),
            (knowledge, "Secret Knowledge", vec![space, Scope { kind: ScopeKind::Record, id: knowledge }]),
            (person, "Bob", vec![Scope { kind: ScopeKind::Record, id: person }]),
        ].into_iter().map(|(id, name, scopes)| (id, FactName { name: name.into(), scopes })).collect();
        keep_and_append(db, &ev_a, &names).await;
        keep_and_append(db, &ev_b, &BTreeMap::from([(space_b, FactName { name: "Deleted Space".into(), scopes: vec![Scope { kind: ScopeKind::Space, id: space_b }] })])).await;

        hold(db, &[ev_a.id, ev_b.id], now + TimeDelta::days(1)).await;
        assert!(sweep_until(db, now, async || event_ids(db).await.unwrap().is_empty()).await);
        let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
        let removals = [
            erasure(ScopeKind::Record, task_a, Some(space_a), ErasureCause::Removal),
            erasure(ScopeKind::Record, knowledge, Some(space_a), ErasureCause::Erasure),
            erasure(ScopeKind::Space, space_b, None, ErasureCause::Deletion),
        ];
        apply_erasures(db, &registry, &removals).await;

        let after_record_and_deletion = read(db, &tenant_audit(), &[ev_a.id, ev_b.id]).await;
        assert_eq!(
            after_record_and_deletion.get(&ev_a.id),
            Some(&named(&[(space_a, "Secret Space"), (task_b, "Sibling"), (file_b, "Sibling File"), (person, "Bob")])),
            "erasure and removal suppress their covered file and record keys while leaving surviving keys"
        );
        assert_eq!(
            after_record_and_deletion.get(&ev_b.id),
            Some(&named(&[(space_b, "Deleted Space")])),
            "deletion leaves retained history untouched"
        );

        let space_erasure = [erasure(ScopeKind::Space, space_a, None, ErasureCause::Erasure)];
        apply_erasures(db, &registry, &space_erasure).await;
        assert_eq!(read(db, &tenant_audit(), &[ev_a.id]).await.get(&ev_a.id), Some(&named(&[(person, "Bob")])));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moment_fact_purge_removes_covered_names_splits_resumes_and_isolates_tenants() {
    on_both_backends(async |db| {
        let mut facts = PurgeFacts::new();
        seed_purge_facts(db, &mut facts).await;
        let functions = moment_fact_purge_functions();
        assert!(
            functions
                .iter()
                .all(|f| f.cause() != ErasureCause::Deletion)
        );
        let record = functions
            .iter()
            .find(|f| f.scope_kind() == ScopeKind::Record && f.cause() == ErasureCause::Removal)
            .unwrap();
        assert_fact_splits(db, &facts, &**record).await;
        let mut steps = 0;
        for (scope, cause) in [
            (facts.task, ErasureCause::Removal),
            (facts.direct, ErasureCause::Removal),
            (facts.knowledge, ErasureCause::Erasure),
        ] {
            let function = functions
                .iter()
                .find(|f| f.scope_kind() == scope.kind && f.cause() == cause)
                .unwrap();
            let boundary = (scope == facts.task).then_some(facts.ids[199]);
            steps += purge_fact_scope(db, &**function, scope, boundary).await;
        }
        assert!(
            steps > 3,
            "the large record removal resumes across bounded steps"
        );
        assert_eq!(
            read(db, &tenant_audit(), &facts.ids).await,
            HashMap::from([(facts.event.id, facts.survivors.clone())])
        );
        let other_reader = FactsReader::Audit {
            tenant_id: facts.other.tenant_id.unwrap(),
        };
        assert_eq!(
            read(db, &other_reader, &[facts.other.id]).await[&facts.other.id],
            named(&[(facts.other.refs.record.as_ref().unwrap().id, "Other Tenant")])
        );
        run_fact_purge_job(db, &facts, functions).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moment_fact_purge_serializes_concurrent_purges_on_postgres() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("sqlite") {
        return;
    }
    on_both_backends(async |db| {
        let [a, b, survivor] = [(); 3].map(|()| Uuid::now_v7());
        let ev = event(KIND, Utc::now());
        let names = record_names(&ev, &named(&[(a, "A"), (b, "B"), (survivor, "Survivor")]));
        keep_and_append(db, &ev, &names).await;
        let second_db = db.connect().await.unwrap();
        let held = Pause::default();
        let function = moment_fact_purge_functions()
            .into_iter()
            .find(|f| f.scope_kind() == ScopeKind::Record && f.cause() == ErasureCause::Removal)
            .unwrap();
        let first = tokio::spawn(hold_fact_purge(
            db.database.clone(),
            function.clone(),
            Scope {
                kind: ScopeKind::Record,
                id: a,
            },
            held.gate(),
        ));
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = tokio::spawn(waiting_fact_purge(
            second_db,
            function,
            Scope {
                kind: ScopeKind::Record,
                id: b,
            },
            report_pid,
        ));
        wait_for_lock(db.database.connection(), next_pid(&mut pid).await).await;
        held.release();
        first.await.unwrap();
        second.await.unwrap();
        assert_eq!(
            read(db, &tenant_audit(), &[ev.id]).await[&ev.id],
            named(&[(survivor, "Survivor")])
        );
    })
    .await;
}

struct PurgeFacts {
    space: Scope,
    task: Scope,
    direct: Scope,
    knowledge: Scope,
    names: BTreeMap<Uuid, FactName>,
    survivors: Names,
    ids: Vec<Uuid>,
    event: Event,
    other: Event,
}

impl PurgeFacts {
    fn new() -> Self {
        let [space, task, direct, knowledge] = [
            ScopeKind::Space,
            ScopeKind::Record,
            ScopeKind::File,
            ScopeKind::Record,
        ]
        .map(|kind| Scope {
            kind,
            id: Uuid::now_v7(),
        });
        let (names, survivors) = purge_fixture_names(space, task, direct, knowledge);
        let aged = Utc::now() - TimeDelta::days(91);
        let mut other = event(KIND, aged);
        other.tenant_id = Some(Uuid::now_v7());
        other.refs.record = Some(RecordRef::builder().kind("task").id(Uuid::now_v7()).build());
        Self {
            space,
            task,
            direct,
            knowledge,
            names,
            survivors,
            ids: Vec::new(),
            event: event(KIND, aged),
            other,
        }
    }
}

fn purge_fixture_names(
    space: Scope,
    task: Scope,
    direct: Scope,
    knowledge: Scope,
) -> (BTreeMap<Uuid, FactName>, Names) {
    let [outer, file, sibling, sibling_file] = [
        ScopeKind::Record,
        ScopeKind::File,
        ScopeKind::Record,
        ScopeKind::File,
    ]
    .map(|kind| Scope {
        kind,
        id: Uuid::now_v7(),
    });
    let names = [
        (task.id, "Task", vec![space, outer, task]),
        (file.id, "Attached File", vec![space, outer, task, file]),
        (sibling.id, "Sibling", vec![space, sibling]),
        (
            sibling_file.id,
            "Sibling File",
            vec![space, sibling, sibling_file],
        ),
        (knowledge.id, "Knowledge", vec![space, knowledge]),
        (direct.id, "Direct File", vec![space, direct]),
    ]
    .into_iter()
    .map(|(id, name, scopes)| {
        (
            id,
            FactName {
                name: name.into(),
                scopes,
            },
        )
    })
    .collect();
    (
        names,
        named(&[(sibling.id, "Sibling"), (sibling_file.id, "Sibling File")]),
    )
}

async fn seed_purge_facts(db: &EventsDatabase, facts: &mut PurgeFacts) {
    let now = Utc::now();
    let names = facts
        .names
        .iter()
        .filter(|(_, name)| name.scopes.contains(&facts.task))
        .map(|(id, name)| (*id, name.clone()))
        .collect();
    for _ in 0..260 {
        let ev = event(KIND, now - TimeDelta::days(91));
        keep_and_append(db, &ev, &names).await;
        facts.ids.push(ev.id);
    }
    // The mixed fact follows the batch in UUID order, so its cursor is beyond that batch.
    facts.event.id = Uuid::now_v7();
    keep_and_append(db, &facts.event, &facts.names).await;
    facts.ids.push(facts.event.id);
    let other_id = facts.other.refs.record.as_ref().unwrap().id;
    let other_names = record_names(&facts.other, &named(&[(other_id, "Other Tenant")]));
    keep_and_append(db, &facts.other, &other_names).await;
    hold(
        db,
        &[facts.ids.clone(), vec![facts.other.id]].concat(),
        now + TimeDelta::days(1),
    )
    .await;
    assert!(sweep_until(db, now, async || event_ids(db).await.unwrap().is_empty()).await);
    let before = read(db, &tenant_audit(), &facts.ids).await;
    assert_eq!(before.len(), facts.ids.len());
    assert_eq!(
        before[&facts.event.id],
        facts
            .names
            .iter()
            .map(|(id, name)| (*id, name.name.clone()))
            .collect()
    );
}

async fn assert_fact_splits(db: &EventsDatabase, facts: &PurgeFacts, function: &dyn PurgeFunction) {
    let first = db
        .database
        .write(async |tx| function.split(tx, &facts.task, None, 100).await)
        .await
        .unwrap();
    let second = db
        .database
        .write(async |tx| {
            function
                .split(tx, &facts.task, first[0].to.as_deref(), 100)
                .await
        })
        .await
        .unwrap();
    assert_eq!(first[0].from, None);
    assert_eq!(second[0].from, first[0].to);
    assert!(second[0].to > first[0].to);
    assert_eq!(first[0].to, Some(facts.ids[99].to_string()));
    assert_eq!(second[0].to, Some(facts.ids[199].to_string()));
    db.database
        .write(async |tx| {
            let request = PurgeRequest {
                scope: &facts.task,
                from: Some("corrupt"),
                to: None,
                class: PurgeClass::Hour,
            };
            assert!(matches!(
                function.purge(tx, &request).await,
                Err(StorageError::Corrupt)
            ));
            Ok::<_, StorageError>(())
        })
        .await
        .unwrap();
}

async fn purge_fact_scope(
    db: &EventsDatabase,
    function: &dyn PurgeFunction,
    scope: Scope,
    boundary: Option<Uuid>,
) -> usize {
    let (mut steps, mut from) = (0, None);
    loop {
        let request = PurgeRequest {
            scope: &scope,
            from: from.as_deref(),
            to: None,
            class: PurgeClass::Hour,
        };
        let step = db
            .database
            .write(async |tx| function.purge(tx, &request).await)
            .await
            .unwrap();
        steps += 1;
        if from.is_none()
            && let Some(boundary) = boundary
        {
            assert_eq!(
                step.last_key,
                Some(boundary.to_string()),
                "scope children count against the 1,000-row mutation budget"
            );
        }
        if let Some(key) = &step.last_key {
            assert!(from.as_ref().is_none_or(|old| key > old));
        }
        if step.done {
            return steps;
        }
        from = Some(step.last_key.unwrap());
    }
}

async fn keep_job_facts(db: &EventsDatabase, facts: &PurgeFacts) -> (Uuid, Uuid) {
    let now = Utc::now();
    let job_event = event(KIND, now - TimeDelta::days(91));
    keep_and_append(db, &job_event, &facts.names).await;
    hold(db, &[job_event.id], now + TimeDelta::days(1)).await;
    assert!(sweep_until(db, now, async || event_ids(db).await.unwrap().is_empty()).await);
    let deleted = event(KIND, now);
    let name = FactName {
        name: "Deleted Space".into(),
        scopes: vec![facts.space],
    };
    keep_and_append(db, &deleted, &BTreeMap::from([(facts.space.id, name)])).await;
    (job_event.id, deleted.id)
}

fn sentinel_registry(
    functions: Vec<Arc<dyn PurgeFunction>>,
    completed: Arc<BTreeMap<Uuid, Notify>>,
) -> ErasureRegistry {
    let sentinels = [ScopeKind::Record, ScopeKind::File]
        .into_iter()
        .flat_map(|kind| {
            let completed = completed.clone();
            [ErasureCause::Removal, ErasureCause::Erasure]
                .into_iter()
                .map(move |cause| {
                    Arc::new(Sentinel {
                        kind,
                        cause,
                        completed: completed.clone(),
                    }) as Arc<dyn PurgeFunction>
                })
        })
        .collect();
    ErasureRegistry::new(
        [purge_functions(), functions, sentinels].concat(),
        Vec::new(),
    )
    .unwrap()
}

async fn run_fact_purge_job(
    db: &EventsDatabase,
    facts: &PurgeFacts,
    functions: Vec<Arc<dyn PurgeFunction>>,
) {
    let (job_event, deleted) = keep_job_facts(db, facts).await;
    let completed: Arc<BTreeMap<_, _>> = Arc::new(
        [facts.task.id, facts.direct.id, facts.knowledge.id]
            .into_iter()
            .map(|id| (id, Notify::new()))
            .collect(),
    );
    let registry = sentinel_registry(functions, completed.clone());
    let erasures = [
        (facts.task, ErasureCause::Removal),
        (facts.direct, ErasureCause::Removal),
        (facts.knowledge, ErasureCause::Erasure),
        (facts.space, ErasureCause::Deletion),
    ]
    .map(|(scope, cause)| {
        erasure(
            scope.kind,
            scope.id,
            (scope.kind != ScopeKind::Space).then_some(facts.space.id),
            cause,
        )
    });
    apply_erasures(db, &registry, &erasures).await;
    sleep(Duration::from_secs(3)).await;
    let directory = Directory::new();
    let config = StorageConfig::builder()
        .path(directory.0.join("blobs"))
        .build();
    let blobs = default_blob_store(&config).await.unwrap();
    let clock = Arc::new(FixedClock((Utc::now() + TimeDelta::seconds(3)).into()));
    let job = jobs(blobs, registry, Root::new("facts").unwrap(), clock).remove(0);
    let runner = run_job(db, job).await;
    for signal in completed.values() {
        timeout(WAIT, signal.notified()).await.unwrap();
    }
    runner.stop().await;
    assert_eq!(
        read(db, &tenant_audit(), &[job_event]).await,
        HashMap::from([(job_event, facts.survivors.clone())])
    );
    assert_eq!(
        read(db, &tenant_audit(), &[deleted]).await[&deleted],
        named(&[(facts.space.id, "Deleted Space")])
    );
}

async fn hold_fact_purge(
    database: Database,
    function: Arc<dyn PurgeFunction>,
    scope: Scope,
    gate: Arc<Gate>,
) {
    database
        .write(async |tx| {
            function
                .purge(
                    tx,
                    &PurgeRequest {
                        scope: &scope,
                        from: None,
                        to: None,
                        class: PurgeClass::Hour,
                    },
                )
                .await?;
            gate.hold().await.map_err(StorageError::Other)
        })
        .await
        .unwrap();
}

async fn waiting_fact_purge(
    database: Database,
    function: Arc<dyn PurgeFunction>,
    scope: Scope,
    report_pid: mpsc::UnboundedSender<i32>,
) {
    database
        .write(async |tx| {
            let row = tx
                .query_one(Query::select().expr(Func::cust(Alias::new("pg_backend_pid"))))
                .await
                .map_err(|error| StorageError::Other(error.into()))?
                .unwrap();
            report_pid
                .send(
                    row.try_get_by_index(0)
                        .map_err(|error| StorageError::Other(error.into()))?,
                )
                .unwrap();
            function
                .purge(
                    tx,
                    &PurgeRequest {
                        scope: &scope,
                        from: None,
                        to: None,
                        class: PurgeClass::Hour,
                    },
                )
                .await
        })
        .await
        .unwrap();
}

struct Sentinel {
    kind: ScopeKind,
    cause: ErasureCause,
    completed: Arc<BTreeMap<Uuid, Notify>>,
}

impl PurgeFunction for Sentinel {
    fn name(&self) -> &'static str {
        "z.sentinel"
    }
    fn scope_kind(&self) -> ScopeKind {
        self.kind
    }
    fn cause(&self) -> ErasureCause {
        self.cause
    }
    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async { Ok(Vec::new()) }.boxed()
    }
    fn purge<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        async {
            self.completed[&request.scope.id].notify_one();
            Ok(PurgeStep {
                done: true,
                last_key: None,
            })
        }
        .boxed()
    }
    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async { Ok(()) }.boxed()
    }
}

fn erasure(kind: ScopeKind, id: Uuid, space_id: Option<Uuid>, cause: ErasureCause) -> Erasure {
    Erasure::builder()
        .scope(Scope::builder().kind(kind).id(id).build())
        .tenant_id(Some(TENANT))
        .space_id(space_id)
        .cause(cause)
        .class(PurgeClass::Hour)
        .build()
}

async fn apply_erasures(db: &EventsDatabase, registry: &ErasureRegistry, erasures: &[Erasure]) {
    db.database
        .write(async |tx| -> Result<(), IoError> {
            erase(tx, registry, erasures, &ErasureParts::new())
                .await
                .map_err(IoError::other)?;
            Ok(())
        })
        .await
        .unwrap();
}

fn annual_plans() -> Names {
    named(&[(Uuid::from_u128(7), "Annual plans")])
}

async fn event_ids(db: &EventsDatabase) -> Result<Vec<Uuid>, EventError> {
    let stored = read_events(db.database.connection(), Position::START, 1_000).await?;
    Ok(stored.iter().map(|stored| stored.id).collect())
}

async fn hold(db: &EventsDatabase, event_ids: &[Uuid], until: DateTime<Utc>) {
    db.database
        .write(async |tx| -> Result<(), DbErr> {
            for event_id in event_ids {
                hold_moment_facts(tx, *event_id, until).await?;
            }
            Ok(())
        })
        .await
        .unwrap();
}

async fn keep_and_append(db: &EventsDatabase, moment: &Event, names: &BTreeMap<Uuid, FactName>) {
    let log = EventLog::new(Vec::new(), EventWake::default());
    db.database
        .write(async |tx| -> Result<(), EventError> {
            keep_moment_facts(tx, moment, names).await?;
            log.append(tx, from_ref(moment)).await
        })
        .await
        .unwrap();
}

async fn kept(db: &EventsDatabase, ids: &[Uuid]) -> Vec<Uuid> {
    let facts = read(db, &tenant_audit(), ids).await;
    sorted_ids(&facts.keys().copied().collect::<Vec<_>>())
}

async fn read(db: &EventsDatabase, reader: &FactsReader, ids: &[Uuid]) -> HashMap<Uuid, Names> {
    moment_facts(db.database.connection(), reader, ids)
        .await
        .unwrap()
}

async fn sweep_until(
    db: &EventsDatabase,
    at: DateTime<Utc>,
    condition: impl AsyncFn() -> bool,
) -> bool {
    let runner = start_retention_at(db, at).await;
    let reached = eventually(WAIT, condition).await;
    runner.stop().await;
    reached
}

fn named(entries: &[(Uuid, &str)]) -> Names {
    entries
        .iter()
        .map(|(id, name)| (*id, (*name).to_owned()))
        .collect()
}

fn sorted_ids(ids: &[Uuid]) -> Vec<Uuid> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids
}

fn tenant_audit() -> FactsReader {
    FactsReader::Audit { tenant_id: TENANT }
}

fn record_names(event: &Event, names: &Names) -> BTreeMap<Uuid, FactName> {
    names
        .iter()
        .map(|(id, name)| {
            let scopes = if Some(*id) == event.tenant_id || Some(*id) == event.account_id {
                Vec::new()
            } else {
                vec![Scope {
                    kind: ScopeKind::Record,
                    id: *id,
                }]
            };
            (
                *id,
                FactName {
                    name: name.clone(),
                    scopes,
                },
            )
        })
        .collect()
}
