use std::collections::HashSet;
use std::fs;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use chrono::TimeDelta;
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_database::{Database, WriteError, is_database_timeout};
use lorebay_jobs::{Job, JobContext, ProcessRole, RetentionJob, RunMode};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    BlobStore, DeletionLate, Erasure, ErasureCause, ErasureParts, ErasureRegistry, Location,
    LocationOwner, ObjectKind, OrphanScan, PurgeClass, PurgeJob, Root, Scope, ScopeKeys, ScopeKind,
    StorageError, TombstoneWindow, advance_tombstone_cutoff, covering_tombstones, erase,
    lock_scope_for_publish, next_tombstone_before, open, purge_functions, read_tombstone_window,
    retention_rules, seal, take_bytes, write,
};
use lorebay_testkit::object_store::object_store;
use lorebay_types::{Clock, SystemClock};
use opentelemetry::metrics::{Meter, MeterProvider};
use opentelemetry_sdk::metrics::data::{AggregatedMetrics, MetricData};
use opentelemetry_sdk::metrics::{InMemoryMetricExporter, SdkMeterProvider};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{
    ConnectionTrait, DatabaseTransaction, IsolationLevel, QueryResult, TransactionOptions,
    TransactionTrait,
};
use tokio::task::yield_now;
use tokio::time::{sleep, timeout};
use tracing::instrument::WithSubscriber;
use uuid::Uuid;

use crate::helpers::{
    LogCapture, Stores, TIMEOUT, TestClock, chain, chunks, read_all, store, version_scopes,
};
use support::{
    Fixture, Gate, ObservedStore, Owned, bytes, count, drain, pending, postgres, scope, until,
    write_tx,
};

mod registry;
pub(super) mod support;

#[tokio::test]
async fn erasure_stamps_at_or_after_issued_cutoff_when_database_clock_moves_back() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let runtime = &fixture.db.runtime;
    let cutoff = advance_tombstone_cutoff(runtime).await.unwrap().unwrap();
    let issued = cutoff + TimeDelta::hours(1);
    let table = Alias::new("erasure_journal_mark");
    let db = &fixture.db.database;
    runtime
        .write(async |tx| {
            tx.execute(
                Query::update()
                    .table(table)
                    .value(Alias::new("tombstone_cutoff"), issued),
            )
            .await
        })
        .await
        .unwrap();
    assert!(advance_tombstone_cutoff(runtime).await.unwrap().unwrap() < issued);
    let record = fixture.erase(version_scopes()[3], PurgeClass::Hour).await;
    assert!(
        next_tombstone_before(db, None, issued)
            .await
            .unwrap()
            .is_none()
    );
    let tombstone = next_tombstone_before(db, None, issued + TimeDelta::seconds(1))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(tombstone.id, record.tombstone_ids[0]);
    assert_eq!(tombstone.created_at, issued);
    let tenant = Uuid::now_v7();
    assert!(
        matches!(read_tombstone_window(db, tenant, Some(issued), 500).await.unwrap(),
        TombstoneWindow::Ids(ids) if ids == [tombstone.id])
    );
    assert!(matches!(
        read_tombstone_window(db, tenant, Some(issued), 0)
            .await
            .unwrap(),
        TombstoneWindow::Count(1)
    ));
    fixture.db.close().await;
}

#[tokio::test]
async fn erased_scope_bytes_are_unreadable_then_purged() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let service = object_store().await.unwrap();
    let store = store(&service).await;
    let scopes = version_scopes();
    let keys = ScopeKeys::new(
        fixture.db.runtime.clone(),
        fixture.db.provider(),
        fixture.clock.clone(),
        &StorageSettings::default(),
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
    until(async || fixture.done(&sentinel).await).await;
    runner.stop().await;
    for location in &locations {
        assert!(store.read(location.as_str(), None, 1_024).await.is_ok());
    }
    assert_eq!(pending(&fixture.db.database).await, 1);
    sleep(Duration::from_secs(3)).await;
    fixture.clock.advance(Duration::from_secs(3));
    drain(&job, &fixture.db.runtime, &fixture.db.database).await;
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
    super::keys::assert_erasure_cache_contract(&fixture.db).await;
    fixture.db.close().await;
}

#[tokio::test]
async fn orphan_scan_lists_only_storage_root() {
    let stores = Stores::new("scan-root").await;
    for (kind, store) in stores.both() {
        let fixture = Fixture::new(ScopeKind::Version, None).await;
        if kind == "local" {
            prepare_local_staging(&stores).await;
        }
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
            &StorageSettings::default(),
        );
        let runner = fixture.start(vec![Arc::new(scan.clone())]).await;
        timeout(TIMEOUT, observed.swept.notified()).await.unwrap();
        runner.stop().await;
        assert!(store.read(orphan.as_str(), None, 32).await.is_ok());
        assert_staging_count(&stores, kind, 2);
        fixture.clock.advance(Duration::from_secs(2 * 86_400));
        let runner = fixture.start(vec![Arc::new(scan.clone())]).await;
        timeout(TIMEOUT, observed.swept.notified()).await.unwrap();
        runner.stop().await;
        assert_scan_result(
            store.as_ref(),
            &orphan,
            &[tracked.as_str(), host.as_str(), neighboring],
        )
        .await;
        assert_staging_count(&stores, kind, 0);
        fixture.db.close().await;
    }
}

async fn prepare_local_staging(stores: &Stores) {
    let store = &stores.local;
    for location in ["scan-root/.writes", "scan-root/.writes/x"] {
        assert!(matches!(
            store.create(location, Bytes::new()).await,
            Err(StorageError::InvalidLocation(_))
        ));
    }
    assert!(matches!(
        store.create_multipart("scan-root/.writes/y").await,
        Err(StorageError::InvalidLocation(_))
    ));
    assert!(matches!(
        store.list("../", None).await,
        Err(StorageError::InvalidLocation(_))
    ));
    store.delete("scan-root/.writes/missing").await.unwrap();
    store
        .create_multipart("scan-root/interrupted")
        .await
        .unwrap();
    fs::write(
        stores.directory.path().join("scan-root/.writes/crashed"),
        b"partial",
    )
    .unwrap();
}

#[tokio::test]
async fn orphan_scan_keeps_bytes_a_row_names() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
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
        &StorageSettings::default(),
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
    assert_membership_failure_keeps_objects(&fixture, store, observed, &location).await;
    fixture.db.close().await;
}

#[tokio::test]
async fn hour_rows_are_purged_before_day_rows() {
    let injected = Location::ext("ext/hour/during-day").unwrap();
    let clock = Arc::new(TestClock::at(SystemTime::now()));
    let fixture = Fixture::new(ScopeKind::Version, Some((injected.clone(), clock.clone()))).await;
    let service = object_store().await.unwrap();
    let store = ObservedStore::new(store(&service).await, None);
    let job = fixture.job(store.clone());
    let runner = fixture.start(vec![Arc::new(job)]).await;
    let sentinel = fixture.sentinel().await;
    until(async || fixture.done(&sentinel).await).await;
    store.deletes.lock().unwrap().clear();
    let day = scope();
    fixture.rows(day, 1_001).await;
    fixture.erase(day, PurgeClass::Day).await;
    let hour = Location::ext("ext/hour/first").unwrap();
    bytes(
        &fixture.db.database,
        &hour,
        PurgeClass::Hour,
        support::database_now(&fixture.db.database).await,
    )
    .await;
    sleep(Duration::from_secs(3)).await;
    fixture.clock.advance(Duration::from_secs(5));
    until(async || pending(&fixture.db.database).await == 0).await;
    runner.stop().await;
    assert_eq!(
        *store.deletes.lock().unwrap(),
        vec![hour.as_str(), injected.as_str()]
    );
    assert_eq!(pending(&fixture.db.database).await, 0);
    assert_eq!(*fixture.records.trace.lock().unwrap(), vec![day.id, day.id]);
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
    let fixture = Fixture::new(ScopeKind::Version, None).await;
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
    let second_gate = Gate::new();
    let second_store = ObservedStore::new(store.inner.clone(), Some(second_gate.clone()));
    let second = fixture.job(second_store.clone());
    let second_worker = fixture.start(vec![Arc::new(second)]).await;
    timeout(TIMEOUT, second_gate.entered.notified())
        .await
        .unwrap();
    let mut stopping = tokio::spawn(worker.stop());
    assert!(
        timeout(Duration::from_millis(50), &mut stopping)
            .await
            .is_err()
    );
    gate.release.notify_one();
    timeout(TIMEOUT, stopping).await.unwrap().unwrap();
    assert_eq!(pending(&fixture.db.database).await, 1);
    assert_claim_held(&fixture).await;
    second_gate.release.notify_one();
    until(async || pending(&fixture.db.database).await == 0).await;
    second_worker.stop().await;
    assert_eq!(pending(&fixture.db.database).await, 0);
    assert_claim_attempts(&fixture).await;
    assert!(service.uploads(location.as_str()).await.unwrap().is_empty());
    assert_eq!(store.deletes.lock().unwrap().len(), 1);
    assert_eq!(second_store.deletes.lock().unwrap().len(), 1);
    assert_delete_timeout_yields(&fixture, second_store.inner.clone()).await;
    fixture.db.close().await;
}

#[tokio::test]
async fn large_scope_splits_into_child_rows() {
    let gate = Gate::new();
    let injected = Location::ext("ext/split/hour").unwrap();
    let fixture = Fixture::new(
        ScopeKind::Version,
        Some((injected, Arc::new(TestClock::at(SystemTime::UNIX_EPOCH)))),
    )
    .await;
    let service = object_store().await.unwrap();
    let store = ObservedStore::new(store(&service).await, Some(gate.clone()));
    let scope = scope();
    fixture.rows(scope, 10_002).await;
    fixture.erase(scope, PurgeClass::Day).await;
    sleep(Duration::from_secs(3)).await;
    fixture.clock.advance(Duration::from_secs(3));
    let first = fixture.job(store.clone());
    let worker = fixture.start(vec![Arc::new(first)]).await;
    timeout(TIMEOUT, gate.entered.notified()).await.unwrap();
    assert!(count(&fixture.db.database, "purge_rows", Some("done_at")).await >= 3);
    assert_parent_waits(&fixture).await;
    let other = support::Records::new(ScopeKind::Version, None);
    let mut functions = purge_functions();
    functions.push(other.clone());
    let registry = ErasureRegistry::new(functions, Vec::new()).unwrap();
    let second = PurgeJob::new(
        store,
        registry,
        fixture.clock.clone(),
        provider_meter(),
        (&StorageSettings::default(), DeletionLate::default()),
    );
    let second_worker = fixture.start(vec![Arc::new(second.clone())]).await;
    {
        timeout(TIMEOUT, async {
            while other.trace.lock().unwrap().is_empty() {
                yield_now().await;
            }
        })
        .await
        .unwrap();
    }
    until(async || done_children(&fixture).await > 0).await;
    second_worker.stop().await;
    assert_parent_waits(&fixture).await;
    retain_done_child(&fixture, scope).await;
    gate.release.notify_one();
    until(async || pending(&fixture.db.database).await == 0).await;
    worker.stop().await;
    assert!(!fixture.records.trace.lock().unwrap().is_empty());
    assert!(!other.trace.lock().unwrap().is_empty());
    assert_eq!(count(&fixture.db.database, "owned", None).await, 0);
    assert_eq!(pending(&fixture.db.database).await, 0);
    fixture.db.close().await;
}

#[tokio::test]
async fn overdue_purge_rows_alert() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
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
        (&StorageSettings::default(), DeletionLate::default()),
    );
    let capture = LogCapture::new();
    let subscriber = capture.dispatch.clone();
    let runner = fixture
        .start(vec![Arc::new(LoggedJob { job, subscriber })])
        .await;
    until(async || pending(&fixture.db.database).await == 0).await;
    insert_below_threshold_rows(&fixture).await;
    let sentinel = fixture.sentinel().await;
    until(async || fixture.done(&sentinel).await).await;
    runner.stop().await;
    provider.force_flush().unwrap();
    let logs = capture.text();
    assert_eq!(logs.matches("purge target overdue").count(), 2);
    assert!(logs.contains("hour"));
    assert!(logs.contains("day"));
    assert_overdue_metrics(&exporter);
    provider.shutdown().unwrap();
    fixture.db.close().await;
}

#[tokio::test]
async fn done_purge_rows_leave_with_retention() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let service = object_store().await.unwrap();
    let scope = scope();
    fixture.erase(scope, PurgeClass::Hour).await;
    let future = Location::ext("ext/retention/future").unwrap();
    bytes(
        &fixture.db.database,
        &future,
        PurgeClass::Day,
        fixture.clock.now() + Duration::from_secs(3_600),
    )
    .await;
    let done = Location::ext("ext/retention/done").unwrap();
    bytes(
        &fixture.db.database,
        &done,
        PurgeClass::Hour,
        fixture.clock.now(),
    )
    .await;
    sleep(Duration::from_secs(3)).await;
    fixture.clock.advance(Duration::from_secs(3));
    let runner = fixture
        .start(vec![Arc::new(fixture.job(store(&service).await))])
        .await;
    until(async || pending(&fixture.db.database).await == 1).await;
    assert!(fixture.done(&done).await);
    runner.stop().await;
    let rules = retention_rules();
    sleep(Duration::from_secs(1)).await;
    let observed = ObservedStore::new(store(&service).await, None);
    let scan = OrphanScan::new(
        observed.clone(),
        fixture.registry.clone(),
        Root::new("retention").unwrap(),
        fixture.clock.clone(),
        &StorageSettings::default(),
    );
    let runner = fixture
        .start(vec![
            Arc::new(RetentionJob::new(rules, Arc::new(SystemClock))),
            Arc::new(scan),
            Arc::new(fixture.job(observed.clone())),
        ])
        .await;
    timeout(TIMEOUT, observed.swept.notified()).await.unwrap();
    until(async || count(&fixture.db.database, "purge_rows", None).await == 1).await;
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

#[tokio::test]
async fn storage_errors_preserve_database_timeouts_and_allow_retry() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let erasures = [Erasure {
        scope: scope(),
        tenant_id: None,
        space_id: None,
        cause: ErasureCause::Erasure,
        class: PurgeClass::Hour,
    }];
    let parts = ErasureParts::new();
    let holder = Database::connect(&fixture.db.options).await.unwrap();
    let held = write_tx(holder.connection()).await;
    erase(&held, &fixture.registry, &erasures, &parts)
        .await
        .unwrap();
    let (result, ()) = tokio::join!(
        fixture
            .db
            .runtime
            .write(async |tx| erase(tx, &fixture.registry, &erasures, &parts).await),
        async {
            sleep(Duration::from_millis(1500)).await;
            held.rollback().await.unwrap();
        }
    );
    assert_storage_timeout(result.unwrap_err());
    assert_eq!(
        count(&fixture.db.database, "erasure_entries", None).await,
        0
    );
    fixture
        .db
        .runtime
        .write(async |tx| erase(tx, &fixture.registry, &erasures, &parts).await)
        .await
        .unwrap();
    assert_eq!(
        count(&fixture.db.database, "erasure_entries", None).await,
        1
    );
    holder.connection().clone().close().await.unwrap();
    fixture.db.close().await;
}

struct SnapshotOwner {
    owner: Arc<support::Records>,
}

fn provider_meter() -> Meter {
    SdkMeterProvider::default().meter("storage-tests")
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
    let prior: Option<Vec<u8>> = snapshot
        .query_one(&query)
        .await
        .unwrap()
        .unwrap()
        .try_get("", "wrapped_key")
        .unwrap();
    assert_eq!(prior, before);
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
                    Alias::new("created_at"),
                    Alias::new("updated_at"),
                ])
                .from(Alias::new("purge_rows"))
                .and_where(Expr::col(Alias::new("parent_id")).is_not_null())
                .order_by(Alias::new("id"), sea_orm::Order::Asc),
        )
        .await
        .unwrap();
    assert_eq!(children.len(), 2);
    assert_child_times(fixture, &children).await;
    let first_to = format!("09999-{}", scope.id);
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
        None
    );
}

async fn assert_parent_waits(fixture: &Fixture) {
    let row = fixture
        .db
        .database
        .query_one(
            Query::select()
                .columns([Alias::new("done_at"), Alias::new("attempts")])
                .from(Alias::new("purge_rows"))
                .and_where(Expr::col(Alias::new("tombstone_id")).is_not_null()),
        )
        .await
        .unwrap()
        .unwrap();
    assert!(
        row.try_get::<Option<DateTimeWithTimeZone>>("", "done_at")
            .unwrap()
            .is_none()
    );
    assert_eq!(row.try_get::<i32>("", "attempts").unwrap(), 1);
}

async fn assert_claim_held(fixture: &Fixture) {
    let held = fixture
        .db
        .database
        .query_one(
            Query::select()
                .columns([Alias::new("done_at"), Alias::new("claimed_until")])
                .from(Alias::new("purge_rows")),
        )
        .await
        .unwrap()
        .unwrap();
    assert!(
        held.try_get::<Option<DateTimeWithTimeZone>>("", "done_at")
            .unwrap()
            .is_none()
    );
    assert!(
        SystemTime::from(
            held.try_get::<DateTimeWithTimeZone>("", "claimed_until")
                .unwrap()
        ) > fixture.clock.now()
    );
}

async fn assert_claim_attempts(fixture: &Fixture) {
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
}

async fn insert_below_threshold_rows(fixture: &Fixture) {
    for (name, class, age) in [
        ("hour-below", PurgeClass::Hour, 29 * 60),
        ("day-below", PurgeClass::Day, 11 * 3_600 + 59 * 60),
    ] {
        bytes(
            &fixture.db.database,
            &Location::ext(format!("ext/overdue/{name}")).unwrap(),
            class,
            fixture.clock.now() - Duration::from_secs(age),
        )
        .await;
    }
}

async fn assert_child_times(fixture: &Fixture, children: &[QueryResult]) {
    let parent = fixture
        .db
        .database
        .query_one(
            Query::select()
                .column(Alias::new("created_at"))
                .from(Alias::new("purge_rows"))
                .and_where(Expr::col(Alias::new("tombstone_id")).is_not_null()),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get::<DateTimeWithTimeZone>("", "created_at")
        .unwrap();
    for child in children {
        let created: DateTimeWithTimeZone = child.try_get("", "created_at").unwrap();
        let updated: DateTimeWithTimeZone = child.try_get("", "updated_at").unwrap();
        assert!(created > parent);
        assert!(updated >= created);
    }
}

fn assert_storage_timeout(error: WriteError<StorageError>) {
    let error = StorageError::from(error);
    assert!(is_database_timeout(&error));
    let context = anyhow::Error::new(error).context("the storage write timed out");
    assert!(is_database_timeout(context.as_ref()));
}

struct FailingOwner;

impl LocationOwner for FailingOwner {
    fn names<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _locations: &'a [String],
    ) -> BoxFuture<'a, Result<HashSet<String>, StorageError>> {
        async { Err(StorageError::Corrupt) }.boxed()
    }
}

struct LoggedJob {
    job: PurgeJob,
    subscriber: tracing::Dispatch,
}

impl Job for LoggedJob {
    fn key(&self) -> &str {
        self.job.key()
    }
    fn role(&self) -> ProcessRole {
        self.job.role()
    }
    fn mode(&self) -> RunMode {
        self.job.mode()
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, anyhow::Result<()>> {
        self.job
            .run(context)
            .with_subscriber(self.subscriber.clone())
            .boxed()
    }
}

async fn assert_membership_failure_keeps_objects(
    fixture: &Fixture,
    store: Arc<dyn BlobStore>,
    observed: Arc<ObservedStore>,
    location: &Location,
) {
    let untracked = Location::new(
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
        .create(untracked.as_str(), Bytes::from_static(b"untracked"))
        .await
        .unwrap();
    let registry = ErasureRegistry::new(
        Vec::new(),
        vec![fixture.records.clone(), Arc::new(FailingOwner)],
    )
    .unwrap();
    let scan = OrphanScan::new(
        observed.clone(),
        registry,
        Root::new("scan").unwrap(),
        fixture.clock.clone(),
        &StorageSettings::default(),
    );
    let runner = fixture.start(vec![Arc::new(scan)]).await;
    timeout(TIMEOUT, observed.swept.notified()).await.unwrap();
    runner.stop().await;
    assert!(store.read(untracked.as_str(), None, 32).await.is_ok());
    assert!(store.read(location.as_str(), None, 32).await.is_ok());
}

async fn done_children(fixture: &Fixture) -> i64 {
    fixture
        .db
        .database
        .query_one(
            Query::select()
                .expr_as(Expr::col(Alias::new("id")).count(), Alias::new("count"))
                .from(Alias::new("purge_rows"))
                .and_where(Expr::col(Alias::new("parent_id")).is_not_null())
                .and_where(Expr::col(Alias::new("done_at")).is_not_null()),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get("", "count")
        .unwrap()
}

async fn retain_done_child(fixture: &Fixture, scope: Scope) {
    assert_child_ranges(fixture, scope).await;
    assert!(done_children(fixture).await > 0);
    sleep(Duration::from_secs(1)).await;
    let runner = fixture
        .start(vec![Arc::new(RetentionJob::new(
            retention_rules(),
            Arc::new(SystemClock),
        ))])
        .await;
    until(async || done_children(fixture).await == 0).await;
    runner.stop().await;
    assert_parent_waits(fixture).await;
    let remaining = fixture
        .db
        .database
        .query_all(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("purge_rows"))
                .and_where(Expr::col(Alias::new("parent_id")).is_not_null()),
        )
        .await
        .unwrap();
    assert_eq!(remaining.len(), 1);
}

async fn assert_delete_timeout_yields(fixture: &Fixture, inner: Arc<dyn BlobStore>) {
    let gate = Gate::new();
    let store = ObservedStore::new(inner.clone(), Some(gate.clone()));
    let blocked = Location::ext("ext/claim/timeout").unwrap();
    bytes(
        &fixture.db.database,
        &blocked,
        PurgeClass::Hour,
        SystemTime::UNIX_EPOCH,
    )
    .await;
    let runner = fixture.start(vec![Arc::new(fixture.job(store))]).await;
    timeout(TIMEOUT, gate.entered.notified()).await.unwrap();
    let healthy = fixture.sentinel().await;
    until(async || fixture.done(&healthy).await).await;
    runner.stop().await;
    assert!(!fixture.done(&blocked).await);
    assert_eq!(pending(&fixture.db.database).await, 1);
    fixture.clock.advance(Duration::from_secs(20));
    drain(
        &fixture.job(inner),
        &fixture.db.runtime,
        &fixture.db.database,
    )
    .await;
}

async fn assert_scan_result(store: &dyn BlobStore, orphan: &Location, kept: &[&str]) {
    assert!(matches!(
        store.read(orphan.as_str(), None, 32).await,
        Err(StorageError::NotFound)
    ));
    for location in kept {
        assert_eq!(
            read_all(store.read(location, None, 32).await.unwrap())
                .await
                .unwrap(),
            b"object"
        );
    }
}

fn assert_staging_count(stores: &Stores, kind: &str, expected: usize) {
    if kind == "local" {
        assert_eq!(
            fs::read_dir(stores.directory.path().join("scan-root/.writes"))
                .unwrap()
                .count(),
            expected
        );
    }
}
