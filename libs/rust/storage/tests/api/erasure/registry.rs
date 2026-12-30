use std::slice::from_ref;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    BlobStore, DeletionLate, Erasure, ErasureCause, ErasureParts, ErasureRegistry, KeyRange,
    PurgeClass, PurgeFunction, PurgeJob, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
    covering_tombstones, erase,
};
use lorebay_testkit::object_store::object_store;
use sea_orm::ConnectionTrait;
use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tokio::time::sleep;
use uuid::Uuid;

use crate::helpers::store;

use super::provider_meter;
use super::support::{Fixture, drain, pending, scope, until, write_tx};

type Calls = Arc<Mutex<Vec<(&'static str, Uuid, Option<String>)>>>;
type PartCalls = Arc<Mutex<Vec<(&'static str, Option<Value>)>>>;
type ReplayCalls = Arc<Mutex<Vec<(&'static str, Value)>>>;

#[derive(Clone, Default)]
struct ScriptLog {
    calls: Calls,
    parts: PartCalls,
    replays: ReplayCalls,
}

struct Script {
    name: &'static str,
    kind: ScopeKind,
    cause: ErasureCause,
    calls: Calls,
    parts: Option<PartCalls>,
    replays: Option<ReplayCalls>,
}

#[tokio::test]
async fn registry_runs_named_functions_with_independent_progress() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let service = object_store().await.unwrap();
    let calls = Calls::default();
    let a = script("a", calls.clone());
    let z = script("z", calls.clone());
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

fn script(name: &'static str, calls: Calls) -> Arc<dyn PurgeFunction> {
    Arc::new(Script {
        name,
        kind: ScopeKind::Version,
        cause: ErasureCause::Erasure,
        calls,
        parts: None,
        replays: None,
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
    })
}

fn private_erasure(scope: Scope, tenant_id: Uuid, space_id: Uuid, class: PurgeClass) -> Erasure {
    Erasure {
        covers_record: None,
        scope,
        tenant_id: Some(tenant_id),
        space_id: Some(space_id),
        cause: ErasureCause::Erasure,
        class,
    }
}

fn erasure(scope: Scope) -> Erasure {
    Erasure {
        covers_record: None,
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
