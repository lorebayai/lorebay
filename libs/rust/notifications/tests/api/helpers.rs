use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::env;
use std::fs;
use std::mem::take;
use std::path::Path;
use std::slice::from_ref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use axum::body::{Body, to_bytes};
use axum::extract::FromRef;
use axum::http::{Extensions, HeaderMap, Request, StatusCode};
use chrono::{DateTime, FixedOffset, Utc};
use futures_util::future::{BoxFuture, ready};
use jiff::tz::TimeZone;
use lorebay_auth::{
    AccountStore, AuthState, Config as AuthConfig, Identity, OrgTenant, SignUpMode, TokenVerifier,
    TokenVerifierCapabilities, UsersFileAccountMap, UsersFileAccounts, Verified,
    account_time_zones_in, agent_names_in, default_account_store, default_sign_up_policy,
    hash_password, notification_tenant_links_in, sign_in_names_in,
};
use lorebay_config::Checks;
use lorebay_core::{
    AllowAll, Caller, CallerResolver, ChangeConsumer, DatabaseTransactions, Event, EventLog,
    EventWake, FactName, FactsReader, Hint, LibraryInterfaces, LibrarySettings, LibraryState,
    LiveBus, LiveMessage, NewSpace, NewTenant, NotificationObjectKind, NotificationReadCandidate,
    NotificationReadDecision, PersonDetails, TenantDetails, TenantKind, TenantSlug, WriteOperation,
    WriteRecord, WriteScope, add_person, create_space, create_tenant, keep_moment_facts,
    moment_facts, notification_names_in, people_in_tenant, read_notifications_in,
    register_positions, tenants_by_id,
};
use lorebay_database::{Database, DatabaseOptions, HostMigrations, begin_read, migrate};
use lorebay_http::{ListenerKind, default_rate_limit_store};
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, PostgresLeases, ProcessRole, RunnerSettings, RunningJobs,
};
use lorebay_live::InProcessLiveBus;
use lorebay_messages::{AccountLanguage, Catalogs, Value as MessageValue};
use lorebay_notifications::{
    AccountEmailRead, AccountEmailState, AccountStop, Action, Channel, CurrentNotification,
    Delivery, DeliverySettings, DeliveryWorker, EmailClass, EmailRule, IdenticalAsk, Link,
    NoDigestSections, NoNotifier, NotificationCandidate, NotificationFacts, NotificationHistory,
    NotificationReadKind, NotificationReader, NotificationSource, NotificationsState, Notifier,
    NotifierCapabilities, RecipientDirectory, RenderContext, RenderedEmail, RenderedText,
    RequestFacts, TypeRegistry, UnsubscribeKeys, core_types, inbox_routes, routes, settings_routes,
};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    Config as StorageConfig, ErasureRegistry, KeyProvider, LocalKeyFile, Scope, ScopeKind,
    default_blob_store,
};
use lorebay_testkit::database::{PostgresDatabase, postgres, sqlite};
use lorebay_types::{Bases, Clock, Parts, Released, Secret, Surface, SystemClock};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DeriveIden};
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use serde_json::{Map, Value, json};
use tokio::time::{sleep, timeout};
use tower::ServiceExt;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use crate::pipeline::Directory;

pub(super) const AT: &str = "2026-12-04T09:02:00Z";
pub(super) const WAIT: Duration = Duration::from_secs(30);
pub(super) const WEB_BASE: &str = "https://lorebay.example.com";

/// A name as a directory answers it.
pub(super) fn named(name: impl Into<String>) -> MessageValue {
    MessageValue::Text(name.into())
}

pub(super) fn values(names: BTreeMap<Uuid, String>) -> BTreeMap<Uuid, MessageValue> {
    let value = |(id, name): (Uuid, String)| (id, named(name));
    names.into_iter().map(value).collect()
}

pub(super) fn moment_values(
    facts: HashMap<Uuid, BTreeMap<Uuid, String>>,
) -> HashMap<Uuid, BTreeMap<Uuid, MessageValue>> {
    let value = |(event, names)| (event, values(names));
    facts.into_iter().map(value).collect()
}

pub(super) struct TestClock(Mutex<SystemTime>);

impl TestClock {
    pub fn new(now: DateTime<Utc>) -> Self {
        Self(Mutex::new(now.into()))
    }

    pub fn set(&self, now: DateTime<Utc>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = now.into();
    }
}

impl Clock for TestClock {
    fn now(&self) -> SystemTime {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(super) struct TestDatabase {
    pub database: Database,
    pub library: LibraryState,
    pub library_commits: Arc<AtomicUsize>,
    leases: Arc<dyn JobLeases>,
}

impl TestDatabase {
    pub async fn register(&self, consumer: Arc<dyn ChangeConsumer>) -> Result<()> {
        Ok(register_positions(&self.database, from_ref(&consumer)).await?)
    }

    pub fn runner_settings(&self) -> RunnerSettings {
        self.runner_settings_keeping(NotificationHistory::default())
    }

    pub fn runner_settings_keeping(&self, history: NotificationHistory) -> RunnerSettings {
        let mut parts = Parts::default();
        parts.insert(self.library.clone());
        parts.insert(lorebay_core::Settings::default());
        parts.insert(history);
        RunnerSettings::builder()
            .parts(Arc::new(parts))
            .database(self.database.clone())
            .leases(self.leases.clone())
            .roles(vec![ProcessRole::Work])
            .build()
    }
}

pub(super) async fn seed_tenant(db: &TestDatabase, tenant: Uuid) -> Result<()> {
    seed_tenant_people(db, tenant, &[]).await
}

pub(super) async fn seed_tenant_people(
    db: &TestDatabase,
    tenant: Uuid,
    people: &[Uuid],
) -> Result<()> {
    let tenant_key = tenant.to_string();
    let tx = begin_read(db.database.connection()).await?;
    let existing_tenant = tenants_by_id(&tx, from_ref(&tenant_key))
        .await?
        .contains_key(&tenant_key);
    let existing_people: BTreeSet<String> = if existing_tenant {
        people_in_tenant(&tx, &tenant_key)
            .await?
            .into_iter()
            .map(|person| person.id)
            .collect()
    } else {
        BTreeSet::new()
    };
    tx.commit().await?;

    let missing: Vec<Uuid> = people
        .iter()
        .copied()
        .filter(|person| !existing_people.contains(&person.to_string()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if existing_tenant && missing.is_empty() {
        return Ok(());
    }
    if !existing_tenant {
        create_seeded_tenant(db, &tenant_key).await?;
    }
    add_missing_people(db, &tenant_key, &missing).await
}

fn seeding_library(db: &TestDatabase) -> Result<LibraryState> {
    inbox_library(
        Arc::new(InboxHost {
            tenant: Uuid::nil(),
            database: db.database.clone(),
            accounts: Arc::default(),
            commits: Arc::default(),
            records: Arc::default(),
        }),
        Arc::new(AllowAll),
        vec![Arc::new(DropSeededEvents)],
    )
}

async fn create_seeded_tenant(db: &TestDatabase, tenant_key: &str) -> Result<()> {
    let tenant_id: Uuid = tenant_key.parse()?;
    let slug = TenantSlug::try_from(format!("t-{}", tenant_id.simple()))?;
    let details = TenantDetails::new("Team".to_owned(), slug)?;
    let library = seeding_library(db)?;
    library
        .run_write(async |write| {
            let input = NewTenant::builder()
                .id(tenant_key.to_owned())
                .kind(TenantKind::Org)
                .creator_account_id(None)
                .creator_person_id(None)
                .details(details)
                .build();
            create_tenant(write, None, input).await?;
            Ok::<_, anyhow::Error>(())
        })
        .await
}

async fn add_missing_people(db: &TestDatabase, tenant_key: &str, missing: &[Uuid]) -> Result<()> {
    if missing.is_empty() {
        return Ok(());
    }
    let library = seeding_library(db)?;
    for person in missing {
        library
            .run_write(async |write| {
                let username = format!("p-{}", person.simple());
                add_person(
                    write,
                    tenant_key,
                    TenantKind::Org,
                    &person.to_string(),
                    PersonDetails::new(username.clone(), username)?,
                )
                .await?;
                Ok::<_, anyhow::Error>(())
            })
            .await?;
    }
    Ok(())
}

pub(super) async fn seed_directory(
    db: &TestDatabase,
    tenant: Option<Uuid>,
    directory: &Directory,
) -> Result<()> {
    let mut by_tenant: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    if let Some(tenant) = tenant {
        by_tenant
            .entry(tenant)
            .or_default()
            .extend(directory.accounts.keys().copied());
    }
    for &(tenant, person) in directory
        .memberships
        .values()
        .flatten()
        .chain(directory.personal.values())
    {
        by_tenant.entry(tenant).or_default().push(person);
    }
    for (tenant, people) in by_tenant {
        seed_tenant_people(db, tenant, &people).await?;
    }
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct InboxHarness {
    pub auth: AuthState,
    pub tenant: Uuid,
    pub account: Uuid,
    pub person: Uuid,
    host: Arc<InboxHost>,
    _directory: Arc<tempfile::TempDir>,
}

impl InboxHarness {
    pub async fn new(db: &TestDatabase) -> Result<Self> {
        Self::with_policy(db, Arc::new(lorebay_core::AllowAll)).await
    }

    pub async fn with_policy(
        db: &TestDatabase,
        policy: Arc<dyn lorebay_core::CallerPolicy>,
    ) -> Result<Self> {
        let directory = Arc::new(tempfile::tempdir()?);
        let tenant = Uuid::now_v7();
        let host = Arc::new(InboxHost {
            tenant,
            database: db.database.clone(),
            accounts: Arc::default(),
            commits: Arc::default(),
            records: Arc::default(),
        });
        let library = inbox_library(host.clone(), policy.clone(), Vec::new())?;
        let input = NewTenant {
            id: tenant.to_string(),
            details: TenantDetails::new("Team".into(), "team".to_owned().try_into()?)?,
            kind: TenantKind::Org,
            creator_account_id: None,
            creator_person_id: None,
        };
        library
            .run_write(async |write| create_tenant(write, None, input).await)
            .await?;
        let hash = hash_password("test-password")?;
        let users = ["alice", "bob"].map(|username| {
            json!({
                "username": username, "password_hash": hash.expose()
            })
        });
        let path = directory.path().join("users.json");
        fs::write(&path, serde_json::to_string(&users)?)?;
        let users = Arc::new(UsersFileAccounts::load(&path, "team", host.clone()).await?);
        let auth = inbox_auth(
            (library, policy),
            host.clone(),
            users.clone(),
            tenant,
            directory.path(),
        )
        .await?;
        users.apply(&auth, &tenant.to_string()).await?;
        let account = host.accounts.lock().unwrap_or_else(PoisonError::into_inner)["alice"];
        let person = people_in_tenant(db.database.connection(), &tenant.to_string())
            .await?
            .into_iter()
            .find(|person| person.username == "alice")
            .context("missing Alice person")?
            .id
            .parse()?;
        Ok(Self {
            auth,
            tenant,
            account,
            person,
            host,
            _directory: directory,
        })
    }

    pub async fn remove_sponsor(&self) -> Result<()> {
        let path = self._directory.path().join("removed-users.json");
        let mut users: Vec<Value> =
            serde_json::from_slice(&fs::read(self._directory.path().join("users.json"))?)?;
        users.retain(|user| user["username"] == "bob");
        fs::write(&path, serde_json::to_string(&users)?)?;
        UsersFileAccounts::load(&path, "team", self.host.clone())
            .await?
            .apply(&self.auth, &self.tenant.to_string())
            .await
    }

    pub async fn space(&self, username: &str) -> Result<Uuid> {
        let person = people_in_tenant(self.auth.database.connection(), &self.tenant.to_string())
            .await?
            .into_iter()
            .find(|person| person.username == username)
            .context("missing space creator")?;
        let caller = Caller::builder()
            .tenant_id(self.tenant.to_string())
            .person_id(person.id)
            .agent(None)
            .agent_sign_in_id(None)
            .tenant_kind(TenantKind::Org)
            .org_role(Some(lorebay_core::OrgRole::Member))
            .build();
        let (space, _) = self
            .auth
            .library
            .run_write(async |write| {
                create_space(write, &caller, NewSpace::new(username.to_owned(), None)?).await
            })
            .await?;
        Ok(space.id.parse()?)
    }

    pub async fn get(&self, namespace: &str, bearer: &str) -> Result<(StatusCode, Value)> {
        self.get_uri(&format!("/namespaces/{namespace}/inbox/counts"), bearer)
            .await
    }

    pub async fn get_uri(&self, uri: &str, bearer: &str) -> Result<(StatusCode, Value)> {
        let request = Request::builder()
            .uri(uri)
            .extension(ListenerKind::Internal)
            .header("authorization", format!("Bearer {bearer}"))
            .body(Body::empty())?;
        let app = self.app(Arc::new(NoNotifier))?;
        let response = routes()
            .merge(inbox_routes())
            .with_state(app)
            .oneshot(request)
            .await?;
        let status = response.status();
        let body = to_bytes(response.into_body(), 64 * 1024).await?;
        let body = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body)?
        };
        Ok((status, body))
    }

    pub async fn mark_read(
        &self,
        namespace: &str,
        bearer: &str,
        body: &Value,
    ) -> Result<(StatusCode, Value)> {
        let request = Request::builder()
            .method("POST")
            .uri(format!("/namespaces/{namespace}/inbox/mark-read"))
            .extension(ListenerKind::Internal)
            .header("authorization", format!("Bearer {bearer}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))?;
        let app = self.app(Arc::new(NoNotifier))?;
        let response = inbox_routes().with_state(app).oneshot(request).await?;
        let status = response.status();
        let body = to_bytes(response.into_body(), 64 * 1024).await?;
        Ok((status, serde_json::from_slice(&body)?))
    }

    pub async fn patch_settings(&self, bearer: &str, body: Value) -> Result<(StatusCode, Value)> {
        let request = Request::builder()
            .method("PATCH")
            .uri("/me/notification-settings")
            .extension(ListenerKind::Internal)
            .header("authorization", format!("Bearer {bearer}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))?;
        let app = self.app(Arc::new(CapturingNotifier::default()))?;
        let response = settings_routes().with_state(app).oneshot(request).await?;
        let status = response.status();
        let body = to_bytes(response.into_body(), 64 * 1024).await?;
        Ok((status, serde_json::from_slice(&body)?))
    }

    pub fn writes(&self) -> RecordedWrites {
        self.host
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn app(&self, notifier: Arc<dyn Notifier>) -> Result<InboxApp> {
        let directory: Arc<dyn RecipientDirectory> = Arc::new(TestNotificationDirectory {
            database: self.auth.database.clone(),
        });
        Ok(InboxApp {
            auth: self.auth.clone(),
            notifications: NotificationsState::builder()
                .bus(Arc::new(InProcessLiveBus::new(100)) as Arc<dyn LiveBus>)
                .clock(self.auth.clock.clone())
                .database(self.auth.database.clone())
                .directory(directory)
                .library(self.auth.library.clone())
                .notifier(notifier)
                .registry(Arc::new(TypeRegistry::new(core_types())?))
                .released(Released::builder().surfaces(HashSet::new()).build())
                .web_base(Some(WEB_BASE.parse::<Url>()?))
                .build(),
        })
    }
}

pub(super) fn worker_settings(
    directory: impl RecipientDirectory + 'static,
    clock: Arc<TestClock>,
    notifier: Arc<dyn Notifier>,
    keys: Option<UnsubscribeKeys>,
) -> Result<DeliverySettings> {
    Ok(DeliverySettings::builder()
        .notifier(notifier)
        .directory(Arc::new(directory) as Arc<dyn RecipientDirectory>)
        .sections(Arc::new(NoDigestSections) as Arc<dyn lorebay_notifications::DigestSections>)
        .released(released(&[]))
        .web_base(Some("https://lorebay.example.com/team/".parse()?))
        .catalogs(Catalogs::new(&[&lorebay_notifications::MESSAGES]))
        .unsubscribe_keys(keys)
        .clock(clock as Arc<dyn Clock>)
        .build())
}

pub(super) async fn run_worker(
    db: &TestDatabase,
    registry: TypeRegistry,
    settings: DeliverySettings,
) -> Result<RunningJobs> {
    let worker = DeliveryWorker::new(Arc::new(registry), settings);
    Ok(JobRunner::start(db.runner_settings(), vec![Arc::new(worker)]).await?)
}

#[derive(Default)]
pub(super) struct CapturingNotifier {
    emails: Mutex<Vec<RenderedEmail>>,
    answers: Mutex<VecDeque<Delivery>>,
}

impl CapturingNotifier {
    pub fn answering(answers: impl IntoIterator<Item = Delivery>) -> Self {
        Self {
            answers: Mutex::new(answers.into_iter().collect()),
            ..Self::default()
        }
    }

    pub fn emails(&self) -> Vec<RenderedEmail> {
        self.emails
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Notifier for CapturingNotifier {
    fn capabilities(&self) -> NotifierCapabilities {
        NotifierCapabilities {
            channels: self.channels(),
            classes: vec![
                EmailClass::Activity,
                EmailClass::Security,
                EmailClass::Transactional,
            ],
        }
    }

    fn channels(&self) -> Vec<Channel> {
        vec![Channel::Email]
    }

    fn from(&self, _class: EmailClass) -> Option<&str> {
        Some("Lorebay <notices@example.test>")
    }

    fn deliver<'a>(&'a self, email: &'a RenderedEmail) -> BoxFuture<'a, Delivery> {
        self.emails
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(email.clone());
        Box::pin(ready(
            self.answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front()
                .unwrap_or(Delivery::Sent { message: None }),
        ))
    }
}

pub(super) async fn with_database(
    scenario: impl AsyncFnOnce(&TestDatabase) -> Result<()>,
) -> Result<()> {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        let guard = postgres().await?;
        let db = open_postgres(&guard).await?;
        let outcome = scenario(&db).await;
        drop(db);
        guard.remove().await?;
        outcome
    } else {
        let guard = sqlite()?;
        let url = Secret::from(format!("sqlite://{}", guard.path().display()));
        let db = open(url, Arc::new(InProcessLeases::default())).await?;
        scenario(&db).await
    }
}

pub(super) async fn append_positioned(database: &Database, events: &[Event]) -> Result<Vec<Event>> {
    let capture = Arc::new(AppendedEvents::default());
    let log = EventLog::new(vec![capture.clone()], EventWake::default());
    database
        .write(async |tx| log.append(tx, events).await)
        .await?;
    capture.take()
}

/// Keeps the moment's names in the write that appends it, before the append, as Core requires.
pub(super) async fn append_with_facts(
    database: &Database,
    event: &Event,
    names: &BTreeMap<Uuid, String>,
) -> Result<Vec<Event>> {
    let names = names
        .iter()
        .map(|(id, name)| {
            let mut scopes = Vec::new();
            if Some(*id) != event.tenant_id && Some(*id) != event.account_id {
                if Some(*id) == event.refs.space_id {
                    scopes.push(Scope {
                        kind: ScopeKind::Space,
                        id: *id,
                    });
                } else {
                    if let Some(space_id) = event.refs.space_id
                        && !event
                            .refs
                            .record
                            .as_ref()
                            .is_some_and(|record| record.kind == "person" && record.id == *id)
                        && !event
                            .actor
                            .as_ref()
                            .is_some_and(|actor| actor.person_id == *id)
                    {
                        scopes.push(Scope {
                            kind: ScopeKind::Space,
                            id: space_id,
                        });
                    }
                    scopes.push(Scope {
                        kind: ScopeKind::Record,
                        id: *id,
                    });
                }
            }
            (
                *id,
                FactName {
                    name: name.clone(),
                    scopes,
                },
            )
        })
        .collect();
    let capture = Arc::new(AppendedEvents::default());
    let log = EventLog::new(vec![capture.clone()], EventWake::default());
    database
        .write(async |tx| {
            keep_moment_facts(tx, event, &names).await?;
            log.append(tx, from_ref(event)).await
        })
        .await?;
    capture.take()
}

pub(super) async fn append(database: &Database, events: &[Event]) -> Result<()> {
    let log = EventLog::new(Vec::new(), EventWake::default());
    database
        .write(async |tx| log.append(tx, events).await)
        .await?;
    Ok(())
}

/// The rule with its messages worded in English, so a test compares them as text.
pub(super) fn worded(rule: &EmailRule) -> EmailRule {
    match rule {
        EmailRule::Always {
            footer,
            listed,
            pace,
        } => EmailRule::Always {
            footer: footer.english().into(),
            listed: listed.as_ref().map(|words| words.english().into()),
            pace: *pace,
        },
        other => other.clone(),
    }
}

/// The text with its messages worded in English, so a test compares them as text.
pub(super) fn in_english(text: RenderedText) -> RenderedText {
    RenderedText {
        subject: text.subject.english().into(),
        preheader: text.preheader.map(|words| words.english().into()),
        lines: text
            .lines
            .iter()
            .map(|line| line.english().into())
            .collect(),
        action: text.action.map(|action| Action {
            sentence: action.sentence.map(|words| words.english().into()),
            link: action.link.map(|link| Link {
                label: link.label.english().into(),
                url: link.url,
            }),
        }),
    }
}

/// The mail's HTML without the isolation around names, so a sentence reads in one piece.
pub(super) fn without_bdi(html: &str) -> String {
    html.replace("<bdi>", "").replace("</bdi>", "")
}

pub(super) fn released(
    keys: &'static [&'static str],
) -> Arc<dyn Fn(Surface) -> bool + Send + Sync> {
    Arc::new(move |surface| keys.contains(&surface.0))
}

pub(super) async fn until<T>(mut observe: impl AsyncFnMut() -> Result<Option<T>>) -> Result<T> {
    timeout(WAIT, async {
        loop {
            if let Some(value) = observe().await? {
                return Ok(value);
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .context("the notification scenario did not reach observable progress")?
}

pub(super) fn take_hints(message: LiveMessage) -> Result<Vec<Hint>> {
    match message {
        LiveMessage::Hints(hints) => Ok(hints),
        other => anyhow::bail!("expected scoped hints, got {other:?}"),
    }
}

pub(super) fn moment(kind: &str, operation: &str, metadata: Map<String, Value>) -> Result<Event> {
    Ok(Event::builder()
        .id(Uuid::now_v7())
        .kind(kind)
        .schema_version(1_i16)
        .operation(operation)
        .occurred_at(AT.parse::<DateTime<Utc>>()?)
        .metadata(metadata)
        .build())
}

pub(super) fn render_context() -> Result<RenderContext> {
    Ok(RenderContext::builder()
        .zone(TimeZone::get("Europe/Berlin")?)
        .web_base(Some(Url::parse(WEB_BASE)?))
        .released(Arc::new(|_| false))
        .offers_email(false)
        .build())
}

#[derive(Default)]
struct AppendedEvents(Mutex<Vec<Event>>);

impl AppendedEvents {
    fn take(&self) -> Result<Vec<Event>> {
        let mut assigned = self.0.lock().map_err(|error| anyhow::anyhow!("{error}"))?;
        Ok(take(&mut *assigned))
    }
}

impl ChangeConsumer for AppendedEvents {
    fn name(&self) -> &str {
        "capture"
    }

    fn in_write<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        let result = self
            .0
            .lock()
            .map(|mut captured| captured.extend_from_slice(events))
            .map_err(|error| anyhow::anyhow!("{error}"));
        Box::pin(ready(result))
    }
}

#[derive(DeriveIden)]
enum EventLogTable {
    Id,
    #[sea_orm(iden = "event")]
    Table,
}

struct DropSeededEvents;

impl ChangeConsumer for DropSeededEvents {
    fn name(&self) -> &str {
        "drop_seeded_events"
    }

    fn in_write<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let ids: Vec<Uuid> = events.iter().map(|event| event.id).collect();
            if !ids.is_empty() {
                transaction
                    .execute(
                        &Query::delete()
                            .from_table(EventLogTable::Table)
                            .and_where(Expr::col(EventLogTable::Id).is_in(ids))
                            .to_owned(),
                    )
                    .await?;
            }
            Ok(())
        })
    }
}

struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations: Vec<_> = [
            lorebay_auth::migrations(),
            lorebay_core::migrations(),
            lorebay_http::migrations(),
            lorebay_jobs::migrations(),
            lorebay_storage::migrations(),
            lorebay_live::migrations(),
            lorebay_notifications::migrations(),
            lorebay_audit::migrations(),
        ]
        .into_iter()
        .flatten()
        .collect();
        migrations.sort_by(|left, right| left.name().cmp(right.name()));
        migrations
    }
}

async fn open_postgres(guard: &PostgresDatabase) -> Result<TestDatabase> {
    let url = Secret::from(guard.url());
    open(url.clone(), Arc::new(PostgresLeases::new(url))).await
}

async fn open(url: Secret<String>, leases: Arc<dyn JobLeases>) -> Result<TestDatabase> {
    let options = DatabaseOptions::from_url(url)?;
    let admin = options.connect_for_migrations().await?;
    migrate(&admin, Migrator, HostMigrations::default()).await?;
    admin.close().await?;
    let database = Database::connect(&options).await?;
    let library_commits = Arc::new(AtomicUsize::default());
    let library = inbox_library(
        Arc::new(InboxHost {
            tenant: Uuid::nil(),
            database: database.clone(),
            accounts: Arc::default(),
            commits: library_commits.clone(),
            records: Arc::default(),
        }),
        Arc::new(lorebay_core::AllowAll),
        Vec::new(),
    )?;
    Ok(TestDatabase {
        database,
        library,
        library_commits,
        leases,
    })
}

pub(super) fn request_facts() -> Result<RequestFacts> {
    Ok(RequestFacts::builder()
        .asker_id(Uuid::from_u128(1_902))
        .provenance(named("Harbor, working for Ana"))
        .target_key(Some("T-38".to_owned()))
        .target_title(Some("Refunds batch 3".to_owned()))
        .words("Can the refund batch go out today?")
        .options(vec!["Yes".to_owned(), "No".to_owned()])
        .blocking_since(None)
        .waiting_since(AT.parse::<DateTime<Utc>>()?)
        .link(Url::parse("https://lorebay.example.com/team/r/k3x9")?)
        .has_chat(false)
        .passed_from(None)
        .build())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct InboxApp {
    auth: AuthState,
    notifications: NotificationsState,
}

impl FromRef<InboxApp> for AuthState {
    fn from_ref(state: &InboxApp) -> Self {
        state.auth.clone()
    }
}

impl FromRef<InboxApp> for NotificationsState {
    fn from_ref(state: &InboxApp) -> Self {
        state.notifications.clone()
    }
}

pub(super) async fn open_auth_state(
    db: &TestDatabase,
    path: &Path,
    clock: Arc<dyn Clock>,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
) -> Result<AuthState> {
    let host = Arc::new(InboxHost {
        tenant: Uuid::nil(),
        database: db.database.clone(),
        accounts: Arc::default(),
        commits: Arc::default(),
        records: Arc::default(),
    });
    let library = inbox_library(host, Arc::new(AllowAll), consumers)?;
    let config = AuthConfig::builder()
        .hash_key(Secret::from("0".repeat(64)))
        .sign_up(SignUpMode::Open)
        .build();
    let store = default_account_store();
    let mut parts = auth_parts(
        &db.database,
        library,
        (store, config, clock),
        (OrgTenant::default(), path),
    )
    .await?;
    let verifier = lorebay_auth::token_verifier(&parts)?;
    parts.insert(verifier);
    lorebay_auth::state(&parts)
}

async fn inbox_auth(
    (library, policy): (LibraryState, Arc<dyn lorebay_core::CallerPolicy>),
    verifier: Arc<InboxHost>,
    users: Arc<UsersFileAccounts>,
    tenant: Uuid,
    path: &Path,
) -> Result<AuthState> {
    let config = AuthConfig::builder()
        .hash_key(Secret::from("0".repeat(64)))
        .build();
    let org = OrgTenant::default();
    org.set(tenant.to_string())?;
    let mut parts = auth_parts(
        &verifier.database,
        library,
        (
            users as Arc<dyn AccountStore>,
            config,
            Arc::new(SystemClock),
        ),
        (org, path),
    )
    .await?;
    let server = lorebay_auth::token_verifier(&parts)?;
    parts.insert(Arc::new(InboxTokens {
        host: verifier.clone(),
        server,
    }) as Arc<dyn TokenVerifier>);
    // Session-start delivery verifies agents through the Host caller port, as in the server.
    let caller = lorebay_auth::caller_resolver(&parts, lorebay_auth::MCP_SURFACE)?;
    parts.insert(inbox_library_with_caller(
        verifier,
        policy,
        Vec::new(),
        caller,
    )?);
    lorebay_auth::state(&parts)
}

async fn auth_parts(
    database: &Database,
    library: LibraryState,
    (store, config, clock): (Arc<dyn AccountStore>, AuthConfig, Arc<dyn Clock>),
    (org, path): (OrgTenant, &Path),
) -> Result<Parts> {
    let mut parts = Parts::default();
    let bases = Bases::builder()
        .web("http://localhost:8080".parse::<Url>()?)
        .api("http://localhost:8080/api".parse::<Url>()?)
        .mcp("http://localhost:8080/mcp".parse::<Url>()?)
        .previews(None)
        .build();
    parts.insert(lorebay_auth::AgentSignInTimers {
        unused: Duration::from_secs(45 * 86_400),
        disconnect: Duration::from_secs(90 * 86_400),
        ended_shown_for: Duration::from_secs(30 * 86_400),
    });
    parts.insert(config.clone());
    let mut checks = Checks::new(Vec::new());
    let settings = config.check(&mut checks.root().group("identity"));
    checks.finish()?;
    parts.insert(settings);
    parts.insert(default_sign_up_policy(&config));
    parts.insert(org.clone());
    parts.insert(database.clone());
    parts.insert(database.connection().clone());
    parts.insert(ErasureRegistry::new(
        [
            lorebay_storage::purge_functions(),
            lorebay_auth::account_purge_functions(library.events().clone()),
        ]
        .concat(),
        Vec::new(),
    )?);
    parts.insert(library);
    let storage = StorageConfig::builder().path(path.join("blobs")).build();
    parts.insert(default_blob_store(&storage, &StorageSettings::default()).await?);
    parts.insert(clock);
    parts.insert(Arc::new(LocalKeyFile::new(Some(path.join("keys")))) as Arc<dyn KeyProvider>);
    parts.insert(bases.clone());
    parts.insert(store);
    parts.insert(default_rate_limit_store());
    parts.insert(Arc::new(
        Identity::new(&config, bases.api.as_str(), &parts, org).await?,
    ));
    Ok(parts)
}

fn inbox_library(
    host: Arc<InboxHost>,
    policy: Arc<dyn lorebay_core::CallerPolicy>,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
) -> Result<LibraryState> {
    inbox_library_with_caller(host, policy, consumers, Arc::new(UnusedInboxPort))
}

fn inbox_library_with_caller(
    host: Arc<InboxHost>,
    policy: Arc<dyn lorebay_core::CallerPolicy>,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
    caller: Arc<dyn CallerResolver>,
) -> Result<LibraryState> {
    LibraryState::new(
        LibrarySettings::builder()
            .web_base("http://localhost")
            .public_url("http://localhost:8080")
            .mcp_path("/mcp")
            .server_name("test")
            .server_version("0")
            .authorization_server("http://localhost:8080/api")
            .build(),
        LibraryInterfaces::builder()
            .caller(caller)
            .caller_policy(policy)
            .database(host)
            .events(EventLog::new(consumers, EventWake::default()))
            .build(),
    )
}

type RecordedWrites = Vec<Vec<(WriteOperation, WriteScope)>>;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct InboxHost {
    tenant: Uuid,
    database: Database,
    accounts: Arc<Mutex<BTreeMap<String, Uuid>>>,
    commits: Arc<AtomicUsize>,
    records: Arc<Mutex<RecordedWrites>>,
}

impl UsersFileAccountMap for InboxHost {
    fn all<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
    ) -> BoxFuture<'a, Result<BTreeMap<String, Uuid>>> {
        Box::pin(ready(Ok(self
            .accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())))
    }

    fn insert<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        name: &'a str,
        account: Uuid,
        _at: DateTime<FixedOffset>,
    ) -> BoxFuture<'a, Result<()>> {
        self.accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.to_owned(), account);
        Box::pin(ready(Ok(())))
    }
}

struct InboxTokens {
    host: Arc<InboxHost>,
    server: Arc<dyn TokenVerifier>,
}

impl TokenVerifier for InboxTokens {
    fn capabilities(&self) -> TokenVerifierCapabilities {
        self.server.capabilities()
    }

    fn verify<'a>(&'a self, bearer: &'a Secret<String>) -> BoxFuture<'a, Result<Option<Verified>>> {
        if bearer.expose().contains(':') {
            self.host.verify(bearer)
        } else {
            self.server.verify(bearer)
        }
    }
}

impl TokenVerifier for InboxHost {
    fn capabilities(&self) -> TokenVerifierCapabilities {
        TokenVerifierCapabilities {
            issuers: Vec::new(),
        }
    }

    fn verify<'a>(&'a self, bearer: &'a Secret<String>) -> BoxFuture<'a, Result<Option<Verified>>> {
        Box::pin(async move {
            let Some((method, username)) = bearer.expose().split_once(':') else {
                return Ok(None);
            };
            let account = self
                .accounts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(username)
                .copied();
            Ok(account.map(|account| {
                Verified::builder()
                    .account(account.to_string())
                    .session(Uuid::now_v7().to_string())
                    .method(method)
                    .audiences(vec!["http://localhost:8080/api".into()])
                    .tenant((method == "cli_sign_in").then(|| self.tenant.to_string()))
                    .build()
            }))
        })
    }
}

impl DatabaseTransactions for InboxHost {
    fn begin_read(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async { Ok(begin_read(self.database.connection()).await?) })
    }
    fn end_read(&self, tx: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(tx.commit().await?) })
    }
    fn begin_write(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async { Ok(self.database.begin_write().await?) })
    }
    fn commit_write<'a>(
        &'a self,
        tx: DatabaseTransaction,
        records: &'a [WriteRecord<'a>],
    ) -> BoxFuture<'a, Result<()>> {
        let batch = records
            .iter()
            .map(|record| (record.operation, record.scope.clone()))
            .collect();
        Box::pin(async move {
            self.database.commit_write(tx).await?;
            self.commits.fetch_add(1, Ordering::SeqCst);
            self.records
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(batch);
            Ok(())
        })
    }
    fn abandon_write(&self, tx: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(tx.rollback().await?) })
    }
}

struct UnusedInboxPort;

struct TestNotificationDirectory {
    database: Database,
}

fn core_read_candidate(c: &NotificationCandidate) -> NotificationReadCandidate {
    let event_id = match c.source {
        NotificationSource::Event { id, .. } => Some(id),
        NotificationSource::Slot { .. } => None,
    };
    let kind = match c.kind {
        NotificationReadKind::DigestUpdate => NotificationObjectKind::DigestUpdate,
        _ => NotificationObjectKind::Notice,
    };
    let refs: Vec<_> = c
        .refs
        .record
        .iter()
        .chain(&c.refs.outermost)
        .map(|r| (r.kind.clone(), r.id))
        .collect();
    NotificationReadCandidate::builder()
        .agent_id(c.agent_id)
        .event_id(event_id)
        .id(c.id)
        .kind(kind)
        .refs(refs)
        .space_id(c.space_id)
        .type_key(c.type_key.clone())
        .build()
}

fn map_dir_decisions(
    decisions: HashMap<Uuid, NotificationReadDecision>,
    extra: &BTreeMap<Uuid, String>,
) -> HashMap<Uuid, CurrentNotification> {
    decisions
        .into_iter()
        .map(|(id, decision)| match decision {
            NotificationReadDecision::Denied => (id, CurrentNotification::Denied),
            NotificationReadDecision::Ready {
                mut names,
                proposal,
                goal,
                unresolved_ids,
            } => {
                for uid in unresolved_ids {
                    if let Some(name) = extra.get(&uid) {
                        names.insert(uid, name.clone());
                    }
                }
                let names = values(names);
                let goal = goal.map(|(title, token)| {
                    Box::new(lorebay_notifications::GoalNoticeFacts {
                        title,
                        short_link: Some(format!("https://lorebay.example.com/g/{token}")),
                    })
                });
                (
                    id,
                    CurrentNotification::Ready(
                        NotificationFacts::builder()
                            .names(names)
                            .proposal(proposal)
                            .goal(goal)
                            .build(),
                    ),
                )
            }
        })
        .collect()
}

impl RecipientDirectory for TestNotificationDirectory {
    fn accounts<'a>(
        &'a self,
        _: Uuid,
        _: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Uuid>>> {
        Box::pin(ready(Ok(HashMap::new())))
    }
    fn deleting<'a>(&'a self, _: &'a [Uuid]) -> BoxFuture<'a, Result<HashSet<Uuid>>> {
        Box::pin(ready(Ok(HashSet::new())))
    }
    fn time_zones<'a>(&'a self, a: &'a [Uuid]) -> BoxFuture<'a, Result<HashMap<Uuid, String>>> {
        Box::pin(async move { Ok(account_time_zones_in(self.database.connection(), a).await?) })
    }
    fn time_zones_in<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        a: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>>> {
        Box::pin(async move { Ok(account_time_zones_in(tx, a).await?) })
    }
    fn account_stops<'a>(
        &'a self,
        _: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountStop>>> {
        Box::pin(ready(Ok(HashMap::new())))
    }
    fn languages<'a>(
        &'a self,
        _: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountLanguage>>> {
        Box::pin(async { Ok(HashMap::new()) })
    }
    fn email_accounts<'a>(
        &'a self,
        _: &'a [AccountEmailRead],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountEmailState>>> {
        Box::pin(ready(Ok(HashMap::new())))
    }
    fn read_notifications<'a>(
        &'a self,
        reader: &'a NotificationReader,
        candidates: &'a [NotificationCandidate],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, CurrentNotification>>> {
        Box::pin(async move {
            test_read_notifications_on(self.database.connection(), reader, candidates).await
        })
    }
    fn read_notifications_in<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        reader: &'a NotificationReader,
        candidates: &'a [NotificationCandidate],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, CurrentNotification>>> {
        Box::pin(async move { test_read_notifications_on(tx, reader, candidates).await })
    }
    fn previous_address(&self, _: Uuid) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(ready(Ok(None)))
    }
    fn personal_namespaces<'a>(
        &'a self,
        _: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, (Uuid, Uuid)>>> {
        Box::pin(ready(Ok(HashMap::new())))
    }
    fn tenants<'a>(
        &'a self,
        _: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Vec<(Uuid, Uuid)>>>> {
        Box::pin(ready(Ok(HashMap::new())))
    }
    fn names<'a>(&'a self, ids: &'a [Uuid]) -> BoxFuture<'a, Result<BTreeMap<Uuid, MessageValue>>> {
        Box::pin(async move {
            let names = notification_names_in(self.database.connection(), ids).await?;
            Ok(values(names))
        })
    }
    fn identical_questions<'a>(
        &'a self,
        _: &'a [IdenticalAsk],
    ) -> BoxFuture<'a, Result<HashSet<(Uuid, Uuid)>>> {
        Box::pin(async { bail!("unused in Inbox harness") })
    }
    fn moment_facts<'a>(
        &'a self,
        reader: &'a NotificationReader,
        event_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, BTreeMap<Uuid, MessageValue>>>> {
        Box::pin(async move {
            let facts = test_moment_facts_on(self.database.connection(), reader, event_ids).await?;
            Ok(moment_values(facts))
        })
    }
    fn moment_facts_in<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        reader: &'a NotificationReader,
        event_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, BTreeMap<Uuid, MessageValue>>>> {
        Box::pin(async move {
            let facts = test_moment_facts_on(tx, reader, event_ids).await?;
            Ok(moment_values(facts))
        })
    }
}

async fn test_read_notifications_on<C: ConnectionTrait + Sync>(
    conn: &C,
    reader: &NotificationReader,
    candidates: &[NotificationCandidate],
) -> Result<HashMap<Uuid, CurrentNotification>> {
    let core: Vec<_> = candidates.iter().map(core_read_candidate).collect();
    let decisions = read_notifications_in(conn, reader.tenant_id, reader.person_id, &core).await?;
    let missing: Vec<_> = decisions
        .values()
        .flat_map(|d| match d {
            NotificationReadDecision::Ready { unresolved_ids, .. } => {
                unresolved_ids.iter().copied().collect::<Vec<_>>()
            }
            NotificationReadDecision::Denied => Vec::new(),
        })
        .collect();
    let mut extra = agent_names_in(conn, &missing).await?;
    let rest: Vec<_> = missing
        .into_iter()
        .filter(|id| !extra.contains_key(id))
        .collect();
    if !rest.is_empty() {
        extra.extend(sign_in_names_in(conn, &rest).await?);
    }
    Ok(map_dir_decisions(decisions, &extra))
}

async fn test_moment_facts_on<C: ConnectionTrait + Sync>(
    conn: &C,
    reader: &NotificationReader,
    event_ids: &[Uuid],
) -> Result<HashMap<Uuid, BTreeMap<Uuid, String>>> {
    let links = notification_tenant_links_in(conn, &[reader.account_id]).await?;
    let mut pids = BTreeSet::from_iter(reader.person_id);
    pids.extend(
        links
            .get(&reader.account_id)
            .into_iter()
            .flatten()
            .map(|&(_, p)| p),
    );
    let facts_reader = FactsReader::Recipient {
        account_id: reader.account_id,
        person_ids: Vec::from_iter(pids),
    };
    Ok(moment_facts(conn, &facts_reader, event_ids).await?)
}

impl CallerResolver for UnusedInboxPort {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _extensions: &'a Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(ready(Ok(None)))
    }
}
