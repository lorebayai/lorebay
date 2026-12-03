use std::collections::HashSet;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_jobs::RetentionJob;
use lorebay_storage::{
    BlobStore, Config, Erasure, ErasureCause, ErasureParts, ErasureRegistry, Location,
    LocationOwner, ObjectKind, OrphanScan, PurgeClass, PurgeJob, Root, Scope, ScopeKeys, ScopeKind,
    StorageError, covering_tombstones, erase, lock_scope_for_publish, open, purge_functions,
    retention_rules, seal, take_bytes, write,
};
use lorebay_testkit::object_store::object_store;
use lorebay_types::Clock;
use opentelemetry::metrics::{Meter, MeterProvider};
use opentelemetry_sdk::metrics::data::{AggregatedMetrics, MetricData};
use opentelemetry_sdk::metrics::{InMemoryMetricExporter, SdkMeterProvider};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{
    ConnectionTrait, DatabaseTransaction, IsolationLevel, TransactionOptions, TransactionTrait,
};
use tokio::task::yield_now;
use tokio::time::{sleep, timeout};
use tracing::instrument::WithSubscriber;
use uuid::Uuid;

use crate::helpers::{TIMEOUT, TestClock, chain, chunks, read_all, store, version_scopes};
use support::{
    Fixture, Gate, ObservedStore, Owned, bytes, count, drain, pending, postgres, scope, write_tx,
};

pub(super) mod support;

#[tokio::test]
async fn erased_scope_bytes_are_unreadable_then_purged() {
    let fixture = Fixture::new(ScopeKind::Version, None, None).await;
    let service = object_store().await.unwrap();
    let store = store(&service).await;
    let scopes = version_scopes();
    let keys = ScopeKeys::new(
        fixture.db.database.clone(),
        fixture.db.provider(),
        fixture.clock.clone(),
    );
    let locations = stored_objects(&fixture, store.clone(), &scopes, &keys).await;
    let entry = fixture.erase(scopes[3], PurgeClass::Hour).await;
    assert_eq!(entry.tombstone_ids.len(), 1);
    assert!(matches!(
        keys.for_read(&chain(&scopes)).await,
        Err(StorageError::ScopeErased(_))
    ));
    let job = fixture.job(store.clone());
    let sentinel = fixture.sentinel().await;
    let runner = fixture.start(vec![Arc::new(job.clone())]).await;
    timeout(TIMEOUT, async {
        while !fixture.done(&sentinel).await {
            yield_now().await;
        }
    })
    .await
    .unwrap();
    runner.stop().await;
    for location in &locations {
        assert!(store.read(location.as_str(), None, 1_024).await.is_ok());
    }
    assert_eq!(pending(&fixture.db.database).await, 1);
    fixture.clock.advance(Duration::from_secs(3));
    drain(&job, &fixture).await;
    for location in &locations {
        assert!(matches!(
            store.read(location.as_str(), None, 1_024).await,
            Err(StorageError::NotFound)
        ));
    }
    assert_eq!(count(&fixture.db.database, "owned", None).await, 0);
    assert_eq!(
        count(&fixture.db.database, "erasure_tombstones", None).await,
        1
    );
    if postgres(&fixture.db.database) {
        assert_publish_waits_and_read_escapes_snapshot(&fixture, keys).await;
    }
    fixture.db.close().await;
}

#[tokio::test]
async fn orphan_scan_lists_only_the_root() {
    let fixture = Fixture::new(ScopeKind::Version, None, None).await;
    let service = object_store().await.unwrap();
    let store = store(&service).await;
    let owner = Scope {
        kind: ScopeKind::Tenant,
        id: Uuid::now_v7(),
    };
    let root = Root::new("scan-root").unwrap();
    let orphan = Location::new(&root, &owner, ObjectKind::Versions, Uuid::now_v7()).unwrap();
    let tracked = Location::new(&root, &owner, ObjectKind::Versions, Uuid::now_v7()).unwrap();
    let host = Location::ext("ext/host/kept").unwrap();
    let neighboring = "scan-root-other/kept";
    for location in [
        orphan.as_str(),
        tracked.as_str(),
        host.as_str(),
        neighboring,
    ] {
        store
            .create(location, Bytes::from_static(b"object"))
            .await
            .unwrap();
    }
    bytes(
        &fixture.db.database,
        &tracked,
        PurgeClass::Day,
        fixture.clock.now(),
    )
    .await;
    let observed = ObservedStore::new(store.clone(), None);
    let scan = OrphanScan::new(
        observed.clone(),
        fixture.registry.clone(),
        root,
        fixture.clock.clone(),
    );
    let runner = fixture.start(vec![Arc::new(scan.clone())]).await;
    timeout(TIMEOUT, observed.swept.notified()).await.unwrap();
    runner.stop().await;
    assert!(store.read(orphan.as_str(), None, 32).await.is_ok());
    fixture.clock.advance(Duration::from_secs(2 * 86_400));
    let runner = fixture.start(vec![Arc::new(scan.clone())]).await;
    timeout(TIMEOUT, observed.swept.notified()).await.unwrap();
    runner.stop().await;
    assert!(matches!(
        store.read(orphan.as_str(), None, 32).await,
        Err(StorageError::NotFound)
    ));
    for location in [tracked.as_str(), host.as_str(), neighboring] {
        assert_eq!(
            read_all(store.read(location, None, 32).await.unwrap())
                .await
                .unwrap(),
            b"object"
        );
    }
    fixture.db.close().await;
}

#[tokio::test]
async fn orphan_scan_keeps_bytes_a_row_names() {
    let fixture = Fixture::new(ScopeKind::Version, None, None).await;
    let service = object_store().await.unwrap();
    let store = store(&service).await;
    let location = Location::new(
        &Root::new("scan").unwrap(),
        &Scope {
            kind: ScopeKind::Tenant,
            id: Uuid::now_v7(),
        },
        ObjectKind::Versions,
        Uuid::now_v7(),
    )
    .unwrap();
    store
        .create(location.as_str(), Bytes::from_static(b"owned"))
        .await
        .unwrap();
    let tx = write_tx(&fixture.db.database).await;
    tx.execute(
        Query::insert()
            .into_table(Owned::Table)
            .columns([Owned::Key, Owned::ScopeId, Owned::Location])
            .values_panic([
                "owned".into(),
                Uuid::now_v7().into(),
                location.as_str().into(),
            ]),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    fixture.clock.advance(Duration::from_secs(2 * 86_400));
    let owners: Vec<Arc<dyn LocationOwner>> = vec![Arc::new(SnapshotOwner {
        owner: fixture.records.clone(),
    })];
    let registry = ErasureRegistry::new(Vec::new(), owners).unwrap();
    let observed = ObservedStore::new(store.clone(), None);
    let scan = OrphanScan::new(
        observed.clone(),
        registry,
        Root::new("scan").unwrap(),
        fixture.clock.clone(),
    );
    let runner = fixture.start(vec![Arc::new(scan)]).await;
    timeout(TIMEOUT, observed.swept.notified()).await.unwrap();
    runner.stop().await;
    assert_eq!(
        read_all(store.read(location.as_str(), None, 32).await.unwrap())
            .await
            .unwrap(),
        b"owned"
    );
    assert_eq!(count(&fixture.db.database, "purge_rows", None).await, 0);
    fixture.db.close().await;
}

#[tokio::test]
async fn hour_rows_are_purged_before_day_rows() {
    let injected = Location::ext("ext/hour/during-day").unwrap();
    let clock = Arc::new(TestClock::at(SystemTime::now()));
    let fixture = Fixture::new(
        ScopeKind::Version,
        None,
        Some((injected.clone(), clock.clone())),
    )
    .await;
    let service = object_store().await.unwrap();
    let store = ObservedStore::new(store(&service).await, None);
    let day = scope();
    fixture.rows(day, 1_001).await;
    fixture.erase(day, PurgeClass::Day).await;
    fixture.clock.advance(Duration::from_secs(5));
    let hour = Location::ext("ext/hour/first").unwrap();
    bytes(
        &fixture.db.database,
        &hour,
        PurgeClass::Hour,
        fixture.clock.now(),
    )
    .await;
    let job = fixture.job(store.clone());
    drain(&job, &fixture).await;
    assert_eq!(
        *store.deletes.lock().unwrap(),
        vec![hour.as_str(), injected.as_str()]
    );
    assert_eq!(pending(&fixture.db.database).await, 0);
    assert!(fixture.records.trace.lock().unwrap().len() >= 3);
    assert!(
        fixture
            .records
            .checkpoints
            .lock()
            .unwrap()
            .iter()
            .all(|done| *done)
    );
    fixture.db.close().await;
}

#[tokio::test]
async fn lapsed_claim_is_taken_over() {
    let fixture = Fixture::new(ScopeKind::Version, None, None).await;
    let service = object_store().await.unwrap();
    let gate = Gate::new();
    let store = ObservedStore::new(store(&service).await, Some(gate.clone()));
    let location = Location::ext("ext/claim/object").unwrap();
    let upload = store
        .inner
        .create_multipart(location.as_str())
        .await
        .unwrap();
    store
        .inner
        .put_part(&upload, 1, Bytes::from_static(b"unfinished"))
        .await
        .unwrap();
    bytes(
        &fixture.db.database,
        &location,
        PurgeClass::Hour,
        fixture.clock.now(),
    )
    .await;
    let first = fixture.job(store.clone());
    let worker = fixture.start(vec![Arc::new(first)]).await;
    timeout(TIMEOUT, gate.entered.notified()).await.unwrap();
    let tx = write_tx(&fixture.db.database).await;
    assert!(!take_bytes(&tx, &location).await.unwrap());
    tx.commit().await.unwrap();
    fixture.clock.advance(Duration::from_secs(20));
    let tx = write_tx(&fixture.db.database).await;
    assert!(!take_bytes(&tx, &location).await.unwrap());
    tx.commit().await.unwrap();
    drain(&fixture.job(store.clone()), &fixture).await;
    gate.release.notify_one();
    worker.stop().await;
    assert_eq!(pending(&fixture.db.database).await, 0);
    let row = fixture
        .db
        .database
        .query_one(
            Query::select()
                .columns([Alias::new("claim"), Alias::new("attempts")])
                .from(Alias::new("purge_rows")),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get::<Option<i64>>("", "claim").unwrap(), Some(2));
    assert_eq!(row.try_get::<i32>("", "attempts").unwrap(), 2);
    assert!(service.uploads(location.as_str()).await.unwrap().is_empty());
    assert_eq!(store.deletes.lock().unwrap().len(), 2);
    fixture.db.close().await;
}

#[tokio::test]
async fn large_scope_splits_into_child_rows() {
    let gate = Gate::new();
    let fixture = Fixture::new(ScopeKind::Version, Some(gate.clone()), None).await;
    let service = object_store().await.unwrap();
    let store = store(&service).await;
    let scope = scope();
    fixture.rows(scope, 10_002).await;
    fixture.erase(scope, PurgeClass::Hour).await;
    fixture.clock.advance(Duration::from_secs(3));
    let first = fixture.job(store.clone());
    let worker = fixture.start(vec![Arc::new(first)]).await;
    timeout(TIMEOUT, gate.entered.notified()).await.unwrap();
    if postgres(&fixture.db.database) {
        assert!(count(&fixture.db.database, "purge_rows", Some("done_at")).await >= 3);
    }
    let other = support::Records::new(ScopeKind::Version, None, None);
    let registry = ErasureRegistry::new(vec![other.clone()], Vec::new()).unwrap();
    let second = PurgeJob::new(store, registry, fixture.clock.clone(), provider_meter());
    let second_worker = fixture.start(vec![Arc::new(second.clone())]).await;
    if postgres(&fixture.db.database) {
        timeout(TIMEOUT, async {
            while other.trace.lock().unwrap().is_empty() {
                yield_now().await;
            }
        })
        .await
        .unwrap();
    }
    gate.release.notify_one();
    second_worker.stop().await;
    worker.stop().await;
    drain(&second, &fixture).await;
    assert_child_ranges(&fixture, scope).await;
    assert!(!fixture.records.trace.lock().unwrap().is_empty());
    assert!(!other.trace.lock().unwrap().is_empty());
    assert_eq!(count(&fixture.db.database, "owned", None).await, 0);
    assert_eq!(pending(&fixture.db.database).await, 0);
    fixture.db.close().await;
}

#[tokio::test]
async fn overdue_purge_rows_alert() {
    let fixture = Fixture::new(ScopeKind::Version, None, None).await;
    let service = object_store().await.unwrap();
    let store = store(&service).await;
    bytes(
        &fixture.db.database,
        &Location::ext("ext/overdue/hour").unwrap(),
        PurgeClass::Hour,
        fixture.clock.now() - Duration::from_secs(30 * 60),
    )
    .await;
    bytes(
        &fixture.db.database,
        &Location::ext("ext/overdue/day").unwrap(),
        PurgeClass::Day,
        fixture.clock.now() - Duration::from_secs(12 * 60 * 60),
    )
    .await;
    let exporter = InMemoryMetricExporter::default();
    let provider = SdkMeterProvider::builder()
        .with_periodic_exporter(exporter.clone())
        .build();
    let job = PurgeJob::new(
        store,
        fixture.registry.clone(),
        fixture.clock.clone(),
        provider.meter("storage-tests"),
    );
    let output = Arc::new(Mutex::new(Vec::new()));
    let captured = output.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(move || LogWriter(captured.clone()))
        .finish();
    let runner = fixture
        .start(vec![Arc::new(job)])
        .with_subscriber(subscriber)
        .await;
    timeout(TIMEOUT, async {
        while pending(&fixture.db.database).await != 0 {
            yield_now().await;
        }
    })
    .await
    .unwrap();
    runner.stop().await;
    provider.force_flush().unwrap();
    let logs = String::from_utf8(output.lock().unwrap().clone()).unwrap();
    assert_eq!(logs.matches("purge target overdue").count(), 2);
    assert!(logs.contains("hour"));
    assert!(logs.contains("day"));
    assert_overdue_metrics(&exporter);
    provider.shutdown().unwrap();
    fixture.db.close().await;
}

#[tokio::test]
async fn done_purge_rows_leave_with_retention() {
    let fixture = Fixture::new(ScopeKind::Version, None, None).await;
    let service = object_store().await.unwrap();
    let scope = scope();
    fixture.erase(scope, PurgeClass::Hour).await;
    let done = Location::ext("ext/retention/done").unwrap();
    bytes(
        &fixture.db.database,
        &done,
        PurgeClass::Hour,
        fixture.clock.now(),
    )
    .await;
    let job = fixture.job(store(&service).await);
    let runner = fixture.start(vec![Arc::new(job)]).await;
    timeout(TIMEOUT, async {
        while !fixture.done(&done).await {
            yield_now().await;
        }
    })
    .await
    .unwrap();
    runner.stop().await;
    let rules = retention_rules(&Config::default());
    assert_eq!(rules.len(), 1);
    let rule = rules[0];
    assert_eq!(rule.table, "purge_rows");
    assert_eq!(rule.age_column, "done_at");
    assert_eq!(rule.window, Duration::ZERO);
    sleep(Duration::from_secs(1)).await;
    let runner = fixture
        .start(vec![Arc::new(RetentionJob::new(rules))])
        .await;
    timeout(TIMEOUT, async {
        while count(&fixture.db.database, "purge_rows", None).await != 1 {
            yield_now().await;
        }
    })
    .await
    .unwrap();
    runner.stop().await;
    assert_eq!(pending(&fixture.db.database).await, 1);
    assert_eq!(
        covering_tombstones(&fixture.db.database, &[scope])
            .await
            .unwrap()
            .len(),
        1
    );
    fixture.db.close().await;
}

struct SnapshotOwner {
    owner: Arc<support::Records>,
}
struct LogWriter(Arc<Mutex<Vec<u8>>>);

fn provider_meter() -> Meter {
    use opentelemetry::global;
    global::meter("storage-tests")
}

fn assert_overdue_metrics(exporter: &InMemoryMetricExporter) {
    let metrics = exporter.get_finished_metrics().unwrap();
    let mut points = Vec::new();
    for metric in metrics
        .iter()
        .flat_map(|resource| resource.scope_metrics())
        .flat_map(|scope| scope.metrics())
    {
        assert_eq!(metric.name(), "lorebay.storage.purge.overdue");
        if let AggregatedMetrics::U64(MetricData::Sum(sum)) = metric.data() {
            points.extend(sum.data_points().map(|point| {
                let class = point
                    .attributes()
                    .find(|kv| kv.key.as_str() == "class")
                    .unwrap();
                (class.value.to_string(), point.value())
            }));
        }
    }
    points.sort();
    assert_eq!(points, vec![("day".to_owned(), 1), ("hour".to_owned(), 1)]);
}

async fn stored_objects(
    fixture: &Fixture,
    store: Arc<dyn BlobStore>,
    scopes: &[Scope],
    keys: &ScopeKeys,
) -> Vec<Location> {
    let key = keys.for_write(&chain(scopes)).await.unwrap();
    let root = Root::new("purge-test").unwrap();
    let mut locations = Vec::new();
    for kind in [ObjectKind::Versions, ObjectKind::Texts] {
        let location = Location::new(&root, &scopes[0], kind, Uuid::now_v7()).unwrap();
        bytes(
            &fixture.db.database,
            &location,
            PurgeClass::Hour,
            fixture.clock.now() + Duration::from_secs(3_600),
        )
        .await;
        let stream = seal(&key, &location, chunks(b"private content".to_vec(), 4));
        write(store.clone(), location.as_str(), stream)
            .await
            .unwrap();
        let tx = write_tx(&fixture.db.database).await;
        lock_scope_for_publish(&tx, &chain(scopes)).await.unwrap();
        assert!(take_bytes(&tx, &location).await.unwrap());
        tx.execute(
            Query::insert()
                .into_table(Owned::Table)
                .columns([Owned::Key, Owned::ScopeId, Owned::Location])
                .values_panic([
                    location.as_str().into(),
                    scopes[3].id.into(),
                    location.as_str().into(),
                ]),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        fixture
            .records
            .locations
            .lock()
            .unwrap()
            .insert(location.as_str().to_owned(), location.clone());
        let raw = read_all(store.read(location.as_str(), None, 1_024).await.unwrap())
            .await
            .unwrap();
        assert_eq!(
            read_all(open(
                &keys.for_read(&chain(scopes)).await.unwrap(),
                &location,
                raw.len() as u64,
                chunks(raw, 7)
            ))
            .await
            .unwrap(),
            b"private content"
        );
        locations.push(location);
    }
    locations
}

#[expect(clippy::panic, reason = "unexpected erasure results fail the scenario")]
async fn assert_publish_waits_and_read_escapes_snapshot(fixture: &Fixture, keys: ScopeKeys) {
    let scopes = version_scopes();
    keys.for_write(&chain(&scopes)).await.unwrap();
    let snapshot = fixture
        .db
        .database
        .begin_with_options(TransactionOptions {
            isolation_level: Some(IsolationLevel::RepeatableRead),
            ..Default::default()
        })
        .await
        .unwrap();
    let query = Query::select()
        .column(Alias::new("wrapped_key"))
        .from(Alias::new("scope_keys"))
        .and_where(Expr::col(Alias::new("scope_kind")).eq("file"))
        .and_where(Expr::col(Alias::new("scope_id")).eq(scopes[2].id))
        .to_owned();
    let before: Option<Vec<u8>> = snapshot
        .query_one(&query)
        .await
        .unwrap()
        .unwrap()
        .try_get("", "wrapped_key")
        .unwrap();
    assert!(before.is_some());
    let erasing = held_erasure(fixture, &scopes).await;
    let database = fixture.db.database.clone();
    let publishing = chain(&scopes);
    let mut publisher = tokio::spawn(async move {
        let tx = write_tx(&database).await;
        let result = lock_scope_for_publish(&tx, &publishing).await;
        tx.rollback().await.unwrap();
        result
    });
    assert!(
        timeout(Duration::from_millis(50), &mut publisher)
            .await
            .is_err()
    );
    erasing.commit().await.unwrap();
    let Err(StorageError::ScopeErased(erased)) = publisher.await.unwrap() else {
        panic!("expected a publish to observe the erasure it waited for")
    };
    assert_eq!(erased, scopes[2]);
    let old: Option<Vec<u8>> = snapshot
        .query_one(&query)
        .await
        .unwrap()
        .unwrap()
        .try_get("", "wrapped_key")
        .unwrap();
    assert_eq!(old, before);
    let Err(StorageError::ScopeErased(erased)) = keys.for_read(&chain(&scopes)).await else {
        panic!("expected fresh keys outside the older content snapshot")
    };
    assert_eq!(erased, scopes[2]);
    snapshot.rollback().await.unwrap();
}

impl LocationOwner for SnapshotOwner {
    fn names<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        locations: &'a [String],
    ) -> BoxFuture<'a, Result<HashSet<String>, StorageError>> {
        async move {
            if tx.get_database_backend() == sea_orm::DbBackend::Postgres {
                let row = tx
                    .query_one(Query::select().expr_as(
                        Func::cust(Alias::new("current_setting")).arg("transaction_isolation"),
                        Alias::new("isolation"),
                    ))
                    .await
                    .map_err(support::storage_error)?
                    .unwrap();
                assert_eq!(
                    row.try_get::<String>("", "isolation").unwrap(),
                    "repeatable read"
                );
            }
            self.owner.names(tx, locations).await
        }
        .boxed()
    }
}

impl Write for LogWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

async fn held_erasure(fixture: &Fixture, scopes: &[Scope]) -> DatabaseTransaction {
    let erasing = write_tx(&fixture.db.database).await;
    let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
    erase(
        &erasing,
        &registry,
        &[Erasure {
            scope: scopes[2],
            tenant_id: Some(scopes[0].id),
            space_id: Some(scopes[1].id),
            cause: ErasureCause::Erasure,
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
    erasing
}

async fn assert_child_ranges(fixture: &Fixture, scope: Scope) {
    let children = fixture
        .db
        .database
        .query_all(
            Query::select()
                .columns([
                    Alias::new("key_from"),
                    Alias::new("key_to"),
                    Alias::new("done_at"),
                ])
                .from(Alias::new("purge_rows"))
                .and_where(Expr::col(Alias::new("parent_id")).is_not_null())
                .order_by(Alias::new("key_to"), sea_orm::Order::Asc),
        )
        .await
        .unwrap();
    assert_eq!(children.len(), 2);
    let first_to = format!("09999-{}", scope.id);
    let last_to = format!("10001-{}", scope.id);
    assert_eq!(
        children[0]
            .try_get::<Option<String>>("", "key_from")
            .unwrap(),
        None
    );
    assert_eq!(
        children[0].try_get::<Option<String>>("", "key_to").unwrap(),
        Some(first_to.clone())
    );
    assert_eq!(
        children[1]
            .try_get::<Option<String>>("", "key_from")
            .unwrap(),
        Some(first_to)
    );
    assert_eq!(
        children[1].try_get::<Option<String>>("", "key_to").unwrap(),
        Some(last_to)
    );
}
