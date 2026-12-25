use std::future::pending;
use std::slice;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

use anyhow::bail;
use bytes::Bytes;
use chrono::{DateTime, Utc};
use lorebay_database::Database;
use lorebay_storage::{
    BlobStore, Erasure, ErasureCause, ErasureParts, ErasureRecord, ErasureRegistry,
    JOURNAL_ENTRY_MAX_BYTES, JournalEntry, PurgeClass, S3BlobStore, S3Config, Scope, ScopeKeys,
    ScopeKind, StorageError, covering_tombstones, purge_functions, reapply_journal,
};
use lorebay_testkit::object_store::{LockMode, TestObjectStore, object_store};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, QueryResult};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tracing::instrument::WithSubscriber;
use uuid::Uuid;
use wiremock::matchers::{body_bytes, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::erasure::support::{
    Fixture, ObservedStore, Records, count, database_now, lose_entry, mark, scope, set_mark, until,
};
use crate::helpers::{LogCapture, TIMEOUT, chain, journal_store, version_scopes};

const JOURNAL_GUARD: Duration = Duration::from_secs(8);
const JOURNAL_LOCK_XML: &str = "<ObjectLockConfiguration><ObjectLockEnabled>Enabled</ObjectLockEnabled><Rule><DefaultRetention><Mode>COMPLIANCE</Mode><Days>42</Days></DefaultRetention></Rule></ObjectLockConfiguration>";

const LOCK_NOTES_XML: &str = "<ListVersionsResult><Version><Key>!lock-00000000001-42</Key><VersionId>1</VersionId></Version></ListVersionsResult>";

const PURGE_DELAY: Duration = Duration::from_secs(3);
const MARK_LAG: Duration = Duration::from_secs(2);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[tokio::test]
async fn erasure_is_journaled_before_it_answers() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let service = journal_service().await;
    let store = ObservedStore::new(compliance_store(&service).await, None);
    assert_oversized_erasure_rolls_back(&fixture, &*store).await;
    let a = erasure(scope());
    let parts = parts();
    let first = fixture
        .erase_with(slice::from_ref(&a), &parts)
        .await
        .unwrap();
    journal_entry(&fixture.db.runtime, &*store, &first)
        .await
        .unwrap();
    let page = store.list_journal("", None).await.unwrap();
    assert_eq!(page.entries.len(), 1);
    assert!(page.cursor.is_none());
    assert_form(&fixture.db.database, &first, &[a], &parts, &page.entries[0]).await;
    assert!(journaled(&fixture.db.database, first.entry_id).await);
    store
        .append_journal(&page.entries[0].name, page.entries[0].bytes.clone())
        .await
        .unwrap();
    store.journal_failing.store(true, Ordering::SeqCst);
    journal_entry(&fixture.db.runtime, &*store, &first)
        .await
        .unwrap();
    store.journal_failing.store(false, Ordering::SeqCst);
    assert_eq!(store.list_journal("", None).await.unwrap().entries.len(), 1);
    assert_reused_tombstone_is_journaled(&fixture, &store).await;
    store.journal_failing.store(true, Ordering::SeqCst);
    let second = fixture.erase(scope(), PurgeClass::Hour).await;
    assert!(
        journal_entry(&fixture.db.runtime, &*store, &second)
            .await
            .is_err()
    );
    assert!(!journaled(&fixture.db.database, second.entry_id).await);
    let second_created = created_at(&fixture.db.database, second.entry_id).await;
    let runner = fixture
        .start(vec![Arc::new(fixture.job(store.clone()))])
        .await;
    sleep(PURGE_DELAY).await;
    fixture.clock.advance(PURGE_DELAY);
    let sentinel = fixture.sentinel().await;
    until(async || fixture.done(&sentinel).await).await;
    assert!(purged(&fixture.db.database, first.tombstone_ids[0]).await);
    assert!(!purged(&fixture.db.database, second.tombstone_ids[0]).await);
    assert!(mark(&fixture.db.database).await <= second_created);
    store.journal_failing.store(false, Ordering::SeqCst);
    until(async || {
        purged(&fixture.db.database, second.tombstone_ids[0]).await
            && mark(&fixture.db.database).await > second_created
    })
    .await;
    runner.stop().await;
    assert_eq!(store.list_journal("", None).await.unwrap().entries.len(), 4);
    assert!(journaled(&fixture.db.database, second.entry_id).await);
    assert_paging_past_delete_marker(&service).await;
    fixture.db.close().await;
}

#[tokio::test]
async fn journal_writes_entries_behind_failing_ones() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let service = journal_service().await;
    let store = ObservedStore::new(compliance_store(&service).await, None);
    let first = fixture.erase(scope(), PurgeClass::Hour).await.entry_id;
    let second = fixture.erase(scope(), PurgeClass::Hour).await.entry_id;
    let third = fixture.erase(scope(), PurgeClass::Hour).await.entry_id;
    store
        .failing_entries
        .lock()
        .unwrap()
        .extend([first, second]);
    let runner = fixture
        .start(vec![Arc::new(fixture.job(store.clone()))])
        .await;
    until(async || journaled(&fixture.db.database, third).await).await;
    assert!(!journaled(&fixture.db.database, first).await);
    assert!(!journaled(&fixture.db.database, second).await);
    store.failing_entries.lock().unwrap().clear();
    until(async || {
        journaled(&fixture.db.database, first).await
            && journaled(&fixture.db.database, second).await
    })
    .await;
    runner.stop().await;
    fixture.db.close().await;
}

#[tokio::test]
async fn journal_reapply_restores_a_lost_erasure() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let service = journal_service().await;
    let bucket = service
        .locked_bucket(LockMode::Compliance, 42)
        .await
        .unwrap();
    let store = journal_store(&service, Some(&bucket), Some(service.bucket())).await;
    let scopes = version_scopes();
    let keys = ScopeKeys::new(
        fixture.db.runtime.clone(),
        fixture.db.provider(),
        fixture.clock.clone(),
    );
    let version = scopes[3];
    let wrapped = wrapped_version_key(&fixture, &keys, &scopes).await;
    let second = scope();
    let erasures = version_erasures(&scopes, second);
    let prior = database_now(&fixture.db.database).await - Duration::from_secs(60);
    set_mark(&fixture.db.database, prior).await;
    let parts = parts();
    let (record, original_time) = erase_and_lose(
        &fixture,
        &*store,
        &erasures,
        &parts,
        &[(version, Some(wrapped)), (second, None)],
    )
    .await;
    let entry = store
        .list_journal("", None)
        .await
        .unwrap()
        .entries
        .remove(0);
    set_mark(&fixture.db.database, prior).await;
    keys.for_read(&chain(&scopes)).await.unwrap();
    let deleter = journal_store(&service, None, Some(&bucket)).await;
    deleter.delete(&entry.name).await.unwrap();
    assert_eq!(store.list_journal("", None).await.unwrap().entries.len(), 1);
    assert_unregistered_replay_is_refused(&fixture, &*store, prior).await;
    assert_eq!(
        reapply_journal(&fixture.db.runtime, &*store, &fixture.registry)
            .await
            .unwrap(),
        1
    );
    let error = keys.for_read(&chain(&scopes)).await.unwrap_err();
    let StorageError::ScopeErased(erased) = error else {
        panic!("{error:?}")
    };
    assert_eq!(erased, version);
    assert_replayed(&fixture, &record, &erasures, original_time, &parts).await;
    assert_mark_advanced(&fixture.db.database, prior).await;
    assert_replay_is_idempotent(&fixture, &*store, prior).await;
    fixture.db.close().await;
}

#[tokio::test]
async fn journal_mark_older_than_41_days_is_refused() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let service = journal_service().await;
    let store = compliance_store(&service).await;
    let erased = scope();
    let record = fixture.erase(erased, PurgeClass::Hour).await;
    journal_entry(&fixture.db.runtime, &*store, &record)
        .await
        .unwrap();
    lose_entry(&fixture.db.database, &record, &[(erased, None)]).await;
    let aged = database_now(&fixture.db.database).await - 41 * DAY - Duration::from_secs(60);
    set_mark(&fixture.db.database, aged).await;
    let error = reapply_journal(&fixture.db.runtime, &*store, &fixture.registry)
        .await
        .unwrap_err();
    let StorageError::JournalMarkExpired { mark: refused, .. } = error else {
        panic!("{error:?}")
    };
    assert_eq!(refused, aged);
    assert_eq!(
        count(&fixture.db.database, "erasure_entries", None).await,
        0
    );
    assert_eq!(mark(&fixture.db.database).await, aged);
    set_mark(
        &fixture.db.database,
        database_now(&fixture.db.database).await - 40 * DAY,
    )
    .await;
    assert_eq!(
        reapply_journal(&fixture.db.runtime, &*store, &fixture.registry)
            .await
            .unwrap(),
        1
    );
    fixture.db.close().await;
}

#[tokio::test]
async fn journal_bucket_without_compliance_lock_offers_no_journal() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let service = journal_service().await;
    assert_refused_configurations(&service).await;
    let accepted = service
        .locked_bucket(LockMode::Compliance, 365)
        .await
        .unwrap();
    assert!(
        journal_store(&service, Some(&accepted), Some(service.bucket()))
            .await
            .capabilities()
            .erasure_journal
            .is_some()
    );
    let store = journal_store(&service, Some(service.bucket()), Some(service.bucket())).await;
    assert!(matches!(
        store.append_journal("unused", Bytes::new()).await,
        Err(StorageError::Unsupported(_))
    ));
    assert!(matches!(
        store.list_journal("", None).await,
        Err(StorageError::Unsupported(_))
    ));
    let prior = database_now(&fixture.db.database).await - Duration::from_secs(60);
    set_mark(&fixture.db.database, prior).await;
    let record = fixture.erase(scope(), PurgeClass::Hour).await;
    journal_entry(&fixture.db.runtime, &*store, &record)
        .await
        .unwrap();
    assert!(!journaled(&fixture.db.database, record.entry_id).await);
    let runner = fixture
        .start(vec![Arc::new(fixture.job(store.clone()))])
        .await;
    until(async || purged(&fixture.db.database, record.tombstone_ids[0]).await).await;
    runner.stop().await;
    assert_mark_advanced(&fixture.db.database, prior).await;
    let ancient = database_now(&fixture.db.database).await - 50 * DAY;
    set_mark(&fixture.db.database, ancient).await;
    assert_eq!(
        reapply_journal(&fixture.db.runtime, &*store, &fixture.registry)
            .await
            .unwrap(),
        0
    );
    assert_eq!(mark(&fixture.db.database).await, ancient);
    fixture.db.close().await;
}

#[tokio::test]
async fn append_journal_retries_conflicts_before_confirming_entry() {
    let server = MockServer::start().await;
    let store = accepted_journal_store(&server).await;
    assert!(store.capabilities().erasure_journal.is_some());
    let conflict = ResponseTemplate::new(409).set_body_raw(
        "<Error><Code>ConditionalRequestConflict</Code></Error>",
        "application/xml",
    );
    Mock::given(method("PUT"))
        .and(path("/journal/retry"))
        .respond_with(conflict.clone())
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/journal/retry"))
        .and(header("if-none-match", "*"))
        .and(body_bytes(b"entry"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    store
        .append_journal("retry", Bytes::from_static(b"entry"))
        .await
        .unwrap();
    assert_eq!(journal_put_count(&server).await, 2);

    server.reset().await;
    Mock::given(method("PUT"))
        .and(header("if-none-match", "*"))
        .respond_with(conflict)
        .mount(&server)
        .await;
    let error = store
        .append_journal("refused", Bytes::from_static(b"entry"))
        .await
        .unwrap_err();
    assert!(matches!(error, StorageError::Conflict(_)), "{error:?}");
    assert_eq!(journal_put_count(&server).await, 3);

    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let record = fixture.erase(scope(), PurgeClass::Hour).await;
    assert!(
        journal_entry(&fixture.db.runtime, &store, &record)
            .await
            .is_err()
    );
    assert!(!journaled(&fixture.db.database, record.entry_id).await);
    assert_eq!(journal_put_count(&server).await, 6);
    fixture.db.close().await;
}

#[tokio::test]
async fn journal_connect_refuses_failed_lock_check() {
    assert_lock_check_timeout().await.unwrap();
    let server = MockServer::start().await;
    let config = fake_journal_config(&server);
    for (status, code) in [
        (503, "ServiceUnavailable"),
        (404, "ObjectLockConfigurationNotFoundError"),
        (404, "NoSuchBucket"),
    ] {
        server.reset().await;
        Mock::given(method("GET"))
            .and(path("/journal/"))
            .respond_with(ResponseTemplate::new(status).set_body_raw(
                format!("<Error><Code>{code}</Code><Message>lock check refused</Message></Error>"),
                "application/xml",
            ))
            .mount(&server)
            .await;
        let capture = LogCapture::new();
        let result = S3BlobStore::connect(&config)
            .with_subscriber(capture.dispatch.clone())
            .await;
        if code != "ObjectLockConfigurationNotFoundError" {
            assert!(
                matches!(result, Err(StorageError::Other(_))),
                "result={:?}; logs={}",
                result.as_ref().map(|store| store.capabilities()),
                capture.text()
            );
        } else {
            assert!(result.unwrap().capabilities().erasure_journal.is_none());
        }
        let logs = capture.text();
        assert!(logs.contains("ERROR"), "{logs}");
        assert!(logs.contains("journal"), "{logs}");
        assert!(logs.contains(code), "{logs}");
    }
}

#[tokio::test]
async fn reapply_journal_trusts_longer_lock_only_since_it_was_noted() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let server = MockServer::start().await;
    for (noted, accepted) in [
        // The bucket's lock was just raised to 365 days.
        (vec![], false),
        (vec![(100, 365)], true),
        // Shortened to 42 days and raised again since.
        (vec![(100, 365), (50, 42)], false),
    ] {
        server.reset().await;
        mount_journal_bucket(&server, 365, &noted).await;
        let store = S3BlobStore::connect(&fake_journal_config(&server))
            .await
            .unwrap();
        let mark = database_now(&fixture.db.database).await - 60 * DAY;
        set_mark(&fixture.db.database, mark).await;
        let replayed = reapply_journal(&fixture.db.runtime, &store, &fixture.registry).await;
        assert_eq!(replayed.is_ok(), accepted, "{noted:?}: {replayed:?}");
    }
    fixture.db.close().await;
}

/// A journal bucket locked for `lock` days, holding no entry and a lock note for each
/// `(days ago, lock days)`.
async fn mount_journal_bucket(server: &MockServer, lock: u32, noted: &[(u64, u32)]) {
    let notes: String = noted
        .iter()
        .map(|(age, days)| {
            let at = SystemTime::now() - u32::try_from(*age).unwrap() * DAY;
            let at = at.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
            format!("<Version><Key>!lock-{at:011}-{days}</Key><VersionId>1</VersionId></Version>")
        })
        .collect();
    let lock = JOURNAL_LOCK_XML.replace("<Days>42</Days>", &format!("<Days>{lock}</Days>"));
    Mock::given(method("GET"))
        .and(path("/journal/"))
        .and(query_param("prefix", "!lock-"))
        .respond_with(versions_xml(&notes))
        .with_priority(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/journal/"))
        .and(query_param("object-lock", ""))
        .respond_with(ResponseTemplate::new(200).set_body_raw(lock, "application/xml"))
        .with_priority(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/journal/"))
        .respond_with(versions_xml(""))
        .mount(server)
        .await;
    Mock::given(method("PUT"))
        .respond_with(ResponseTemplate::new(200))
        .mount(server)
        .await;
}

fn versions_xml(versions: &str) -> ResponseTemplate {
    let body = format!("<ListVersionsResult>{versions}</ListVersionsResult>");
    ResponseTemplate::new(200).set_body_raw(body, "application/xml")
}

async fn accepted_journal_store(server: &MockServer) -> S3BlobStore {
    mount_journal_bucket(server, 42, &[(0, 42)]).await;
    let config = fake_journal_config(server);
    S3BlobStore::connect(&config).await.unwrap()
}

fn fake_journal_config(server: &MockServer) -> S3Config {
    S3Config::builder()
        .bucket("objects")
        .journal_bucket("journal")
        .endpoint(server.uri())
        .region("us-east-1")
        .access_key_id("fake-access-key".to_owned())
        .secret_access_key("fake-secret-key".to_owned())
        .build()
}

async fn journal_put_count(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.method == "PUT")
        .count()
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

fn parts() -> ErasureParts {
    ErasureParts::from([(
        "fixture.records".to_owned(),
        json!({"ids": [Uuid::now_v7()]}),
    )])
}

fn version_erasures(scopes: &[Scope], second: Scope) -> Vec<Erasure> {
    [scopes[3], second]
        .into_iter()
        .map(|scope| Erasure {
            tenant_id: Some(scopes[0].id),
            space_id: Some(scopes[1].id),
            ..erasure(scope)
        })
        .collect()
}

async fn compliance_store(service: &TestObjectStore) -> Arc<dyn BlobStore> {
    let bucket = service
        .locked_bucket(LockMode::Compliance, 42)
        .await
        .unwrap();
    let store = journal_store(service, Some(&bucket), Some(service.bucket())).await;
    assert!(
        store.capabilities().erasure_journal.is_some(),
        "compliance bucket has no erasure journal"
    );
    store
}

async fn entry_row(db: &DatabaseConnection, id: Uuid) -> QueryResult {
    db.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new("erasure_entries"))
            .and_where(Expr::col(Alias::new("id")).eq(id)),
    )
    .await
    .unwrap()
    .unwrap()
}

async fn journaled(db: &DatabaseConnection, id: Uuid) -> bool {
    entry_row(db, id)
        .await
        .try_get::<Option<DateTimeWithTimeZone>>("", "journaled_at")
        .unwrap()
        .is_some()
}

async fn created_at(db: &DatabaseConnection, id: Uuid) -> SystemTime {
    entry_row(db, id)
        .await
        .try_get::<DateTimeWithTimeZone>("", "created_at")
        .unwrap()
        .into()
}

async fn purge_row(db: &DatabaseConnection, tombstone: Uuid) -> QueryResult {
    db.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new("purge_rows"))
            .and_where(Expr::col(Alias::new("tombstone_id")).eq(tombstone)),
    )
    .await
    .unwrap()
    .unwrap()
}

async fn purged(db: &DatabaseConnection, tombstone: Uuid) -> bool {
    purge_row(db, tombstone)
        .await
        .try_get::<Option<DateTimeWithTimeZone>>("", "done_at")
        .unwrap()
        .is_some()
}

async fn key_row(db: &DatabaseConnection, scope: Scope) -> QueryResult {
    assert_eq!(scope.kind, ScopeKind::Version);
    db.query_one(
        Query::select()
            .column(Asterisk)
            .from(Alias::new("scope_keys"))
            .and_where(Expr::col(Alias::new("scope_kind")).eq("version"))
            .and_where(Expr::col(Alias::new("scope_id")).eq(scope.id)),
    )
    .await
    .unwrap()
    .unwrap()
}

async fn assert_mark_advanced(db: &DatabaseConnection, prior: SystemTime) {
    let current = mark(db).await;
    assert!(current > prior);
    assert!(current <= database_now(db).await - MARK_LAG);
}

async fn assert_replay_is_idempotent(fixture: &Fixture, store: &dyn BlobStore, prior: SystemTime) {
    let before = mark(&fixture.db.database).await;
    set_mark(&fixture.db.database, prior).await;
    assert_eq!(
        reapply_journal(&fixture.db.runtime, store, &fixture.registry)
            .await
            .unwrap(),
        0
    );
    assert!(mark(&fixture.db.database).await >= before);
    assert_eq!(fixture.records.replayed.lock().unwrap().len(), 1);
}

async fn wrapped_version_key(fixture: &Fixture, keys: &ScopeKeys, scopes: &[Scope]) -> Vec<u8> {
    keys.for_write(&chain(scopes)).await.unwrap();
    key_row(&fixture.db.database, scopes[3])
        .await
        .try_get::<Option<Vec<u8>>>("", "wrapped_key")
        .unwrap()
        .unwrap()
}

async fn erase_and_lose(
    fixture: &Fixture,
    store: &dyn BlobStore,
    erasures: &[Erasure],
    parts: &ErasureParts,
    restore: &[(Scope, Option<Vec<u8>>)],
) -> (ErasureRecord, SystemTime) {
    let record = fixture.erase_with(erasures, parts).await.unwrap();
    let time = created_at(&fixture.db.database, record.entry_id).await;
    journal_entry(&fixture.db.runtime, store, &record)
        .await
        .unwrap();
    lose_entry(&fixture.db.database, &record, restore).await;
    (record, time)
}

#[expect(clippy::panic, reason = "unexpected replay errors fail the scenario")]
async fn assert_unregistered_replay_is_refused(
    fixture: &Fixture,
    store: &dyn BlobStore,
    prior: SystemTime,
) {
    for (functions, expected) in [
        (
            purge_functions(),
            "unregistered erasure part: fixture.records",
        ),
        (
            vec![Records::new(ScopeKind::Tenant, None)],
            "unregistered erasure pair",
        ),
    ] {
        let registry = ErasureRegistry::new(functions, vec![]).unwrap();
        let error = reapply_journal(&fixture.db.runtime, store, &registry)
            .await
            .unwrap_err();
        let StorageError::InvalidScope(reason) = error else {
            panic!("{error:?}")
        };
        assert_eq!(reason, expected);
        assert_eq!(
            count(&fixture.db.database, "erasure_entries", None).await,
            0
        );
        assert_eq!(
            count(&fixture.db.database, "erasure_tombstones", None).await,
            0
        );
        assert_eq!(count(&fixture.db.database, "purge_rows", None).await, 0);
        assert_eq!(mark(&fixture.db.database).await, prior);
        assert!(fixture.records.replayed.lock().unwrap().is_empty());
    }
}

#[expect(clippy::panic, reason = "unexpected size errors fail the scenario")]
async fn assert_oversized_erasure_rolls_back(fixture: &Fixture, store: &dyn BlobStore) {
    let oversized = "x".repeat(JOURNAL_ENTRY_MAX_BYTES as usize + 1);
    let parts = ErasureParts::from([("fixture.records".to_owned(), json!(oversized))]);
    let error = fixture
        .erase_with(&[erasure(scope())], &parts)
        .await
        .unwrap_err();
    let StorageError::TooLarge { limit } = error else {
        panic!("{error:?}")
    };
    assert_eq!(limit, JOURNAL_ENTRY_MAX_BYTES);
    assert_eq!(
        count(&fixture.db.database, "erasure_entries", None).await,
        0
    );
    assert_eq!(
        count(&fixture.db.database, "erasure_tombstones", None).await,
        0
    );
    let error = store
        .append_journal("oversized", Bytes::from(oversized))
        .await
        .unwrap_err();
    let StorageError::TooLarge { limit } = error else {
        panic!("{error:?}")
    };
    assert_eq!(limit, JOURNAL_ENTRY_MAX_BYTES);
}

async fn assert_reused_tombstone_is_journaled(fixture: &Fixture, store: &ObservedStore) {
    store.journal_failing.store(true, Ordering::SeqCst);
    let erased = erasure(scope());
    let parts = parts();
    let first = fixture
        .erase_with(slice::from_ref(&erased), &parts)
        .await
        .unwrap();
    assert!(
        journal_entry(&fixture.db.runtime, store, &first)
            .await
            .is_err()
    );
    assert!(!journaled(&fixture.db.database, first.entry_id).await);
    store.journal_failing.store(false, Ordering::SeqCst);
    let retry = fixture
        .erase_with(slice::from_ref(&erased), &ErasureParts::new())
        .await
        .unwrap();
    assert_ne!(retry.entry_id, first.entry_id);
    assert_eq!(retry.tombstone_ids, first.tombstone_ids);
    journal_entry(&fixture.db.runtime, store, &retry)
        .await
        .unwrap();
    assert!(journaled(&fixture.db.database, first.entry_id).await);
    let page = store.list_journal("", None).await.unwrap();
    assert!(page.cursor.is_none());
    let first_id = first.entry_id.to_string();
    let entry = page
        .entries
        .iter()
        .find(|entry| entry.name.ends_with(&first_id))
        .unwrap();
    assert_form(
        &fixture.db.database,
        &first,
        slice::from_ref(&erased),
        &parts,
        entry,
    )
    .await;
    assert!(journaled(&fixture.db.database, retry.entry_id).await);
}

async fn assert_form(
    db: &DatabaseConnection,
    record: &ErasureRecord,
    erasures: &[Erasure],
    parts: &ErasureParts,
    entry: &JournalEntry,
) {
    let time: DateTime<Utc> = created_at(db, record.entry_id).await.into();
    assert_eq!(
        entry.name,
        format!("{}-{}", time.format("%Y%m%dT%H%M%S%.6fZ"), record.entry_id)
    );
    let mut tombstones: Vec<_> = record.tombstone_ids.iter().zip(erasures).map(|(id, erasure)| json!({
        "id": id, "cause": "erasure", "class": "hour", "scope_kind": "version",
        "scope_id": erasure.scope.id, "tenant_id": erasure.tenant_id, "space_id": erasure.space_id,
    })).collect();
    tombstones.sort_by_key(|form| form["id"].as_str().unwrap().to_owned());
    assert_eq!(
        serde_json::from_slice::<Value>(&entry.bytes).unwrap(),
        json!({
            "version": 1, "id": record.entry_id, "created_at": time.format("%Y-%m-%dT%H:%M:%S%.6fZ").to_string(),
            "parts": parts, "tombstones": tombstones,
        })
    );
}

async fn assert_replayed(
    fixture: &Fixture,
    record: &ErasureRecord,
    erasures: &[Erasure],
    time: SystemTime,
    parts: &ErasureParts,
) {
    let db = &fixture.db.database;
    let scopes: Vec<_> = erasures.iter().map(|erasure| erasure.scope).collect();
    let mut found: Vec<_> = covering_tombstones(db, &scopes)
        .await
        .unwrap()
        .into_iter()
        .map(|tombstone| tombstone.id)
        .collect();
    let mut expected = record.tombstone_ids.clone();
    found.sort_unstable();
    expected.sort_unstable();
    assert_eq!(found, expected);
    for tombstone in &record.tombstone_ids {
        let row = purge_row(db, *tombstone).await;
        let due: DateTimeWithTimeZone = row.try_get("", "due_at").unwrap();
        let created: DateTimeWithTimeZone = row.try_get("", "created_at").unwrap();
        assert_eq!(SystemTime::from(created), time);
        assert_eq!(SystemTime::from(due), time + PURGE_DELAY);
    }
    assert_eq!(created_at(db, record.entry_id).await, time);
    assert!(journaled(db, record.entry_id).await);
    let row = key_row(db, erasures[1].scope).await;
    assert!(
        row.try_get::<Option<Vec<u8>>>("", "wrapped_key")
            .unwrap()
            .is_none()
    );
    assert_eq!(
        row.try_get::<Option<Uuid>>("", "tenant_id").unwrap(),
        erasures[1].tenant_id
    );
    assert_eq!(
        row.try_get::<Option<Uuid>>("", "space_id").unwrap(),
        erasures[1].space_id
    );
    assert_eq!(
        *fixture.records.replayed.lock().unwrap(),
        vec![parts["fixture.records"].clone()]
    );
}

async fn assert_paging_past_delete_marker(service: &TestObjectStore) {
    let bucket = service
        .locked_bucket(LockMode::Compliance, 42)
        .await
        .unwrap();
    let store = journal_store(service, Some(&bucket), Some(service.bucket())).await;
    let names: Vec<_> = (0..33)
        .map(|index| format!("20000101T000000.{index:06}Z-{}", Uuid::now_v7()))
        .collect();
    for name in &names {
        store
            .append_journal(name, Bytes::from_static(b"entry"))
            .await
            .unwrap();
    }
    let deleter = journal_store(service, None, Some(&bucket)).await;
    deleter.delete(&names[31]).await.unwrap();
    store
        .append_journal(&names[31], Bytes::from_static(b"replacement"))
        .await
        .unwrap();
    let first = store.list_journal("", None).await.unwrap();
    assert_eq!(first.entries.len(), 31);
    assert!(
        first
            .entries
            .iter()
            .all(|entry| entry.bytes == b"entry"[..])
    );
    let mut cursor = first.cursor;
    assert!(cursor.is_some());
    let mut found: Vec<_> = first.entries.into_iter().map(|entry| entry.name).collect();
    let mut pages = 1;
    while let Some(next) = cursor {
        let page = store.list_journal("", Some(&next)).await.unwrap();
        assert!(page.entries.iter().all(|entry| entry.bytes == b"entry"[..]));
        found.extend(page.entries.into_iter().map(|entry| entry.name));
        cursor = page.cursor;
        pages += 1;
    }
    assert!(pages >= 2);
    assert_eq!(found, names);
}

#[expect(
    clippy::panic,
    reason = "unexpected configuration errors fail the scenario"
)]
async fn assert_refused_configurations(service: &TestObjectStore) {
    let governance = service
        .locked_bucket(LockMode::Governance, 42)
        .await
        .unwrap();
    let short = service
        .locked_bucket(LockMode::Compliance, 30)
        .await
        .unwrap();
    let compliance = service
        .locked_bucket(LockMode::Compliance, 42)
        .await
        .unwrap();
    for journal in [
        None,
        Some(service.bucket()),
        Some(&governance),
        Some(&short),
    ] {
        let capture = LogCapture::new();
        let store = journal_store(service, journal, Some(service.bucket()))
            .with_subscriber(capture.dispatch.clone())
            .await;
        assert!(store.capabilities().erasure_journal.is_none());
        let logs = capture.text();
        assert!(logs.contains("ERROR"), "{logs}");
        assert!(
            logs.contains(journal.unwrap_or("storage.s3.journal_bucket")),
            "{logs}"
        );
    }
    let capture = LogCapture::new();
    let store = journal_store(service, Some(&compliance), None)
        .with_subscriber(capture.dispatch.clone())
        .await;
    assert!(store.capabilities().erasure_journal.is_none());
    let logs = capture.text();
    assert!(logs.contains("ERROR"), "{logs}");
    assert!(logs.contains("storage.s3.bucket"), "{logs}");
    let error = store
        .append_journal("unused", Bytes::new())
        .await
        .unwrap_err();
    let StorageError::NotConfigured(key) = error else {
        panic!("{error:?}")
    };
    assert_eq!(key, "storage.s3.bucket");
    let error = store.list_journal("", None).await.unwrap_err();
    let StorageError::NotConfigured(key) = error else {
        panic!("{error:?}")
    };
    assert_eq!(key, "storage.s3.bucket");
}

#[expect(
    clippy::print_stderr,
    reason = "captured journal timing is printed with a failed scenario"
)]
async fn journal_entry(
    database: &Database,
    store: &dyn BlobStore,
    record: &ErasureRecord,
) -> Result<(), StorageError> {
    let started = Instant::now();
    let result = lorebay_storage::journal_entry(database, store, record).await;
    eprintln!(
        "journal write {}: elapsed {:?}; result {result:?}",
        record.entry_id,
        started.elapsed()
    );
    result
}

#[expect(
    clippy::print_stderr,
    reason = "captured service readiness is printed with a failed scenario"
)]
async fn journal_service() -> TestObjectStore {
    let started = Instant::now();
    let service = object_store().await.unwrap();
    eprintln!("S3 test service acquired after {:?}", started.elapsed());
    service
}

#[tokio::test]
async fn reapply_journal_refuses_timed_out_reads() {
    let fixture = Fixture::new(ScopeKind::Version, None).await;
    let (config, stalled, server) = stalled_journal(JournalStall::Listing).await;
    let store = S3BlobStore::connect(&config).await.unwrap();
    let mut replay = Box::pin(reapply_journal(
        &fixture.db.runtime,
        &store,
        &fixture.registry,
    ));
    tokio::select! {
        _ = stalled.notified() => {},
        result = &mut replay => panic!("replay finished before the held call: {result:?}"),
        _ = sleep(TIMEOUT) => panic!("journal call did not arrive"),
    }
    let error = timeout(JOURNAL_GUARD, replay).await.unwrap().unwrap_err();
    assert!(
        format!("{error:#}").contains("journal listing timed out"),
        "{error:#}"
    );
    server.abort();
    let _ = server.await;
    fixture.db.close().await;
}

#[derive(Clone, Copy, Debug)]
enum JournalStall {
    Listing,
    Lock,
}

async fn stalled_journal(step: JournalStall) -> (S3Config, Arc<Notify>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = S3Config::builder()
        .bucket("objects")
        .journal_bucket("journal")
        .endpoint(format!("http://{}", listener.local_addr().unwrap()))
        .region("us-east-1")
        .access_key_id("fake-access-key".to_owned())
        .secret_access_key("fake-secret-key".to_owned())
        .build();
    let stalled = Arc::new(Notify::new());
    let observed = stalled.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                head.push(socket.read_u8().await.unwrap());
            }
            let head = String::from_utf8_lossy(&head);
            // Connecting reads the lock and its notes; only the entry listing stalls.
            let answer = [
                ("object-lock", JOURNAL_LOCK_XML),
                ("prefix=", LOCK_NOTES_XML),
            ]
            .into_iter()
            .find(|(query, _)| head.contains(query));
            if matches!(step, JournalStall::Listing)
                && let Some((_, body)) = answer
            {
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(response.as_bytes()).await.unwrap();
            } else {
                observed.notify_one();
                pending::<()>().await;
            }
        }
    });
    (config, stalled, server)
}

async fn assert_lock_check_timeout() -> anyhow::Result<()> {
    let (config, stalled, server) = stalled_journal(JournalStall::Lock).await;
    let capture = LogCapture::new();
    let connecting = S3BlobStore::connect(&config).with_subscriber(capture.dispatch.clone());
    tokio::pin!(connecting);
    tokio::select! {
        _ = stalled.notified() => {},
        result = &mut connecting => bail!("connect finished before the held call: {:?}", result.err()),
        _ = sleep(TIMEOUT) => bail!("lock check did not arrive"),
    }
    let error = timeout(JOURNAL_GUARD, connecting).await?.err().unwrap();
    let expected = "Object Lock check timed out";
    assert!(format!("{error:#}").contains(expected), "{error:#}");
    let logs = capture.text();
    assert_eq!(logs.matches("ERROR").count(), 1, "{logs}");
    assert!(
        logs.contains("bucket=journal") && logs.contains(expected),
        "{logs}"
    );
    server.abort();
    let _ = server.await;
    Ok(())
}
