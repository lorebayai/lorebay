use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    DeletionLate, Erasure, ErasureCause, ErasureParts, ErasureRegistry, GeneratedKey, KeyMaterial,
    KeyProvider, KeyProviderCapabilities, KeyProviderError, LocalKeyFile, Location, PurgeClass,
    PurgeJob, ReadGuard, Scope, ScopeKey, ScopeKeys, ScopeKind, StorageError,
    TOKEN_SIGNING_CONTEXT, WrappedKey, erase, erase_export_keys, key_call, lock_scope_for_publish,
    open, purge_functions, seal,
};
use opentelemetry::metrics::MeterProvider;
use opentelemetry_sdk::metrics::SdkMeterProvider;
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use tokio::runtime::Builder;
use tokio::sync::oneshot;
use tokio::task::{spawn_blocking, yield_now};
use tokio::time::{advance, resume, sleep, timeout};
use tracing::instrument::WithSubscriber;
use tracing::subscriber::set_default;
use uuid::Uuid;

use super::erasure::support::{database_now, drain, write_tx};
use super::helpers::{
    KeyDatabase, LogWriter, TIMEOUT, TestClock, chain, chunks, local_store, read_all,
    version_scopes,
};

lorebay_testkit::conformance_key_provider!(local_key_file);

async fn local_key_file() -> Result<(Arc<dyn KeyProvider>, TempDir)> {
    let directory = tempdir()?;
    let provider = LocalKeyFile::new(Some(directory.path().join("keys")));
    Ok((Arc::new(provider), directory))
}

#[test]
fn open_waits_for_disk_and_keeps_shared_keys_in_memory() {
    let runtime = Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .max_blocking_threads(1)
        .build()
        .unwrap();
    let directory = tempdir().unwrap();
    let path = directory.path().join("keys");
    let keys = [
        LocalKeyFile::new(Some(path.clone())),
        LocalKeyFile::new(Some(path.clone())),
    ];
    let output = Arc::new(Mutex::new(Vec::new()));
    let captured = output.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .with_writer(move || LogWriter(captured.clone()))
        .without_time()
        .with_ansi(false)
        .finish();
    let _subscriber = set_default(subscriber);
    runtime.block_on(async {
        let release = hold_blocking_thread().await;
        let opening = keys
            .clone()
            .map(|keys| tokio::spawn(async move { keys.open().await }));
        yield_now().await;
        advance(Duration::from_secs(5)).await;
        for _ in 0..10 {
            yield_now().await;
            if String::from_utf8_lossy(&output.lock().unwrap()).contains("waiting for the disk") {
                break;
            }
        }
        let logs = String::from_utf8(output.lock().unwrap().clone()).unwrap();
        assert!(
            logs.contains("waiting for the disk to read or write the key file"),
            "{logs}"
        );
        assert!(logs.contains(&path.display().to_string()), "{logs}");
        resume();
        release.send(()).unwrap();
        for task in opening {
            timeout(TIMEOUT, task).await.unwrap().unwrap().unwrap();
        }
        let release = hold_blocking_thread().await;
        let material = KeyMaterial::new(vec![42; 137]);
        let wrapped = key_call(TIMEOUT, || keys[0].wrap(TOKEN_SIGNING_CONTEXT, &material))
            .await
            .unwrap();
        let unwrapped = timeout(TIMEOUT, keys[1].unwrap(TOKEN_SIGNING_CONTEXT, &wrapped))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(unwrapped.expose(), material.expose());
        release.send(()).unwrap();
    });
}

async fn hold_blocking_thread() -> mpsc::Sender<()> {
    let (release, gate) = mpsc::channel();
    let (started, waiting) = oneshot::channel();
    spawn_blocking(move || {
        started.send(()).unwrap();
        let _ = gate.recv();
    });
    waiting.await.unwrap();
    release
}

#[tokio::test]
async fn key_wrapped_before_rotation_still_unwraps() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("keys");
    let provider = LocalKeyFile::new(Some(path.clone()));
    let generated = provider.generate("tenant:a").await.unwrap();
    let mut document: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let first = Uuid::parse_str(document["current"].as_str().unwrap()).unwrap();
    assert_eq!(generated.wrapped.master_key_id, first);
    assert_eq!(first.get_version_num(), 7);
    let second = Uuid::now_v7();
    let mut master = document["masters"][0].clone();
    master["id"] = json!(second);
    master["key"] = json!("AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=");
    document["masters"].as_array_mut().unwrap().push(master);
    document["current"] = json!(second);
    fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
    let rotated = LocalKeyFile::new(Some(path.clone()));
    let opened = rotated
        .unwrap("tenant:a", &generated.wrapped)
        .await
        .unwrap();
    assert_eq!(opened.expose(), generated.key.expose());
    let signing = KeyMaterial::new(vec![42; 137]);
    let wrapped = rotated.wrap(TOKEN_SIGNING_CONTEXT, &signing).await.unwrap();
    assert_eq!(wrapped.master_key_id, second);
    assert_eq!(
        rotated
            .unwrap(TOKEN_SIGNING_CONTEXT, &wrapped)
            .await
            .unwrap()
            .expose(),
        signing.expose()
    );
    assert_ne!(
        rotated
            .wrap(TOKEN_SIGNING_CONTEXT, &signing)
            .await
            .unwrap()
            .bytes,
        wrapped.bytes
    );
    assert_eq!(format!("{opened:?}"), "[redacted]");
    let Err(KeyProviderError::UnknownMaster(id)) =
        provider.unwrap(TOKEN_SIGNING_CONTEXT, &wrapped).await
    else {
        panic!("expected the rotated master to be unknown to the earlier provider");
    };
    assert_eq!(id, second);
    for broken in [
        json!({"version":2,"current":second,"masters":document["masters"]}),
        json!({"version":1,"current":second,"masters":[]}),
        json!({"version":1,"current":second,"masters":[document["masters"][1],document["masters"][1]]}),
    ] {
        fs::write(&path, serde_json::to_vec(&broken).unwrap()).unwrap();
        assert_key_file(
            LocalKeyFile::new(Some(path.clone()))
                .generate("tenant:a")
                .await,
            &path,
        );
    }
}

#[tokio::test]
async fn for_write_persists_new_scope_keys_on_runtime_pool() {
    let fixture = KeyDatabase::new().await;
    let scope_chain = chain(&version_scopes());
    let clock = Arc::new(TestClock::new());
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        fixture.provider(),
        clock.clone(),
        &StorageSettings::default(),
    );
    assert!(matches!(
        keys.for_read(&scope_chain).await,
        Err(StorageError::ScopeErased(_))
    ));
    let output = Arc::new(Mutex::new(Vec::new()));
    let captured = output.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .with_writer(move || LogWriter(captured.clone()))
        .without_time()
        .with_ansi(false)
        .finish();
    let created = keys
        .for_write(&scope_chain)
        .with_subscriber(subscriber)
        .await
        .unwrap();
    let logs = String::from_utf8(output.lock().unwrap().clone()).unwrap();
    assert!(
        !logs.lines().any(|line| line.contains("isolation level")),
        "unexpected isolation-level warning:\n{logs}"
    );
    let reopened = ScopeKeys::new(
        fixture.runtime.clone(),
        fixture.provider(),
        clock,
        &StorageSettings::default(),
    );
    let persisted = reopened.for_read(&scope_chain).await.unwrap();
    assert_same_keys(&[created, persisted]).await;
    fixture.close().await;
}

#[tokio::test]
async fn key_is_not_made_under_an_erased_scope() {
    let fixture = KeyDatabase::new().await;
    let clock = Arc::new(TestClock::at(database_now(&fixture.database).await));
    let scopes = version_scopes();
    let provider = Arc::new(CountingProvider::new(fixture.provider()));
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        provider.clone(),
        clock.clone(),
        &StorageSettings::default(),
    );
    keys.for_write(&chain(&scopes)).await.unwrap();
    let wrapped = stored_wrap(&fixture, scopes[2]).await;
    erase_scope(&fixture, scopes[2]).await;
    let Err(StorageError::ScopeErased(scope)) = keys.for_read(&chain(&scopes)).await else {
        panic!("expected reading the erased file to fail");
    };
    assert_eq!(scope, scopes[2]);
    let mut new_child = scopes.clone();
    new_child[3].id = Uuid::now_v7();
    let Err(StorageError::ScopeErased(scope)) = keys.for_write(&chain(&new_child)).await else {
        panic!("expected the erased file to refuse its new child key");
    };
    assert_eq!(scope, scopes[2]);
    let mut sibling = scopes.clone();
    sibling[2].id = Uuid::now_v7();
    sibling[3].id = Uuid::now_v7();
    keys.for_write(&chain(&sibling)).await.unwrap();
    keys.for_read(&chain(&sibling)).await.unwrap();
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    assert_tombstone_refuses_prior_key(&fixture, &keys, &scopes, wrapped).await;
    let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
    let (_directory, blobs) = local_store("lorebay").await;
    let job = PurgeJob::new(
        blobs,
        registry,
        clock.clone(),
        SdkMeterProvider::default().meter("storage-tests"),
        (&StorageSettings::default(), DeletionLate::default()),
    );
    sleep(Duration::from_secs(3)).await;
    clock.advance(Duration::from_secs(3));
    drain(&job, &fixture.runtime, &fixture.database).await;
    let Err(StorageError::ScopeErased(scope)) = keys.for_write(&chain(&new_child)).await else {
        panic!("expected a permanent tombstone to refuse a purged scope's key");
    };
    assert_eq!(scope, scopes[2]);
    let tx = write_tx(&fixture.database).await;
    let Err(StorageError::ScopeErased(scope)) = lock_scope_for_publish(&tx, &chain(&scopes)).await
    else {
        panic!("expected publishing under the tombstone to fail");
    };
    assert_eq!(scope, scopes[2]);
    tx.rollback().await.unwrap();

    fixture.close().await;
}

#[tokio::test]
async fn purge_functions_remove_scope_keys_and_keep_siblings() {
    let fixture = KeyDatabase::new().await;
    let clock = Arc::new(TestClock::at(database_now(&fixture.database).await));
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        fixture.provider(),
        clock.clone(),
        &StorageSettings::default(),
    );
    let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
    let (_directory, blobs) = local_store("lorebay").await;
    let job = PurgeJob::new(
        blobs,
        registry,
        clock.clone(),
        SdkMeterProvider::default().meter("storage-tests"),
        (&StorageSettings::default(), DeletionLate::default()),
    );
    let mut cases = Vec::new();
    for index in 0..5 {
        let scopes: Vec<_> = [
            ScopeKind::Tenant,
            ScopeKind::Space,
            ScopeKind::Record,
            ScopeKind::File,
            ScopeKind::Version,
        ]
        .into_iter()
        .map(|kind| Scope {
            kind,
            id: Uuid::now_v7(),
        })
        .collect();
        keys.for_write(&chain(&scopes)).await.unwrap();
        let mut sibling = scopes.clone();
        sibling[index].id = Uuid::now_v7();
        for scope in &mut sibling[index + 1..] {
            scope.id = Uuid::now_v7();
        }
        keys.for_write(&chain(&sibling)).await.unwrap();
        erase_scope(&fixture, scopes[index]).await;
        cases.push((scopes, sibling));
    }
    sleep(Duration::from_secs(3)).await;
    clock.advance(Duration::from_secs(3));
    drain(&job, &fixture.runtime, &fixture.database).await;
    for (index, (scopes, sibling)) in cases.iter().enumerate() {
        assert_scope_rows(&fixture, scopes, index).await;
        keys.for_read(&chain(sibling)).await.unwrap();
        assert!(matches!(
            keys.for_read(&chain(scopes)).await,
            Err(StorageError::ScopeErased(_))
        ));
    }
    fixture.close().await;
}

#[expect(clippy::panic, reason = "an unexpected key release fails the scenario")]
async fn assert_erased_root_evicts_cache(
    fixture: &KeyDatabase,
    keys: &ScopeKeys,
    provider: &CountingProvider,
    root: Scope,
) {
    let row = fixture
        .database
        .query_one(
            Query::select()
                .columns([Alias::new("wrapped_key"), Alias::new("master_key_id")])
                .from(Alias::new("scope_keys"))
                .and_where(Expr::col(Alias::new("scope_kind")).eq("tenant"))
                .and_where(Expr::col(Alias::new("scope_id")).eq(root.id)),
        )
        .await
        .unwrap()
        .unwrap();
    let wrapped: Option<Vec<u8>> = row.try_get("", "wrapped_key").unwrap();
    let master: Option<Uuid> = row.try_get("", "master_key_id").unwrap();
    erase_scope(fixture, root).await;
    let Err(StorageError::ScopeErased(scope)) = keys.for_read(&chain(&[root])).await else {
        panic!("expected reading the erased tenant to fail");
    };
    assert_eq!(scope, root);
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    // Restoring an earlier database image is the only way to expose an incorrectly retained cached key.
    let tx = write_tx(&fixture.database).await;
    tx.execute(
        Query::update()
            .table(Alias::new("scope_keys"))
            .values([
                (Alias::new("wrapped_key"), wrapped.into()),
                (Alias::new("master_key_id"), master.into()),
            ])
            .and_where(Expr::col(Alias::new("scope_kind")).eq("tenant"))
            .and_where(Expr::col(Alias::new("scope_id")).eq(root.id)),
    )
    .await
    .unwrap();
    tx.execute(
        Query::delete()
            .from_table(Alias::new("erasure_tombstones"))
            .and_where(Expr::col(Alias::new("scope_id")).eq(root.id)),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    keys.for_read(&chain(&[root])).await.unwrap();
    assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
}

async fn erase_scope(fixture: &KeyDatabase, scope: Scope) {
    let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
    let tx = write_tx(&fixture.database).await;
    erase(
        &tx,
        &registry,
        &[Erasure {
            scope,
            tenant_id: None,
            space_id: None,
            cause: ErasureCause::Erasure,
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

struct CountingProvider {
    local: Arc<LocalKeyFile>,
    calls: AtomicUsize,
    generates: AtomicUsize,
}

impl CountingProvider {
    fn new(local: Arc<LocalKeyFile>) -> Self {
        Self {
            local,
            calls: AtomicUsize::new(0),
            generates: AtomicUsize::new(0),
        }
    }
}

impl KeyProvider for CountingProvider {
    fn capabilities(&self) -> KeyProviderCapabilities {
        self.local.capabilities()
    }

    fn generate<'a>(
        &'a self,
        context: &'a str,
    ) -> BoxFuture<'a, Result<GeneratedKey, KeyProviderError>> {
        async move {
            self.generates.fetch_add(1, Ordering::SeqCst);
            self.local.generate(context).await
        }
        .boxed()
    }

    fn unwrap<'a>(
        &'a self,
        context: &'a str,
        wrapped: &'a WrappedKey,
    ) -> BoxFuture<'a, Result<KeyMaterial, KeyProviderError>> {
        async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.local.unwrap(context, wrapped).await
        }
        .boxed()
    }

    fn wrap<'a>(
        &'a self,
        context: &'a str,
        key: &'a KeyMaterial,
    ) -> BoxFuture<'a, Result<WrappedKey, KeyProviderError>> {
        self.local.wrap(context, key)
    }
}

#[tokio::test]
async fn unwrap_refuses_key_file_others_can_read() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("keys");
    let provider = LocalKeyFile::new(Some(path.clone()));
    let generated = provider.generate("tenant:a").await.unwrap();
    fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();

    let loaded = LocalKeyFile::new(Some(path.clone()))
        .unwrap("tenant:a", &generated.wrapped)
        .await;

    assert_key_file(loaded, &path);
}

#[expect(
    clippy::panic,
    reason = "unexpected error variants must fail the scenario"
)]
fn assert_key_file<T>(result: Result<T, KeyProviderError>, expected_path: &Path) {
    let Err(KeyProviderError::KeyFile { path, .. }) = result else {
        panic!("expected a key-file error");
    };
    assert_eq!(path, expected_path);
}

async fn assert_same_keys(keys: &[ScopeKey]) {
    let location = Location::ext("ext/concurrent-key").unwrap();
    let plain = b"one persisted winner".to_vec();
    let sealed = read_all(seal(&keys[0], &location, chunks(plain.clone(), 3)))
        .await
        .unwrap();
    for key in keys {
        assert_eq!(
            read_all(open(
                key,
                &location,
                sealed.len() as u64,
                chunks(sealed.clone(), 7)
            ))
            .await
            .unwrap(),
            plain
        );
    }
}

pub(super) async fn assert_erasure_cache_contract(fixture: &KeyDatabase) {
    let scopes = version_scopes();
    let clock = Arc::new(TestClock::at(database_now(&fixture.database).await));
    let provider = Arc::new(CountingProvider::new(fixture.provider()));
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        provider.clone(),
        clock,
        &StorageSettings::default(),
    );
    keys.for_write(&chain(&scopes)).await.unwrap();
    for index in [3, 2] {
        erase_scope(fixture, scopes[index]).await;
        let mut sibling = scopes.clone();
        for scope in &mut sibling[index..] {
            scope.id = Uuid::now_v7();
        }
        keys.for_write(&chain(&sibling)).await.unwrap();
        keys.for_read(&chain(&sibling)).await.unwrap();
        assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    }
    assert_erased_root_evicts_cache(fixture, &keys, &provider, scopes[0]).await;
}

async fn stored_wrap(fixture: &KeyDatabase, scope: Scope) -> Option<Vec<u8>> {
    fixture
        .database
        .query_one(
            Query::select()
                .column(Alias::new("wrapped_key"))
                .from(Alias::new("scope_keys"))
                .and_where(Expr::col(Alias::new("scope_id")).eq(scope.id)),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get("", "wrapped_key")
        .unwrap()
}

#[expect(clippy::panic, reason = "unexpected key releases fail the scenario")]
async fn assert_tombstone_refuses_prior_key(
    fixture: &KeyDatabase,
    keys: &ScopeKeys,
    scopes: &[Scope],
    wrapped: Option<Vec<u8>>,
) {
    let tx = write_tx(&fixture.database).await;
    tx.execute(
        Query::update()
            .table(Alias::new("scope_keys"))
            .value(Alias::new("wrapped_key"), wrapped)
            .and_where(Expr::col(Alias::new("scope_id")).eq(scopes[2].id)),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let Err(StorageError::ScopeErased(erased)) = keys.for_read(&chain(scopes)).await else {
        panic!("tombstone must refuse reading an old key")
    };
    assert_eq!(erased, scopes[2]);
    let tx = write_tx(&fixture.database).await;
    let Err(StorageError::ScopeErased(erased)) = lock_scope_for_publish(&tx, &chain(scopes)).await
    else {
        panic!("tombstone must refuse publishing with an old key")
    };
    assert_eq!(erased, scopes[2]);
    tx.rollback().await.unwrap();
}

async fn assert_scope_rows(fixture: &KeyDatabase, scopes: &[Scope], expected: usize) {
    let remaining = fixture
        .database
        .query_all(
            Query::select()
                .column(Alias::new("scope_id"))
                .from(Alias::new("scope_keys"))
                .and_where(
                    Expr::col(Alias::new("scope_id")).is_in(scopes.iter().map(|scope| scope.id)),
                ),
        )
        .await
        .unwrap();
    assert_eq!(remaining.len(), expected);
}

#[tokio::test]
async fn guarded_key_release_checks_refusal_before_opening_and_respects_ancestors() {
    let fixture = KeyDatabase::new().await;
    let source = version_scopes();
    let (tenant, space) = (source[0], source[1]);
    let export = Scope {
        kind: ScopeKind::Export,
        id: Uuid::now_v7(),
    };
    let scopes = [tenant, space, export];
    let scope_chain = chain(&scopes);
    let clock = Arc::new(TestClock::new());
    let settings = StorageSettings::default();
    let seed = ScopeKeys::new(
        fixture.runtime.clone(),
        fixture.provider(),
        clock.clone(),
        &settings,
    );
    let original = seed.for_write(&scope_chain).await.unwrap();
    let provider = Arc::new(CountingProvider::new(fixture.provider()));
    let keys = ScopeKeys::new(fixture.runtime.clone(), provider.clone(), clock, &settings);
    let guard = |live, refuse| ReadGuard {
        live: Expr::val(live),
        refuse: Expr::val(refuse),
    };
    assert!(matches!(
        keys.for_read_guarded(&scope_chain, guard(true, true)).await,
        Err(StorageError::GuardRefused)
    ));
    assert!(matches!(
        keys.for_read_guarded(&scope_chain, guard(false, false))
            .await,
        Err(StorageError::NotFound)
    ));
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    let opened = keys
        .for_read_guarded(&scope_chain, guard(true, false))
        .await
        .unwrap();
    assert_same_keys(&[original, opened]).await;

    let now = DateTime::<Utc>::from(database_now(&fixture.database).await).fixed_offset();
    let tx = write_tx(&fixture.database).await;
    erase_export_keys(&tx, &[(export.id, tenant.id, Some(space.id))], now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(
        keys.for_read(&scope_chain).await,
        Err(StorageError::ScopeErased(scope)) if scope == export
    ));
    assert!(matches!(
        keys.for_read_guarded(&scope_chain, guard(true, true)).await,
        Err(StorageError::GuardRefused)
    ));

    erase_scope(&fixture, scopes[1]).await;
    assert!(matches!(
        keys.for_read_guarded(&scope_chain, guard(true, true)).await,
        Err(StorageError::ScopeErased(scope)) if scope == scopes[1]
    ));
    fixture.close().await;
}
