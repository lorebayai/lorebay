use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::slice::from_ref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use chrono::{DateTime, Utc};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join_all, pending};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    Config, DeletionLate, Erasure, ErasureCause, ErasureParts, ErasureRegistry, GeneratedKey,
    KeyMaterial, KeyProvider, KeyProviderCapabilities, KeyProviderError, LocalKeyFile, Location,
    PurgeClass, PurgeJob, ReadGuard, RootCache, Scope, ScopeChain, ScopeKey, ScopeKeys, ScopeKind,
    StorageError, TOKEN_SIGNING_CONTEXT, WrappedKey, default_key_provider, erase,
    erase_export_keys, lock_scope_for_publish, open, purge_functions, queue_erased_bytes,
    record_bytes, seal,
};
use opentelemetry::metrics::MeterProvider;
use opentelemetry_sdk::metrics::SdkMeterProvider;
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::time::{sleep, timeout};
use tracing::instrument::WithSubscriber;
use uuid::Uuid;

use super::erasure::support::{database_now, drain, write_tx};
use super::helpers::{
    KeyDatabase, LogWriter, TIMEOUT, TestClock, chain, chunks, local_store, read_all,
    version_scopes,
};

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
async fn generate_shares_one_private_key_file() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("keys");
    let providers: Vec<_> = (0..8)
        .map(|_| LocalKeyFile::new(Some(path.clone())))
        .collect();
    let generated = join_all(
        providers
            .iter()
            .map(|provider| provider.generate("tenant:a")),
    )
    .await;
    let generated: Vec<_> = generated.into_iter().map(Result::unwrap).collect();
    assert!(
        generated
            .iter()
            .all(|key| key.wrapped.master_key_id == generated[0].wrapped.master_key_id)
    );
    let wrapped = &generated[0].wrapped;
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o7777,
        0o600
    );
    let link = directory.path().join("link");
    symlink(&path, &link).unwrap();
    assert_key_file(
        LocalKeyFile::new(Some(link.clone()))
            .generate("tenant:a")
            .await,
        &link,
    );
    for mode in [0o644, 0o4600] {
        fs::set_permissions(&path, Permissions::from_mode(mode)).unwrap();
        assert_key_file(
            LocalKeyFile::new(Some(path.clone()))
                .unwrap("tenant:a", wrapped)
                .await,
            &path,
        );
    }
    assert!(matches!(
        default_key_provider(
            &Config::default(),
            StorageSettings::default().key_file_limit
        )
        .generate("tenant:a")
        .await,
        Err(KeyProviderError::KeyFile { .. })
    ));
    assert_eq!(Config::default().root, "lorebay");
    assert_eq!(Config::builder().build().root, "lorebay");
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
async fn concurrent_misses_on_a_root_share_one_unwrap() {
    let fixture = KeyDatabase::new().await;
    let clock = Arc::new(TestClock::new());
    let scopes = version_scopes();
    let seed = ScopeKeys::new(
        fixture.runtime.clone(),
        fixture.provider(),
        clock.clone(),
        &StorageSettings::default(),
    );
    let scope_chain = chain(&scopes);
    let created: Vec<_> = join_all((0..8).map(|_| seed.for_write(&scope_chain)))
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect();
    assert_same_keys(&created).await;
    let provider = Arc::new(CountingProvider::new(fixture.provider(), Failure::None));
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        provider.clone(),
        clock,
        &StorageSettings::default(),
    );
    for result in join_all((0..32).map(|_| keys.for_read(&scope_chain))).await {
        result.unwrap();
    }
    assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
    let mut changed_parent = scopes.clone();
    changed_parent[1].id = Uuid::now_v7();
    assert!(matches!(
        keys.for_write(&chain(&changed_parent)).await,
        Err(StorageError::InvalidScope(_))
    ));
    let Err(StorageError::ScopeErased(scope)) = keys.for_read(&chain(&changed_parent[..2])).await
    else {
        panic!("expected the invalid chain to leave its space without a key");
    };
    assert_eq!(scope, changed_parent[1]);
    fixture.close().await;
}

#[tokio::test]
async fn cached_root_is_dropped_after_five_minutes() {
    let fixture = KeyDatabase::new().await;
    let clock = Arc::new(TestClock::new());
    let root = version_scopes()[0];
    let context = format!("tenant:{}", root.id);
    let local = fixture.provider();
    let generated = local.generate(&context).await.unwrap();
    let provider = Arc::new(CountingProvider::new(local.clone(), Failure::None));
    let cache = RootCache::new(provider.clone(), clock.clone(), &StorageSettings::default());
    cache.open(&root, &generated.wrapped).await.unwrap();
    clock.advance(Duration::from_secs(299));
    cache.open(&root, &generated.wrapped).await.unwrap();
    assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
    clock.advance(Duration::from_secs(1));
    cache.open(&root, &generated.wrapped).await.unwrap();
    assert_eq!(provider.calls.load(Ordering::SeqCst), 2);
    let rewrapped = local.wrap(&context, &generated.key).await.unwrap();
    cache.open(&root, &rewrapped).await.unwrap();
    assert_eq!(provider.calls.load(Ordering::SeqCst), 3);
    cache.evict(&root);
    cache.open(&root, &rewrapped).await.unwrap();
    assert_eq!(provider.calls.load(Ordering::SeqCst), 4);
    fixture.close().await;
}

#[tokio::test]
async fn failing_unwrap_answers_keys_unavailable() {
    let directory = tempdir().unwrap();
    let local = Arc::new(LocalKeyFile::new(Some(directory.path().join("keys"))));
    let root = version_scopes()[0];
    let context = format!("tenant:{}", root.id);
    let generated = local.generate(&context).await.unwrap();
    for (failure, retry) in [
        (Failure::Throttled, 1),
        (Failure::Unavailable, 5),
        (Failure::Stalled, 5),
    ] {
        let provider = Arc::new(CountingProvider::new(local.clone(), failure));
        let cache = RootCache::new(
            provider.clone(),
            Arc::new(TestClock::new()),
            &StorageSettings::default(),
        );
        for result in join_all((0..16).map(|_| cache.open(&root, &generated.wrapped))).await {
            let error = result.unwrap_err();
            assert_eq!(error.to_string(), "storage.keys_unavailable");
            let StorageError::KeysUnavailable { retry_after, .. } = error else {
                panic!("expected a retryable key-provider failure");
            };
            assert_eq!(retry_after, Duration::from_secs(retry));
        }
        assert_eq!(provider.calls.load(Ordering::SeqCst), 2);
    }
    for failure in [
        Failure::Invalid,
        Failure::InvalidLength,
        Failure::KeyFile,
        Failure::Other,
        Failure::UnknownMaster,
    ] {
        let provider = Arc::new(CountingProvider::new(local.clone(), failure));
        let cache = RootCache::new(
            provider.clone(),
            Arc::new(TestClock::new()),
            &StorageSettings::default(),
        );
        assert_failure(
            cache.open(&root, &generated.wrapped).await.unwrap_err(),
            failure,
        );
        assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn generate_answers_typed_errors_without_publishing_a_key() {
    let fixture = KeyDatabase::new().await;
    for failure in [
        Failure::Invalid,
        Failure::InvalidLength,
        Failure::KeyFile,
        Failure::Other,
        Failure::Stalled,
        Failure::Throttled,
        Failure::Unavailable,
        Failure::UnknownMaster,
    ] {
        let provider = Arc::new(CountingProvider {
            generate_failure: failure,
            ..CountingProvider::new(fixture.provider(), Failure::None)
        });
        let keys = ScopeKeys::new(
            fixture.runtime.clone(),
            provider.clone(),
            Arc::new(TestClock::new()),
            &StorageSettings::default(),
        );
        let root = version_scopes()[0];
        let scope_chain = chain(&[root]);
        assert_failure(keys.for_write(&scope_chain).await.unwrap_err(), failure);
        let attempts = if matches!(
            failure,
            Failure::Stalled | Failure::Throttled | Failure::Unavailable
        ) {
            2
        } else {
            1
        };
        assert_eq!(provider.generates.load(Ordering::SeqCst), attempts);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
        let Err(StorageError::ScopeErased(scope)) = keys.for_read(&scope_chain).await else {
            panic!("expected the failed generation to leave its root without a key");
        };
        assert_eq!(scope, root);
    }
    assert_generated_root_needs_no_unwrap(&fixture).await;
    fixture.close().await;
}

#[tokio::test]
async fn key_is_not_made_under_an_erased_scope() {
    let fixture = KeyDatabase::new().await;
    let clock = Arc::new(TestClock::at(database_now(&fixture.database).await));
    let scopes = version_scopes();
    let provider = Arc::new(CountingProvider::new(fixture.provider(), Failure::None));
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

#[derive(Clone, Copy)]
enum Failure {
    Invalid,
    InvalidLength,
    KeyFile,
    None,
    Other,
    Stalled,
    Throttled,
    Unavailable,
    UnknownMaster,
}

struct CountingProvider {
    local: Arc<LocalKeyFile>,
    calls: AtomicUsize,
    failure: Failure,
    generates: AtomicUsize,
    generate_failure: Failure,
    gate: Option<Arc<super::erasure::support::Gate>>,
}

impl CountingProvider {
    fn new(local: Arc<LocalKeyFile>, failure: Failure) -> Self {
        Self {
            local,
            calls: AtomicUsize::new(0),
            failure,
            generates: AtomicUsize::new(0),
            generate_failure: Failure::None,
            gate: None,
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
            simulate_failure(self.generate_failure).await?;
            let mut generated = self.local.generate(context).await?;
            if matches!(self.generate_failure, Failure::InvalidLength) {
                generated.key = KeyMaterial::new(vec![0; 31]);
            }
            Ok(generated)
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
            if let Some(gate) = &self.gate {
                gate.pause().await;
            }
            simulate_failure(self.failure).await?;
            if matches!(self.failure, Failure::InvalidLength) {
                return Ok(KeyMaterial::new(vec![0; 31]));
            }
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

async fn simulate_failure(failure: Failure) -> Result<(), KeyProviderError> {
    sleep(Duration::from_millis(10)).await;
    match failure {
        Failure::Invalid => Err(KeyProviderError::InvalidKey),
        Failure::KeyFile => Err(KeyProviderError::KeyFile {
            path: "provider-keys".into(),
            reason: "invalid key file mode".to_owned(),
        }),
        Failure::InvalidLength | Failure::None => Ok(()),
        Failure::Other => Err(KeyProviderError::Other(Box::new(io::Error::other(
            "provider failure",
        )))),
        Failure::Stalled => pending().await,
        Failure::Throttled => Err(KeyProviderError::Throttled(Box::new(io::Error::other(
            "throttled",
        )))),
        Failure::Unavailable => Err(KeyProviderError::Unavailable(Box::new(io::Error::other(
            "unavailable",
        )))),
        Failure::UnknownMaster => Err(KeyProviderError::UnknownMaster(Uuid::nil())),
    }
}

#[expect(
    clippy::panic,
    reason = "unexpected error variants must fail the scenario"
)]
fn assert_failure(error: StorageError, failure: Failure) {
    match (failure, error) {
        (
            Failure::Invalid | Failure::InvalidLength,
            StorageError::KeyRefused(KeyProviderError::InvalidKey),
        ) => {}
        (Failure::KeyFile, StorageError::KeyFile { path, .. }) => {
            assert_eq!(path, Path::new("provider-keys"))
        }
        (Failure::Other, StorageError::Other(source)) => {
            assert_eq!(source.to_string(), "provider failure")
        }
        (
            Failure::Stalled | Failure::Unavailable,
            StorageError::KeysUnavailable { retry_after, .. },
        ) => assert_eq!(retry_after, Duration::from_secs(5)),
        (Failure::Throttled, StorageError::KeysUnavailable { retry_after, .. }) => {
            assert_eq!(retry_after, Duration::from_secs(1))
        }
        (Failure::UnknownMaster, StorageError::KeyRefused(KeyProviderError::UnknownMaster(id))) => {
            assert_eq!(id, Uuid::nil())
        }
        (_, error) => panic!("unexpected provider failure: {error:?}"),
    }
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

async fn assert_generated_root_needs_no_unwrap(fixture: &KeyDatabase) {
    let provider = Arc::new(CountingProvider::new(
        fixture.provider(),
        Failure::Unavailable,
    ));
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        provider.clone(),
        Arc::new(TestClock::new()),
        &StorageSettings::default(),
    );
    let scope_chain = chain(&version_scopes());
    let generated = keys.for_write(&scope_chain).await.unwrap();
    let read = keys.for_read(&scope_chain).await.unwrap();
    assert_same_keys(&[generated, read]).await;
    assert_eq!(provider.generates.load(Ordering::SeqCst), 1);
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
}

pub(super) async fn assert_erasure_cache_contract(fixture: &KeyDatabase) {
    let scopes = version_scopes();
    let clock = Arc::new(TestClock::at(database_now(&fixture.database).await));
    let provider = Arc::new(CountingProvider::new(fixture.provider(), Failure::None));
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
async fn scope_key_ranges_page_by_kind_and_keep_pending_ancestors() {
    use super::erasure::support::write_tx;
    use lorebay_storage::PurgeRequest;
    let fixture = KeyDatabase::new().await;
    let clock = Arc::new(TestClock::at(database_now(&fixture.database).await));
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        fixture.provider(),
        clock,
        &StorageSettings::default(),
    );
    let (scopes, sibling) = many_scope_keys(&keys).await;
    let function = purge_functions()
        .into_iter()
        .find(|f| f.scope_kind() == ScopeKind::Tenant && f.cause() == ErasureCause::Erasure)
        .unwrap();
    let tx = write_tx(&fixture.database).await;
    let first = function.split(&tx, &scopes[0], None, 1_000).await.unwrap();
    let first_to = first[0].to.as_deref().unwrap();
    assert!(first_to.starts_with("0:"));
    let next = function
        .split(&tx, &scopes[0], Some(first_to), 1_000)
        .await
        .unwrap();
    assert_eq!(next[0].to, Some(format!("5:{}", scopes[0].id)));
    let ancestors = PurgeRequest {
        scope: &scopes[0],
        from: Some(first_to),
        to: None,
        class: PurgeClass::Hour,
        part: None,
    };
    let step = function.purge(&tx, &ancestors).await.unwrap();
    assert!(!step.done);
    assert_scope_rows_tx(&tx, &scopes[..4], 4).await;
    let stalled = PurgeRequest {
        from: step.last_key.as_deref(),
        ..ancestors
    };
    let step = function.purge(&tx, &stalled).await.unwrap();
    assert!(!step.done);
    assert!(step.last_key.is_none());
    tx.commit().await.unwrap();
    for _ in 0..10 {
        let tx = write_tx(&fixture.database).await;
        let request = PurgeRequest {
            scope: &scopes[0],
            from: None,
            to: None,
            class: PurgeClass::Hour,
            part: None,
        };
        let step = function.purge(&tx, &request).await.unwrap();
        tx.commit().await.unwrap();
        if step.done {
            break;
        }
    }
    assert_scope_rows(&fixture, &scopes, 0).await;
    keys.for_read(&chain(&sibling)).await.unwrap();
    fixture.close().await;
}

async fn assert_scope_rows_tx(
    tx: &sea_orm::DatabaseTransaction,
    scopes: &[Scope],
    expected: usize,
) {
    let rows = tx
        .query_all(
            Query::select()
                .column(Alias::new("scope_id"))
                .from(Alias::new("scope_keys"))
                .and_where(Expr::col(Alias::new("scope_id")).is_in(scopes.iter().map(|s| s.id))),
        )
        .await
        .unwrap();
    assert_eq!(rows.len(), expected);
}

async fn many_scope_keys(keys: &ScopeKeys) -> (Vec<Scope>, Vec<Scope>) {
    let mut scopes = vec![
        Scope {
            kind: ScopeKind::Tenant,
            id: Uuid::now_v7(),
        },
        Scope {
            kind: ScopeKind::Space,
            id: Uuid::now_v7(),
        },
        Scope {
            kind: ScopeKind::Record,
            id: Uuid::now_v7(),
        },
        Scope {
            kind: ScopeKind::File,
            id: Uuid::now_v7(),
        },
        Scope {
            kind: ScopeKind::Version,
            id: Uuid::now_v7(),
        },
    ];
    let sibling = version_scopes();
    keys.for_write(&chain(&sibling)).await.unwrap();
    for _ in 0..1_002 {
        scopes[4].id = Uuid::now_v7();
        keys.for_write(&chain(&scopes)).await.unwrap();
    }
    let export = Scope {
        kind: ScopeKind::Export,
        id: Uuid::now_v7(),
    };
    keys.for_write(&chain(&[scopes[0], scopes[1], export]))
        .await
        .unwrap();
    (scopes, sibling)
}

#[tokio::test]
async fn key_creation_rechecks_ancestor_tombstones_in_write() {
    use super::erasure::support::{Gate, count};
    let fixture = KeyDatabase::new().await;
    let clock = Arc::new(TestClock::at(database_now(&fixture.database).await));
    let scopes = version_scopes();
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        fixture.provider(),
        clock.clone(),
        &StorageSettings::default(),
    );
    keys.for_write(&chain(&scopes)).await.unwrap();
    let prior = stored_wrap(&fixture, scopes[1]).await;
    let gate = Gate::new();
    let provider = Arc::new(CountingProvider {
        gate: Some(gate.clone()),
        ..CountingProvider::new(fixture.provider(), Failure::None)
    });
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        provider,
        clock,
        &StorageSettings::default(),
    );
    let mut child = scopes.clone();
    child[2].id = Uuid::now_v7();
    child.truncate(3);
    let worker = tokio::spawn(async move { keys.for_write(&chain(&child)).await });
    timeout(TIMEOUT, gate.entered.notified()).await.unwrap();
    erase_scope(&fixture, scopes[1]).await;
    let tx = write_tx(&fixture.database).await;
    tx.execute(
        Query::update()
            .table(Alias::new("scope_keys"))
            .value(Alias::new("wrapped_key"), prior)
            .and_where(Expr::col(Alias::new("scope_id")).eq(scopes[1].id)),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    gate.release.notify_one();
    assert!(matches!(
        worker.await.unwrap(),
        Err(StorageError::ScopeErased(_))
    ));
    assert_eq!(count(&fixture.database, "scope_keys", None).await, 4);
    fixture.close().await;
}

#[tokio::test]
async fn scope_chain_refuses_personal_context_scopes() {
    let tenant = Scope {
        kind: ScopeKind::Tenant,
        id: Uuid::now_v7(),
    };
    let space = Scope {
        kind: ScopeKind::Space,
        id: Uuid::now_v7(),
    };
    let private = Scope {
        kind: ScopeKind::PersonalContext,
        id: Uuid::now_v7(),
    };
    for scopes in [
        vec![private],
        vec![tenant, private],
        vec![tenant, space, private],
    ] {
        assert!(matches!(
            ScopeChain::new(scopes),
            Err(StorageError::InvalidScope(_))
        ));
    }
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
    let provider = Arc::new(CountingProvider::new(fixture.provider(), Failure::None));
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

#[tokio::test]
async fn queue_erased_bytes_expedites_reserved_upload() {
    let fixture = KeyDatabase::new().await;
    let (_directory, blobs) = local_store("lorebay").await;
    let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
    let key = Location::ext("ext/exports/revoked").unwrap();
    let now = database_now(&fixture.database).await;
    let tx = write_tx(&fixture.database).await;
    record_bytes(
        &tx,
        &key,
        PurgeClass::Day,
        now + Duration::from_secs(86_400),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let upload = blobs.create_multipart(key.as_str()).await.unwrap();
    let part = blobs
        .put_part(&upload, 1, Bytes::from_static(b"export"))
        .await
        .unwrap();
    blobs.complete(&upload, vec![part]).await.unwrap();

    let tx = write_tx(&fixture.database).await;
    queue_erased_bytes(
        &tx,
        from_ref(&key),
        PurgeClass::Hour,
        DateTime::<Utc>::from(now).fixed_offset(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let job = PurgeJob::new(
        blobs.clone(),
        registry,
        Arc::new(TestClock::at(now)),
        SdkMeterProvider::default().meter("storage-tests"),
        (&StorageSettings::default(), DeletionLate::default()),
    );
    drain(&job, &fixture.runtime, &fixture.database).await;
    assert!(matches!(
        blobs.read(key.as_str(), None, 32).await,
        Err(StorageError::NotFound)
    ));
    fixture.close().await;
}
