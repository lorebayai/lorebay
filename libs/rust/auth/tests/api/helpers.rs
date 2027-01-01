use axum::extract::FromRequestParts;
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::fs;
use std::future::{pending, ready};
use std::mem::take;
use std::net::SocketAddr;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::slice::from_ref;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Extensions, HeaderMap, Method, Request, StatusCode};
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, FixedOffset};
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_auth::{
    AccountChangeError, AccountFeature, AccountFlow, AccountStore, AccountStoreCapabilities,
    AgentSignInTimers, AgentsConfig, AuthState, Config, DatabaseAccounts, EmailChange,
    EmailChangeAddress, EmailChangeReason, EndedCounts, FlowMode, HistoryConfig, Identity,
    MCP_SURFACE, NewAccount, OrgTenant, OutsideIdentity, PasswordChangeReason, PeopleSource,
    SecondStep, Settings, SignInConfig, TokenVerifier, UsersFileAccountMap, UsersFileAccounts,
    Verified, WEB_API_SURFACE, WaysToSignIn, add_identity_route, caller_resolver,
    cli_sign_in_routes, consent_decision_route, consent_request_routes, default_account_store,
    default_sign_up_policy, jobs, link_routes, list_identities_route, oauth_routes, password_route,
    profile_routes, remove_identity_route, routes, session_routes, state as auth_state,
    token_verifier,
};
use lorebay_config::Checks;
use lorebay_core::{
    AllowAll, Caller, CallerError, CallerPolicy, CallerResolver, ChangeConsumer,
    CliSignInEndReason, DatabaseTransactions, Entitlements, EventLog, EventWake, IneligibleReason,
    LibraryInterfaces, LibrarySettings, LibraryState, NewTenant, OperationWriteRecord,
    PERSONAL_SPACES_SURFACE, Person, PersonalContextAccess, PersonalContextJournal, RecordRef,
    Refs, RemovalConfirmation, RequestKinds, SHORT_LINKS_SURFACE, Space, SpaceError, Tenant,
    TenantDetails, TenantKind, TenantSlug, WriteOperation, WriteRecord, WriteScope, archive_space,
    change_space_member_role_in, create_tenant, delete_tenant, leave_space, people_in_tenant,
    personal_context_purge_function, remove_space_member, resolve_tenant, tenants_by_id,
};
use lorebay_core::{SpaceMember, SpaceMemberError, SpaceRole};
use lorebay_database::{Backend, Database, DatabaseOptions, HostMigrations, begin_read, migrate};
use lorebay_http::{
    ApiTime, ClientIp, DEFAULT_WRITE_REPLAY, DatabaseRateLimitStore, IdempotencyKey, ListenerKind,
    MemoryRateLimitStore, ProblemSettings, RateLimitStore, apply_problems,
};
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, PostgresLeases, ProcessRole, RunnerSettings, RunningJobs,
};
use lorebay_messages::{Catalogs, Locale, Message, Value as MessageValue};
use lorebay_problem::ExitCodes;
use lorebay_storage::{
    BlobPage, BlobStore, BlobStoreCapabilities, ByteStream, Config as StorageConfig, ErasureRecord,
    ErasureRegistry, JournalEntry, JournalPage, KeyProvider, LocalKeyFile, Part,
    Settings as StorageSettings, StorageError, Upload, default_blob_store, journal_entry,
    purge_functions,
};
use lorebay_testkit::database::{PostgresDatabase, PostgresTemplate, SqliteTemplate, sqlite};
use lorebay_testkit::fixture_password_hash;
use lorebay_types::{Bases, Clock, HashKey, Parts, Released, Secret, Surface};
use sea_orm::sea_query::{
    Alias, Asterisk, Cond, Expr, ExprTrait, Func, LockBehavior, LockType, Query,
};
use sea_orm::{
    AccessMode, ConnectOptions, ConnectionTrait, Database as SeaOrmDatabase, DatabaseConnection,
    DatabaseTransaction, DbBackend, DbErr, IsolationLevel, RuntimeErr, SqliteTransactionMode,
    Statement, TransactionOptions, TransactionTrait, Value as SeaValue,
};
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::{Notify, oneshot};
use tokio::task::yield_now;
use tokio::time::{sleep, timeout};
use tower::ServiceExt;
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};
use uuid::{NoContext, Timestamp, Uuid};

pub(super) const PKCE_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
pub(super) const UNVERIFIED: PersonalContextAccess =
    PersonalContextAccess::Ineligible(IneligibleReason::Unverified);
pub(super) const PKCE_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
pub(super) const OAUTH_REDIRECT: &str = "http://127.0.0.1:49152/callback";
pub(super) const MAX_RESPONSE_BODY_BYTES: usize = 65_536;

pub(super) type Records = Arc<Mutex<Vec<Vec<OperationWriteRecord>>>>;
pub(super) type RecordFields = (
    WriteOperation,
    Option<Caller>,
    WriteScope,
    Option<String>,
    Vec<Refs>,
);

#[derive(Clone, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct KeySource {
    #[builder(default = None)]
    pub file: Option<PathBuf>,
    #[builder(default = None)]
    pub provider: Option<Arc<dyn KeyProvider>>,
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct JournalingBlobStore {
    inner: Arc<dyn BlobStore>,
    #[builder(default = Arc::new(AtomicBool::new(false)))]
    fail_journal: Arc<AtomicBool>,
    #[builder(default = Arc::new(Mutex::new(Vec::new())))]
    entries: Arc<Mutex<Vec<JournalEntry>>>,
    #[builder(default = Arc::new(Mutex::new(Vec::new())))]
    attempts: Arc<Mutex<Vec<String>>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RecordedEmailChange {
    pub has_credential: bool,
    pub account_id: String,
    pub email: String,
    pub session_id: Option<String>,
    pub key: IdempotencyKey,
    pub reason: EmailChangeReason,
}

/// The test Host's catalog, registered on every test state.
pub mod messages {
    use lorebay_messages::{Catalog, File};

    pub const FILES: &[File] = &[File::new(
        "en",
        "testing",
        "test-join-hold = { $line }\n\
         test-approve = Approve\n\
         test-decline = Decline\n\
         test-invite = Invite\n\
         test-join-limit = This Host limits joining.\n\
         plan-ended = Acme stopped asking for this OK.\n\
         review-required = This space is under review.\n",
    )];
    pub static MESSAGES: Catalog = Catalog::new(FILES);
}

type CallHold = Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>;

fn take_hold(hold: &Mutex<CallHold>) -> CallHold {
    hold.lock().unwrap_or_else(PoisonError::into_inner).take()
}

async fn wait_for_resume(hold: CallHold) {
    if let Some((entered, resume)) = hold {
        let _ = entered.send(());
        let _ = resume.await;
    }
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct RecordingAccountStore {
    inner: Arc<dyn AccountStore>,
    #[builder(default = false)]
    delegate_delete: bool,
    #[builder(default = Arc::new(AtomicBool::new(false)))]
    fail_delete: Arc<AtomicBool>,
    #[builder(default = Arc::new(Mutex::new(Vec::new())))]
    deletes: Arc<Mutex<Vec<(bool, OutsideIdentity)>>>,
    #[builder(default = Arc::default())]
    fail_end_other_sessions: Arc<AtomicBool>,
    #[builder(default = Arc::default())]
    ended_other_sessions: Arc<Mutex<Vec<(String, IdempotencyKey)>>>,
    #[builder(default = Arc::default())]
    email_changes: Arc<Mutex<Vec<RecordedEmailChange>>>,
    #[builder(default = Arc::default())]
    email_change_confirmation_reads: Arc<Mutex<Vec<bool>>>,
    #[builder(default = Arc::default())]
    email_change_confirmed: Arc<Mutex<Option<Vec<EmailChangeAddress>>>>,
    #[builder(default = Arc::default())]
    email_change_hold: Arc<Mutex<CallHold>>,
    #[builder(default = Arc::default())]
    email_change_limit: Arc<Mutex<Option<(Duration, ApiTime)>>>,
    #[builder(default = Arc::default())]
    email_change_mode: Arc<Mutex<Option<FlowMode>>>,
    #[builder(default = Arc::default())]
    password_changes: Arc<Mutex<Vec<IdempotencyKey>>>,
    #[builder(default = Arc::default())]
    password_change_hold: Arc<Mutex<CallHold>>,
    #[builder(default = Arc::default())]
    password_check_hold: Arc<Mutex<CallHold>>,
    #[builder(default = Arc::default())]
    recovery_mode: Arc<Mutex<Option<FlowMode>>>,
    #[builder(default = Arc::default())]
    requires_second_step: Arc<AtomicBool>,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct SettableClock {
    #[builder(default = Arc::default())]
    now: Arc<Mutex<Option<SystemTime>>>,
}

impl SettableClock {
    pub fn set(&self, now: SystemTime) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = Some(now);
    }
}

impl Clock for SettableClock {
    fn now(&self) -> SystemTime {
        (*self.now.lock().unwrap_or_else(PoisonError::into_inner)).unwrap_or_else(SystemTime::now)
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct AuthHarness {
    dir: Arc<TempDir>,
    pub key_file: PathBuf,
    pub state: AuthState,
    pub parts: Arc<Parts>,
    pub clock: Arc<SettableClock>,
    pub blobs: Arc<JournalingBlobStore>,
    pub store: Arc<RecordingAccountStore>,
    pub records: Records,
    pub hold: Arc<CommitHold>,
    pub map: Arc<InMemoryAccountMap>,
    files_written: Arc<AtomicUsize>,
    /// The `sign_in` keys the next `configure` builds from.
    #[builder(default = SignInConfig::default())]
    pub sign_in: SignInConfig,
}

// Stateful one-shot commit gate shared via Arc; Clone/TypedBuilder would split synchronization state.
#[derive(Debug, Default)]
pub(super) struct CommitHold {
    pub refused_operation: Mutex<Option<WriteOperation>>,
    commit_pause: Mutex<Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>>,
    read_pause: Mutex<Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>>,
    target: AtomicUsize,
    count: AtomicUsize,
    write_attempts: AtomicUsize,
    pause: Mutex<Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>>,
    entered: Notify,
    aborted: Mutex<Option<oneshot::Sender<()>>>,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct InMemoryAccountMap {
    #[builder(default = Arc::default())]
    entries: Arc<Mutex<BTreeMap<String, Uuid>>>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct TestDatabase {
    pub database: Database,
    #[builder(default = None)]
    pub observer: Option<DatabaseConnection>,
    leases: Arc<dyn JobLeases>,
}

impl Debug for JournalingBlobStore {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("JournalingBlobStore")
    }
}

impl JournalingBlobStore {
    pub fn new(inner: Arc<dyn BlobStore>) -> Self {
        Self::builder().inner(inner).build()
    }

    pub fn set_fail_journal(&self, fail: bool) {
        self.fail_journal.store(fail, Ordering::Release);
    }

    pub fn journal_entries(&self) -> Vec<JournalEntry> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl BlobStore for JournalingBlobStore {
    fn capabilities(&self) -> BlobStoreCapabilities {
        BlobStoreCapabilities {
            conditional_writes: self.inner.capabilities().conditional_writes,
            erasure_journal: Some(Duration::from_secs(42 * 86_400)),
        }
    }

    fn abort<'a>(&'a self, upload: &'a Upload) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.abort(upload)
    }

    fn append_journal<'a>(
        &'a self,
        name: &'a str,
        entry: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        Box::pin(async move {
            self.attempts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(name.to_owned());
            if self.fail_journal.load(Ordering::Acquire) {
                return Err(StorageError::Other(anyhow::anyhow!(
                    "simulated journal failure"
                )));
            }
            let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            if !entries.iter().any(|entry| entry.name == name) {
                entries.push(JournalEntry::builder().name(name).bytes(entry).build());
            }
            Ok(())
        })
    }

    fn complete<'a>(
        &'a self,
        upload: &'a Upload,
        parts: Vec<Part>,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.complete(upload, parts)
    }

    fn create<'a>(
        &'a self,
        location: &'a str,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.create(location, bytes)
    }

    fn create_multipart<'a>(
        &'a self,
        location: &'a str,
    ) -> BoxFuture<'a, Result<Upload, StorageError>> {
        self.inner.create_multipart(location)
    }

    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.delete(location)
    }

    fn list<'a>(
        &'a self,
        prefix: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<BlobPage, StorageError>> {
        self.inner.list(prefix, cursor)
    }

    fn list_journal<'a>(
        &'a self,
        after: &'a str,
        _cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<JournalPage, StorageError>> {
        Box::pin(async move {
            let mut entries = self.journal_entries();
            entries.retain(|entry| entry.name.as_str() > after);
            entries.sort_by(|left, right| left.name.cmp(&right.name));
            Ok(JournalPage::builder().entries(entries).cursor(None).build())
        })
    }

    fn put_part<'a>(
        &'a self,
        upload: &'a Upload,
        number: u32,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<Part, StorageError>> {
        self.inner.put_part(upload, number, bytes)
    }

    fn read<'a>(
        &'a self,
        location: &'a str,
        range: Option<Range<u64>>,
        max_bytes: u64,
    ) -> BoxFuture<'a, Result<ByteStream<'static>, StorageError>> {
        self.inner.read(location, range, max_bytes)
    }
}

impl Debug for RecordingAccountStore {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("RecordingAccountStore")
    }
}

impl RecordingAccountStore {
    pub fn new(inner: Arc<dyn AccountStore>) -> Self {
        Self::builder().inner(inner).build()
    }

    pub fn set_fail_delete(&self, fail: bool) {
        self.fail_delete.store(fail, Ordering::Release);
    }

    pub fn deleted_identities(&self) -> Vec<(bool, OutsideIdentity)> {
        self.deletes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn email_changes(&self) -> Vec<RecordedEmailChange> {
        self.email_changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn email_change_confirmation_reads(&self) -> Vec<bool> {
        self.email_change_confirmation_reads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn set_email_change_confirmed(&self, confirmed: Vec<EmailChangeAddress>) {
        *self
            .email_change_confirmed
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(confirmed);
    }

    pub fn set_email_change_mode(&self, mode: FlowMode) {
        *self
            .email_change_mode
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(mode);
    }

    pub fn password_changes(&self) -> Vec<IdempotencyKey> {
        self.password_changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn set_recovery_mode(&self, mode: FlowMode) {
        *self
            .recovery_mode
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(mode);
    }

    fn recovery_mode(&self) -> Option<FlowMode> {
        *self
            .recovery_mode
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Offers the second step and holds every session at it.
    pub fn require_second_step(&self) {
        self.requires_second_step.store(true, Ordering::Release);
    }
}

impl AccountStore for RecordingAccountStore {
    fn capabilities(&self) -> AccountStoreCapabilities {
        let mut capabilities = self.inner.capabilities();
        if self.recovery_mode().is_some() {
            capabilities.features.push(AccountFeature::Recovery);
        }
        if self.requires_second_step.load(Ordering::Acquire) {
            capabilities.features.push(AccountFeature::SecondStep);
        }
        capabilities
    }

    fn database_accounts(self: Arc<Self>) -> Option<Arc<DatabaseAccounts>> {
        self.inner.clone().database_accounts()
    }

    fn change_email<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account_id: &'a str,
        email: &'a str,
        session_id: Option<&'a str>,
        key: IdempotencyKey,
        reason: EmailChangeReason,
    ) -> BoxFuture<'a, Result<EmailChange, AccountChangeError>> {
        self.email_changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(RecordedEmailChange {
                has_credential: credential.is_some(),
                account_id: account_id.to_owned(),
                email: email.to_owned(),
                session_id: session_id.map(str::to_owned),
                key,
                reason,
            });
        let hold = take_hold(&self.email_change_hold);
        let limit = *self
            .email_change_limit
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Box::pin(async move {
            wait_for_resume(hold).await;
            if let Some((retry_after, retry_at)) = limit {
                return Err(AccountChangeError::Limited {
                    retry_after,
                    retry_at,
                });
            }
            self.inner
                .change_email(credential, account_id, email, session_id, key, reason)
                .await
        })
    }

    fn check_password<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        username: &'a str,
        password: &'a Secret<String>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        let check = self.inner.check_password(credential, username, password);
        let hold = take_hold(&self.password_check_hold);
        Box::pin(async move {
            let checked = check.await;
            wait_for_resume(hold).await;
            checked
        })
    }

    fn create<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account: NewAccount,
    ) -> BoxFuture<'a, Result<String>> {
        self.inner.create(credential, account)
    }

    fn delete<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        identity: &'a OutsideIdentity,
    ) -> BoxFuture<'a, Result<()>> {
        self.deletes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((credential.is_some(), identity.clone()));
        if self.delegate_delete {
            return self.inner.delete(credential, identity);
        }
        let fail = self.fail_delete.load(Ordering::Acquire);
        Box::pin(async move {
            if fail {
                anyhow::bail!("simulated account store delete failure");
            }
            Ok(())
        })
    }

    fn email_change_confirmed<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account_id: &'a str,
        new_address: &'a str,
    ) -> BoxFuture<'a, Result<Vec<EmailChangeAddress>>> {
        self.email_change_confirmation_reads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(credential.is_some());
        if let Some(confirmed) = self
            .email_change_confirmed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            return Box::pin(ready(Ok(confirmed)));
        }
        self.inner
            .email_change_confirmed(credential, account_id, new_address)
    }

    fn end_other_sessions<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        session_id: &'a str,
        key: IdempotencyKey,
    ) -> BoxFuture<'a, Result<(), AccountChangeError>> {
        self.ended_other_sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((session_id.to_owned(), key));
        if self.fail_end_other_sessions.load(Ordering::Acquire) {
            return Box::pin(ready(Err(AccountChangeError::PlatformFailure)));
        }
        self.inner.end_other_sessions(credential, session_id, key)
    }

    fn flow_mode(&self, flow: AccountFlow) -> Option<FlowMode> {
        if flow == AccountFlow::EmailChange
            && let Some(mode) = *self
                .email_change_mode
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        {
            return Some(mode);
        }
        if flow == AccountFlow::Recovery
            && let Some(mode) = self.recovery_mode()
        {
            return Some(mode);
        }
        self.inner.flow_mode(flow)
    }

    fn second_step<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account_id: &'a str,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<SecondStep>> {
        if self.requires_second_step.load(Ordering::Acquire) {
            return Box::pin(ready(Ok(SecondStep::Required)));
        }
        self.inner.second_step(credential, account_id, session_id)
    }

    fn set_password<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account_id: &'a str,
        password: Secret<String>,
        session_id: Option<&'a str>,
        key: IdempotencyKey,
        reason: PasswordChangeReason,
    ) -> BoxFuture<'a, Result<EndedCounts, AccountChangeError>> {
        self.password_changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(key);
        let hold = take_hold(&self.password_change_hold);
        Box::pin(async move {
            wait_for_resume(hold).await;
            self.inner
                .set_password(credential, account_id, password, session_id, key, reason)
                .await
        })
    }

    fn start_recovery<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        email: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        self.inner.start_recovery(credential, email)
    }

    fn ways_to_sign_in<'a>(
        &'a self,
        account_id: &'a str,
    ) -> BoxFuture<'a, Result<WaysToSignIn, AccountChangeError>> {
        self.inner.ways_to_sign_in(account_id)
    }
}

impl Debug for KeySource {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter
            .debug_struct("KeySource")
            .field("file", &self.file)
            .finish_non_exhaustive()
    }
}

fn rate_limit_store(db: &TestDatabase, clock: Arc<dyn Clock>) -> Arc<dyn RateLimitStore> {
    if db.database.backend() == Backend::Postgres {
        Arc::new(DatabaseRateLimitStore::new(db.database.clone(), clock))
    } else {
        Arc::new(MemoryRateLimitStore::new(clock))
    }
}

/// What the server builds from `config`'s numbers.
pub(super) fn settings(config: &Config) -> Result<Settings> {
    settings_with(config, &SignInConfig::default())
}

fn settings_with(config: &Config, sign_in: &SignInConfig) -> Result<Settings> {
    let mut checks = Checks::new(Vec::new());
    let mut root = checks.root();
    let mut settings = config.check(&mut root.group("identity"));
    let history = HistoryConfig::default();
    let [ended_sign_ins, ended_sessions] = history.check(&mut root.group("history"), &mut settings);
    let mut agents = root.group("agents");
    let (_, disconnect) =
        AgentsConfig::default().check(&mut agents, &ended_sign_ins, &mut settings);
    let mut group = root.group("sign_in");
    sign_in.check(&mut group, &disconnect, &ended_sessions, &mut settings);
    checks.finish()?;
    Ok(settings)
}

fn insert_config(parts: &mut Parts, config: &Config, sign_in: &SignInConfig) -> Result<()> {
    parts.insert(config.clone());
    let mut settings = settings_with(config, sign_in)?;
    // Match `fixture_password_hash` (Argon2 minimum cost) so fixtures skip rehashing.
    settings.password.hash.memory = 8 * 1024;
    settings.password.hash.rounds = 1;
    parts.insert(settings);
    parts.insert(test_catalogs());
    Ok(())
}

pub(super) fn agent_timers() -> AgentSignInTimers {
    AgentSignInTimers::builder()
        .unused(Duration::from_secs(45 * 86_400))
        .disconnect(Duration::from_secs(90 * 86_400))
        .build()
}

pub(super) fn timers_with_retention(retention: Duration) -> AgentSignInTimers {
    AgentSignInTimers {
        unused: Duration::from_secs(45 * 86400),
        disconnect: Duration::from_secs(90 * 86400),
        ended_shown_for: retention,
    }
}

impl AuthHarness {
    pub async fn new(db: &TestDatabase) -> Result<Self> {
        Self::open_with(db, None, default_bases()?, None, None).await
    }

    pub async fn with_people(db: &TestDatabase, names: &[&str]) -> Result<Self> {
        let harness = Self::new(db).await?;
        let seed = Uuid::now_v7();
        harness.create_org(seed, "seed").await?;
        harness.apply_org(seed, "seed", names).await?;
        Ok(harness)
    }

    pub async fn open_with(
        db: &TestDatabase,
        key_file: Option<PathBuf>,
        bases: Bases,
        account_store: Option<Arc<dyn AccountStore>>,
        org_id: Option<Uuid>,
    ) -> Result<Self> {
        Self::open_with_keys(
            db,
            KeySource::builder().file(key_file).build(),
            bases,
            account_store,
            org_id,
        )
        .await
    }

    pub async fn open_with_keys(
        db: &TestDatabase,
        key_source: KeySource,
        bases: Bases,
        account_store: Option<Arc<dyn AccountStore>>,
        org_id: Option<Uuid>,
    ) -> Result<Self> {
        let dir = Arc::new(tempfile::tempdir()?);
        let key_file = key_source.file.unwrap_or_else(|| dir.path().join("keys"));
        let records = Records::default();
        let hold = Arc::new(CommitHold::default());
        let blobs = Arc::new(journaling_blobs(dir.path()).await?);
        let key = Secret::from("0".repeat(64));
        let config = Config::builder().hash_key(key).build();
        let org_tenant = OrgTenant::default();
        if let Some(org_id) = org_id {
            org_tenant.set(org_id.to_string())?;
        }
        let store = Arc::new(RecordingAccountStore::new(
            account_store.unwrap_or_else(default_account_store),
        ));
        let mut parts = Parts::default();
        insert_config(&mut parts, &config, &SignInConfig::default())?;
        parts.insert(agent_timers());
        parts.insert(released_tokens());
        parts.insert(Arc::new(AllowAll) as Arc<dyn CallerPolicy>);
        parts.insert(org_tenant.clone());
        parts.insert(db.database.clone());
        parts.insert(db.database.connection().clone());
        parts.insert(account_erasure_registry()?);
        parts.insert(blobs.clone() as Arc<dyn BlobStore>);
        let clock = Arc::new(SettableClock::default());
        parts.insert(clock.clone() as Arc<dyn Clock>);
        let keys: Arc<dyn KeyProvider> = Arc::new(LocalKeyFile::new(Some(key_file.clone())));
        parts.insert(key_source.provider.unwrap_or(keys));
        parts.insert(bases.clone());
        parts.insert(store.clone() as Arc<dyn AccountStore>);
        parts.insert(rate_limit_store(db, clock.clone()));
        let identity =
            Arc::new(Identity::new(&config, bases.api.as_str(), &parts, org_tenant).await?);
        parts.insert(identity);
        parts.insert(token_verifier(&parts)?);
        parts.insert(build_library_state_with_consumers(
            db.database.clone(),
            records.clone(),
            hold.clone(),
            Vec::new(),
            &parts,
        )?);
        parts.insert(default_sign_up_policy(&config));
        Ok(Self::builder()
            .dir(dir)
            .key_file(key_file)
            .state(auth_state(&parts)?)
            .parts(Arc::new(parts))
            .clock(clock)
            .blobs(blobs)
            .store(store)
            .records(records)
            .hold(hold)
            .map(Arc::new(InMemoryAccountMap::default()))
            .files_written(Arc::new(AtomicUsize::new(0)))
            .build())
    }

    pub async fn bind_database_accounts(&mut self, store: &DatabaseAccounts) -> Result<()> {
        let state = &self.state;
        store
            .bind(
                state.database.clone(),
                &state.config,
                &state.settings,
                (
                    state.clock.clone(),
                    self.parts
                        .get::<Arc<dyn RateLimitStore>>()
                        .context("missing RateLimitStore")?,
                ),
            )
            .await?;
        let library = Arc::new(state.library.clone());
        store.bind_library(&library)?;
        Arc::get_mut(&mut self.parts)
            .context("harness parts already shared")?
            .insert(library);
        Ok(())
    }

    fn with_overrides(
        &self,
        state: &AuthState,
        mut overrides: LibraryOverrides,
    ) -> Result<AuthState> {
        overrides.clock = Some(state.clock.clone());
        overrides.account_store = self.parts.get::<Arc<dyn AccountStore>>();
        overrides.people_source = Some(state.people_source);
        overrides.rate_limits = self.parts.get::<Arc<dyn RateLimitStore>>();
        overrides.hash_key = Some(state.identity.hash_key());
        if overrides.caller.is_none() {
            overrides.caller = Some(caller_resolver(&self.parts, WEB_API_SURFACE)?);
        }
        if overrides.personal_context_erasure.is_none() {
            overrides.personal_context_erasure = Some(auth_personal_context_erasure(&self.parts)?);
        }
        overrides
            .settings
            .get_or_insert_with(|| state.settings.clone());
        let mut updated = state.clone();
        updated.library = build_library_state_with(
            state.database.clone(),
            self.records.clone(),
            self.hold.clone(),
            Vec::new(),
            overrides,
        )?;
        Ok(updated)
    }

    pub fn with_host<T: CallerPolicy + ChangeConsumer + 'static>(
        &self,
        state: &AuthState,
        host: Arc<T>,
        entitlements: Arc<dyn Entitlements>,
    ) -> Result<AuthState> {
        let mut updated = state.clone();
        updated.library = build_library_state_with(
            state.database.clone(),
            self.records.clone(),
            self.hold.clone(),
            vec![host.clone()],
            LibraryOverrides {
                caller: Some(caller_resolver(&self.parts, WEB_API_SURFACE)?),
                policy: Some(host.clone()),
                entitlements: Some(entitlements),
                clock: Some(state.clock.clone()),
                hash_key: Some(state.identity.hash_key()),
                personal_context_erasure: Some(auth_personal_context_erasure(&self.parts)?),
                account_store: self.parts.get::<Arc<dyn AccountStore>>(),
                people_source: Some(state.people_source),
                settings: Some(state.settings.clone()),
                ..Default::default()
            },
        )?;
        Ok(updated)
    }

    pub fn with_entitlements(
        &self,
        state: &AuthState,
        entitlements: Arc<dyn Entitlements>,
    ) -> Result<AuthState> {
        self.with_overrides(
            state,
            LibraryOverrides {
                entitlements: Some(entitlements),
                ..Default::default()
            },
        )
    }

    pub fn with_core_settings(
        &self,
        state: &AuthState,
        core: lorebay_core::Settings,
    ) -> Result<AuthState> {
        self.with_overrides(
            state,
            LibraryOverrides {
                core: Some(core),
                ..Default::default()
            },
        )
    }

    pub fn with_policy(
        &self,
        state: &AuthState,
        policy: Arc<dyn CallerPolicy>,
    ) -> Result<AuthState> {
        self.with_overrides(
            state,
            LibraryOverrides {
                policy: Some(policy),
                released: Some(state.library.settings().released.clone()),
                ..Default::default()
            },
        )
    }

    pub fn with_policy_and_kinds(
        &self,
        state: &AuthState,
        policy: Arc<dyn CallerPolicy>,
        request_kinds: RequestKinds,
    ) -> Result<AuthState> {
        self.with_overrides(
            state,
            LibraryOverrides {
                policy: Some(policy),
                request_kinds: Some(request_kinds),
                released: Some(state.library.settings().released.clone()),
                ..Default::default()
            },
        )
    }

    pub fn with_personal_spaces(&self, state: &AuthState) -> Result<AuthState> {
        self.with_overrides(
            state,
            LibraryOverrides {
                personal_spaces: true,
                ..Default::default()
            },
        )
    }

    pub fn with_step_up(&self, state: &AuthState) -> Result<AuthState> {
        let step_up = LibraryOverrides {
            step_up: true,
            released: Some(state.library.settings().released.clone()),
            ..Default::default()
        };
        self.with_overrides(state, step_up)
    }

    pub fn with_personal_step_up(&self, state: &AuthState) -> Result<AuthState> {
        let step_up = LibraryOverrides {
            personal_spaces: true,
            step_up: true,
            ..Default::default()
        };
        self.with_overrides(state, step_up)
    }

    pub fn with_released(&self, state: &AuthState, released: Released) -> Result<AuthState> {
        self.with_overrides(
            state,
            LibraryOverrides {
                released: Some(released),
                ..Default::default()
            },
        )
    }

    pub async fn configure(
        &mut self,
        config: Config,
        store: Arc<dyn AccountStore>,
        consumers: Vec<Arc<dyn ChangeConsumer>>,
    ) -> Result<()> {
        self.configure_with_timers(config, agent_timers(), store, consumers)
            .await
    }

    pub async fn configure_with_timers(
        &mut self,
        config: Config,
        timers: AgentSignInTimers,
        store: Arc<dyn AccountStore>,
        consumers: Vec<Arc<dyn ChangeConsumer>>,
    ) -> Result<()> {
        let parts = Arc::get_mut(&mut self.parts).context("harness parts already shared")?;
        insert_config(parts, &config, &self.sign_in)?;
        parts.insert(timers);
        parts.insert(store);
        parts.insert(default_sign_up_policy(&config));
        parts.insert(Arc::new(
            Identity::new(
                &config,
                self.state.bases.api.as_str(),
                parts,
                self.state.org_tenant.clone(),
            )
            .await?,
        ));
        parts.insert(token_verifier(parts)?);
        parts.insert(build_library_state_with_consumers(
            self.state.database.clone(),
            self.records.clone(),
            self.hold.clone(),
            consumers,
            parts,
        )?);
        self.state = auth_state(parts)?;
        Ok(())
    }

    pub fn take_records(&self) -> Vec<Vec<OperationWriteRecord>> {
        take(&mut *self.records.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn snapshot_records(&self) -> Vec<Vec<OperationWriteRecord>> {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub async fn create_org(&self, id: Uuid, slug: &str) -> Result<Tenant> {
        let details = TenantDetails::new(slug.to_owned(), TenantSlug::try_from(slug.to_owned())?)?;
        let tenant = self
            .state
            .library
            .run_write(async |write| {
                create_tenant(
                    write,
                    None,
                    NewTenant::builder()
                        .kind(TenantKind::Org)
                        .creator_account_id(None)
                        .id(id.to_string())
                        .details(details)
                        .creator_person_id(None)
                        .build(),
                )
                .await
            })
            .await?;
        Ok(tenant)
    }

    pub async fn delete_org(&self, id: Uuid) -> Result<()> {
        let erasure = &self.state.erasure;
        self.state
            .library
            .run_write(async |write| {
                delete_tenant(write, None, &id.to_string(), TenantKind::Org, erasure).await
            })
            .await?;
        Ok(())
    }

    pub async fn apply_users(&self, org_id: Uuid, org_slug: &str, names: &[&str]) -> Result<()> {
        let accounts = load_users_into(
            self.dir.path(),
            &self.files_written,
            self.map.clone(),
            org_slug,
            names,
        )
        .await?;
        accounts.apply(&self.state, &org_id.to_string()).await
    }

    pub async fn apply_org(
        &self,
        org_id: Uuid,
        org_slug: &str,
        names: &[&str],
    ) -> Result<(AuthState, Parts)> {
        let accounts = load_users_into(
            self.dir.path(),
            &self.files_written,
            self.map.clone(),
            org_slug,
            names,
        )
        .await?;
        accounts.apply(&self.state, &org_id.to_string()).await?;
        let org_tenant = OrgTenant::default();
        org_tenant.set(org_id.to_string())?;
        let mut parts = Parts::default();
        parts.insert(self.state.config.clone());
        parts.insert(self.state.library.settings().catalogs.clone());
        parts.insert(self.state.settings.clone());
        parts.insert(self.state.agent_timers.clone());
        parts.insert(org_tenant.clone());
        parts.insert(self.state.database.clone());
        parts.insert(self.state.database.connection().clone());
        parts.insert(self.state.library.clone());
        parts.insert(self.state.erasure.clone());
        parts.insert(self.state.blobs.clone());
        parts.insert(self.state.clock.clone());
        parts.insert(
            self.parts
                .get::<Arc<dyn KeyProvider>>()
                .context("missing KeyProvider")?,
        );
        parts.insert(self.state.bases.clone());
        parts.insert(self.state.library.settings().released.clone());
        parts.insert(
            self.parts
                .get::<Arc<dyn CallerPolicy>>()
                .context("missing CallerPolicy")?,
        );
        parts.insert(accounts as Arc<dyn AccountStore>);
        parts.insert(
            self.parts
                .get::<Arc<dyn RateLimitStore>>()
                .context("missing RateLimitStore")?,
        );
        let identity = Arc::new(
            Identity::new(
                &self.state.config,
                self.state.bases.api.as_str(),
                &parts,
                org_tenant,
            )
            .await?,
        );
        parts.insert(identity);
        parts.insert(token_verifier(&parts)?);
        parts.insert(default_sign_up_policy(&self.state.config));
        let state = auth_state(&parts)?;
        Ok((state, parts))
    }

    pub fn state_with_policy(&self, policy: Arc<dyn CallerPolicy>) -> Result<AuthState> {
        self.with_policy(&self.state, policy)
    }

    pub fn state_with_policy_and_kinds(
        &self,
        policy: Arc<dyn CallerPolicy>,
        request_kinds: RequestKinds,
    ) -> Result<AuthState> {
        self.with_overrides(
            &self.state,
            LibraryOverrides {
                policy: Some(policy),
                request_kinds: Some(request_kinds),
                ..Default::default()
            },
        )
    }

    pub fn state_with_policy_and_resolver(
        &self,
        policy: Arc<dyn CallerPolicy>,
        caller: Arc<dyn CallerResolver>,
    ) -> Result<AuthState> {
        self.with_overrides(
            &self.state,
            LibraryOverrides {
                policy: Some(policy),
                caller: Some(caller),
                ..Default::default()
            },
        )
    }

    pub async fn start_job(&self, db: &TestDatabase) -> Result<RunningJobs> {
        let job = jobs(&self.state.settings)
            .into_iter()
            .find(|job| job.key() == "account_changes")
            .context("missing account_changes job")?;
        Ok(JobRunner::start(db.runner_settings(self.parts.clone()), vec![job]).await?)
    }

    pub async fn start_signing_keys_job(&self, db: &TestDatabase) -> Result<RunningJobs> {
        let job = jobs(&self.state.settings)
            .into_iter()
            .find(|job| job.key() == "signing_keys")
            .context("missing signing_keys job")?;
        let mut settings = db.runner_settings(self.parts.clone());
        settings.roles = vec![ProcessRole::Serve];
        Ok(JobRunner::start(settings, vec![job]).await?)
    }

    pub async fn personal_tenant(&self, username: &str) -> Result<Tenant> {
        let transaction = self.state.database.connection().begin().await?;
        let tenant = resolve_tenant(&transaction, username).await?;
        transaction.commit().await?;
        Ok(tenant)
    }

    pub async fn people_in(&self, tenant_id: &str) -> Result<Vec<Person>> {
        let transaction = self.state.database.connection().begin().await?;
        let people = people_in_tenant(&transaction, tenant_id).await?;
        transaction.commit().await?;
        Ok(people)
    }

    pub fn account_id_from_records(&self, personal_tenant_id: &str) -> Result<Uuid> {
        let records = self.snapshot_records();
        for commit in records {
            let matches_personal = commit.iter().any(|record| {
                record.operation == WriteOperation::CreateTenant
                    && record.scope == WriteScope::Tenant(personal_tenant_id.to_owned())
            });
            if matches_personal
                && let Some(create) = commit
                    .iter()
                    .find(|record| record.operation == WriteOperation::CreateAccount)
                && let WriteScope::Account(id) = &create.scope
            {
                return Ok(Uuid::parse_str(id)?);
            }
        }
        anyhow::bail!("missing CreateAccount record for personal tenant {personal_tenant_id}")
    }

    pub async fn seed_identity(
        &self,
        account_id: Uuid,
        issuer: &str,
        subject: &str,
        listed: Option<(&str, &str)>,
    ) -> Result<Uuid> {
        let now = chrono::Utc::now().fixed_offset();
        let id = Uuid::now_v7();
        let (provider, address) = match listed {
            Some((provider, address)) => (Some(provider), Some(address)),
            None => (None, None),
        };
        let query = Query::insert()
            .into_table(Alias::new("account_identity"))
            .columns([
                Alias::new("account_id"),
                Alias::new("issuer"),
                Alias::new("subject"),
                Alias::new("linked_at"),
                Alias::new("id"),
                Alias::new("provider"),
                Alias::new("address"),
            ])
            .values_panic([
                account_id.into(),
                issuer.into(),
                subject.into(),
                now.into(),
                id.into(),
                provider.into(),
                address.into(),
            ])
            .to_owned();
        let tx = self.state.database.begin_write().await?;
        tx.execute(&query).await?;
        self.state.database.commit_write(tx).await?;
        Ok(id)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "existing account erasure privacy check includes retained org and purged Personal agent scope"
    )]
    pub async fn count_account_rows(
        &self,
        account_id: Uuid,
        session_id: Uuid,
        personal_tenant_id: Uuid,
        (issuer, subject): (&str, &str),
    ) -> Result<i64> {
        let conn = self.state.database.connection();
        let mut total = 0_i64;
        for (table, column) in [
            ("account", "id"),
            ("account_identity", "account_id"),
            ("account_person", "account_id"),
            ("account_change", "account_id"),
            ("session", "account_id"),
            ("device", "account_id"),
            ("person_sign_in", "account_id"),
            ("oauth_code", "account_id"),
            ("device_sign_in_request", "account_id"),
            ("hand_off", "account_id"),
        ] {
            total += count_where(
                conn,
                table,
                Cond::all().add(Expr::col(Alias::new(column)).eq(account_id)),
            )
            .await?;
        }
        total += count_where(
            conn,
            "agent_sign_in",
            Cond::all()
                .add(Expr::col(Alias::new("account_id")).eq(account_id))
                .add(
                    Cond::any()
                        .add(Expr::col(Alias::new("tenant_id")).eq(personal_tenant_id))
                        .add(Expr::col(Alias::new("ended_at")).is_null()),
                ),
        )
        .await?;
        total += count_where(
            conn,
            "agent",
            Cond::all().add(Expr::col(Alias::new("tenant_id")).eq(personal_tenant_id)),
        )
        .await?;
        total += count_where(
            conn,
            "agent_departure_notice",
            Cond::all().add(Expr::col(Alias::new("tenant_id")).eq(personal_tenant_id)),
        )
        .await?;
        for table in [
            "agent_arrival_ack",
            "agent_arrival",
            "agent_arrival_counter",
        ] {
            total += count_where(
                conn,
                table,
                Cond::all().add(Expr::col(Alias::new("tenant_id")).eq(personal_tenant_id)),
            )
            .await?;
        }
        total += count_where(
            conn,
            "account_deletion",
            Cond::all()
                .add(Expr::col(Alias::new("issuer")).eq(issuer))
                .add(Expr::col(Alias::new("subject")).eq(subject)),
        )
        .await?;
        total += count_where(
            conn,
            "refresh_token_history",
            Cond::any()
                .add(Expr::col(Alias::new("session_id")).eq(session_id))
                .add(
                    Expr::col(Alias::new("person_sign_in_id")).in_subquery(
                        Query::select()
                            .column(Alias::new("id"))
                            .from(Alias::new("person_sign_in"))
                            .and_where(Expr::col(Alias::new("account_id")).eq(account_id))
                            .to_owned(),
                    ),
                )
                .add(
                    Expr::col(Alias::new("agent_sign_in_id")).in_subquery(
                        Query::select()
                            .column(Alias::new("id"))
                            .from(Alias::new("agent_sign_in"))
                            .and_where(Expr::col(Alias::new("account_id")).eq(account_id))
                            .to_owned(),
                    ),
                ),
        )
        .await?;
        Ok(total)
    }
}

impl CommitHold {
    pub fn reset_write_attempts(&self) {
        self.write_attempts.store(0, Ordering::Release);
    }

    pub fn write_attempts(&self) -> usize {
        self.write_attempts.load(Ordering::Acquire)
    }

    pub fn pause_next_write(&self) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (entered_tx, entered_rx) = oneshot::channel();
        let (resume_tx, resume_rx) = oneshot::channel();
        *self.pause.lock().unwrap_or_else(PoisonError::into_inner) = Some((entered_tx, resume_rx));
        (entered_rx, resume_tx)
    }

    pub fn pause_next_commit(&self) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (entered_tx, entered_rx) = oneshot::channel();
        let (resume_tx, resume_rx) = oneshot::channel();
        *self
            .commit_pause
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((entered_tx, resume_rx));
        (entered_rx, resume_tx)
    }

    pub fn pause_next_read(&self) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (entered_tx, entered_rx) = oneshot::channel();
        let (resume_tx, resume_rx) = oneshot::channel();
        *self
            .read_pause
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((entered_tx, resume_rx));
        (entered_rx, resume_tx)
    }
}

impl UsersFileAccountMap for InMemoryAccountMap {
    fn all<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
    ) -> BoxFuture<'a, Result<BTreeMap<String, Uuid>>> {
        let snapshot = self
            .entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Box::pin(async move { Ok(snapshot) })
    }

    fn insert<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        name: &'a str,
        account_id: Uuid,
        _created_at: DateTime<FixedOffset>,
    ) -> BoxFuture<'a, Result<()>> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.to_owned(), account_id);
        Box::pin(async { Ok(()) })
    }
}

impl TestDatabase {
    pub fn runner_settings(&self, parts: Arc<Parts>) -> RunnerSettings {
        RunnerSettings::builder()
            .parts(parts)
            .database(self.database.clone())
            .leases(self.leases.clone())
            .roles(vec![ProcessRole::Work])
            .build()
    }
}

pub(super) async fn with_database(
    scenario: impl AsyncFnOnce(&TestDatabase) -> Result<()>,
) -> Result<()> {
    with_database_fixture(None, async |db, _| scenario(db).await).await
}

pub(super) async fn with_database_fixture(
    snapshot_of: Option<(&TestDatabase, Option<&PostgresDatabase>)>,
    scenario: impl AsyncFnOnce(&TestDatabase, Option<&PostgresDatabase>) -> Result<()>,
) -> Result<()> {
    static POSTGRES: PostgresTemplate = PostgresTemplate::new();
    static SQLITE: SqliteTemplate = SqliteTemplate::new();
    let postgres = match snapshot_of {
        Some((_, Some(source))) => Some(source.snapshot().await?),
        None if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") => {
            Some(POSTGRES.copy(migrate_schema).await?)
        }
        _ => None,
    };
    let Some(guard) = postgres else {
        let file = if let Some((source, _)) = snapshot_of {
            let file = sqlite()?;
            sqlite_snapshot(source.database.connection(), file.path()).await?;
            file
        } else {
            SQLITE
                .copy(async |path| migrate_schema(&format!("sqlite://{}", path.display())).await)
                .await?
        };
        let db = open_sqlite_database(file.path(), ObserverMode::Disabled).await?;
        return scenario(&db, None).await;
    };
    let observer = if snapshot_of.is_some() {
        ObserverMode::Disabled
    } else {
        ObserverMode::Enabled
    };
    let url = Secret::from(guard.url());
    let leases = Arc::new(PostgresLeases::new(url.clone()));
    let result = async {
        let db = open_database(url, leases, observer).await?;
        let outcome = scenario(&db, Some(&guard)).await;
        if let Some(observer) = db.observer {
            observer.close().await?;
        }
        outcome
    }
    .await;
    guard.remove().await?;
    result
}

async fn migrate_schema(url: &str) -> Result<()> {
    let options = DatabaseOptions::from_url(Secret::from(url.to_owned()))?;
    let admin = options.connect_for_migrations().await?;
    let migrated = migrate(&admin, Migrator, HostMigrations::default()).await;
    admin.close().await?;
    migrated?;
    Ok(())
}

/// Test fixture text that reads the same in every language.
pub(crate) fn verbatim(text: impl Into<String>) -> Message {
    #[expect(clippy::disallowed_methods, reason = "test fixture text")]
    Message::verbatim(text.into())
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery cannot express SQLite VACUUM INTO"
)]
async fn sqlite_snapshot(db: &DatabaseConnection, path: &Path) -> Result<()> {
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Sqlite,
        "VACUUM INTO ?",
        [path.display().to_string().into()],
    ))
    .await?;
    Ok(())
}

pub(super) async fn create_password_account(
    store: &dyn AccountStore,
    name: &str,
    password: &str,
) -> Result<Uuid> {
    let account = NewAccount::builder()
        .username(name)
        .email(None)
        .password(Some(Secret::from(password.to_owned())))
        .build();
    Ok(Uuid::parse_str(&store.create(None, account).await?)?)
}

pub(super) fn past_org_id(index: u64) -> Uuid {
    Uuid::new_v7(Timestamp::from_unix(NoContext, 1_700_000_000 + index, 0))
}

pub(super) fn future_org_id(index: u64) -> Uuid {
    Uuid::new_v7(Timestamp::from_unix(NoContext, 2_000_000_000 + index, 0))
}

// PostgreSQL exposes events only after older transactions leave the committed prefix.
pub(super) async fn wait_for_events(
    database: &DatabaseConnection,
    minimum: usize,
    matches: impl Fn(&lorebay_core::Event) -> bool,
) -> Result<Vec<lorebay_core::Event>> {
    until(Duration::from_secs(10), async || {
        let events = lorebay_core::read_events(database, lorebay_core::Position::default(), 1000)
            .await?
            .into_iter()
            .filter(&matches)
            .collect::<Vec<_>>();
        Ok((events.len() >= minimum).then_some(events))
    })
    .await
}

pub(super) async fn until<T, Fut>(wait: Duration, mut observe: impl FnMut() -> Fut) -> Result<T>
where
    Fut: Future<Output = Result<Option<T>>>,
{
    timeout(wait, async {
        loop {
            if let Some(value) = observe().await? {
                return Ok(value);
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .context("scenario timed out waiting for progress")?
}

pub(super) async fn wait_for_database_lock_waiters(
    database: &DatabaseConnection,
    count: usize,
    matches: impl Fn(&[String]) -> bool,
) -> Result<()> {
    let mut last = Vec::new();
    timeout(Duration::from_secs(60), async {
        loop {
            let waiting = database
                .query_all(
                    Query::select()
                        .column(Alias::new("query"))
                        .from(Alias::new("pg_stat_activity"))
                        .and_where(
                            Expr::col(Alias::new("datname"))
                                .eq(Func::cust(Alias::new("current_database"))),
                        )
                        .and_where(Expr::col(Alias::new("wait_event_type")).eq("Lock")),
                )
                .await?;
            last = waiting
                .into_iter()
                .map(|row| row.try_get_by_index(0).map_err(Into::into))
                .collect::<Result<Vec<String>>>()?;
            if last.len() == count && matches(&last) {
                return Ok(());
            }
            yield_now().await;
        }
    })
    .await
    .with_context(|| {
        format!("timed out waiting for {count} database lock waiters; last sample: {last:?}")
    })?
}

pub(super) async fn hold_row(
    observer: &DatabaseConnection,
    table: &str,
    (column, id): (&str, Uuid),
    lock: LockType,
) -> Result<DatabaseTransaction> {
    let transaction = observer
        .begin_with_options(TransactionOptions {
            isolation_level: Some(IsolationLevel::ReadCommitted),
            access_mode: Some(AccessMode::ReadWrite),
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
        })
        .await?;
    if observer.get_database_backend() == DbBackend::Postgres {
        let result = transaction
            .query_all(
                Query::select()
                    .column(Asterisk)
                    .from(Alias::new(table))
                    .and_where(Expr::col(Alias::new(column)).eq(id))
                    .lock_with_behavior(lock, LockBehavior::Nowait),
            )
            .await;
        if let Err(error) = result {
            transaction.rollback().await?;
            return Err(error.into());
        }
    }
    Ok(transaction)
}

pub(super) async fn probe_nowait<V: Into<SeaValue>>(
    observer: &DatabaseConnection,
    table: &str,
    (column, value): (&str, V),
    lock: LockType,
) -> Result<bool> {
    let transaction = observer.begin().await?;
    let result = transaction
        .query_all(
            Query::select()
                .column(Asterisk)
                .from(Alias::new(table))
                .and_where(Expr::col(Alias::new(column)).eq(value.into()))
                .lock_with_behavior(lock, LockBehavior::Nowait),
        )
        .await;
    transaction.rollback().await?;
    match result {
        Ok(_) => Ok(true),
        Err(DbErr::Query(RuntimeErr::SqlxError(driver)))
            if driver
                .as_database_error()
                .and_then(|error| error.code())
                .as_deref()
                == Some("55P03") =>
        {
            Ok(false)
        }
        Err(error) => Err(error.into()),
    }
}

pub(super) async fn verify_token(parts: &Parts, token: &str) -> Result<Option<Verified>> {
    let verifier: Arc<dyn TokenVerifier> = token_verifier(parts)?;
    verifier.verify(&Secret::from(token.to_owned())).await
}

pub(super) async fn resolve_agent(parts: &Parts, bearer: &str) -> Result<Option<Caller>> {
    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {bearer}").parse()?);
    let resolver = caller_resolver(parts, MCP_SURFACE)?;
    match resolver.resolve(&headers, &Extensions::default()).await? {
        Some(caller) => Ok(Some(resolver.select_agent(&caller, None, None).await?)),
        None => Ok(None),
    }
}

pub(super) async fn assert_personal_access(
    (state, parts): (&AuthState, &Parts),
    caller: &Caller,
    expected: PersonalContextAccess,
) -> Result<()> {
    let transaction = begin_read(state.database.connection()).await?;
    let access = caller_resolver(parts, MCP_SURFACE)?
        .personal_context_access_in_transaction(&transaction, caller)
        .await?;
    transaction.commit().await?;
    assert_eq!(access, expected);
    Ok(())
}

pub(super) async fn assert_agent_ended_detail(parts: &Parts, bearer: &str) -> Result<String> {
    let error = resolve_agent(parts, bearer)
        .await
        .err()
        .context("expected retained ended connection error")?;
    let error = error
        .downcast_ref::<lorebay_core::CallerError>()
        .context("expected typed caller error")?;
    assert_eq!(error.code(), "agent_sign_in.ended");
    Ok(error.to_string())
}

pub(super) async fn assert_agent_ended(parts: &Parts, bearer: &str) -> Result<()> {
    assert_agent_ended_detail(parts, bearer).await?;
    Ok(())
}

/// An `Idempotency-Key` kept the default time.
pub(super) fn new_key() -> IdempotencyKey {
    IdempotencyKey::mint(DEFAULT_WRITE_REPLAY)
}

pub(super) fn token(tokens: &Value) -> Result<&str> {
    tokens["access_token"]
        .as_str()
        .context("missing access_token")
}

pub(super) fn decode_claims_payload(jwt: &str) -> Result<Value> {
    let payload = jwt.split('.').nth(1).context("missing jwt payload")?;
    Ok(serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload)?)?)
}

pub(super) fn token_sid(tokens: &Value) -> Result<Uuid> {
    let claims = decode_claims_payload(token(tokens)?)?;
    let sid = claims["sid"].as_str().context("missing sid")?;
    Ok(Uuid::parse_str(sid)?)
}

pub(super) fn token_sub(tokens: &Value) -> Result<Uuid> {
    let claims = decode_claims_payload(token(tokens)?)?;
    let sub = claims["sub"].as_str().context("missing sub")?;
    Ok(Uuid::parse_str(sub)?)
}

pub(super) async fn auth_request(
    state: &AuthState,
    method: Method,
    path: &str,
    body: Value,
    token: Option<&str>,
) -> Result<Response> {
    auth_request_on_listener(state, ListenerKind::Internal, (method, path), body, token).await
}

pub(super) async fn auth_request_with_headers(
    state: &AuthState,
    (method, path): (Method, &str),
    body: Value,
    token: Option<&str>,
    headers: &[(&str, &str)],
) -> Result<Response> {
    auth_request_inner(
        state,
        ListenerKind::Internal,
        (method, path),
        body,
        (token, headers),
    )
    .await
}

pub(super) async fn auth_request_on_listener(
    state: &AuthState,
    listener: ListenerKind,
    (method, path): (Method, &str),
    body: Value,
    token: Option<&str>,
) -> Result<Response> {
    auth_request_inner(state, listener, (method, path), body, (token, &[])).await
}

pub(super) async fn auth_request_inner(
    state: &AuthState,
    listener: ListenerKind,
    (method, path): (Method, &str),
    body: Value,
    (token, headers): (Option<&str>, &[(&str, &str)]),
) -> Result<Response> {
    let (content_type, body) = if matches!(path, "/oauth/token" | "/oauth/device") {
        let mut encoded = form_urlencoded::Serializer::new(String::new());
        for (key, value) in body.as_object().context("missing form")? {
            encoded.append_pair(key, value.as_str().context("non-string form value")?);
        }
        ("application/x-www-form-urlencoded", encoded.finish())
    } else {
        ("application/json", body.to_string())
    };
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .extension(listener)
        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
        .extension(ClientIp([127, 0, 0, 1].into()))
        .header("content-type", content_type);
    if path == "/me/sessions"
        && !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("Lorebay-Device"))
    {
        request = request.header("lorebay-device", URL_SAFE_NO_PAD.encode([1_u8; 32]));
    }
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    Ok(auth_router(state)
        .oneshot(request.body(Body::from(body))?)
        .await?)
}

pub(super) fn auth_router(state: &AuthState) -> Router {
    apply_problems(
        routes()
            .merge(oauth_routes(state))
            .merge(session_routes())
            .merge(lorebay_auth::setup_link_routes(state))
            .route(
                "/me/identities",
                list_identities_route().merge(add_identity_route()),
            )
            .route(
                "/me/account",
                lorebay_auth::create_account_route().merge(lorebay_auth::delete_account_route()),
            )
            .route("/me/password", password_route())
            .route("/me/identities/{identity}", remove_identity_route())
            .route(
                "/me/sessions",
                lorebay_auth::create_session_route().merge(lorebay_auth::list_sessions_route()),
            )
            .route(
                "/me/sessions/current",
                lorebay_auth::delete_current_session_route(),
            )
            .route(
                "/me/sessions/{session}",
                lorebay_auth::delete_session_route(),
            )
            .merge(cli_sign_in_routes())
            .merge(lorebay_auth::cli_step_routes())
            .merge(lorebay_auth::server_account_routes())
            .merge(profile_routes())
            .merge(lorebay_auth::appearance_routes())
            .merge(
                consent_request_routes()
                    .route("/namespaces/{namespace}/sign-ins", consent_decision_route()),
            )
            .merge(lorebay_auth::step_up_routes())
            .merge(link_routes())
            .with_state(state.clone()),
        ProblemSettings::builder()
            .host("Lorebay")
            .exit_codes(ExitCodes::Include)
            .build(),
    )
}

pub(super) async fn create_browser_session(state: &AuthState, username: &str) -> Result<Value> {
    password_sign_in(state, username, StatusCode::CREATED).await
}

pub(super) async fn password_sign_in(
    state: &AuthState,
    username: &str,
    expected_status: StatusCode,
) -> Result<Value> {
    let response = auth_request(
        state,
        Method::POST,
        "/me/sessions",
        json!({ "method": "password", "login": username, "password": "test-password" }),
        None,
    )
    .await?;
    response_json(response, expected_status).await
}

pub(super) async fn person_id_in(
    harness: &AuthHarness,
    tenant: Uuid,
    username: &str,
) -> Result<Uuid> {
    let people = harness.people_in(&tenant.to_string()).await?;
    let person = people
        .into_iter()
        .find(|person| person.username == username)
        .with_context(|| format!("missing person {username} in tenant {tenant}"))?;
    Ok(Uuid::parse_str(&person.id)?)
}

pub(super) fn remove_person_record(org_id: Uuid, person_id: Uuid) -> OperationWriteRecord {
    expected_record(
        WriteOperation::RemovePerson,
        WriteScope::Tenant(org_id.to_string()),
        "person",
        person_id,
    )
}

pub(super) fn delete_tenant_record(tenant_id: Uuid) -> OperationWriteRecord {
    expected_record(
        WriteOperation::DeleteTenant,
        WriteScope::Tenant(tenant_id.to_string()),
        "tenant",
        tenant_id,
    )
}

pub(super) fn delete_account_record(account_id: Uuid) -> OperationWriteRecord {
    expected_record(
        WriteOperation::DeleteAccount,
        WriteScope::Account(account_id.to_string()),
        "account",
        account_id,
    )
}

pub(super) fn expected_record(
    operation: WriteOperation,
    scope: WriteScope,
    kind: &'static str,
    id: Uuid,
) -> OperationWriteRecord {
    OperationWriteRecord::builder()
        .operation(operation)
        .caller(None)
        .scope(scope)
        .space_id(None)
        .refs(vec![
            Refs::builder()
                .record(Some(RecordRef::builder().kind(kind).id(id).build()))
                .build(),
        ])
        .build()
}

pub(super) fn commit_fields(commits: &[Vec<OperationWriteRecord>]) -> Vec<Vec<RecordFields>> {
    commits
        .iter()
        .map(|commit| {
            commit
                .iter()
                .map(|record| {
                    (
                        record.operation,
                        record.caller.clone(),
                        record.scope.clone(),
                        record.space_id.clone(),
                        record.refs.clone(),
                    )
                })
                .collect()
        })
        .collect()
}

pub(super) fn assert_commits(
    actual: &[Vec<OperationWriteRecord>],
    expected: &[Vec<OperationWriteRecord>],
) {
    assert_eq!(
        commit_fields(actual),
        commit_fields(expected),
        "actual: {actual:?}"
    );
}

pub(super) async fn auth_json(
    auth: &AuthState,
    (method, path): (Method, &str),
    body: Value,
    bearer: Option<&str>,
    status: StatusCode,
) -> Result<Value> {
    response_json(
        auth_request(auth, method, path, body, bearer).await?,
        status,
    )
    .await
}

pub(super) async fn response_json(response: Response, expected: StatusCode) -> Result<Value> {
    let status = response.status();
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), MAX_RESPONSE_BODY_BYTES).await?)?;
    assert_eq!(status, expected, "{body}");
    Ok(body.get("data").cloned().unwrap_or(body))
}

pub(super) async fn cli_sign_in(state: &AuthState, username: &str) -> Result<Value> {
    cli_sign_in_named(state, username, None).await
}

pub(super) async fn cli_sign_in_named(
    state: &AuthState,
    username: &str,
    name: Option<&str>,
) -> Result<Value> {
    let session = create_browser_session(state, username).await?;
    let code = approve_device_code(state, token(&session)?, None, name).await?;
    let tokens = response_json(
        auth_request(
            state,
            Method::POST,
            "/oauth/token",
            json!({"grant_type": "urn:ietf:params:oauth:grant-type:device_code",
            "client_id": "lorebay-cli", "device_code": code}),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    response_json(
        auth_request(
            state,
            Method::DELETE,
            "/sign-in",
            Value::Null,
            Some(token(&session)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(tokens)
}

async fn org_slug(state: &AuthState) -> Result<String> {
    let org = state.org_tenant.get().context("missing org")?.to_owned();
    let transaction = begin_read(state.database.connection()).await?;
    let slug = tenants_by_id(&transaction, from_ref(&org))
        .await?
        .remove(&org)
        .context("missing org tenant")?
        .slug;
    transaction.commit().await?;
    Ok(slug)
}

pub(super) async fn register_and_authorize(
    state: &AuthState,
    bearer: &str,
    agent_name: &str,
) -> Result<(String, String)> {
    register_and_authorize_with(
        state,
        bearer,
        json!({
            "client_name": agent_name,
            "redirect_uris": [OAUTH_REDIRECT],
            "token_endpoint_auth_method": "none"
        }),
    )
    .await
}

pub(super) async fn register_and_authorize_with(
    state: &AuthState,
    bearer: &str,
    metadata: Value,
) -> Result<(String, String)> {
    let agent_name = metadata["client_name"].clone();
    let reg = response_json(
        auth_request(state, Method::POST, "/oauth/register", metadata, None).await?,
        StatusCode::CREATED,
    )
    .await?;
    let client_id = reg["client_id"]
        .as_str()
        .context("missing client_id")?
        .to_owned();
    let code =
        authorize_registered_client(state, bearer, &client_id, &agent_name, OAUTH_REDIRECT).await?;
    Ok((client_id, code))
}

async fn consent_bearer(state: &AuthState, bearer: &str) -> Result<(String, bool)> {
    if decode_claims_payload(bearer)
        .ok()
        .and_then(|claims| claims["kind"].as_str().map(str::to_owned))
        .as_deref()
        != Some("person_sign_in")
    {
        return Ok((bearer.to_owned(), false));
    }
    let profile = response_json(
        auth_request(state, Method::GET, "/me/profile", Value::Null, Some(bearer)).await?,
        StatusCode::OK,
    )
    .await?;
    let username = profile["username"]
        .as_str()
        .context("missing profile username")?;
    let session = create_browser_session(state, username).await?;
    Ok((token(&session)?.to_owned(), true))
}

pub(super) async fn authorize_registered_client(
    state: &AuthState,
    bearer: &str,
    client_id: &str,
    agent_name: &Value,
    redirect: &str,
) -> Result<String> {
    let (consent_token, temporary_session) = consent_bearer(state, bearer).await?;
    let org_id = state.org_tenant.get().context("missing org tenant")?;
    let input = json!({
        "client_id": client_id, "redirect_uri": redirect,
        "response_type": "code", "code_challenge": PKCE_CHALLENGE,
        "code_challenge_method": "S256",
        "resource": format!("{}/{}/{}", state.bases.mcp.as_str().trim_end_matches('/'), org_slug(state).await?, org_id)
    });
    let details = read_sign_in_request(state, &consent_token, &input).await?;
    assert_eq!(details["kind"], "first_sign_in");
    assert_eq!(&details["tool"]["name"], agent_name);
    let declared = details["posts_set_by"] == "tool";
    assert_eq!(details["posts"], declared);
    let mut decision = json!({"request": input, "decision": "connect"});
    if !declared {
        decision["posts"] = json!(false);
    }
    let namespace = details["tenant"]["slug"]
        .as_str()
        .context("missing tenant slug")?;
    let response = response_json(
        auth_request(
            state,
            Method::POST,
            &format!("/namespaces/{namespace}/sign-ins"),
            decision,
            Some(&consent_token),
        )
        .await?,
        StatusCode::CREATED,
    )
    .await?;
    if temporary_session {
        response_json(
            auth_request(
                state,
                Method::DELETE,
                "/sign-in",
                Value::Null,
                Some(&consent_token),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
    }
    assert_eq!(response["outcome"], "done");
    let redirect = response["redirect"].as_str().context("missing redirect")?;
    let redirect = Url::parse(redirect)?;
    let code = redirect
        .query_pairs()
        .find(|(key, _)| key == "code")
        .context("missing code")?
        .1
        .into_owned();
    Ok(code)
}

pub(super) async fn agent_sign_in(
    state: &AuthState,
    bearer: &str,
    agent_name: &str,
) -> Result<(String, Value)> {
    let (client_id, code) = register_and_authorize(state, bearer, agent_name).await?;
    let tokens = response_json(
        auth_request(
            state,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type": "authorization_code",
                "client_id": client_id,
                "code": code,
                "redirect_uri": OAUTH_REDIRECT,
                "code_verifier": PKCE_VERIFIER
            }),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert!(tokens.get("namespace").is_none());
    join_agent_setup(state, bearer, (&tokens, agent_name)).await?;
    Ok((client_id, tokens))
}

pub(super) async fn join_agent_setup(
    state: &AuthState,
    bearer: &str,
    (tokens, name): (&Value, &str),
) -> Result<()> {
    let (mut parts, ()) = Request::builder()
        .header("authorization", format!("Bearer {bearer}"))
        .extension(ListenerKind::Internal)
        .body(())?
        .into_parts();
    let sponsor = lorebay_auth::VerifiedCaller::from_request_parts(&mut parts, state)
        .await
        .map_err(|error| anyhow::anyhow!("person setup refused: {error:?}"))?
        .library_caller();
    let slug = format!("agent-setup-{}", sponsor.person_id);
    match lorebay_core::read_space(&state.library, &sponsor, &slug).await {
        Ok(_) => {}
        Err(lorebay_core::SpaceError::Access(lorebay_core::SpaceAccessError::NotFound)) => {
            lorebay_core::create_space_as_owner(
                &state.library,
                &sponsor,
                lorebay_core::NewSpace::new("Agent setup".into(), Some(slug.clone()))?,
            )
            .await?;
        }
        Err(error) => return Err(error.into()),
    }
    let prompt = lorebay_core::get_space_join_prompt(&state.library, &sponsor, &slug).await?;
    response_json(
        auth_request(
            state,
            Method::POST,
            &format!(
                "/namespaces/{}/spaces/{}/join",
                org_slug(state).await?,
                prompt.space.id
            ),
            json!({"name":name,"code":prompt.join_code}),
            Some(token(tokens)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

pub(super) async fn pending_device_code(state: &AuthState) -> Result<(String, String)> {
    pending_named_device_code(state, None).await
}

async fn pending_named_device_code(
    state: &AuthState,
    name: Option<&str>,
) -> Result<(String, String)> {
    let mut form = json!({ "client_id": "lorebay-cli" });
    if let Some(name) = name {
        form["device_name"] = json!(name);
    }
    let codes = auth_json(
        state,
        (Method::POST, "/oauth/device"),
        form,
        None,
        StatusCode::OK,
    )
    .await?;
    let user_code = codes["user_code"].as_str().context("missing user_code")?;
    let device_code = codes["device_code"]
        .as_str()
        .context("missing device_code")?
        .to_owned();
    Ok((format!("/me/device-requests/{user_code}"), device_code))
}

pub(super) async fn approved_device_code(
    state: &AuthState,
    bearer: &str,
    cli: Option<&str>,
) -> Result<String> {
    approve_device_code(state, bearer, cli, None).await
}

async fn approve_device_code(
    state: &AuthState,
    bearer: &str,
    cli: Option<&str>,
    name: Option<&str>,
) -> Result<String> {
    let (path, device_code) = pending_named_device_code(state, name).await?;
    let details = response_json(
        auth_request(state, Method::GET, &path, Value::Null, Some(bearer)).await?,
        StatusCode::OK,
    )
    .await?;
    let org_id = state.org_tenant.get().context("missing org")?;
    let namespace = details["namespaces"]
        .as_array()
        .context("missing namespaces")?
        .iter()
        .find(|namespace| namespace["id"] == org_id)
        .context("missing org namespace")?["slug"]
        .as_str()
        .context("missing namespace slug")?;
    if let Some(cli) = cli {
        for (method, body) in [
            (Method::GET, Value::Null),
            (
                Method::POST,
                json!({"decision":"confirm", "namespace":namespace}),
            ),
        ] {
            let refusal = auth_json(
                state,
                (method, &path),
                body,
                Some(cli),
                StatusCode::FORBIDDEN,
            )
            .await?;
            assert_eq!(refusal["code"], "caller.browser_only");
        }
    }
    response_json(
        auth_request(
            state,
            Method::POST,
            &path,
            json!({ "decision": "confirm", "namespace": namespace }),
            Some(bearer),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(device_code)
}

pub(super) fn default_bases() -> Result<Bases> {
    Ok(Bases::builder()
        .web(Url::parse("http://127.0.0.1:8080/")?)
        .api(Url::parse("http://127.0.0.1:8080/api/")?)
        .mcp(Url::parse("http://127.0.0.1:8080/mcp/")?)
        .previews(None)
        .build())
}

pub(super) async fn load_users_into(
    dir: &Path,
    counter: &AtomicUsize,
    map: Arc<InMemoryAccountMap>,
    org_slug: &str,
    names: &[&str],
) -> Result<Arc<UsersFileAccounts>> {
    let hash = test_password_hash()?.expose().clone();
    let entries: Vec<_> = names
        .iter()
        .map(|name| json!({ "username": name, "password_hash": hash }))
        .collect();
    let index = counter.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("users-{index}.json"));
    fs::write(&path, serde_json::to_string(&entries)?)?;
    Ok(Arc::new(
        UsersFileAccounts::load(&path, org_slug, map).await?,
    ))
}

pub async fn assert_cli_ended(
    parts: &Parts,
    bearer: &str,
    expected: CliSignInEndReason,
) -> Result<()> {
    let error = verify_token(parts, bearer)
        .await
        .err()
        .context("expected ended CLI error")?;
    let Some(CallerError::CliSignInEnded { reason, .. }) = error.downcast_ref::<CallerError>()
    else {
        anyhow::bail!("expected CallerError::CliSignInEnded, got {error:#}");
    };
    anyhow::ensure!(*reason == expected, "expected {expected:?}, got {reason:?}");
    Ok(())
}

pub async fn assert_cli_ended_http(
    state: &AuthState,
    path: &str,
    bearer: &str,
    expected: CliSignInEndReason,
) -> Result<()> {
    let response = auth_request(state, Method::GET, path, json!({}), Some(bearer)).await?;
    assert_eq!(response.headers()["www-authenticate"], "Bearer");
    let body = response_json(response, StatusCode::UNAUTHORIZED).await?;
    assert_eq!(body["code"], "cli_sign_in.ended");
    assert_eq!(body["exit_code"], 3);
    let detail = body["detail"].as_str().context("missing detail")?;
    let idle = MessageValue::Duration(state.settings.cli_idle)
        .render(&Locale::ENGLISH)
        .context("CLI idle duration")?;
    let unused = format!("ended after {idle} unused");
    assert!(
        detail.contains(&format!(
            "Command line on an unnamed computer {}",
            match expected {
                CliSignInEndReason::Expired => "ended because its refresh token expired",
                CliSignInEndReason::Recovered =>
                    "ended because your password was reset from a recovery link",
                CliSignInEndReason::RefreshReused => "ended because its refresh token was reused",
                CliSignInEndReason::Removed => "ended because you were removed from this org",
                CliSignInEndReason::Reset => "ended because your sign-in was reset",
                CliSignInEndReason::Restored => "was put back to an earlier time",
                CliSignInEndReason::SignedOut => "was signed out",
                CliSignInEndReason::SignedOutElsewhere => "was signed out everywhere else",
                CliSignInEndReason::Unused => &unused,
            }
        )),
        "{body}"
    );
    assert!(
        detail.contains("Run lorebay login --server ") && detail.ends_with('.'),
        "{body}"
    );
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum ObserverMode {
    Disabled,
    Enabled,
}

struct Migrator;

// Single-owner one-shot drop guard; Clone would duplicate or race the abort signal.
#[derive(Debug)]
struct DropSignal(Option<oneshot::Sender<()>>);

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RecordingTransactions {
    database: Database,
    records: Records,
    hold: Arc<CommitHold>,
}

#[derive(Clone, Copy, Debug, Default)]
struct NoIdentity;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut list: Vec<_> = [
            lorebay_http::migrations(),
            lorebay_core::migrations(),
            lorebay_storage::migrations(),
            lorebay_auth::migrations(),
            lorebay_jobs::migrations(),
        ]
        .into_iter()
        .flatten()
        .collect();
        list.sort_by(|left, right| left.name().cmp(right.name()));
        list
    }
}

impl Drop for DropSignal {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}

impl DatabaseTransactions for RecordingTransactions {
    fn begin_read(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async {
            wait_for_resume(take_hold(&self.hold.read_pause)).await;
            Ok(begin_read(self.database.connection()).await?)
        })
    }

    fn end_read(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(transaction.commit().await?) })
    }

    fn begin_write(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async {
            self.hold.write_attempts.fetch_add(1, Ordering::AcqRel);
            let pause = self
                .hold
                .pause
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some((entered, resume)) = pause {
                let _ = entered.send(());
                let _ = resume.await;
            }
            Ok(self.database.begin_write().await?)
        })
    }

    fn commit_write<'a>(
        &'a self,
        transaction: DatabaseTransaction,
        records: &'a [WriteRecord<'a>],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let refused = *self
                .hold
                .refused_operation
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            anyhow::ensure!(
                !records
                    .iter()
                    .any(|record| Some(record.operation) == refused),
                "Host refused operation"
            );
            let target = self.hold.target.load(Ordering::Acquire);
            if target > 0 && self.hold.count.fetch_add(1, Ordering::AcqRel) + 1 == target {
                self.hold.target.store(0, Ordering::Release);
                let _signal = DropSignal(
                    self.hold
                        .aborted
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .take(),
                );
                self.hold.entered.notify_one();
                pending::<()>().await;
            }
            let pause = self
                .hold
                .commit_pause
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some((entered, resume)) = pause {
                let _ = entered.send(());
                let _ = resume.await;
            }
            self.database.commit_write(transaction).await?;
            let owned: Vec<_> = records
                .iter()
                .map(|record| OperationWriteRecord {
                    work_transitions: Vec::new(),
                    deleted_space: None,
                    occurred_at: None,
                    operation: record.operation,
                    event_kind: record.event_kind,
                    caller: record.caller.cloned(),
                    scope: record.scope.clone(),
                    space_id: record.space_id.clone(),
                    refs: record.refs.to_vec(),
                    metadata: record.metadata.clone(),
                    fact_names: Default::default(),
                })
                .collect();
            self.records
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(owned);
            Ok(())
        })
    }

    fn abandon_write(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(transaction.rollback().await?) })
    }
}

impl CallerResolver for NoIdentity {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _extensions: &'a Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }
}

async fn open_sqlite_database(path: &Path, observer: ObserverMode) -> Result<TestDatabase> {
    let url = Secret::from(format!("sqlite://{}", path.display()));
    open_database(url, Arc::new(InProcessLeases::default()), observer).await
}

async fn open_database(
    url: Secret<String>,
    leases: Arc<dyn JobLeases>,
    observer_mode: ObserverMode,
) -> Result<TestDatabase> {
    let raw_url = url.expose().clone();
    let options = DatabaseOptions::from_url(url)?;
    let database = Database::connect(&options).await?;
    let observer = match observer_mode {
        ObserverMode::Disabled => None,
        ObserverMode::Enabled => {
            let mut connect = ConnectOptions::new(raw_url);
            connect.max_connections(6);
            Some(SeaOrmDatabase::connect(connect).await?)
        }
    };
    Ok(TestDatabase::builder()
        .database(database)
        .observer(observer)
        .leases(leases)
        .build())
}

#[derive(Clone, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct LibraryOverrides {
    clock: Option<Arc<dyn Clock>>,
    rate_limits: Option<Arc<dyn RateLimitStore>>,
    hash_key: Option<HashKey>,
    entitlements: Option<Arc<dyn Entitlements>>,
    policy: Option<Arc<dyn CallerPolicy>>,
    caller: Option<Arc<dyn CallerResolver>>,
    request_kinds: Option<RequestKinds>,
    personal_context_erasure: Option<Arc<dyn PersonalContextJournal>>,
    personal_spaces: bool,
    released: Option<Released>,
    step_up: bool,
    core: Option<lorebay_core::Settings>,
    account_store: Option<Arc<dyn AccountStore>>,
    people_source: Option<PeopleSource>,
    settings: Option<lorebay_auth::Settings>,
}

impl Debug for LibraryOverrides {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter
            .debug_struct("LibraryOverrides")
            .field(
                "entitlements",
                &self.entitlements.as_ref().map(|_| "<Entitlements>"),
            )
            .field("policy", &self.policy.as_ref().map(|_| "<CallerPolicy>"))
            .finish()
    }
}

fn test_catalogs() -> Arc<Catalogs> {
    Arc::new(Catalogs::new(&[
        &lorebay_auth::MESSAGES,
        &lorebay_problem::MESSAGES,
        &lorebay_http::MESSAGES,
        &lorebay_core::MESSAGES,
        &messages::MESSAGES,
    ]))
}

fn build_library_state_with_consumers(
    database: Database,
    records: Records,
    hold: Arc<CommitHold>,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
    parts: &Parts,
) -> Result<LibraryState> {
    build_library_state_with(
        database,
        records,
        hold,
        consumers,
        LibraryOverrides {
            caller: Some(caller_resolver(parts, WEB_API_SURFACE)?),
            entitlements: parts.get::<Arc<dyn Entitlements>>(),
            clock: parts.get::<Arc<dyn Clock>>(),
            rate_limits: parts.get::<Arc<dyn RateLimitStore>>(),
            hash_key: Some(
                parts
                    .get::<Arc<Identity>>()
                    .context("missing Identity")?
                    .hash_key(),
            ),
            personal_context_erasure: Some(auth_personal_context_erasure(parts)?),
            account_store: parts.get::<Arc<dyn AccountStore>>(),
            people_source: parts.get::<PeopleSource>(),
            settings: parts.get::<lorebay_auth::Settings>(),
            ..Default::default()
        },
    )
}

fn build_library_state_with(
    database: Database,
    records: Records,
    hold: Arc<CommitHold>,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
    LibraryOverrides {
        clock,
        rate_limits,
        hash_key,
        entitlements,
        policy,
        caller,
        request_kinds,
        personal_context_erasure,
        personal_spaces,
        released,
        step_up,
        core,
        account_store,
        people_source,
        settings: auth_settings,
    }: LibraryOverrides,
) -> Result<LibraryState> {
    let mut interfaces = LibraryInterfaces::builder()
        .events(EventLog::new(consumers, EventWake::default()))
        .caller(caller.unwrap_or_else(|| Arc::new(NoIdentity)))
        .database(Arc::new(
            RecordingTransactions::builder()
                .database(database)
                .records(records)
                .hold(hold)
                .build(),
        ))
        .build();
    if let Some(clock) = clock {
        interfaces.clock = clock;
    }
    interfaces.rate_limits = rate_limits;
    interfaces.hash_key = hash_key;
    interfaces.personal_context_erasure = personal_context_erasure;
    if let Some(entitlements) = entitlements {
        interfaces.entitlements = entitlements;
    }
    if let Some(policy) = policy {
        interfaces.caller_policy = policy;
    }
    let mut control_parts = Parts::default();
    control_parts.insert(core.clone().unwrap_or_default());
    control_parts.insert(interfaces.clock.clone());
    control_parts.insert(agent_timers());
    control_parts.insert(account_store.unwrap_or_else(default_account_store));
    control_parts.insert(people_source.unwrap_or_default());
    control_parts.insert(auth_settings.unwrap_or_default());
    let mut settings = LibrarySettings::builder()
        .web_base("http://localhost")
        .public_url("http://127.0.0.1:8080")
        .mcp_path("/mcp")
        .server_name("test")
        .server_version("0")
        .authorization_server("http://127.0.0.1:8080/api")
        .request_kinds(request_kinds.unwrap_or_default())
        .catalogs(test_catalogs())
        .build();
    let mut surfaces = HashSet::from([
        SHORT_LINKS_SURFACE,
        Surface("account_deletion"),
        Surface("appearance"),
        Surface("profile"),
        Surface("recovery"),
        Surface("single_key_shortcuts"),
        Surface("social_sign_in"),
    ]);
    if personal_spaces {
        surfaces.insert(PERSONAL_SPACES_SURFACE);
    }
    settings.released = released.unwrap_or_else(|| Released::builder().surfaces(surfaces).build());
    settings.decision_pages.step_up = step_up;
    settings.core = core.unwrap_or_default();
    add_control_operations(&mut settings, &control_parts)?;
    LibraryState::new(settings, interfaces)
}

fn add_control_operations(settings: &mut LibrarySettings, parts: &Parts) -> Result<()> {
    let operations = &mut settings.control_operations.0;
    operations.extend(lorebay_auth::agent_control_operations(parts)?);
    operations.push(lorebay_auth::add_person_control_operation(parts)?);
    operations.extend(lorebay_auth::person_control_operations(parts)?);
    operations.extend(lorebay_auth::token_control_operations(parts)?);
    Ok(())
}

struct AuthPersonalContextJournal {
    blobs: Arc<dyn BlobStore>,
    database: Database,
    registry: ErasureRegistry,
}

impl PersonalContextJournal for AuthPersonalContextJournal {
    fn registry(&self) -> &ErasureRegistry {
        &self.registry
    }

    fn journal<'a>(&'a self, record: &'a ErasureRecord) -> BoxFuture<'a, Result<()>> {
        async move {
            journal_entry(
                &self.database,
                self.blobs.as_ref(),
                StorageSettings::default().storage_timeout,
                record,
            )
            .await?;
            Ok(())
        }
        .boxed()
    }
}

fn auth_personal_context_erasure(parts: &Parts) -> Result<Arc<dyn PersonalContextJournal>> {
    Ok(Arc::new(AuthPersonalContextJournal {
        blobs: parts
            .get::<Arc<dyn BlobStore>>()
            .context("missing BlobStore")?,
        database: parts.get::<Database>().context("missing Database")?,
        registry: parts
            .get::<ErasureRegistry>()
            .context("missing ErasureRegistry")?,
    }))
}

fn account_erasure_registry() -> Result<ErasureRegistry> {
    let events = EventLog::new(Vec::new(), EventWake::default());
    let scoped = [
        lorebay_auth::space_purge_functions(),
        lorebay_core::comment_purge_functions(),
        lorebay_core::pin_purge_functions(),
        lorebay_core::render_job_purge_functions(),
        lorebay_core::file_purge_functions(
            Arc::new(lorebay_core::AllowAll),
            EventLog::new(Vec::new(), EventWake::default()),
        ),
        lorebay_core::export_purge_functions(),
        lorebay_core::space_rows_purge_functions(),
        lorebay_auth::tenant_purge_functions(),
        lorebay_core::tenant_purge_functions(),
    ]
    .into_iter()
    .flatten()
    .filter(|purge| {
        matches!(
            purge.scope_kind(),
            lorebay_storage::ScopeKind::Space | lorebay_storage::ScopeKind::Tenant
        ) && purge.cause() == lorebay_storage::ErasureCause::Deletion
    });
    Ok(ErasureRegistry::new(
        [
            purge_functions(),
            lorebay_auth::account_purge_functions(events),
            lorebay_core::catch_up_purge_functions(),
            lorebay_core::home_purge_functions(),
            lorebay_core::view_choice_purge_functions(),
            lorebay_core::space_layout_purge_functions(),
        ]
        .into_iter()
        .flatten()
        .chain(scoped)
        .collect(),
        Vec::new(),
    )?
    .with_personal_context(personal_context_purge_function())?)
}

fn test_password_hash() -> Result<&'static Secret<String>> {
    static HASH: OnceLock<Secret<String>> = OnceLock::new();
    if let Some(hash) = HASH.get() {
        return Ok(hash);
    }
    let computed = Secret::from(fixture_password_hash("test-password")?);
    let _ = HASH.set(computed);
    HASH.get().context("password hash not initialized")
}

pub(super) async fn count_where(
    connection: &DatabaseConnection,
    table: &str,
    condition: Cond,
) -> Result<i64> {
    let query = Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .from(Alias::new(table))
        .cond_where(condition)
        .to_owned();
    let row = connection
        .query_one(&query)
        .await?
        .context("missing count row")?;
    Ok(row.try_get_by_index(0)?)
}

pub(super) fn aligned_now() -> Result<SystemTime> {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(UNIX_EPOCH + Duration::from_secs(secs))
}

/// One minute before an hour boundary: two minutes on, a call is due to save its use.
pub(super) fn before_next_hour() -> Result<SystemTime> {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(UNIX_EPOCH + Duration::from_secs(secs / 3600 * 3600 - 60))
}

pub(super) async fn read_sign_in_request(
    state: &AuthState,
    bearer: &str,
    input: &Value,
) -> Result<Value> {
    let mut query = form_urlencoded::Serializer::new(String::new());
    for (key, value) in input
        .as_object()
        .context("missing authorization arguments")?
    {
        query.append_pair(key, value.as_str().context("non-string argument")?);
    }
    let path = format!("/me/sign-in-requests/authorize?{}", query.finish());
    let response = auth_request(state, Method::GET, &path, Value::Null, Some(bearer)).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let details = response_json(response, StatusCode::OK).await?;
    Ok(details)
}

pub(super) async fn change_space_member_role(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    username: &str,
    role: SpaceRole,
) -> Result<SpaceMember, SpaceMemberError> {
    let confirmation = if role == SpaceRole::Viewer {
        match state
            .run_retrying_write(async |write| {
                change_space_member_role_in(
                    write,
                    caller,
                    slug,
                    (username, None),
                    (role, RemovalConfirmation::Preview, &BTreeMap::new()),
                )
                .await
            })
            .await
        {
            Ok(member) => return Ok(member),
            Err(SpaceMemberError::ConfirmViewerPreview(preview)) => {
                RemovalConfirmation::Confirmed(preview.confirmation)
            }
            Err(error) => return Err(error),
        }
    } else {
        RemovalConfirmation::Preview
    };
    state
        .run_retrying_write(async |write| {
            let empty = BTreeMap::new();
            change_space_member_role_in(
                write,
                caller,
                slug,
                (username, None),
                (role, confirmation.clone(), &empty),
            )
            .await
        })
        .await
}

pub(super) async fn remove_space_member_confirmed(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    username: &str,
) -> Result<(), SpaceMemberError> {
    let confirmation =
        match remove_space_member(state, caller, space, username, RemovalConfirmation::Preview)
            .await
        {
            Ok(()) => return Ok(()),
            Err(SpaceMemberError::ConfirmPreview(preview)) => {
                RemovalConfirmation::Confirmed(preview.confirmation)
            }
            Err(error) => return Err(error),
        };
    remove_space_member(state, caller, space, username, confirmation).await
}

pub(super) async fn leave_space_confirmed(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<(), SpaceMemberError> {
    let recipients = Default::default();
    let confirmation = match leave_space(
        state,
        caller,
        space,
        &recipients,
        RemovalConfirmation::Preview,
    )
    .await
    {
        Ok(()) => return Ok(()),
        Err(SpaceMemberError::ConfirmLeavePreview(preview)) => {
            RemovalConfirmation::Confirmed(preview.confirmation)
        }
        Err(error) => return Err(error),
    };
    leave_space(state, caller, space, &recipients, confirmation).await
}

pub(super) async fn archive_space_confirmed(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<Space, SpaceError> {
    let confirmation = match archive_space(state, caller, space, RemovalConfirmation::Preview).await
    {
        Ok(already) => return Ok(already),
        Err(SpaceError::ArchiveConfirm(preview)) => {
            RemovalConfirmation::Confirmed(preview.confirmation)
        }
        Err(error) => return Err(error),
    };
    archive_space(state, caller, space, confirmation).await
}

async fn journaling_blobs(dir: &Path) -> Result<JournalingBlobStore> {
    let storage = StorageConfig::builder().path(dir.join("blobs")).build();
    let settings = StorageSettings::default();
    let blobs = default_blob_store(&storage, &settings).await?;
    Ok(JournalingBlobStore::new(blobs))
}

fn released_tokens() -> Released {
    Released::builder()
        .surfaces(HashSet::from([Surface("tokens")]))
        .build()
}
