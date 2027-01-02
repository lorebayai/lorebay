use lorebay_core::FileDetailBody;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::env;
use std::future::Future;
use std::mem::take;
use std::ops::{Bound, Range};
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use bytes::Bytes;
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use http::{Extensions, HeaderMap};
use lorebay_core::{
    ActorChannel, AgentFileCompleted, AgentFileError, AgentFileName, AgentFileStore,
    AgentFileSummary, AllowAll, Allowance, ApprovePersonalContextProposalResult, CallContext,
    CallOperation, Caller, CallerError, CallerPolicy, CallerResolver, CheckpointAdded, Comment,
    CommentCall, CommentTarget, CreatedTask, DatabaseTransactions,
    DecidePersonalContextProposalInput, DeclinePersonalContextProposalResult,
    DeletePersonalContextInput, DeletePersonalContextResult, Entitlements, FileAt, FileStreams,
    GetPersonalContextResult, LeaveRecipients, LibraryInterfaces, LibrarySettings, LibraryState,
    NewAgentFile, NewAgentFileStore, NewCheckpoint, NewComment, NewSpace, NewTenant,
    OperationWriteRecord, PageOptions, PersonDetails, PersonError, PersonalContextAccess,
    PersonalContextAgentWriter, PersonalContextError, PersonalContextJournal,
    ProposePersonalContextInput, ProposePersonalContextResult, Refusal, RefusalKind,
    RemovalConfirmation, SetPersonalContextInput, SetPersonalContextResult, Space, SpaceError,
    SpaceMemberError, SpaceReference, SpaceRole, SponsoredAgent, StorePart, StoreReport,
    TaskFilters, TaskInclude, TaskRead, TaskTarget, TaskTitle, Tenant, TenantDetails, TenantError,
    TenantKind, Write, WriteOperation, WriteRecord, WriteScope, add_checkpoint, add_comment,
    add_person, add_space_member, approve_personal_context_proposal, comment_purge_functions,
    create_space, create_task, create_tenant, decline_personal_context_proposal,
    delete_personal_context, get_personal_context, list_comments, personal_context_purge_function,
    pin_purge_functions, prepare_comment_call, propose_personal_context, put_agent_file_part,
    read_space, read_task, record_deletion_purge_functions, remove_person, remove_space_member,
    remove_space_member_in, report_agent_file, set_personal_context, space_of_target,
    start_agent_file_store, view_choice_purge_functions,
};
use lorebay_core::{
    RequestNotificationRead, SpaceMember, archive_space, change_space_member_role_in, leave_space,
    request_notifications_in,
};
use lorebay_database::{Database as RuntimeDatabase, DatabaseOptions, begin_read};
use lorebay_http::RateLimitStore;
use lorebay_messages::{Catalogs, Message};
use lorebay_renderer::PreviewKind;
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    BlobPage, BlobStore, BlobStoreCapabilities, ByteStream, ErasureRecord, ErasureRegistry,
    JournalEntry, JournalPage, Part, StorageError, Upload, journal_entry, purge_functions,
};
use lorebay_testkit::database::{PostgresDatabase, PostgresTemplate, SqliteFile, SqliteTemplate};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DatabaseTransaction, DbErr,
    IsolationLevel, SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio::task::{JoinHandle, yield_now};
use tokio::time::timeout;
use url::Url;
use uuid::Uuid;

use super::agent_file_stores::support::{StoreFixture, blob_streams};

mod sqlite_busy;

pub use sqlite_busy::*;

/// The test Host's catalog, registered on every test state.
pub mod messages {
    use lorebay_messages::{Catalog, File};

    pub const FILES: &[File] = &[File::new(
        "en",
        "testing",
        "review-required = { $sentence }\n\
         test-held-join = Agent waits for host verification.\n\
         ref-stale = { $words }\n\
         ref-expired = it waited more than { $days } days.\n\
         plan-covers = { $words }\n\
         plan-ended = { $words }\n\
         host-role = Roles changed.\n\
         test-approve = Approve\n\
         test-decline = Decline\n\
         test-allow-vendor = Allow vendor\n\
         test-refuse-vendor = Refuse vendor\n\
         test-choose-vendor = Choose vendor\n",
    )];
    pub static MESSAGES: Catalog = Catalog::new(FILES);
}

pub const PERSON_ID: &str = "019b0200-0000-7000-8000-000000000011";
pub const TENANT_ID: &str = "019b0200-0000-7000-8000-000000000012";
pub const FIRST_TENANT_ID: &str = "019b0200-0000-7000-8000-000000000013";
pub const SECOND_TENANT_ID: &str = "019b0200-0000-7000-8000-000000000014";
pub const OTHER_TENANT_ID: &str = "019b0200-0000-7000-8000-000000000015";

pub const TIMEOUT: Duration = Duration::from_secs(20);
pub const CONDITION_WAIT: Duration = Duration::from_secs(90);
pub const SPACE: &str = "team";
pub const POSTGRES_CONNECTIONS: usize = 6;

pub struct Fixture {
    pub runtime: RuntimeDatabase,
    pub database: DatabaseConnection,
    pub state: LibraryState,
    pub streams: FileStreams,
    _directory: super::agent_file_stores::support::Directory,
    pub personal_context_erasure: Arc<PersonalContextErasure>,
    pub registry: ErasureRegistry,
    pub agent: Caller,
    pub person: Caller,
}

impl Fixture {
    pub async fn space(&self) {
        self.state
            .run_write(async |write| {
                create_space(
                    write,
                    &self.person,
                    NewSpace::new("Team".to_owned(), None).unwrap(),
                )
                .await
            })
            .await
            .unwrap();
        self.join_agent(&self.agent, SPACE).await;
    }

    pub async fn agent_named(&self, sponsor: &Caller, name: &str) -> Caller {
        let caller = Caller {
            account_id: None,
            agent: Some(lorebay_core::AgentIdentity {
                id: uuid::Uuid::now_v7().to_string(),
                name: name.into(),
            }),
            ..sponsor.clone()
        };
        self.join_agent(&caller, SPACE).await;
        caller
    }

    pub async fn join_agent(&self, caller: &Caller, space: &str) {
        self.state
            .run_write(async |write| admit_agent(write, caller, space).await)
            .await
            .unwrap();
    }

    pub async fn task(&self, title: &str) -> CreatedTask {
        new_task(&self.state, &self.agent, title).await
    }

    pub async fn read(&self, task: &CreatedTask) -> TaskRead {
        self.read_in_space(SPACE, task).await
    }

    pub async fn read_in_space(&self, space: &str, task: &CreatedTask) -> TaskRead {
        read_task(
            &self.state,
            &self.person,
            space,
            &task.key,
            Some(TaskInclude::Outline(page())),
        )
        .await
        .unwrap()
    }

    pub fn state_with(&self, gates: Gates) -> LibraryState {
        state(self.database.clone(), gates)
    }

    pub fn recording_state(&self, records: &Records) -> LibraryState {
        self.state_with(Gates {
            records: Some(records.clone()),
            personal_context_erasure: Some(self.personal_context_erasure.clone()),
            ..Gates::default()
        })
    }

    pub fn state_on(&self, database: &DatabaseConnection, gates: Gates) -> LibraryState {
        state(database.clone(), gates)
    }

    pub fn state_reporting_pid(&self) -> (LibraryState, mpsc::UnboundedReceiver<i32>) {
        let (report_pid, pid) = mpsc::unbounded_channel();
        let state = self.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        (state, pid)
    }

    pub async fn wait_for_tenant_lock(&self, pid: i32, mode: &str) {
        self.wait_for_lock(pid).await;
        let tables = [
            "space",
            "space_task",
            "space_person",
            "member",
            "space_agent_file",
        ];
        let child_tables = Query::select()
            .column(Alias::new("oid"))
            .from(Alias::new("pg_class"))
            .and_where(Expr::col(Alias::new("relname")).is_in(tables))
            .to_owned();
        let modes = ["RowShareLock", "RowExclusiveLock"];
        let child_locks = Query::select()
            .column(Alias::new("relation"))
            .from(Alias::new("pg_locks"))
            .and_where(Expr::col(Alias::new("pid")).eq(pid))
            .and_where(Expr::col(Alias::new("granted")).eq(true))
            .and_where(Expr::col(Alias::new("mode")).is_in(modes))
            .and_where(Expr::col(Alias::new("relation")).in_subquery(child_tables))
            .to_owned();
        let row = self
            .database
            .query_one(
                Query::select()
                    .column(Alias::new("query"))
                    .expr(Expr::exists(child_locks))
                    .from(Alias::new("pg_stat_activity"))
                    .and_where(Expr::col(Alias::new("pid")).eq(pid)),
            )
            .await
            .unwrap()
            .unwrap();
        let query: String = row.try_get_by_index(0).unwrap();
        assert!(query.contains("space_tenant"), "{query}");
        assert!(query.contains(mode), "{query}");
        assert!(
            !row.try_get_by_index::<bool>(1).unwrap(),
            "child lock precedes tenant wait"
        );
    }

    pub async fn wait_for_slug_lock(&self, pid: i32, slug: &str) {
        let hash = self
            .database
            .query_one(
                Query::select().expr(
                    Func::cust(Alias::new("hashtextextended"))
                        .args([Expr::val(slug), Expr::val(0_i64)]),
                ),
            )
            .await
            .unwrap()
            .unwrap()
            .try_get_by_index::<i64>(0)
            .unwrap();
        let [a, b, c, d, e, f, g, h] = hash.to_be_bytes();
        let class = i64::from(u32::from_be_bytes([a, b, c, d]));
        let object = i64::from(u32::from_be_bytes([e, f, g, h]));
        timeout(TIMEOUT, async {
            loop {
                let mut query = Query::select();
                query.columns([Alias::new("locktype"), Alias::new("mode")]);
                for column in ["classid", "objid", "objsubid"] {
                    query.expr(Expr::col(Alias::new(column)).cast_as(Alias::new("bigint")));
                }
                let row = self
                    .database
                    .query_one(
                        query
                            .from(Alias::new("pg_locks"))
                            .and_where(Expr::col(Alias::new("pid")).eq(pid))
                            .and_where(Expr::col(Alias::new("granted")).eq(false)),
                    )
                    .await
                    .unwrap();
                if let Some(row) = row {
                    assert_eq!(
                        row.try_get_by_index::<String>(0).unwrap(),
                        "advisory",
                        "expected the slug advisory lock for {slug}"
                    );
                    assert_eq!(row.try_get_by_index::<String>(1).unwrap(), "ExclusiveLock");
                    assert_eq!(row.try_get_by_index::<Option<i64>>(2).unwrap(), Some(class));
                    assert_eq!(
                        row.try_get_by_index::<Option<i64>>(3).unwrap(),
                        Some(object)
                    );
                    assert_eq!(row.try_get_by_index::<Option<i64>>(4).unwrap(), Some(1));
                    break;
                }
                yield_now().await;
            }
        })
        .await
        .expect("expected the competing claim to wait for its slug advisory lock");
    }

    pub async fn wait_for_lock(&self, pid: i32) {
        wait_for_lock(&self.database, pid).await;
    }
}

pub async fn wait_for_lock(database: &DatabaseConnection, pid: i32) {
    timeout(CONDITION_WAIT, async {
        loop {
            let row = database
                .query_one(
                    Query::select()
                        .expr(Expr::value(1))
                        .from(Alias::new("pg_locks"))
                        .and_where(Expr::col(Alias::new("pid")).eq(pid))
                        .and_where(Expr::col(Alias::new("granted")).eq(false)),
                )
                .await
                .unwrap();
            if row.is_some() {
                break;
            }
            yield_now().await;
        }
    })
    .await
    .expect("second transaction did not wait for a PostgreSQL lock");
}

pub async fn wait_for_database_lock_waiters(
    database: &DatabaseConnection,
    count: usize,
    matches: impl Fn(&[String]) -> bool,
) -> Result<()> {
    let mut last_queries = Vec::new();
    match timeout(super::events::WAIT, async {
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
            let queries = waiting
                .into_iter()
                .map(|row| row.try_get_by_index(0))
                .collect::<Result<Vec<String>, DbErr>>()?;
            if queries.len() == count && matches(&queries) {
                return Ok(());
            }
            last_queries = queries;
            yield_now().await;
        }
    })
    .await
    {
        Ok(result) => result,
        Err(_) => anyhow::bail!(
            "timed out waiting for {count} PostgreSQL lock waiter(s); last observed queries: {last_queries:?}"
        ),
    }
}

// Each fixture can open seven connections against a shared 100-connection service.
static DATABASE_SLOTS: Semaphore = Semaphore::const_new(4);

pub async fn notification_reads(
    fixture: &Fixture,
    reader: (&dyn CallerPolicy, &Caller),
    requests: &[Uuid],
) -> Result<HashMap<Uuid, RequestNotificationRead>> {
    let tx = begin_read(&fixture.database).await?;
    let catalogs = lorebay_messages::Catalogs::new(&[&lorebay_core::MESSAGES, &messages::MESSAGES]);
    let reads = request_notifications_in(
        &tx,
        reader,
        ("https://lorebay.example", &catalogs),
        requests,
    )
    .await?;
    tx.commit().await?;
    Ok(reads)
}

// PostgreSQL exposes events only after older transactions leave the committed prefix.
pub async fn wait_for_events(
    database: &DatabaseConnection,
    minimum: usize,
    matches: impl Fn(&lorebay_core::Event) -> bool,
) -> Result<Vec<lorebay_core::Event>> {
    anyhow::ensure!(
        super::events::eventually(super::events::WAIT, async || {
            lorebay_core::read_events(database, lorebay_core::Position::START, 1_000)
                .await
                .is_ok_and(|events| events.iter().filter(|event| matches(event)).count() >= minimum)
        })
        .await,
        "scenario timed out waiting for committed event progress"
    );
    Ok(lorebay_core::read_events(database, lorebay_core::Position::START, 1_000).await?)
}

pub async fn with_postgres(run: impl AsyncFnOnce(&Fixture)) {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("sqlite") {
        return;
    }
    let _database_slot = DATABASE_SLOTS.acquire().await.unwrap();
    let test_database = migrated_postgres().await;
    let test = AssertUnwindSafe(async {
        let database = connect(
            &test_database.url(),
            POSTGRES_CONNECTIONS.try_into().unwrap(),
        )
        .await
        .unwrap();
        let result = AssertUnwindSafe(async {
            let fixture = fixture(database.clone(), &test_database.url()).await;
            initialize_tenant(&fixture).await;
            run(&fixture).await;
        })
        .catch_unwind()
        .await;
        let closed = database.close().await;
        if let Err(cause) = result {
            resume_unwind(cause);
        }
        closed.unwrap();
    })
    .catch_unwind()
    .await;

    let removed = test_database.remove().await;
    if let Err(cause) = test {
        if let Err(error) = removed {
            eprintln!("{error:#}");
        }
        resume_unwind(cause);
    }
    removed.unwrap();
}

pub async fn with_sqlite(run: impl AsyncFnOnce(&Fixture, &Fixture)) {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    let file = migrated_sqlite().await;
    let mut options = ConnectOptions::new(format!("sqlite://{}?mode=rwc", file.path().display()));
    options
        .max_connections(1)
        .map_sqlx_sqlite_opts(|options| options.foreign_keys(true).busy_timeout(TIMEOUT));
    let database = Database::connect(options.clone()).await.unwrap();
    let other = Database::connect(options).await.unwrap();
    let result = AssertUnwindSafe(async {
        let fixture = fixture(
            database.clone(),
            &format!("sqlite://{}?mode=rwc", file.path().display()),
        )
        .await;
        initialize_tenant(&fixture).await;
        run(
            &fixture,
            &self::fixture(
                other.clone(),
                &format!("sqlite://{}?mode=rwc", file.path().display()),
            )
            .await,
        )
        .await;
    })
    .catch_unwind()
    .await;
    let closed = database.close().await;
    let other_closed = other.close().await;
    if let Err(cause) = result {
        resume_unwind(cause);
    }
    closed.unwrap();
    other_closed.unwrap();
}

pub async fn new_space(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
) -> Result<(Space, SpaceReference), SpaceError> {
    create_space(
        write,
        caller,
        NewSpace::new("Team".to_owned(), Some(slug.to_owned())).unwrap(),
    )
    .await
}

pub fn spawn_tenant(
    state: LibraryState,
    caller: Caller,
) -> JoinHandle<Result<Tenant, TenantError>> {
    tokio::spawn(async move {
        let input =
            TenantDetails::new("Acme".to_owned(), "acme".to_owned().try_into().unwrap()).unwrap();
        let input = NewTenant::builder()
            .kind(TenantKind::Org)
            .creator_account_id(None)
            .id(caller.tenant_id.clone())
            .details(input)
            .creator_person_id(caller.person_id.clone())
            .build();
        state
            .run_write(async |write| create_tenant(write, Some(&caller), input).await)
            .await
    })
}

async fn initialize_tenant(fixture: &Fixture) {
    let transaction = fixture
        .database
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .unwrap();
    let input =
        TenantDetails::new("Team".to_owned(), "team".to_owned().try_into().unwrap()).unwrap();
    fixture
        .state
        .run_write_in_transaction(&transaction, async |write| {
            create_tenant(
                write,
                Some(&fixture.person),
                NewTenant::builder()
                    .kind(TenantKind::Org)
                    .creator_account_id(None)
                    .id(fixture.person.tenant_id.clone())
                    .details(input)
                    .creator_person_id(fixture.person.person_id.clone())
                    .build(),
            )
            .await?;
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &fixture.person.person_id,
                PersonDetails::new("alice".to_owned(), "alice".to_owned())?,
            )
            .await?;
            Ok::<_, anyhow::Error>(())
        })
        .await
        .unwrap();
    transaction.commit().await.unwrap();
}

#[derive(Default)]
pub struct Gates {
    pub seen_state: bool,
    pub personal_spaces: bool,
    pub previews: bool,
    /// Released besides the ones every test has.
    pub surfaces: Vec<lorebay_types::Surface>,
    pub renderer_kinds: Vec<PreviewKind>,
    pub hash_key: Option<lorebay_types::HashKey>,
    pub request_kinds: lorebay_core::RequestKinds,
    pub catalogs: Option<Arc<Catalogs>>,
    pub decision_pages: lorebay_core::DecisionPages,
    pub clock: Option<Arc<dyn lorebay_types::Clock>>,
    pub person_time_zones: Option<Arc<dyn lorebay_core::PersonTimeZones>>,
    pub task_timers: Option<lorebay_core::TaskSettings>,
    pub report_wait: Option<Duration>,
    pub paces: Option<lorebay_core::Paces>,
    pub core: Option<lorebay_core::Settings>,
    pub texts: Option<lorebay_core::TextSettings>,
    pub request_reminder: Option<Duration>,
    pub changes_kept: Option<Duration>,
    pub begin_started: Option<Arc<Notify>>,
    pub before_begin: Option<Arc<Gate>>,
    pub commit_error: Option<&'static str>,
    pub before_commit: Option<Arc<Gate>>,
    pub before_commit_number: Option<(usize, Arc<Gate>)>,
    pub report_pid: Option<mpsc::UnboundedSender<i32>>,
    pub records: Option<Records>,
    pub caller: Option<Arc<dyn CallerResolver>>,
    pub caller_policy: Option<Arc<dyn CallerPolicy>>,
    pub entitlements: Option<Arc<dyn Entitlements>>,
    pub events: Option<lorebay_core::EventLog>,
    pub personal_context_erasure: Option<Arc<dyn PersonalContextJournal>>,
    pub rate_limits: Option<Arc<dyn RateLimitStore>>,
}

pub struct RefuseRead {
    pub operation: &'static str,
    pub space_id: Option<String>,
}

impl CallerPolicy for RefuseRead {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        async move {
            if call.operation != CallOperation::Read(self.operation) {
                return Ok(Allowance::Allowed);
            }
            if let Some(id) = &self.space_id {
                let space = space_of_target(transaction, call.caller, call.target).await?;
                if space.as_ref().map(|space| &space.id) != Some(id) {
                    return Ok(Allowance::Allowed);
                }
            }
            Ok(Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.read_refused")
                    .sentence(Message::verbatim("This read is refused by the Host."))
                    .build(),
            ))
        }
        .boxed()
    }
}

pub struct RefuseReadForPerson {
    pub person: String,
    pub refuse: RefuseRead,
    pub batch_sizes: Mutex<Vec<usize>>,
}

impl CallerPolicy for RefuseReadForPerson {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        self.refuse.permissions(tx, caller)
    }

    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        if call.caller.person_id() == self.person {
            self.refuse.allow(tx, call)
        } else {
            CallerPolicy::allow(&AllowAll, tx, call)
        }
    }

    fn allow_batch<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        calls: &'a [CallContext<'a>],
    ) -> BoxFuture<'a, Result<Vec<Allowance>>> {
        async move {
            self.batch_sizes.lock().unwrap().push(calls.len());
            let mut answers = Vec::new();
            for call in calls {
                assert!(matches!(call.target, lorebay_core::CallTarget::Space(space) if Uuid::parse_str(space).is_ok()));
                assert!(call.space.is_none());
                assert!(call.caller.account_id.is_some());
                answers.push(self.allow(tx, call).await?);
            }
            Ok(answers)
        }.boxed()
    }
}

/// The person in their signed-in browser, the one channel that approves.
pub fn browser(person: &Caller) -> Caller {
    Caller {
        channel: Some(ActorChannel::Web),
        ..person.clone()
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "Test policies supply deliberately verbatim refusal text"
)]
pub fn assert_read_refusal(error: CallerError) {
    let actual = match error {
        CallerError::Refused(refusal) => Some(refusal),
        _ => None,
    };
    assert_eq!(
        actual,
        Some(
            Refusal::builder()
                .kind(RefusalKind::Rule)
                .code("test.read_refused")
                .sentence(Message::verbatim("This read is refused by the Host."))
                .build()
        )
    );
}

#[derive(Default)]
pub struct Pause(Arc<Gate>);

impl Pause {
    pub fn gate(&self) -> Arc<Gate> {
        Arc::clone(&self.0)
    }

    pub async fn reached(&self) {
        timeout(CONDITION_WAIT, self.0.reached.notified())
            .await
            .expect("transaction did not reach the gate");
    }

    pub fn release(&self) {
        self.0.release.notify_one();
    }
}

impl Drop for Pause {
    fn drop(&mut self) {
        self.release();
    }
}

#[derive(Default)]
pub struct Gate {
    reached: Notify,
    release: Notify,
}

impl Gate {
    pub async fn hold(&self) -> Result<()> {
        self.reached.notify_one();
        timeout(CONDITION_WAIT, self.release.notified())
            .await
            .context("transaction gate release notification missing")
    }
}

pub type Records = Arc<Mutex<Vec<Vec<OperationWriteRecord>>>>;

struct NoIdentity;

impl CallerResolver for NoIdentity {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _extensions: &'a Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }
}

pub struct PersonalContextErasure {
    entries: Mutex<Vec<ErasureRecord>>,
    registry: ErasureRegistry,
    sink: Mutex<Option<(RuntimeDatabase, Arc<dyn BlobStore>)>>,
}

impl PersonalContextErasure {
    pub fn new(registry: ErasureRegistry) -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
            registry,
            sink: Mutex::new(None),
        }
    }

    pub fn attach_journal(&self, database: RuntimeDatabase, blobs: Arc<dyn BlobStore>) {
        *self.sink.lock().unwrap() = Some((database, blobs));
    }

    pub fn entries(&self) -> Vec<ErasureRecord> {
        self.entries.lock().unwrap().clone()
    }
}

impl PersonalContextJournal for PersonalContextErasure {
    fn registry(&self) -> &ErasureRegistry {
        &self.registry
    }

    fn journal<'a>(&'a self, record: &'a ErasureRecord) -> BoxFuture<'a, Result<()>> {
        self.entries.lock().unwrap().push(record.clone());
        let sink = self.sink.lock().unwrap().clone();
        async move {
            if let Some((database, blobs)) = sink {
                journal_entry(
                    &database,
                    blobs.as_ref(),
                    StorageSettings::default().storage_timeout,
                    record,
                )
                .await?;
            }
            Ok(())
        }
        .boxed()
    }
}

#[derive(Default)]
pub struct JournalingBlobStore {
    entries: Mutex<BTreeMap<String, Bytes>>,
    fail_append: AtomicBool,
}

impl JournalingBlobStore {
    pub fn set_fail_append(&self, fail: bool) {
        self.fail_append.store(fail, Ordering::Relaxed);
    }
}

type BlobFut<'a, T> = BoxFuture<'a, Result<T, StorageError>>;
type OptStr<'a> = Option<&'a str>;
type OptRange = Option<Range<u64>>;

macro_rules! blob_err {
    ($($fn:ident($($arg:tt)*) -> $ret:ty;)*) => {
        $(fn $fn<'a>(&'a self, $($arg)*) -> BlobFut<'a, $ret> {
            Box::pin(async { Err(StorageError::Unsupported("object operations")) })
        })*
    };
}

impl BlobStore for JournalingBlobStore {
    fn capabilities(&self) -> BlobStoreCapabilities {
        BlobStoreCapabilities {
            conditional_writes: false,
            erasure_journal: Some(Duration::from_secs(42 * 86_400)),
        }
    }
    fn append_journal<'a>(&'a self, name: &'a str, entry: Bytes) -> BlobFut<'a, ()> {
        if self.fail_append.load(Ordering::Relaxed) {
            return Box::pin(async { Err(StorageError::Unsupported("journal append failed")) });
        }
        self.entries
            .lock()
            .unwrap()
            .entry(name.to_owned())
            .or_insert(entry);
        Box::pin(async { Ok(()) })
    }
    fn list_journal<'a>(&'a self, after: &'a str, cur: OptStr<'a>) -> BlobFut<'a, JournalPage> {
        let map = self.entries.lock().unwrap();
        let range = (Bound::Excluded(cur.unwrap_or(after)), Bound::Unbounded);
        let to_e = |(n, b): (&String, &Bytes)| JournalEntry {
            name: n.clone(),
            bytes: b.clone(),
        };
        let entries: Vec<_> = map.range::<str, _>(range).take(50).map(to_e).collect();
        let cursor = (entries.len() == 50).then(|| entries.last().unwrap().name.clone());
        Box::pin(async move { Ok(JournalPage { entries, cursor }) })
    }
    blob_err! {
        abort(_: &'a Upload) -> ();
        complete(_: &'a Upload, _: Vec<Part>) -> ();
        create(_: &'a str, _: Bytes) -> ();
        create_multipart(_: &'a str) -> Upload;
        delete(_: &'a str) -> ();
        list(_: &'a str, _: OptStr<'a>) -> BlobPage;
        put_part(_: &'a Upload, _: u32, _: Bytes) -> Part;
        read(_: &'a str, _: OptRange, _: u64) -> ByteStream<'static>;
    }
}

#[derive(Clone, Copy)]
pub struct Pc<'a>(pub &'a LibraryState, pub &'a str);

type PcR<T> = Result<T, PersonalContextError>;
type SetR = SetPersonalContextResult;
type PropR = ProposePersonalContextResult;
type OkR = ApprovePersonalContextProposalResult;
type NoR = DeclinePersonalContextProposalResult;
type DelR = DeletePersonalContextResult;
type SmR = Result<(), SpaceMemberError>;

fn dec(r: &str, id: &str) -> DecidePersonalContextProposalInput {
    let b = DecidePersonalContextProposalInput::builder();
    b.proposal_id(id.to_owned()).revision(r.to_owned()).build()
}

macro_rules! pc_rw {
    ($s:expr, $f:expr) => {
        $s.run_write(async |w| $f(w).await).await
    };
}

impl<'a> Pc<'a> {
    pub async fn get(&self, c: &Caller) -> GetPersonalContextResult {
        get_personal_context(self.0, c, self.1).await.unwrap()
    }
    pub async fn set(&self, c: &Caller, r: &str, t: &str) -> PcR<SetR> {
        let b = SetPersonalContextInput::builder();
        let i = b.revision(r.to_owned()).text(t).build();
        pc_rw!(self.0, |w| set_personal_context(w, c, self.1, i))
    }
    pub async fn agree(&self, c: &Caller, r: &str, id: &str, t: &str) -> PcR<SetR> {
        let b = SetPersonalContextInput::builder().revision(r.to_owned());
        let i = b.proposal_id(id.to_owned()).text(t).build();
        pc_rw!(self.0, |w| set_personal_context(w, c, self.1, i))
    }
    pub async fn prop(&self, c: &Caller, r: &str, t: &str) -> PcR<PropR> {
        let b = ProposePersonalContextInput::builder();
        let i = b.revision(r.to_owned()).text(t).build();
        pc_rw!(self.0, |w| propose_personal_context(w, c, self.1, i))
    }
    pub async fn ok(&self, c: &Caller, r: &str, id: &str) -> PcR<OkR> {
        let (s, sp, i) = (self.0, self.1, dec(r, id));
        pc_rw!(s, |w| approve_personal_context_proposal(w, c, sp, i))
    }
    pub async fn no(&self, c: &Caller, r: &str, id: &str) -> PcR<NoR> {
        let (s, sp, i) = (self.0, self.1, dec(r, id));
        pc_rw!(s, |w| decline_personal_context_proposal(w, c, sp, i))
    }
    pub async fn del(&self, c: &Caller, r: &str) -> PcR<DelR> {
        let b = DeletePersonalContextInput::builder();
        let i = b.confirm(true).revision(r.to_owned()).build();
        pc_rw!(self.0, |w| delete_personal_context(w, c, self.1, i))
    }
    pub async fn rm(&self, by: &Caller, who: (&str, Option<Uuid>), c: RemovalConfirmation) -> SmR {
        let (s, sp, r) = (self.0, self.1, LeaveRecipients::default());
        pc_rw!(s, |w| remove_space_member_in(w, by, sp, who, (c, &r))).map(|_| ())
    }
    pub async fn rm_confirmed(&self, by: &Caller, who: (&str, Option<Uuid>)) -> SmR {
        let (s, sp, r) = (self.0, self.1, LeaveRecipients::default());
        let confirmation = match pc_rw!(s, |w| {
            remove_space_member_in(w, by, sp, who, (RemovalConfirmation::Preview, &r))
        }) {
            Err(SpaceMemberError::ConfirmPreview(preview)) => {
                RemovalConfirmation::Confirmed(preview.confirmation)
            }
            Err(other) => return Err(other),
            Ok(()) => return Ok(()),
        };
        pc_rw!(s, |w| remove_space_member_in(
            w,
            by,
            sp,
            who,
            (confirmation, &r)
        ))
        .map(|_| ())
    }
}

pub fn uid(s: &str) -> Uuid {
    Uuid::parse_str(s).unwrap()
}

pub async fn space_uuid(state: &LibraryState, caller: &Caller, space: &str) -> Uuid {
    uid(&read_space(state, caller, space).await.unwrap().id)
}

pub async fn pc_err<T>(f: impl Future<Output = PcR<T>>, code: &str) {
    assert_eq!(f.await.err().unwrap().code(), code);
}

pub async fn admit(s: &LibraryState, a: &Caller, sp: &str) {
    pc_rw!(s, |w| admit_agent(w, a, sp)).unwrap();
}

pub async fn mk_space(s: &LibraryState, by: &Caller, name: &str) -> String {
    pc_rw!(s, |w| new_space(w, by, name)).unwrap().0.slug
}

pub async fn rm_person(s: &LibraryState, tenant: &str, id: &str) -> Result<(), PersonError> {
    pc_rw!(s, |w| remove_person(w, tenant, id)).map(|_| ())
}

pub async fn org_member(
    s: &LibraryState,
    res: &TestCallerResolver,
    by: &Caller,
    slug: &str,
    spaces: &[&str],
) -> (Caller, String) {
    let (id, sign) = (Uuid::now_v7().to_string(), format!("{slug}-sign"));
    res.set_access(&sign, PersonalContextAccess::Person);
    let d = PersonDetails::new(slug.to_owned(), slug.to_owned()).unwrap();
    pc_rw!(s, |w| add_person(w, &by.tenant_id, TenantKind::Org, &id, d)).unwrap();
    for &sp in spaces {
        let r = add_space_member(s, by, sp, slug, SpaceRole::Contributor);
        r.await.unwrap();
    }
    let mut c = by.clone();
    (c.person_id, c.person_sign_in_id) = (id.clone(), Some(sign));
    (c, id)
}

type SponsoredKey = (uuid::Uuid, uuid::Uuid);
type SponsoredEntry = (Option<uuid::Uuid>, SponsoredAgent);

#[derive(Default)]
pub struct TestCallerResolver {
    relays: Mutex<HashMap<String, lorebay_core::RelaySignIn>>,
    access: Mutex<HashMap<String, PersonalContextAccess>>,
    agents: Mutex<HashMap<uuid::Uuid, PersonalContextAgentWriter>>,
    vendor_marks: Mutex<HashMap<(uuid::Uuid, uuid::Uuid), lorebay_core::AgentVendorMark>>,
    sponsored: Mutex<HashMap<SponsoredKey, Vec<SponsoredEntry>>>,
    pub deleting: Vec<uuid::Uuid>,
}

impl TestCallerResolver {
    pub fn set_relay_sign_in(&self, id: &str, sign_in: lorebay_core::RelaySignIn) {
        self.relays.lock().unwrap().insert(id.to_owned(), sign_in);
    }

    pub fn set_access(&self, sign_in_id: impl Into<String>, access: PersonalContextAccess) {
        self.access
            .lock()
            .unwrap()
            .insert(sign_in_id.into(), access);
    }

    pub fn set_agent_writer(&self, agent_id: uuid::Uuid, writer: PersonalContextAgentWriter) {
        self.agents.lock().unwrap().insert(agent_id, writer);
    }

    pub fn set_vendor_mark(
        &self,
        tenant_id: uuid::Uuid,
        agent_id: uuid::Uuid,
        mark: lorebay_core::AgentVendorMark,
    ) {
        self.vendor_marks
            .lock()
            .unwrap()
            .insert((tenant_id, agent_id), mark);
    }

    pub fn add_sponsored_agent(
        &self,
        tenant: &str,
        sponsor_person: &str,
        account: Option<&str>,
        agent: SponsoredAgent,
    ) {
        let key = (tenant.parse().unwrap(), sponsor_person.parse().unwrap());
        let account = account.map(|id| id.parse().unwrap());
        self.sponsored
            .lock()
            .unwrap()
            .entry(key)
            .or_default()
            .push((account, agent));
    }

    pub fn sponsored_now(id: &str, name: &str, created_at: DateTime<Utc>) -> SponsoredAgent {
        SponsoredAgent::builder()
            .id(id.parse::<uuid::Uuid>().unwrap())
            .name(name)
            .created_at(created_at)
            .build()
    }
}

impl CallerResolver for TestCallerResolver {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _extensions: &'a Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }

    fn relay_sign_in_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Option<lorebay_core::RelaySignIn>>> {
        let result = caller
            .agent_sign_in_id
            .as_ref()
            .and_then(|id| self.relays.lock().unwrap().get(id).cloned());
        Box::pin(async move { Ok(result) })
    }

    fn request_audience_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<lorebay_core::RequestAudience>> {
        Box::pin(async move {
            let sign_in = self
                .relay_sign_in_in_transaction(transaction, caller)
                .await?;
            Ok(if sign_in.is_some_and(|sign_in| sign_in.unattended) {
                lorebay_core::RequestAudience::SharedChannel
            } else {
                lorebay_core::RequestAudience::Direct
            })
        })
    }

    fn personal_context_access_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<PersonalContextAccess>> {
        let key = if caller.is_agent() {
            caller.agent_sign_in_id.as_deref()
        } else {
            caller.person_sign_in_id.as_deref()
        };
        let access = key
            .and_then(|id| self.access.lock().unwrap().get(id).copied())
            .unwrap_or(PersonalContextAccess::Ineligible(
                lorebay_core::IneligibleReason::Unverified,
            ));
        Box::pin(async move { Ok(access) })
    }

    fn agent_writer_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: uuid::Uuid,
        agent_id: uuid::Uuid,
    ) -> BoxFuture<'a, Result<Option<PersonalContextAgentWriter>>> {
        let writer = self.agents.lock().unwrap().get(&agent_id).cloned();
        Box::pin(async move { Ok(writer) })
    }

    fn agent_vendor_marks_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        tenant_id: uuid::Uuid,
        agent_ids: &'a [uuid::Uuid],
        _now: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<HashMap<uuid::Uuid, lorebay_core::AgentVendorMark>>> {
        let marks = self.vendor_marks.lock().unwrap();
        let found = agent_ids
            .iter()
            .filter_map(|id| marks.get(&(tenant_id, *id)).cloned().map(|m| (*id, m)))
            .collect();
        Box::pin(async move { Ok(found) })
    }

    fn pending_account_deletion_people_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: uuid::Uuid,
    ) -> BoxFuture<'a, Result<Vec<uuid::Uuid>>> {
        Box::pin(async { Ok(self.deleting.clone()) })
    }

    fn sponsored_agents<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        tenant_id: uuid::Uuid,
        (account_id, sponsor_person_id): (Option<uuid::Uuid>, uuid::Uuid),
    ) -> BoxFuture<'a, Result<Vec<SponsoredAgent>>> {
        let mut agents: Vec<_> = self
            .sponsored
            .lock()
            .unwrap()
            .get(&(tenant_id, sponsor_person_id))
            .into_iter()
            .flatten()
            .filter(|(account, _)| account_id.is_none_or(|id| *account == Some(id)))
            .map(|(_, agent)| agent.clone())
            .collect();
        agents.sort_by_key(|agent| (agent.name.to_lowercase(), agent.id));
        Box::pin(async move { Ok(agents) })
    }
}

struct Transactions {
    database: DatabaseConnection,
    gates: Gates,
    commits: AtomicUsize,
}

impl DatabaseTransactions for Transactions {
    fn begin_read(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async {
            Ok(self
                .database
                .begin_with_options(TransactionOptions {
                    isolation_level: Some(IsolationLevel::RepeatableRead),
                    ..Default::default()
                })
                .await?)
        })
    }

    fn end_read(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(transaction.commit().await?) })
    }

    fn begin_write(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async {
            if let Some(gate) = &self.gates.before_begin {
                gate.hold().await?;
            }
            if let Some(started) = &self.gates.begin_started {
                started.notify_one();
            }
            let transaction = self
                .database
                .begin_with_options(TransactionOptions {
                    sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                    ..Default::default()
                })
                .await?;
            if let Some(report) = &self.gates.report_pid {
                let row = transaction
                    .query_one(Query::select().expr(Func::cust(Alias::new("pg_backend_pid"))))
                    .await?
                    .context("no PostgreSQL backend PID")?;
                report.send(row.try_get_by_index(0)?)?;
            }
            Ok(transaction)
        })
    }

    fn commit_write<'a>(
        &'a self,
        transaction: DatabaseTransaction,
        records: &'a [WriteRecord<'a>],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if let Some(gate) = &self.gates.before_commit {
                gate.hold().await?;
            }
            let number = self.commits.fetch_add(1, Ordering::Relaxed) + 1;
            if let Some((expected, gate)) = &self.gates.before_commit_number
                && number == *expected
            {
                gate.hold().await?;
            }
            if let Some(error) = self.gates.commit_error {
                transaction.rollback().await?;
                anyhow::bail!(error);
            }
            transaction.commit().await?;
            if let Some(observed) = &self.gates.records {
                observed.lock().unwrap().push(
                    records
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
                        .collect(),
                );
            }
            Ok(())
        })
    }

    fn abandon_write(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(transaction.rollback().await?) })
    }
}

pub async fn admit_agent(
    write: &mut lorebay_core::Write<'_>,
    caller: &Caller,
    space: &str,
) -> anyhow::Result<()> {
    let target = lorebay_core::resolve_space(write.transaction(), caller, space).await?;
    let named = caller.agent.as_ref().unwrap();
    let code =
        lorebay_core::agent_join_code(write.transaction(), &caller.tenant_id, &target.id).await?;
    write
        .begin_agent_join(caller, &target.id, &named.name, true)
        .await?;
    lorebay_core::admit_named_agent(
        write,
        caller,
        lorebay_core::AgentAdmissionInput {
            graph_changed: false,
            agent: named.clone(),
            code,
            held: None,
            now: lorebay_types::now_millis()?,
        },
    )
    .await?;
    Ok(())
}

pub async fn new_task(state: &LibraryState, caller: &Caller, title: &str) -> CreatedTask {
    new_task_in_space(state, caller, SPACE, title).await
}

pub async fn new_task_in_space(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    title: &str,
) -> CreatedTask {
    let title: TaskTitle = title.to_owned().try_into().unwrap();
    state
        .run_write(async |write| create_task(write, caller, space, title).await)
        .await
        .unwrap()
}

pub async fn register(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    task: &CreatedTask,
) -> AgentFileStore {
    state
        .run_write(async |write| {
            start_agent_file_store(
                write,
                streams,
                caller,
                target(task),
                NewAgentFileStore {
                    file: agent_file_input(),
                    size: 6,
                },
            )
            .await
        })
        .await
        .unwrap()
}

pub async fn put(fixture: &Fixture, file: &AgentFileStore, bytes: &[u8]) {
    put_agent_file_part(
        &fixture.state,
        &fixture.streams,
        &fixture.agent,
        StorePart {
            at: FileAt {
                space: SPACE,
                file: &file.file_id,
            },
            store: &file.id,
            offset: 0,
        },
        super::agent_file_stores::support::body(bytes.to_vec()),
    )
    .await
    .unwrap();
}

pub async fn finish_registration(
    fixture: &Fixture,
    task: &CreatedTask,
    file: AgentFileStore,
) -> AgentFileStore {
    put(fixture, &file, b"result").await;
    complete(
        &fixture.state,
        &fixture.streams,
        &fixture.agent,
        target(task),
        &file.id,
    )
    .await
    .unwrap();
    file
}

pub async fn complete_registered_file(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    file: &AgentFileStore,
) -> AgentFileCompleted {
    put_agent_file_part(
        state,
        streams,
        caller,
        StorePart {
            at: FileAt {
                space: SPACE,
                file: &file.file_id,
            },
            store: &file.id,
            offset: 0,
        },
        super::agent_file_stores::support::body(b"result".to_vec()),
    )
    .await
    .unwrap();
    report_agent_file(
        state,
        streams,
        caller,
        StoreReport {
            at: None,
            store: &file.id,
            sent: 6,
        },
    )
    .await
    .unwrap()
}

pub async fn complete(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    _target: TaskTarget<'_>,
    store: &str,
) -> Result<AgentFileCompleted, AgentFileError> {
    report_agent_file(
        state,
        streams,
        caller,
        StoreReport {
            at: None,
            store,
            sent: 6,
        },
    )
    .await
}

pub fn agent_file_input() -> NewAgentFile {
    NewAgentFile::builder()
        .file_name(AgentFileName::try_from("report.bin".to_owned()).unwrap())
        .summary(AgentFileSummary::try_from("Result".to_owned()).unwrap())
        .build()
}

pub fn agent_file_store_input() -> NewAgentFileStore {
    NewAgentFileStore {
        file: agent_file_input(),
        size: 6,
    }
}

pub async fn delete(
    state: &LibraryState,
    caller: &Caller,
    target: TaskTarget<'_>,
    key: &str,
) -> Result<(), AgentFileError> {
    let at = lorebay_core::FileAt {
        space: target.path_space.unwrap_or(SPACE),
        file: key,
    };
    let detail = lorebay_core::read_space_file_detail(state, caller, at.clone(), None).await?;
    let version = match detail {
        FileDetailBody::Live(detail) => detail.file.file.version.unwrap_or(1) as i64,
        FileDetailBody::Erased(detail) => detail.number as i64,
    };
    confirm_delete_file_version(
        state,
        caller,
        at,
        lorebay_core::FileVersionDeletion {
            version,
            reason: "No longer needed".into(),
            confirm: RemovalConfirmation::Preview,
        },
    )
    .await
}

pub fn target(task: &CreatedTask) -> TaskTarget<'_> {
    TaskTarget {
        path_space: None,
        task_id: task.task_id.expose(),
    }
}

pub fn page() -> PageOptions {
    PageOptions {
        page_size: 100,
        cursor: None,
    }
}

pub async fn next_pid(receiver: &mut mpsc::UnboundedReceiver<i32>) -> i32 {
    timeout(CONDITION_WAIT, receiver.recv())
        .await
        .expect("backend PID did not arrive")
        .expect("backend PID unavailable")
}

pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
        .try_into()
        .unwrap()
}

pub async fn append(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    content: &str,
) -> CheckpointAdded {
    let content = NewCheckpoint {
        used: Vec::new(),
        spend: None,
        headline: content.to_owned().try_into().unwrap(),
        body: None,
        steps: None,
        result: None,
    };
    state
        .run_write(async |write| add_checkpoint(write, caller, target(task), content).await)
        .await
        .unwrap()
}

pub fn filters(keyword: Option<&str>) -> TaskFilters {
    TaskFilters {
        person: None,
        agent: None,
        state: None,
        own: false,
        claimable: false,
        keyword: keyword.map(|value| value.to_owned().try_into().unwrap()),
        goal: None,
    }
}

pub async fn wait_until_after(then: i64) {
    timeout(TIMEOUT, async {
        while now_millis() <= then {
            yield_now().await;
        }
    })
    .await
    .expect("clock did not advance before the timeout");
}

pub fn title(value: &str) -> TaskTitle {
    value.to_owned().try_into().unwrap()
}

async fn migrated_sqlite() -> SqliteFile {
    static TEMPLATE: SqliteTemplate = SqliteTemplate::new();
    TEMPLATE
        .copy(async |path| migrate_fixture(&format!("sqlite://{}?mode=rwc", path.display())).await)
        .await
        .unwrap()
}

async fn migrated_postgres() -> PostgresDatabase {
    static TEMPLATE: PostgresTemplate = PostgresTemplate::new();
    TEMPLATE.copy(migrate_fixture).await.unwrap()
}

async fn migrate_fixture(url: &str) -> Result<()> {
    let database = connect(url, 1).await?;
    let migrated = Migrator::up(&database, None).await;
    database.close().await?;
    migrated?;
    Ok(())
}

async fn connect(url: &str, connections: u32) -> Result<DatabaseConnection> {
    let mut options = ConnectOptions::new(url);
    options
        .max_connections(connections)
        .connect_timeout(Duration::from_secs(3));
    Ok(Database::connect(options).await?)
}

async fn fixture(database: DatabaseConnection, url: &str) -> Fixture {
    let runtime =
        RuntimeDatabase::connect(&DatabaseOptions::from_url(url.to_owned().into()).unwrap())
            .await
            .unwrap();
    let (streams, directory, _service) = blob_streams(&runtime, "local").await;
    let person = Caller {
        token: None,
        sign_in_device: None,
        account_id: None,
        person_id: PERSON_ID.to_owned(),
        person_sign_in_id: None,
        agent: None,
        agent_sign_in_id: None,
        agent_session_key: None,
        channel: None,
        tenant_id: TENANT_ID.to_owned(),
        tenant_kind: TenantKind::Org,
        org_role: Some(lorebay_core::OrgRole::Member),
    };
    let agent = Caller {
        account_id: None,
        agent: Some(lorebay_core::AgentIdentity {
            id: "019b0200-0000-7000-8000-000000000016".into(),
            name: "research".into(),
        }),
        ..person.clone()
    };
    let registry = test_erasure_registry();
    let personal_context_erasure = Arc::new(PersonalContextErasure::new(registry.clone()));
    let gates = Gates {
        personal_context_erasure: Some(personal_context_erasure.clone()),
        ..Gates::default()
    };
    let state = state(database.clone(), gates);
    Fixture {
        runtime,
        database,
        state,
        streams,
        _directory: directory,
        personal_context_erasure,
        registry,
        agent,
        person,
    }
}

fn test_erasure_registry() -> ErasureRegistry {
    ErasureRegistry::new(
        [
            purge_functions(),
            comment_purge_functions(),
            pin_purge_functions(),
            view_choice_purge_functions(),
            lorebay_core::file_purge_functions(
                Arc::new(AllowAll),
                lorebay_core::EventLog::new(vec![], lorebay_core::EventWake::default()),
            ),
            record_deletion_purge_functions(Arc::new(AllowAll)),
            lorebay_core::knowledge_erasure_purge_functions(
                Arc::new(AllowAll),
                lorebay_core::TextSettings::default().rules as u64,
            ),
            lorebay_core::record_field_erasure_purge_functions(),
            lorebay_core::trim_purge_functions(),
            lorebay_core::space_rows_purge_functions(),
        ]
        .concat(),
        Vec::new(),
    )
    .and_then(|registry| registry.with_personal_context(personal_context_purge_function()))
    .unwrap()
}

pub fn state(database: DatabaseConnection, mut gates: Gates) -> LibraryState {
    let settings = test_settings(&mut gates);
    LibraryState::new(settings, test_interfaces(database, gates)).unwrap()
}

fn test_surfaces(gates: &mut Gates) -> HashSet<lorebay_types::Surface> {
    let mut surfaces = HashSet::from([
        lorebay_core::SHORT_LINKS_SURFACE,
        lorebay_core::COMMENTS_SURFACE,
        lorebay_core::PINS_SURFACE,
        lorebay_core::ACHIEVEMENT_REQUESTS_SURFACE,
        lorebay_core::OVERVIEW_SURFACE,
        lorebay_core::SEARCH_BY_KEY_SURFACE,
        lorebay_core::SEARCH_BY_NAME_SURFACE,
    ]);
    if gates.personal_spaces {
        surfaces.insert(lorebay_core::PERSONAL_SPACES_SURFACE);
    }
    if gates.previews {
        surfaces.insert(lorebay_core::PREVIEWS_SURFACE);
    }
    if gates.seen_state {
        surfaces.insert(lorebay_core::SEEN_STATE_SURFACE);
    }
    surfaces.extend(take(&mut gates.surfaces));
    surfaces
}

fn test_settings(gates: &mut Gates) -> LibrarySettings {
    let request_kinds = take(&mut gates.request_kinds);
    let mut core = gates.core.take().unwrap_or_default();
    if let Some(tasks) = gates.task_timers.take() {
        core.tasks = tasks;
    }
    if let Some(texts) = gates.texts.take() {
        core.texts = texts;
    }
    core.paces = gates.paces.take().unwrap_or(core.paces);
    if let Some(reminder) = gates.request_reminder.take() {
        core.requests.remind_after = reminder;
    }
    if let Some(kept) = gates.changes_kept.take() {
        core.changes_kept = kept;
    }
    core.report_wait = gates.report_wait.take().unwrap_or(core.report_wait);
    let surfaces = test_surfaces(gates);
    let catalogs = gates.catalogs.take().unwrap_or_else(|| {
        Arc::new(Catalogs::new(&[
            &lorebay_problem::MESSAGES,
            &lorebay_http::MESSAGES,
            &lorebay_core::MESSAGES,
            &messages::MESSAGES,
        ]))
    });
    LibrarySettings::builder()
        .catalogs(catalogs)
        .released(
            lorebay_types::Released::builder()
                .surfaces(surfaces)
                .build(),
        )
        .preview_kinds(take(&mut gates.renderer_kinds))
        .render_source_url(Url::parse("http://localhost:8082").unwrap())
        .request_kinds(request_kinds)
        .decision_pages(gates.decision_pages)
        .core(core)
        .web_base("http://localhost")
        .public_url("http://localhost".to_owned())
        .mcp_path("/mcp".to_owned())
        .server_name("test".to_owned())
        .server_version("0".to_owned())
        .authorization_server("http://localhost".to_owned())
        .build()
}

fn test_interfaces(database: DatabaseConnection, mut gates: Gates) -> LibraryInterfaces {
    let caller = gates.caller.take().unwrap_or_else(|| Arc::new(NoIdentity));
    let caller_policy = gates
        .caller_policy
        .take()
        .unwrap_or_else(|| Arc::new(AllowAll));
    let entitlements = gates
        .entitlements
        .take()
        .unwrap_or_else(|| Arc::new(AllowAll));
    let clock = gates
        .clock
        .take()
        .unwrap_or_else(|| Arc::new(lorebay_types::SystemClock));
    let erasure = gates.personal_context_erasure.take();
    let rate_limits = gates.rate_limits.take();
    let hash_key = gates.hash_key.take();
    let events = gates.events.take();
    let person_time_zones = gates.person_time_zones.take();
    let database: Arc<dyn DatabaseTransactions> = Arc::new(Transactions {
        database,
        gates,
        commits: AtomicUsize::new(0),
    });
    macro_rules! interfaces {
        ($($method:ident($arg:expr)),*) => {
            LibraryInterfaces::builder()
                .clock(clock)
                .caller(caller)
                .caller_policy(caller_policy)
                .database(database)
                .entitlements(entitlements)
                $(.$method($arg))*
                .build()
        };
    }
    let mut interfaces = match (erasure, rate_limits) {
        (Some(erasure), Some(rate_limits)) => {
            interfaces!(personal_context_erasure(erasure), rate_limits(rate_limits))
        }
        (Some(erasure), None) => interfaces!(personal_context_erasure(erasure)),
        (None, Some(rate_limits)) => interfaces!(rate_limits(rate_limits)),
        (None, None) => interfaces!(),
    };
    interfaces.hash_key = hash_key;
    interfaces.person_time_zones = person_time_zones;
    if let Some(events) = events {
        interfaces.events = events;
    }
    interfaces
}

struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut list: Vec<_> = [
            lorebay_core::migrations(),
            lorebay_storage::migrations(),
            lorebay_jobs::migrations(),
            lorebay_http::migrations(),
        ]
        .into_iter()
        .flatten()
        .collect();
        list.sort_by(|left, right| left.name().cmp(right.name()));
        list
    }
}

pub fn assert_record_refs(records: &Records, tenant: &str, kind: &str) {
    let committed = records.lock().unwrap();
    let record = &committed[0][0];
    assert_eq!(record.scope, WriteScope::Tenant(tenant.to_owned()));
    assert_eq!(record.refs[0].record.as_ref().unwrap().kind, kind);
    assert!(record.refs[0].space_id.is_some());
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no SQLite busy_timeout pragma builder"
)]
pub async fn sqlite_no_wait(connection: &DatabaseConnection) -> Result<()> {
    connection
        .execute_unprepared("PRAGMA busy_timeout = 0")
        .await?;
    Ok(())
}

pub async fn with_blob_stores(run: impl AsyncFn(&StoreFixture)) {
    for backend in ["sqlite", "postgres"] {
        if env::var("LOREBAY_TEST_DATABASE").is_ok_and(|selected| selected != backend) {
            continue;
        }
        for kind in ["local", "s3"] {
            if env::var("LOREBAY_TEST_BLOB_STORE").is_ok_and(|selected| selected != kind) {
                continue;
            }
            with_blob_store(backend, kind, &run).await;
        }
    }
}

pub async fn with_local_blob_stores(run: impl AsyncFn(&StoreFixture)) {
    for backend in ["sqlite", "postgres"] {
        if env::var("LOREBAY_TEST_DATABASE").is_ok_and(|selected| selected != backend) {
            continue;
        }
        with_blob_store(backend, "local", &run).await;
    }
}

async fn with_blob_store(backend: &str, kind: &str, run: &impl AsyncFn(&StoreFixture)) {
    let _slot = DATABASE_SLOTS.acquire().await.unwrap();
    let postgres = if backend == "postgres" {
        Some(migrated_postgres().await)
    } else {
        None
    };
    let sqlite = if backend == "sqlite" {
        Some(migrated_sqlite().await)
    } else {
        None
    };
    let url = postgres.as_ref().map_or_else(
        || {
            format!(
                "sqlite://{}?mode=rwc",
                sqlite.as_ref().unwrap().path().display()
            )
        },
        |db| db.url(),
    );
    let connection = connect(
        &url,
        if backend == "sqlite" {
            1
        } else {
            POSTGRES_CONNECTIONS.try_into().unwrap()
        },
    )
    .await
    .unwrap();
    let fixture = fixture(connection.clone(), &url).await;
    initialize_tenant(&fixture).await;
    let runtime = RuntimeDatabase::connect(&DatabaseOptions::from_url(url.into()).unwrap())
        .await
        .unwrap();
    let (streams, _directory, _service) = blob_streams(&runtime, kind).await;
    let blobs = streams.blobs.clone();
    let store = StoreFixture {
        fixture,
        runtime,
        blobs,
        streams,
    };
    let result = AssertUnwindSafe(run(&store)).catch_unwind().await;
    store.runtime.connection().clone().close().await.unwrap();
    connection.close().await.unwrap();
    if let Some(postgres) = postgres {
        postgres.remove().await.unwrap();
    }
    if let Err(cause) = result {
        resume_unwind(cause);
    }
}

pub(super) async fn add_test_comment(fixture: &Fixture, to: CommentTarget<'_>) -> Comment {
    let ids = prepare_comment_call(
        &fixture.state,
        &fixture.person,
        CommentCall {
            target: to,
            operation: WriteOperation::AddComment,
            number: None,
        },
    )
    .await
    .unwrap();
    fixture
        .state
        .run_write(async |write| {
            add_comment(
                write,
                &fixture.person,
                to,
                NewComment::builder()
                    .body("Review the final reconciliation.")
                    .build(),
                &ids,
            )
            .await
        })
        .await
        .unwrap()
        .comment
}

pub(super) async fn test_comment_count(fixture: &Fixture, to: CommentTarget<'_>) -> u64 {
    list_comments(&fixture.state, &fixture.person, to, page())
        .await
        .unwrap()
        .count
}

pub async fn change_space_member_role(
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

pub async fn remove_space_member_confirmed(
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

pub async fn leave_space_confirmed(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    recipients: &LeaveRecipients,
) -> Result<(), SpaceMemberError> {
    let confirmation = match leave_space(
        state,
        caller,
        space,
        recipients,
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
    leave_space(state, caller, space, recipients, confirmation).await
}

pub async fn archive_space_confirmed(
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

pub async fn confirm_delete_file_version(
    state: &LibraryState,
    caller: &Caller,
    at: FileAt<'_>,
    mut input: lorebay_core::FileVersionDeletion,
) -> Result<(), AgentFileError> {
    input.confirm = RemovalConfirmation::Preview;
    match state
        .run_write(async |write| {
            lorebay_core::delete_file_version(write, caller, at.clone(), input.clone()).await
        })
        .await
    {
        Ok(()) => Ok(()),
        Err(AgentFileError::DeleteConfirm(preview)) => {
            input.confirm = RemovalConfirmation::Confirmed(preview.confirmation);
            state
                .run_write(async |write| {
                    lorebay_core::delete_file_version(write, caller, at, input).await
                })
                .await
        }
        Err(error) => Err(error),
    }
}

pub async fn confirm_erase_knowledge(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    mut input: lorebay_core::EraseKnowledgeInput,
) -> Result<lorebay_core::EraseKnowledgeResult, lorebay_core::KnowledgeError> {
    input.confirm = RemovalConfirmation::Preview;
    match state
        .run_write(async |write| {
            lorebay_core::erase_knowledge(write, caller, space, input.clone()).await
        })
        .await
    {
        Ok(result) => Ok(result),
        Err(lorebay_core::KnowledgeError::EraseConfirm(preview)) => {
            input.confirm = RemovalConfirmation::Confirmed(preview.confirmation);
            state
                .run_write(async |write| {
                    lorebay_core::erase_knowledge(write, caller, space, input).await
                })
                .await
        }
        Err(error) => Err(error),
    }
}

pub async fn confirm_drop_goal(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    goal: &str,
    mut input: lorebay_core::GoalDrop,
) -> Result<lorebay_core::GoalWrite, lorebay_core::GoalError> {
    input.confirm = RemovalConfirmation::Preview;
    match state
        .run_write(async |write| {
            lorebay_core::drop_goal(write, caller, space, goal, input.clone()).await
        })
        .await
    {
        Ok(result) => Ok(result),
        Err(lorebay_core::GoalError::DropPreview { confirmation, .. }) => {
            input.confirm = RemovalConfirmation::Confirmed(confirmation);
            state
                .run_write(async |write| {
                    lorebay_core::drop_goal(write, caller, space, goal, input).await
                })
                .await
        }
        Err(error) => Err(error),
    }
}

pub async fn confirm_change_space_role_cap(
    state: &LibraryState,
    (tenant, kind, person): (&str, TenantKind, &str),
    target_caller: Option<&Caller>,
    input: lorebay_core::SpaceRoleCapInput,
) -> Result<lorebay_core::SpaceRoleCapResult, lorebay_core::SpaceRoleCapError> {
    match state
        .run_write(async |write| {
            lorebay_core::change_space_role_cap(
                write,
                tenant,
                kind,
                person,
                target_caller,
                input.clone(),
                RemovalConfirmation::Preview,
            )
            .await
        })
        .await
    {
        Ok(result) => Ok(result),
        Err(lorebay_core::SpaceRoleCapError::Preview(preview)) => {
            state
                .run_write(async |write| {
                    lorebay_core::change_space_role_cap(
                        write,
                        tenant,
                        kind,
                        person,
                        target_caller,
                        input,
                        RemovalConfirmation::Confirmed(preview.confirmation),
                    )
                    .await
                })
                .await
        }
        Err(error) => Err(error),
    }
}

pub async fn delete_file_version(
    state: &LibraryState,
    caller: &Caller,
    target: TaskTarget<'_>,
    key: &str,
) -> Result<(), AgentFileError> {
    confirm_delete_file_version(
        state,
        caller,
        lorebay_core::FileAt {
            space: target.path_space.unwrap_or(SPACE),
            file: key,
        },
        lorebay_core::FileVersionDeletion {
            version: 1,
            reason: "No longer needed".into(),
            confirm: RemovalConfirmation::Preview,
        },
    )
    .await
}

pub async fn preview_delete(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
    version: i64,
) -> lorebay_core::FileVersionDeletePreview {
    let refused = state
        .run_write(async |write| {
            lorebay_core::delete_file_version(
                write,
                caller,
                lorebay_core::FileAt {
                    space: SPACE,
                    file: key,
                },
                lorebay_core::FileVersionDeletion {
                    version,
                    reason: String::new(),
                    confirm: RemovalConfirmation::Preview,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    let AgentFileError::DeleteConfirm(preview) = refused else {
        panic!("unexpected deletion refusal: {refused}")
    };
    *preview
}

pub async fn file_short_link(state: &LibraryState, caller: &Caller, key: &str) -> String {
    let at = lorebay_core::FileAt {
        space: SPACE,
        file: key,
    };
    let detail = lorebay_core::read_space_file_detail(state, caller, at, None)
        .await
        .unwrap();
    let FileDetailBody::Live(detail) = detail else {
        panic!("live evidence")
    };
    detail.file.file.short_link.unwrap()
}
