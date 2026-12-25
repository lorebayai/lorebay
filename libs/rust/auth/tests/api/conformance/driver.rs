use std::collections::HashSet;
use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::mem::take;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::body::Body;
use axum::http::Request;
use axum::response::Response;
use futures_util::future::BoxFuture;
use jsonwebtoken::{EncodingKey, decode_header, encode};
use lorebay_auth::{
    AccountInbound, AccountStore, AuthState, ClaimsConfig, Config, DatabaseAccounts, NewAccount,
    SetupLinkUsedCallback, SignInConfig, SignUpMode,
};
use lorebay_core::{
    CallerPolicy, ChangeConsumer, Entitlements, Event, OperationWriteRecord, Person, RequestKinds,
    Tenant,
};
use lorebay_jobs::RunningJobs;
use lorebay_storage::{KeyProvider, LocalKeyFile};
use lorebay_types::{Released, Secret, Surface};
use sea_orm::DatabaseTransaction;
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt as _;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::helpers::{
    AuthHarness, InMemoryAccountMap, KeySource, RecordingAccountStore, TestDatabase, agent_sign_in,
    auth_router, cli_sign_in, default_bases, load_users_into, token,
};
use super::identity_fixture::{FakeHostedStore, FakeIssuer, IssuerGuard, TestSigningKey};
use super::keys::CapturingKeys;

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct EventRecorder {
    #[builder(default = Arc::default())]
    events: Arc<Mutex<Vec<Event>>>,
}

// Owns the fixture server's shutdown task and per-scenario fixture users file until the scenario ends.
pub(super) struct IdentityDriver {
    harness: AuthHarness,
    store: Arc<dyn AccountStore>,
    events: EventRecorder,
    captured_keys: CapturingKeys,
    hosted: Option<HostedFixture>,
    password: String,
    _files: TempDir,
}

// The guard must be joined once after the scenario's final request.
#[derive(Debug)]
pub(super) struct HostedFixture {
    pub issuer: FakeIssuer,
    pub key: TestSigningKey,
    store: Arc<FakeHostedStore>,
    guard: IssuerGuard,
}

impl Debug for IdentityDriver {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("IdentityDriver")
    }
}

impl ChangeConsumer for EventRecorder {
    fn name(&self) -> &str {
        "identity_conformance"
    }

    fn in_write<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend_from_slice(events);
            Ok(())
        })
    }
}

impl EventRecorder {
    pub fn take(&self) -> Vec<Event> {
        take(&mut *self.events.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl IdentityDriver {
    /// The password of the accounts a database-accounts server starts with.
    pub fn password(&self) -> &str {
        &self.password
    }

    pub async fn database(db: &TestDatabase) -> Result<Self> {
        Self::database_with(db, SignInConfig::default(), TEST_PASSWORD).await
    }

    /// A database-accounts server with these `sign_in` keys, whose alice and bob take `password`.
    pub async fn database_with(
        db: &TestDatabase,
        sign_in: SignInConfig,
        password: &str,
    ) -> Result<Self> {
        let store = Arc::new(DatabaseAccounts::default());
        let config = Config::builder()
            .hash_key(Secret::from("0".repeat(64)))
            .build();
        let files = tempfile::tempdir()?;
        let mut driver = Self::base(db, store.clone(), (config, sign_in), files, None).await?;
        let state = driver.state();
        let rule = &state.settings.password;
        store
            .bind(
                state.database.clone(),
                &state.config,
                rule,
                state.clock.clone(),
            )
            .await?;
        let library = Arc::new(state.library.clone());
        store.bind_library(&library)?;
        let parts =
            Arc::get_mut(&mut driver.harness.parts).context("harness parts already shared")?;
        parts.insert(library);
        driver.password = password.to_owned();
        for username in ["alice", "bob"] {
            store
                .create(
                    None,
                    NewAccount::builder()
                        .username(username)
                        .email(None)
                        .password(Some(Secret::from(password.to_owned())))
                        .build(),
                )
                .await?;
        }
        driver.events.take();
        driver.harness.take_records();
        Ok(driver)
    }

    pub async fn users_file(db: &TestDatabase) -> Result<Self> {
        let files = tempfile::tempdir()?;
        let store = load_users_into(
            files.path(),
            &AtomicUsize::new(0),
            Arc::new(InMemoryAccountMap::default()),
            TEST_ORG,
            &["alice", "bob"],
        )
        .await?;
        let config = Config::builder()
            .hash_key(Secret::from("0".repeat(64)))
            .build();
        let driver = Self::base(
            db,
            store.clone(),
            (config, SignInConfig::default()),
            files,
            None,
        )
        .await?;
        let org = Uuid::now_v7();
        driver.harness.create_org(org, TEST_ORG).await?;
        driver.harness.state.org_tenant.set(org.to_string())?;
        store.apply(&driver.harness.state, &org.to_string()).await?;
        driver.events.take();
        driver.harness.take_records();
        Ok(driver)
    }

    pub async fn hosted(
        db: &TestDatabase,
        claims: ClaimsConfig,
        callback: Option<Arc<dyn SetupLinkUsedCallback>>,
    ) -> Result<Self> {
        let (issuer, guard) = FakeIssuer::start().await?;
        let key = TestSigningKey::new("initial")?;
        issuer.publish(&[&key]);
        let store = Arc::new(FakeHostedStore::new(issuer.url.clone()));
        let config = Config::builder()
            .hash_key(Secret::from("0".repeat(64)))
            .sign_up(SignUpMode::Open)
            .issuers(vec![issuer.config(claims)])
            .build();
        let server = (config, SignInConfig::default());
        let files = tempfile::tempdir()?;
        let mut driver = Self::base(db, store.clone(), server, files, callback).await?;
        store.bind(AccountInbound::new(driver.state().clone()))?;
        store.use_clock(driver.state().clock.clone());
        driver.hosted = Some(HostedFixture {
            issuer,
            key,
            store,
            guard,
        });
        for username in ["alice", "bob"] {
            driver
                .store
                .create(
                    None,
                    NewAccount::builder()
                        .username(username)
                        .email(Some(format!("{username}@example.com")))
                        .password(Some(Secret::from(TEST_PASSWORD.to_owned())))
                        .build(),
                )
                .await?;
        }
        driver.events.take();
        driver.harness.take_records();
        Ok(driver)
    }

    async fn base(
        db: &TestDatabase,
        store: Arc<dyn AccountStore>,
        (config, sign_in): (Config, SignInConfig),
        files: TempDir,
        callback: Option<Arc<dyn SetupLinkUsedCallback>>,
    ) -> Result<Self> {
        let captured_keys = CapturingKeys::builder()
            .inner(Arc::new(LocalKeyFile::new(Some(files.path().join("keys"))))
                as Arc<dyn KeyProvider>)
            .build();
        let mut harness = AuthHarness::open_with_keys(
            db,
            KeySource::builder()
                .file(Some(files.path().join("keys")))
                .provider(Some(Arc::new(captured_keys.clone()) as Arc<dyn KeyProvider>))
                .build(),
            default_bases()?,
            None,
            None,
        )
        .await?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        harness.clock.set(UNIX_EPOCH + Duration::from_secs(now));
        let events = EventRecorder::default();
        if let Some(callback) = callback {
            let parts = Arc::get_mut(&mut harness.parts).context("harness parts already shared")?;
            parts.insert(callback);
        }
        let recording = Arc::new(
            RecordingAccountStore::builder()
                .inner(store)
                .delegate_delete(true)
                .build(),
        );
        harness.store = recording.clone();
        harness.sign_in = sign_in;
        harness
            .configure(config, recording.clone(), vec![Arc::new(events.clone())])
            .await?;
        Ok(Self {
            harness,
            store: recording,
            events,
            captured_keys,
            hosted: None,
            password: TEST_PASSWORD.to_owned(),
            _files: files,
        })
    }

    pub async fn finish(self) -> Result<()> {
        if let Some(hosted) = self.hosted {
            hosted.guard.finish().await?;
        }
        Ok(())
    }

    pub fn state(&self) -> &AuthState {
        &self.harness.state
    }

    pub fn state_without_recovery(&self) -> Result<AuthState> {
        let nothing = Released::builder().surfaces(HashSet::new()).build();
        self.harness.with_released(self.state(), nothing)
    }

    pub async fn start_account_job(&self, db: &TestDatabase) -> Result<RunningJobs> {
        self.harness.start_job(db).await
    }

    pub fn state_releasing(&self, surfaces: &[&'static str]) -> Result<AuthState> {
        let surfaces = HashSet::from_iter(surfaces.iter().copied().map(Surface));
        let released = Released::builder().surfaces(surfaces).build();
        self.harness.with_released(self.state(), released)
    }

    pub fn state_with_policy(&self, policy: Arc<dyn CallerPolicy>) -> Result<AuthState> {
        self.harness.state_with_policy(policy)
    }

    pub fn state_with_kinds(
        &self,
        policy: Arc<dyn CallerPolicy>,
        kinds: RequestKinds,
    ) -> Result<AuthState> {
        self.harness.state_with_policy_and_kinds(policy, kinds)
    }

    pub fn host_state<T: CallerPolicy + ChangeConsumer + 'static>(
        &self,
        host: Arc<T>,
        entitlements: Arc<dyn Entitlements>,
    ) -> Result<AuthState> {
        self.harness.with_host(self.state(), host, entitlements)
    }

    pub fn account_store(&self) -> Arc<dyn AccountStore> {
        self.store.clone()
    }

    pub fn recording_store(&self) -> &RecordingAccountStore {
        &self.harness.store
    }

    pub fn set_time(&self, time: SystemTime) {
        self.harness.clock.set(time);
    }

    pub fn take_events(&self) -> Vec<Event> {
        self.events.take()
    }

    pub fn take_records(&self) -> Vec<Vec<OperationWriteRecord>> {
        self.harness.take_records()
    }

    pub fn snapshot_records(&self) -> Vec<Vec<OperationWriteRecord>> {
        self.harness.snapshot_records()
    }

    pub async fn create_org(&self, id: Uuid, slug: &str) -> Result<Tenant> {
        self.harness.create_org(id, slug).await
    }

    pub async fn personal_tenant(&self, username: &str) -> Result<Tenant> {
        self.harness.personal_tenant(username).await
    }

    pub async fn people_in(&self, tenant: &str) -> Result<Vec<Person>> {
        self.harness.people_in(tenant).await
    }

    pub async fn seed_identity(
        &self,
        account_id: Uuid,
        issuer: &str,
        subject: &str,
        listed: Option<(&str, &str)>,
    ) -> Result<Uuid> {
        self.harness
            .seed_identity(account_id, issuer, subject, listed)
            .await
    }

    pub async fn dispatch(&self, request: Request<Body>) -> Result<Response> {
        Ok(auth_router(self.state()).oneshot(request).await?)
    }

    pub fn issuer(&self) -> Result<&FakeIssuer> {
        Ok(&self
            .hosted
            .as_ref()
            .context("hosted fixture required")?
            .issuer)
    }

    pub fn new_signing_key(&self, kid: &str) -> Result<TestSigningKey> {
        TestSigningKey::new(kid)
    }

    pub fn sign_outside(&self, claims: &Value) -> Result<Secret<String>> {
        self.hosted
            .as_ref()
            .context("hosted fixture required")?
            .key
            .sign(claims)
    }

    pub async fn provider_request(&self, action: &str, body: Value) -> Result<Value> {
        self.hosted
            .as_ref()
            .context("hosted fixture required")?
            .store
            .request(action, body)
            .await
    }

    pub async fn issue(&self, claims: &Value) -> Result<Secret<String>> {
        let hosted = self.hosted.as_ref().context("hosted fixture required")?;
        hosted.issuer.issue(&hosted.key, claims).await
    }

    pub fn sign_local(&self, bearer: &Secret<String>, claims: &Value) -> Result<Secret<String>> {
        let keys = self
            .captured_keys
            .material
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let key = keys.as_ref().context("missing captured signing key")?;
        Ok(Secret::from(encode(
            &decode_header(bearer.expose())?,
            claims,
            &EncodingKey::from_ec_der(key.expose()),
        )?))
    }

    pub async fn credentials(&self, username: &str) -> Result<(Secret<String>, Secret<String>)> {
        let cli = cli_sign_in(self.state(), username).await?;
        let (_, agent) = agent_sign_in(
            self.state(),
            token(&cli)?,
            &format!("conformance-{}", Uuid::now_v7()),
        )
        .await?;
        Ok((
            Secret::from(token(&cli)?.to_owned()),
            Secret::from(token(&agent)?.to_owned()),
        ))
    }
}

const TEST_ORG: &str = "test-org";
const TEST_PASSWORD: &str = "test-password";
