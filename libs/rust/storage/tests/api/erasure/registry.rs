use std::slice::from_ref;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    BlobStore, DeletionLate, Erasure, ErasureCause, ErasureParts, ErasureRecord, ErasureRegistry,
    KeyRange, PurgeClass, PurgeFunction, PurgeJob, PurgeRequest, PurgeStep, Scope, ScopeKind,
    StorageError, covering_tombstones, erase, journal_entry, reapply_journal,
};
use lorebay_testkit::object_store::{LockMode, object_store};
use sea_orm::ConnectionTrait;
use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{TIMEOUT, journal_store, local_store, store};

use super::provider_meter;
use super::support::{
    Fixture, Gate, count, drain, lose_entry, pending, scope, set_mark, until, write_tx,
};

type Calls = Arc<Mutex<Vec<(&'static str, Uuid, Option<String>)>>>;
type PartCalls = Arc<Mutex<Vec<(&'static str, Option<Value>)>>>;
type ReplayCalls = Arc<Mutex<Vec<(&'static str, Value)>>>;

#[derive(Clone, Default)]
struct ScriptLog {
    calls: Calls,
    parts: PartCalls,
    replays: ReplayCalls,
}

enum Behavior {
    Fail(Vec<Uuid>),
    Run,
    Stall(Uuid),
}
struct Script {
    name: &'static str,
    kind: ScopeKind,
    cause: ErasureCause,
    calls: Calls,
    parts: Option<PartCalls>,
    replays: Option<ReplayCalls>,
    behavior: Behavior,
    gate: Option<(Uuid, Arc<Gate>)>,
}

#[tokio::test]
async fn registry_runs_named_functions_with_independent_progress() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let service = object_store().await.unwrap();
    let calls = Calls::default();
    let a = script("a", calls.clone(), Behavior::Run);
    let z = script("z", calls.clone(), Behavior::Run);
    assert_duplicate(&a);
    let registry = ErasureRegistry::new(vec![z, a], vec![]).unwrap();
    let target = scope();
    let tx = write_tx(&fixture.db.database).await;
    let later = scope();
    let entries = [erasure(later), erasure(target), erasure(later)];
    let record = erase(&tx, &registry, &entries, &ErasureParts::new())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(record.tombstone_ids.len(), 3);
    assert_eq!(record.tombstone_ids[0], record.tombstone_ids[2]);
    let tombstones = lorebay_storage::covering_tombstones(&fixture.db.database, &[target])
        .await
        .unwrap();
    assert_eq!(record.tombstone_ids[1], tombstones[0].id);
    let job = PurgeJob::new(
        store(&service).await,
        registry,
        fixture.clock.clone(),
        provider_meter(),
        (&StorageSettings::default(), DeletionLate::default()),
    );
    fixture.clock.advance(Duration::from_secs(86_400));
    let sentinel = fixture.sentinel().await;
    let runner = fixture.start(vec![Arc::new(job.clone())]).await;
    until(async || fixture.done(&sentinel).await).await;
    runner.stop().await;
    assert!(calls.lock().unwrap().is_empty());
    sleep(Duration::from_secs(3)).await;
    drain(&job, &fixture.db.runtime, &fixture.db.database).await;
    let recorded = calls.lock().unwrap().clone();
    let target_calls: Vec<_> = recorded
        .iter()
        .filter(|(_, id, _)| *id == target.id)
        .map(|(name, _, from)| (*name, from.as_deref()))
        .collect();
    assert_eq!(
        target_calls,
        [
            ("a", None),
            ("a", Some("001")),
            ("z", None),
            ("z", Some("001"))
        ]
    );
    assert_eq!(pending(&fixture.db.database).await, 0);
    assert_eq!(
        progress(&fixture, record.tombstone_ids[0]).await,
        serde_json::json!({"a":{"state":"done"}, "z":{"state":"done"}})
    );
    fixture.db.close().await;
}

#[tokio::test]
async fn erase_refuses_unregistered_pairs_and_parts_before_writing() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let missing = ErasureRegistry::new(vec![], vec![]).unwrap();
    let tx = write_tx(&fixture.db.database).await;
    assert!(matches!(
        erase(&tx, &missing, &[erasure(scope())], &ErasureParts::new()).await,
        Err(StorageError::InvalidScope(_))
    ));
    let parts = ErasureParts::from([("unknown".to_owned(), Value::Null)]);
    assert!(matches!(
        erase(&tx, &fixture.registry, &[erasure(scope())], &parts).await,
        Err(StorageError::InvalidScope(_))
    ));
    tx.commit().await.unwrap();
    assert_eq!(
        count(&fixture.db.database, "erasure_entries", None).await,
        0
    );
    fixture.db.close().await;
}

#[tokio::test]
async fn purge_round_continues_after_failing_and_stalled_rows() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let calls = Calls::default();
    let bad: Vec<_> = (0..21).map(|_| scope()).collect();
    let stalled = scope();
    let healthy = scope();
    let gate = Gate::new();
    let registry = ErasureRegistry::new(
        vec![
            script(
                "a",
                calls.clone(),
                Behavior::Fail(bad.iter().map(|s| s.id).collect()),
            ),
            Arc::new(Script {
                name: "b",
                kind: ScopeKind::Version,
                cause: ErasureCause::Erasure,
                calls: calls.clone(),
                parts: None,
                replays: None,
                behavior: Behavior::Stall(stalled.id),
                gate: Some((stalled.id, gate.clone())),
            }),
        ],
        vec![],
    )
    .unwrap();
    let tx = write_tx(&fixture.db.database).await;
    let entries: Vec<_> = bad
        .iter()
        .copied()
        .chain([stalled, healthy])
        .map(erasure)
        .collect();
    erase(&tx, &registry, &entries, &ErasureParts::new())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sleep(Duration::from_secs(3)).await;
    let (_directory, blobs) = local_store("lorebay").await;
    let runner = fixture
        .start(vec![Arc::new(job(&fixture, registry, blobs))])
        .await;
    timeout(TIMEOUT, gate.entered.notified()).await.unwrap();
    assert_round(&calls, &bad, stalled, healthy);
    assert_eq!(pending(&fixture.db.database).await, 22);
    let stop = tokio::spawn(runner.stop());
    gate.release.notify_one();
    stop.await.unwrap();
    fixture.db.close().await;
}

#[tokio::test]
async fn registry_reserves_personal_context_for_one_function() {
    let log = ScriptLog::default();
    let reserved = script_for(
        "core.personal_context",
        ScopeKind::PersonalContext,
        ErasureCause::Erasure,
        &log,
    );
    assert!(matches!(
        ErasureRegistry::new(vec![reserved.clone()], vec![]),
        Err(StorageError::InvalidScope(_))
    ));
    let space_fn = script_for("shared.name", ScopeKind::Space, ErasureCause::Erasure, &log);
    let registry = ErasureRegistry::new(vec![space_fn.clone()], vec![])
        .unwrap()
        .with_personal_context(reserved)
        .unwrap();
    let second = script_for(
        "core.other",
        ScopeKind::PersonalContext,
        ErasureCause::Erasure,
        &log,
    );
    assert!(matches!(
        registry.with_personal_context(second),
        Err(StorageError::InvalidScope(_))
    ));
    let wrong_cause = script_for(
        "core.deletion",
        ScopeKind::PersonalContext,
        ErasureCause::Deletion,
        &log,
    );
    let collides = script_for(
        "shared.name",
        ScopeKind::PersonalContext,
        ErasureCause::Erasure,
        &log,
    );
    for invalid in [space_fn.clone(), wrong_cause, collides] {
        let base = ErasureRegistry::new(vec![space_fn.clone()], vec![]).unwrap();
        assert!(matches!(
            base.with_personal_context(invalid),
            Err(StorageError::InvalidScope(_))
        ));
    }
}

#[tokio::test]
async fn personal_context_purge_reaches_only_the_reserved_function() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let service = object_store().await.unwrap();
    let log = ScriptLog::default();
    let reserved = script_for(
        "core.personal_context",
        ScopeKind::PersonalContext,
        ErasureCause::Erasure,
        &log,
    );
    let other_space = script_for("other.space", ScopeKind::Space, ErasureCause::Erasure, &log);
    let other_version = script_for(
        "other.version",
        ScopeKind::Version,
        ErasureCause::Erasure,
        &log,
    );
    let registry = ErasureRegistry::new(vec![other_space, other_version], vec![])
        .unwrap()
        .with_personal_context(reserved)
        .unwrap();
    let target = Scope {
        kind: ScopeKind::PersonalContext,
        id: Uuid::now_v7(),
    };
    let item = private_erasure(target, Uuid::now_v7(), Uuid::now_v7(), PurgeClass::Hour);
    let tx = write_tx(&fixture.db.database).await;
    assert!(matches!(
        erase(&tx, &registry, from_ref(&item), &ErasureParts::new()).await,
        Err(StorageError::InvalidScope(_))
    ));
    let expected = json!([{"tag": "proposal"}]);
    let parts = ErasureParts::from([
        ("core.personal_context".to_owned(), expected.clone()),
        ("other.version".to_owned(), json!({"n": 2})),
    ]);
    erase(&tx, &registry, &[item], &parts).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        covering_tombstones(&fixture.db.database, &[target])
            .await
            .unwrap()
            .len(),
        1
    );
    let job = job(&fixture, registry, store(&service).await);
    sleep(Duration::from_secs(3)).await;
    drain(&job, &fixture.db.runtime, &fixture.db.database).await;
    assert_eq!(pending(&fixture.db.database).await, 0);
    assert_eq!(
        log.parts.lock().unwrap().clone(),
        vec![
            ("core.personal_context", Some(expected.clone())),
            ("core.personal_context", Some(expected))
        ]
    );
    fixture.db.close().await;
}

#[tokio::test]
async fn journal_replay_runs_core_part_first_and_alone() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let service = object_store().await.unwrap();
    let bucket = service
        .locked_bucket(LockMode::Compliance, 42)
        .await
        .unwrap();
    let blobs = journal_store(&service, Some(&bucket), Some(service.bucket())).await;
    let log = ScriptLog::default();
    let private_fn = script_for(
        "z.private",
        ScopeKind::PersonalContext,
        ErasureCause::Erasure,
        &log,
    );
    let other_fn = script_for("a.other", ScopeKind::Space, ErasureCause::Erasure, &log);
    let registry = ErasureRegistry::new(vec![other_fn], vec![])
        .unwrap()
        .with_personal_context(private_fn)
        .unwrap();
    let (private_part, other_part) = (json!([{"tag": "owner"}]), json!({"other": 1}));
    let parts = ErasureParts::from([
        ("a.other".to_owned(), other_part.clone()),
        ("z.private".to_owned(), private_part.clone()),
    ]);
    let private_scope = erase_and_lose_entry_only(&fixture, &*blobs, &registry, &parts).await;
    assert_eq!(
        reapply_journal(&fixture.db.runtime, &*blobs, &registry)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        log.replays.lock().unwrap().clone(),
        vec![("z.private", private_part), ("a.other", other_part)]
    );
    let tombstones = covering_tombstones(&fixture.db.database, &[private_scope])
        .await
        .unwrap();
    assert_eq!(tombstones.len(), 1);
    assert_eq!(
        reapply_journal(&fixture.db.runtime, &*blobs, &registry)
            .await
            .unwrap(),
        0
    );
    fixture.db.close().await;
}

impl PurgeFunction for Script {
    fn name(&self) -> &'static str {
        self.name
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
        async { Ok(vec![]) }.boxed()
    }
    fn purge<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        async move {
            if let Some((id, gate)) = &self.gate {
                let calls = self
                    .calls
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(name, scope, _)| *name == self.name && scope == id)
                    .count();
                if request.scope.id == *id && calls == 2 {
                    gate.pause().await;
                }
            }
            self.calls.lock().unwrap().push((
                self.name,
                request.scope.id,
                request.from.map(str::to_owned),
            ));
            if let Some(parts) = &self.parts {
                parts
                    .lock()
                    .unwrap()
                    .push((self.name, request.part.cloned()));
            }
            if let Behavior::Fail(ids) = &self.behavior
                && ids.contains(&request.scope.id)
            {
                return Err(StorageError::Corrupt);
            }
            if let Behavior::Stall(id) = self.behavior
                && id == request.scope.id
                && request.from.is_some()
            {
                return Ok(PurgeStep {
                    done: false,
                    last_key: None,
                });
            }
            Ok(PurgeStep {
                done: request.from.is_some(),
                last_key: Some(if request.from.is_none() { "001" } else { "002" }.to_owned()),
            })
        }
        .boxed()
    }
    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async move {
            if let Some(replays) = &self.replays {
                replays.lock().unwrap().push((self.name, part.clone()));
            }
            Ok(())
        }
        .boxed()
    }
}

fn script(name: &'static str, calls: Calls, behavior: Behavior) -> Arc<dyn PurgeFunction> {
    Arc::new(Script {
        name,
        kind: ScopeKind::Version,
        cause: ErasureCause::Erasure,
        calls,
        parts: None,
        replays: None,
        behavior,
        gate: None,
    })
}

fn script_for(
    name: &'static str,
    kind: ScopeKind,
    cause: ErasureCause,
    log: &ScriptLog,
) -> Arc<dyn PurgeFunction> {
    Arc::new(Script {
        name,
        kind,
        cause,
        calls: log.calls.clone(),
        parts: Some(log.parts.clone()),
        replays: Some(log.replays.clone()),
        behavior: Behavior::Run,
        gate: None,
    })
}

fn private_erasure(scope: Scope, tenant_id: Uuid, space_id: Uuid, class: PurgeClass) -> Erasure {
    Erasure {
        scope,
        tenant_id: Some(tenant_id),
        space_id: Some(space_id),
        cause: ErasureCause::Erasure,
        class,
    }
}

async fn erase_and_lose_entry_only(
    fixture: &Fixture,
    blobs: &dyn BlobStore,
    registry: &ErasureRegistry,
    parts: &ErasureParts,
) -> Scope {
    let (tenant_id, space_id) = (Uuid::now_v7(), Uuid::now_v7());
    let private_scope = Scope {
        kind: ScopeKind::PersonalContext,
        id: Uuid::now_v7(),
    };
    let erasures = [
        private_erasure(private_scope, tenant_id, space_id, PurgeClass::Hour),
        erasure(Scope {
            kind: ScopeKind::Space,
            id: space_id,
        }),
    ];
    let tx = write_tx(&fixture.db.database).await;
    let record = erase(&tx, registry, &erasures, parts).await.unwrap();
    tx.commit().await.unwrap();
    let entry_only = ErasureRecord {
        entry_id: record.entry_id,
        tombstone_ids: vec![],
    };
    journal_entry(
        &fixture.db.runtime,
        blobs,
        StorageSettings::default().storage_timeout,
        &entry_only,
    )
    .await
    .unwrap();
    lose_entry(&fixture.db.database, &record, &[]).await;
    set_mark(
        &fixture.db.database,
        SystemTime::now() - Duration::from_secs(60),
    )
    .await;
    private_scope
}
fn erasure(scope: Scope) -> Erasure {
    Erasure {
        scope,
        tenant_id: None,
        space_id: None,
        cause: ErasureCause::Erasure,
        class: PurgeClass::Hour,
    }
}
fn job(fixture: &Fixture, registry: ErasureRegistry, blobs: Arc<dyn BlobStore>) -> PurgeJob {
    PurgeJob::new(
        blobs,
        registry,
        fixture.clock.clone(),
        provider_meter(),
        (&StorageSettings::default(), DeletionLate::default()),
    )
}
async fn progress(fixture: &Fixture, tombstone: Uuid) -> Value {
    fixture
        .db
        .database
        .query_one(
            Query::select()
                .column(Alias::new("progress"))
                .from(Alias::new("purge_rows"))
                .and_where(Expr::col(Alias::new("tombstone_id")).eq(tombstone)),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get("", "progress")
        .unwrap()
}

#[expect(
    clippy::panic,
    reason = "unexpected duplicate registration fails the scenario"
)]
fn assert_duplicate(a: &Arc<dyn PurgeFunction>) {
    let Err(StorageError::DuplicatePurgeFunction {
        name,
        scope_kind,
        cause,
    }) = ErasureRegistry::new(vec![a.clone(), a.clone()], vec![])
    else {
        panic!("duplicate name must fail")
    };
    assert_eq!(name, "a");
    assert_eq!(scope_kind, ScopeKind::Version);
    assert_eq!(cause, ErasureCause::Erasure);
}

fn assert_round(calls: &Calls, bad: &[Scope], stalled: Scope, healthy: Scope) {
    let recorded = calls.lock().unwrap().clone();
    assert_eq!(
        recorded
            .iter()
            .filter(|(name, id, _)| *name == "b" && *id == stalled.id)
            .count(),
        2
    );
    assert_eq!(
        recorded
            .iter()
            .filter(|(_, id, _)| *id == healthy.id)
            .count(),
        4
    );
    assert!(
        bad.iter()
            .all(|scope| recorded.iter().filter(|(_, id, _)| *id == scope.id).count() == 1)
    );
}
