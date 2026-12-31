use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_jobs::RetentionJob;
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    BlobStore, Erasure, ErasureCause, ErasureParts, ErasureRegistry, Location, LocationOwner,
    ObjectKind, OrphanScan, PurgeClass, Root, Scope, ScopeKeys, ScopeKind, StorageError,
    covering_tombstones, erase, lock_scope_for_publish, open, purge_functions, retention_rules,
    seal, take_bytes, write,
};
use lorebay_testkit::object_store::object_store;
use lorebay_types::{Clock, SystemClock};
use opentelemetry::metrics::{Meter, MeterProvider};
use opentelemetry_sdk::metrics::SdkMeterProvider;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, IsolationLevel, TransactionOptions,
    TransactionTrait,
};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{TIMEOUT, chain, chunks, read_all, store, version_scopes};
use support::{
    Fixture, ObservedStore, Owned, bytes, count, drain, pending, postgres, scope, until, write_tx,
};

mod registry;
pub(super) mod support;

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

struct SnapshotOwner {
    owner: Arc<support::Records>,
}

fn provider_meter() -> Meter {
    SdkMeterProvider::default().meter("storage-tests")
}

#[tokio::test]
async fn retention_removes_done_purge_rows_only() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let scope = scope();
    fixture.erase(scope, PurgeClass::Hour).await;
    let location = Location::ext("ext/retention/done").unwrap();
    let now = fixture.clock.now();
    bytes(&fixture.db.database, &location, PurgeClass::Hour, now).await;
    finish_purge(
        &fixture.db.database,
        &location,
        Utc::now() - TimeDelta::hours(1),
    )
    .await;

    let job = RetentionJob::new(retention_rules(), Arc::new(SystemClock));
    let runner = fixture.start(vec![Arc::new(job)]).await;
    until(async || count(&fixture.db.database, "purge_rows", None).await == 1).await;
    runner.stop().await;

    assert_eq!(pending(&fixture.db.database).await, 1);
    let tombstones = covering_tombstones(&fixture.db.database, &[scope]).await;
    assert_eq!(tombstones.unwrap().len(), 1);
    fixture.db.close().await;
}

/// Marks a purge row done, as the purge job does once the bytes are gone.
async fn finish_purge(database: &DatabaseConnection, location: &Location, at: DateTime<Utc>) {
    let done = Query::update()
        .table(Alias::new("purge_rows"))
        .value(Alias::new("done_at"), at.fixed_offset())
        .and_where(Expr::col(Alias::new("location")).eq(location.as_str()))
        .to_owned();
    let tx = write_tx(database).await;
    tx.execute(&done).await.unwrap();
    tx.commit().await.unwrap();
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
            covers_record: None,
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

#[tokio::test]
async fn restore_keep_window_protects_files_and_second_release_never_shortens() {
    use lorebay_storage::RestoreMarks;
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let second = Fixture::new(ScopeKind::Version, None).await;
    let service = object_store().await.unwrap();
    let store = store(&service).await;
    let root = Root::new("scan").unwrap();
    let marks = RestoreMarks::new(store.clone(), root.clone(), Duration::from_secs(5));
    let owners = seed_owner_objects(&store, &root).await;
    fixture.clock.advance(Duration::from_micros(456));
    let now = fixture.clock.now();
    let queued = Location::ext("ext/restore/queued").unwrap();
    bytes(
        &fixture.db.database,
        &queued,
        PurgeClass::Hour,
        now + Duration::from_secs(3_600),
    )
    .await;

    let (_, keep) = hold_and_release(&fixture, &marks, Duration::from_secs(35 * 86_400)).await;
    let saved = marks.latest_keep_until().await.unwrap().unwrap();
    assert!(saved >= SystemTime::from(keep));
    assert_eq!(queued_due_at(&fixture.db.database, &queued).await, keep);
    assert_requeue_keeps_deadline(&fixture, &queued, now, keep).await;

    fixture.clock.advance(Duration::from_secs(2 * 86_400));
    run_orphan_scan(&fixture, store.clone(), root.clone()).await;
    second.clock.set(fixture.clock.now());
    let (_, second_keep) = hold_and_release(&second, &marks, Duration::from_secs(7 * 86_400)).await;
    assert!(second_keep >= keep);
    second.clock.advance(Duration::from_secs(10 * 86_400));
    run_orphan_scan(&second, store.clone(), root.clone()).await;
    for loc in &owners {
        assert!(store.read(loc.as_str(), None, 16).await.is_ok());
    }

    second.clock.advance(Duration::from_secs(25 * 86_400));
    run_orphan_scan(&second, store.clone(), root).await;
    for loc in &owners {
        assert!(matches!(
            store.read(loc.as_str(), None, 16).await,
            Err(StorageError::NotFound)
        ));
    }
    second.db.close().await;
    fixture.db.close().await;
}

async fn assert_requeue_keeps_deadline(
    fixture: &Fixture,
    queued: &Location,
    now: SystemTime,
    keep: DateTime<chrono::FixedOffset>,
) {
    use lorebay_storage::{queue_erased_bytes, record_bytes_many, take_bytes};
    use std::slice::from_ref;
    let now_tz = DateTime::<Utc>::from(now).fixed_offset();
    let tx = write_tx(&fixture.db.database).await;
    queue_erased_bytes(&tx, from_ref(queued), PurgeClass::Hour, now_tz)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(queued_due_at(&fixture.db.database, queued).await, keep);
    let tx = write_tx(&fixture.db.database).await;
    assert!(take_bytes(&tx, queued).await.unwrap());
    record_bytes_many(
        &tx,
        from_ref(queued),
        PurgeClass::Hour,
        now + Duration::from_secs(60),
        now_tz,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(queued_due_at(&fixture.db.database, queued).await, keep);
}

async fn hold_and_release(
    fixture: &Fixture,
    marks: &lorebay_storage::RestoreMarks,
    keep_for: Duration,
) -> (Uuid, DateTime<chrono::FixedOffset>) {
    use lorebay_storage::{
        ReleaseError, ReleasePlan, begin_release, check_restore, commit_release_in_tx,
        delay_queued_bytes, require_open_hold,
    };
    let now = fixture.clock.now();
    let latest = marks.latest().await.unwrap();
    let store_keep = marks
        .latest_keep_until()
        .await
        .unwrap()
        .map(|at| DateTime::<Utc>::from(at).fixed_offset());
    let hold = check_restore(&fixture.db.runtime, latest, Some(Uuid::now_v7()))
        .await
        .unwrap()
        .unwrap();
    let (keep_until, observed_seq) = match begin_release(
        &fixture.db.runtime,
        hold,
        latest,
        (now, keep_for),
        store_keep,
    )
    .await
    .unwrap()
    {
        ReleasePlan::Proceed {
            keep_until,
            observed_seq,
        } => Some((keep_until, observed_seq)),
        ReleasePlan::AlreadyReleased { .. } => None,
    }
    .unwrap();
    marks.publish_keep_until(keep_until.into()).await.unwrap();
    delay_queued_bytes(&fixture.db.runtime, hold, keep_until, 10)
        .await
        .unwrap();
    let clock = fixture.clock.clone();
    let durable = fixture.db.runtime.durable().await.unwrap();
    let (next_seq, committed) = durable
        .write(
            async |tx| -> Result<(i64, DateTime<chrono::FixedOffset>), ReleaseError> {
                require_open_hold(tx, hold).await?;
                commit_release_in_tx(
                    tx,
                    hold,
                    (clock.now(), keep_for),
                    (observed_seq, store_keep),
                )
                .await
            },
        )
        .await
        .unwrap();
    marks.publish_keep_until(committed.into()).await.unwrap();
    marks.publish_mark(next_seq).await.unwrap();
    (hold, committed)
}

async fn seed_owner_objects(store: &Arc<dyn BlobStore>, root: &Root) -> [Location; 2] {
    let tenant_obj = Location::new(
        root,
        &Scope {
            kind: ScopeKind::Tenant,
            id: Uuid::now_v7(),
        },
        ObjectKind::Versions,
        Uuid::now_v7(),
    )
    .unwrap();
    let account_obj = Location::new(
        root,
        &Scope {
            kind: ScopeKind::Account,
            id: Uuid::now_v7(),
        },
        ObjectKind::Photos,
        Uuid::now_v7(),
    )
    .unwrap();
    for loc in [&tenant_obj, &account_obj] {
        store
            .create(loc.as_str(), Bytes::from_static(b"kept"))
            .await
            .unwrap();
    }
    [tenant_obj, account_obj]
}

async fn queued_due_at(
    db: &DatabaseConnection,
    queued: &Location,
) -> DateTime<chrono::FixedOffset> {
    let due: DateTime<Utc> = db
        .query_one(
            Query::select()
                .column(Alias::new("due_at"))
                .from(Alias::new("purge_rows"))
                .and_where(Expr::col(Alias::new("location")).eq(queued.as_str())),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap();
    due.fixed_offset()
}

async fn run_orphan_scan(fixture: &Fixture, store: Arc<dyn BlobStore>, root: Root) {
    let registry = ErasureRegistry::new(Vec::new(), Vec::new()).unwrap();
    let observed = ObservedStore::new(store, None);
    let scan = OrphanScan::new(
        observed.clone(),
        registry,
        root,
        fixture.clock.clone(),
        &StorageSettings::default(),
    );
    let runner = fixture.start(vec![Arc::new(scan)]).await;
    timeout(TIMEOUT, observed.swept.notified()).await.unwrap();
    runner.stop().await;
}
