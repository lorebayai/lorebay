use std::array;
use std::collections::{BTreeMap, BTreeSet};
use std::future::ready;
use std::net::SocketAddr;
use std::path::Path;
use std::str::from_utf8;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Extensions, HeaderMap, Method, Request, StatusCode};
use axum::response::Response;
use axum::routing::get;
use chrono::{TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountStore, AuthState, Identity, OrgTenant, TokenVerifier, UsersFileAccounts,
    WEB_API_SURFACE, begin_org_write, caller_resolver, delete_account, delete_org_tenant,
    token_verifier,
};
use lorebay_core::{
    Allowance, CallContext, CallOperation, Caller, CallerPolicy, NewSpace, OperationWriteRecord,
    PersonDetails, RecordRef, Refs, Refusal, RefusalKind, SpaceRole, TenantDetails, TenantError,
    TenantKind, TenantSlug, WriteOperation, WriteScope, add_person, change_tenant,
    create_space_as_owner, delete_tenant, people_in_tenant, read_role, resolve_space,
};
use lorebay_database::{Database, DatabaseOptions, is_database_timeout};
use lorebay_http::{ClientIp, ListenerKind, ProblemSettings, RateLimitStore, apply_problems};
use lorebay_jobs::{LeaseBackend, ProcessRole};
use lorebay_problem::ExitCodes;
use lorebay_server::{HostRoute, Listener, ServerCommand};
use lorebay_storage::{ErasureRegistry, KeyProvider, purge_functions};
use lorebay_types::{Parts, Surface};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, Func, LockBehavior, LockType, Query};
use sea_orm::{
    AccessMode, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr,
    FromQueryResult, IsolationLevel, RuntimeErr, SqliteTransactionMode, TransactionOptions,
    TransactionTrait,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Builder;
use tokio::sync::oneshot;
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::{sleep, timeout};
use tower::ServiceExt;
use tracing::instrument::WithSubscriber;
use tracing::span::{Attributes, Id};
use tracing::subscriber::NoSubscriber;
use tracing::{Dispatch, Subscriber};
use tracing_subscriber::layer::{Context as LayerContext, SubscriberExt};
use tracing_subscriber::{Layer, registry::LookupSpan};
use url::{Position, Url, form_urlencoded};
use uuid::Uuid;

use crate::STARTUP_TIMEOUT;
use crate::helpers::{
    Commit, Fixture, RecordingAccountMap, Records, TestUsersFileAccountMap, WriteBoundary,
    assert_sqlite_busy, host_job, observed_library, public_listener, recording_library,
    recording_library_with_policy, rollback_library, set_sqlite_busy_timeout, sign_in_with,
    start_then_stop, users_file_builder, wait_for_database_lock_waiters,
    wait_for_person_tenant_lock, write_users_file,
};

use crate::helpers::{cli_credentials, network_cli_credentials};
use crate::sign_in_cleanup::{age_rotated_at, approve_code, sign_in_session};

const COMMIT_REFUSED: &str = "commit refused by host adapter";
pub(super) const AGENTS: &str = "/namespaces/team/agents";
pub(super) const PASSWORD: &str = "test-password";
pub(super) const PEOPLE: &str = "/namespaces/team/people";
const SNAPSHOT: &[&str] = &["alice", "bob", "carol"];
const WITHOUT_ALICE: &[&str] = &["bob", "carol"];

#[tokio::test]
async fn person_bearer_resolves_bound_tenant_when_org_handle_is_unset() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |mut auth, source_parts| {
        let org = auth.org_tenant.get().context("missing org")?.to_owned();
        let token = log_in(&auth).await?;
        let mut parts = Parts::default();
        let users: Arc<dyn AccountStore> = load_users_file(
            &fixture.directory.path().join("users.json"),
            fixture.config.org.slug_or_default(),
        )
        .await?;
        parts.insert(users);
        parts.insert(
            source_parts
                .get::<Arc<dyn RateLimitStore>>()
                .context("missing RateLimitStore")?,
        );
        parts.insert(
            source_parts
                .get::<Arc<dyn KeyProvider>>()
                .context("missing KeyProvider")?,
        );
        parts.insert(auth.database.clone());
        parts.insert(auth.database.connection().clone());
        parts.insert(auth.clock.clone());
        parts.insert(auth.agent_timers.clone());
        parts.insert(auth.bases.clone());
        let org_tenant = OrgTenant::default();
        auth.identity = Arc::new(
            Identity::new(
                &auth.config,
                auth.bases.api.as_str(),
                &parts,
                org_tenant.clone(),
            )
            .await?,
        );
        auth.org_tenant = org_tenant;
        auth.token_verifier = verifier_for(&auth)?;
        parts.insert(auth.identity.clone());
        parts.insert(auth.token_verifier.clone());
        let resolver = caller_resolver(&parts, WEB_API_SURFACE)?;
        let response = request(&auth, Method::GET, PEOPLE, Some(&token)).await?;
        assert_eq!(response.status(), StatusCode::OK);
        let mut headers = HeaderMap::new();
        headers.insert("authorization", format!("Bearer {token}").parse()?);
        let caller = resolver
            .resolve(&headers, &Extensions::default())
            .await?
            .context("missing caller without org handle")?;
        assert_eq!(caller.tenant_id, org);
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

async fn load_users_file(path: &Path, org_slug: &str) -> Result<Arc<UsersFileAccounts>> {
    Ok(Arc::new(
        UsersFileAccounts::load(path, org_slug, Arc::new(TestUsersFileAccountMap)).await?,
    ))
}

async fn load_snapshot(fixture: &Fixture, usernames: &[&str]) -> Result<Arc<UsersFileAccounts>> {
    let path = write_users_file(fixture.directory.path(), "sync-users.json", usernames);
    load_users_file(&path, fixture.config.org.slug_or_default()).await
}

async fn apply_users(
    auth: &AuthState,
    fixture: &Fixture,
    usernames: &[&str],
    tenant_id: &str,
) -> Result<Arc<UsersFileAccounts>> {
    let users = load_snapshot(fixture, usernames).await?;
    users.apply(auth, tenant_id).await?;
    Ok(users)
}

async fn with_account_store(
    auth: &AuthState,
    source_parts: &Parts,
    store: Arc<dyn AccountStore>,
) -> Result<AuthState> {
    let mut parts = Parts::default();
    parts.insert(store);
    parts.insert(
        source_parts
            .get::<Arc<dyn RateLimitStore>>()
            .context("missing RateLimitStore")?,
    );
    parts.insert(
        source_parts
            .get::<Arc<dyn KeyProvider>>()
            .context("missing KeyProvider")?,
    );
    parts.insert(auth.database.clone());
    parts.insert(auth.clock.clone());
    parts.insert(auth.agent_timers.clone());
    let mut rebuilt = auth.clone();
    rebuilt.identity = Arc::new(
        Identity::new(
            &auth.config,
            auth.bases.api.as_str(),
            &parts,
            auth.org_tenant.clone(),
        )
        .await?,
    );
    Ok(rebuilt)
}

pub(super) async fn with_auth(
    fixture: &Fixture,
    run: impl AsyncFnOnce(AuthState, Parts) -> Result<()>,
) -> Result<()> {
    with_mounted(fixture, async |mounted| {
        run(mounted.auth, mounted.parts).await
    })
    .await
}

pub(super) struct Mounted {
    pub(super) auth: AuthState,
    public: SocketAddr,
    internal: SocketAddr,
    parts: Parts,
    pub(super) accounts: BTreeMap<String, Uuid>,
    pub(super) map: RecordingAccountMap,
}

async fn with_mounted(
    fixture: &Fixture,
    run: impl AsyncFnOnce(Mounted) -> Result<()>,
) -> Result<()> {
    with_mounted_with(fixture, ProcessRole::Work, Vec::new(), run).await
}

async fn with_mounted_with(
    fixture: &Fixture,
    role: ProcessRole,
    routes: Vec<HostRoute>,
    run: impl AsyncFnOnce(Mounted) -> Result<()>,
) -> Result<()> {
    with_mounted_users(fixture, &["alice"], role, routes, run).await
}

pub(super) async fn with_mounted_users(
    fixture: &Fixture,
    usernames: &[&str],
    role: ProcessRole,
    routes: Vec<HostRoute>,
    run: impl AsyncFnOnce(Mounted) -> Result<()>,
) -> Result<()> {
    let path = write_users_file(fixture.directory.path(), "users.json", usernames);
    let mut config = fixture.config.clone();
    config.users_file = Some(path);
    config.listen_address = "127.0.0.1:0".parse()?;
    config.internal_listen_address = Some("127.0.0.1:0".parse()?);
    config.render_listen_address = Some("127.0.0.1:0".parse()?);
    if role == ProcessRole::Serve {
        config.roles = vec![ProcessRole::Serve];
        config.jobs.leases = LeaseBackend::Postgres;
        config.live.bus = lorebay_live::LiveBusBackend::Postgres;
    }
    let map = RecordingAccountMap::builder().build();
    let (send_auth, receive_auth) = oneshot::channel();
    let builder = users_file_builder(config)
        .users_file_accounts(Arc::new(map.clone()))
        .routes(routes)
        .jobs(vec![host_job("host.auth", role, 4, move |context| {
            let parts = context.parts();
            let caller_parts = mounted_caller_parts(parts)?;
            send_auth
                .send((lorebay_auth::state(parts)?, caller_parts))
                .map_err(|_| anyhow::anyhow!("auth receiver closed"))?;
            Ok(())
        })]);
    let (dispatch, listening) = public_listener();
    let serving = tokio::spawn(
        builder
            .command(ServerCommand::Serve)
            .run()
            .with_subscriber(dispatch),
    );
    let result = async {
        let (auth, parts) = timeout(STARTUP_TIMEOUT, receive_auth).await??;
        let (public, internal, _) = timeout(STARTUP_TIMEOUT, listening).await??;
        let public = public.context("Public listener missing")?;
        run(Mounted {
            auth,
            public,
            internal,
            parts,
            accounts: map.accounts(),
            map,
        })
        .await
    }
    .await;
    serving.abort();
    match serving.await {
        Ok(result) => result?,
        Err(error) if error.is_cancelled() => {}
        Err(error) => return Err(error.into()),
    }
    result
}

fn mounted_caller_parts(parts: &Parts) -> Result<Parts> {
    let mut caller_parts = Parts::default();
    caller_parts.insert(
        parts
            .get::<Arc<dyn RateLimitStore>>()
            .context("missing RateLimitStore")?,
    );
    caller_parts.insert(
        parts
            .get::<Arc<dyn KeyProvider>>()
            .context("missing KeyProvider")?,
    );
    Ok(caller_parts)
}

pub(super) async fn log_in(auth: &AuthState) -> Result<String> {
    log_in_as(auth, "alice").await
}

async fn log_in_as(auth: &AuthState, username: &str) -> Result<String> {
    sign_in_with(auth, username).await
}

async fn request(
    auth: &AuthState,
    method: Method,
    path: &str,
    token: Option<&str>,
) -> Result<Response> {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .extension(ListenerKind::Internal)
        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
        .extension(ClientIp([127, 0, 0, 1].into()))
        .header("content-type", "application/json");
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let request = request.body(Body::empty())?;
    Ok(lorebay_auth::routes()
        .with_state(auth.clone())
        .oneshot(request)
        .await?)
}

#[tokio::test]
async fn overlapping_syncs_keep_one_person_id_per_username() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |auth, source_parts| {
        let options = DatabaseOptions::from_url(
            fixture
                .config
                .database_url
                .clone()
                .context("missing database URL")?,
        )?;
        let observer = options.connect_for_migrations().await?;
        let tenant_id = auth.org_tenant.get().context("missing org")?.to_owned();
        let records = Records::default();
        let actors = overlap_sync_actors(&fixture, &auth, &options, &records, &observer).await?;
        let databases = actors.each_ref().map(|actor| actor.database.clone());
        let path = write_users_file(fixture.directory.path(), "sync-users.json", SNAPSHOT);
        let slug = fixture.config.org.slug_or_default();
        let actor_stores = [
            load_users_file(&path, slug).await?,
            load_users_file(&path, slug).await?,
        ];
        let boundary = WriteBoundary::default();
        let alice = assert_account_rows(&auth, "alice").await?[3];
        let transaction = begin_org_write(&auth.database).await?;
        auth.library
            .run_write_in_transaction(&transaction, async |write| {
                lorebay_core::change_person(
                    write,
                    &tenant_id,
                    &alice.to_string(),
                    PersonDetails::new("alice".into(), "Held Alice".into())?,
                )
                .await
            })
            .await?;
        let syncing = spawn_overlap_syncs(&actors, &actor_stores, &tenant_id, &boundary);
        if observer.get_database_backend() == DbBackend::Postgres {
            wait_for_database_lock_waiters(&observer, 2, |_| true).await?;
        } else {
            boundary.wait(2).await?;
        }
        assert!(syncing.iter().all(|task| !task.is_finished()));
        auth.database.commit_write(transaction).await?;
        for task in syncing {
            task.await??;
        }
        let ids = assert_synced_people(&auth, &alice.to_string()).await?;
        assert_overlap_records(&records, &tenant_id, ids);
        assert_carol_sign_ins(&actors, &source_parts, actor_stores).await?;
        for database in databases {
            database.connection().clone().close().await?;
        }
        observer.close().await?;
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

async fn assert_carol_sign_ins(
    actors: &[AuthState; 2],
    source_parts: &Parts,
    stores: [Arc<UsersFileAccounts>; 2],
) -> Result<()> {
    for (actor, store) in actors.iter().zip(stores) {
        let signed_in = with_account_store(actor, source_parts, store).await?;
        log_in_as(&signed_in, "carol").await?;
    }
    Ok(())
}

fn spawn_overlap_syncs(
    actors: &[AuthState; 2],
    stores: &[Arc<UsersFileAccounts>; 2],
    tenant_id: &str,
    boundary: &WriteBoundary,
) -> [JoinHandle<Result<()>>; 2] {
    array::from_fn(|index| {
        let actor = actors[index].clone();
        let users = stores[index].clone();
        let tenant_id = tenant_id.to_owned();
        tokio::spawn(
            async move { users.apply(&actor, &tenant_id).await }
                .with_subscriber(boundary.dispatch()),
        )
    })
}

#[tokio::test]
async fn account_writes_lock_account_then_tenant_then_link() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |mut auth, _| {
        let tenant = auth.org_tenant.get().context("missing org")?.to_owned();
        apply_users(&auth, &fixture, SNAPSHOT, &tenant).await?;
        let [account, namespace, personal] = personal_account_ids(&auth, "alice").await?;
        let original =
            lorebay_core::active_person_by_username(auth.database.connection(), &tenant, "alice")
                .await?
                .unwrap();
        let records = Records::default();
        auth.library = recording_library(&fixture, &auth.database, records.clone()).await?;
        let connections = [
            credential_observer(&fixture).await?,
            credential_observer(&fixture).await?,
            credential_observer(&fixture).await?,
        ];
        for operation in [WriteOperation::RemovePerson, WriteOperation::AddPerson] {
            let removing = operation == WriteOperation::RemovePerson;
            let usernames = if removing { WITHOUT_ALICE } else { SNAPSHOT };
            let users = load_snapshot(&fixture, usernames).await?;
            sync_member_under_locks(
                (&auth, users),
                &connections,
                account,
                Uuid::parse_str(&original.id)?,
                operation,
            )
            .await?;
            let person =
                lorebay_core::person_by_id(auth.database.connection(), &tenant, &original.id)
                    .await?
                    .unwrap();
            assert_member_sync_result(removing, &person, &original);
            assert_eq!(person.name, original.name);
            assert_eq!(
                assert_account_rows(&auth, "alice").await?,
                [account, namespace, personal, Uuid::parse_str(&original.id)?]
            );
            let committed = records.lock().unwrap().clone();
            assert_eq!(committed.len(), if removing { 1 } else { 2 });
            assert_batch(
                committed.last().unwrap(),
                &[person_record(
                    operation,
                    &tenant,
                    Uuid::parse_str(&original.id)?,
                )],
            );
        }
        for connection in connections {
            connection.close().await?;
        }
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

async fn sync_member_under_locks(
    (auth, users): (&AuthState, Arc<UsersFileAccounts>),
    [accounts, links, observer]: &[DatabaseConnection; 3],
    account: Uuid,
    person: Uuid,
    operation: WriteOperation,
) -> Result<()> {
    let tenant = Uuid::parse_str(auth.org_tenant.get().unwrap())?;
    let postgres = observer.get_database_backend() == DbBackend::Postgres;
    let held_account = hold_row(accounts, "account", ("id", account), LockType::Update).await?;
    let link_holder = if postgres && operation == WriteOperation::RemovePerson {
        Some(
            hold_row(
                links,
                "account_person",
                ("person_id", person),
                LockType::KeyShare,
            )
            .await?,
        )
    } else {
        None
    };
    let actor = auth.clone();
    let boundary = WriteBoundary::default();
    let running = tokio::spawn(
        async move { users.apply(&actor, &tenant.to_string()).await }
            .with_subscriber(boundary.dispatch()),
    );
    if postgres {
        let mode = if operation == WriteOperation::AddPerson {
            "FOR SHARE"
        } else {
            "FOR KEY SHARE"
        };
        assert_account_before_tenant(observer, tenant, mode).await?;
    } else {
        boundary.wait(1).await?;
    }
    assert!(!running.is_finished());
    held_account.rollback().await?;
    if let Some(link_holder) = link_holder {
        wait_for_database_lock_waiters(observer, 1, |waiting| {
            waiting[0].contains("\"account_person\"") && waiting[0].contains("FOR UPDATE")
        })
        .await?;
        assert_tenant_held(observer, tenant, LockType::NoKeyUpdate).await?;
        link_holder.rollback().await?;
    }
    running.await??;
    Ok(())
}

async fn assert_account_before_tenant(
    observer: &DatabaseConnection,
    tenant: Uuid,
    mode: &str,
) -> Result<()> {
    wait_for_database_lock_waiters(observer, 1, |waiting| {
        waiting[0].contains("\"account\"")
            && !waiting[0].contains("account_person")
            && waiting[0].contains(mode)
    })
    .await
    .context("account lock waiter missing")?;
    hold_row(observer, "space_tenant", ("id", tenant), LockType::Update)
        .await?
        .rollback()
        .await?;
    Ok(())
}

async fn assert_tenant_held(
    observer: &DatabaseConnection,
    tenant: Uuid,
    mode: LockType,
) -> Result<()> {
    let transaction = observer.begin().await?;
    let result = transaction
        .query_all(
            Query::select()
                .column(Asterisk)
                .from(Alias::new("space_tenant"))
                .and_where(Expr::col(Alias::new("id")).eq(tenant))
                .lock_with_behavior(mode, LockBehavior::Nowait),
        )
        .await;
    transaction.rollback().await?;
    let error = result.expect_err("tenant lock unexpectedly available");
    if matches!(&error, DbErr::Query(RuntimeErr::SqlxError(driver)) if driver.as_database_error().and_then(|error| error.code()).as_deref() == Some("55P03"))
    {
        return Ok(());
    }
    Err(error.into())
}

pub(super) async fn hold_row(
    observer: &DatabaseConnection,
    table: &str,
    (column, id): (&str, Uuid),
    lock: LockType,
) -> Result<sea_orm::DatabaseTransaction> {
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

async fn assert_synced_people(auth: &AuthState, alice_id: &str) -> Result<[[Uuid; 4]; 2]> {
    let tenant_id = auth.org_tenant.get().unwrap();
    let bob = assert_account_rows(auth, "bob").await?;
    let carol = assert_account_rows(auth, "carol").await?;
    let transaction = auth.database.connection().begin().await?;
    let people = people_in_tenant(&transaction, tenant_id).await?;
    assert_eq!(people.len(), 3);
    for username in ["alice", "bob", "carol"] {
        let matching: Vec<_> = people
            .iter()
            .filter(|person| person.username == username)
            .collect();
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].removed_at, None);
        if username == "alice" {
            assert_eq!(matching[0].id, alice_id);
            assert_eq!(matching[0].name, "Held Alice");
        }
    }
    transaction.commit().await?;
    Ok([bob, carol])
}

async fn overlap_sync_actors(
    fixture: &Fixture,
    original: &AuthState,
    options: &DatabaseOptions,
    records: &Records,
    observer: &DatabaseConnection,
) -> Result<[AuthState; 2]> {
    let actors = [
        sync_actor(fixture, original, options, records).await?,
        sync_actor(fixture, original, options, records).await?,
    ];
    if observer.get_database_backend() == DbBackend::Sqlite {
        for actor in &actors {
            set_sqlite_busy_timeout(actor.database.connection(), 5_000).await?;
        }
    }
    Ok(actors)
}

async fn sync_actor(
    fixture: &Fixture,
    original: &AuthState,
    options: &DatabaseOptions,
    records: &Records,
) -> Result<AuthState> {
    let mut actor = original.clone();
    actor.database = Database::connect(options).await?;
    actor.library = recording_library(fixture, &actor.database, records.clone()).await?;
    Ok(actor)
}

#[tokio::test]
async fn org_lock_timeout_keeps_acquire_error_when_rollback_fails() {
    let fixture = Fixture::new().await;
    if fixture.postgres.is_none() {
        fixture.close().await;
        return;
    }
    with_auth(&fixture, async |auth, _| {
        let holder = begin_org_write(&auth.database).await?;
        // The fixture gate is unbounded; the tested waiter keeps its normal one-second deadline.
        holder
            .execute(
                &Query::select()
                    .expr(Func::cust(Alias::new("set_config")).args([
                        "transaction_timeout".into(),
                        "0".into(),
                        true.into(),
                    ]))
                    .to_owned(),
            )
            .await?;
        let boundary = WriteBoundary::default();
        let error = begin_org_write(&auth.database)
            .with_subscriber(boundary.dispatch())
            .await
            .unwrap_err();
        assert!(is_database_timeout(&error), "{error:#}");
        assert!(boundary.rollback_reported());
        holder.rollback().await?;
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

#[tokio::test]
async fn sync_people_forwards_add_remove_and_restore_records_with_original_effects() {
    use crate::helpers::{Records, recording_library, rollback_library};
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |mut auth, source_parts| {
        let token = log_in(&auth).await?;
        let tenant = auth.org_tenant.get().context("missing org")?.to_owned();
        let transaction = auth.database.connection().begin().await?;
        let alice = people_in_tenant(&transaction, &tenant).await?.remove(0);
        transaction.commit().await?;
        assert_resolved_people(&fixture, (&auth, &source_parts), &token, &alice.id, None).await?;
        let caller = Caller {
            sign_in_device: None,
            account_id: None,
            person_id: alice.id.clone(),
            person_sign_in_id: None,
            tenant_id: tenant.clone(),
            agent: None,
            agent_sign_in_id: None,
            agent_session_key: None,
            channel: None,
            tenant_kind: TenantKind::Org,
            org_role: Some(lorebay_core::OrgRole::Member),
        };
        let space =
            create_space_as_owner(&auth.library, &caller, NewSpace::new("Team".into(), None)?)
                .await?;
        let records = Records::default();
        auth.library = recording_library(&fixture, &auth.database, records.clone()).await?;
        assert_steady_snapshot_sync(&auth, &fixture, &tenant, &records).await?;
        assert_sync_keeps_account_member(&auth, &fixture, &caller, &space.slug, &records).await?;
        assert_eq!(records.lock().unwrap().len(), 6);
        let library = auth.library.clone();
        auth.library = rollback_library(&fixture, &auth.database, records.clone()).await?;
        let error = apply_users(&auth, &fixture, WITHOUT_ALICE, &tenant)
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("commit refused by host adapter"));
        assert!(format!("{error:#}").contains("could not remove username alice from the org"));
        assert_eq!(records.lock().unwrap().len(), 6);
        assert_sync_active(&auth, &caller, &space.slug, &token).await?;
        auth.library = library;
        remove_and_restore(
            (&auth, &fixture),
            &caller,
            (&space.slug, &token),
            alice.created_at,
        )
        .await?;
        let bob = assert_account_rows(&auth, "bob").await?;
        let carol = assert_account_rows(&auth, "carol").await?;
        assert_sync_records(&records, &tenant, &alice.id, [bob, carol]);
        assert_personal_alias_refused(&auth, &fixture, bob[1]).await?;
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

async fn assert_resolved_people(
    fixture: &Fixture,
    (auth, source_parts): (&AuthState, &Parts),
    token: &str,
    alice: &str,
    agent_name: Option<&str>,
) -> Result<()> {
    let [account, _namespace, personal] = personal_account_ids(auth, "alice").await?;
    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {token}").parse()?);
    let parts = caller_parts(fixture, (auth, source_parts), auth.org_tenant.clone()).await?;
    let resolved = caller_resolver(&parts, WEB_API_SURFACE)?
        .resolve(&headers, &Extensions::default())
        .await?
        .context("missing caller")?;
    assert_eq!(resolved.person_id, alice);
    assert_ne!(resolved.person_id, account.to_string());
    assert_eq!(resolved.tenant_id, auth.org_tenant.get().unwrap());
    assert_eq!(
        resolved.agent.as_ref().map(|agent| agent.name.as_str()),
        agent_name
    );
    assert_eq!(resolved.tenant_kind, TenantKind::Org);
    assert_ne!(personal.to_string(), alice);
    Ok(())
}

fn assert_sync_records(records: &Records, tenant: &str, alice: &str, people: [[Uuid; 4]; 2]) {
    let committed = records.lock().unwrap().clone();
    assert_eq!(committed.len(), 9);
    assert_provisions(&committed[..4], tenant, people);
    for (batch, operation) in committed[4..].iter().zip([
        WriteOperation::ChangePerson,
        WriteOperation::ChangePerson,
        WriteOperation::ChangePerson,
        WriteOperation::RemovePerson,
        WriteOperation::AddPerson,
    ]) {
        assert_batch(
            batch,
            &[person_record(
                operation,
                tenant,
                Uuid::parse_str(alice).unwrap(),
            )],
        );
    }
}

fn assert_provisions(
    committed: &[Vec<OperationWriteRecord>],
    tenant: &str,
    people: [[Uuid; 4]; 2],
) {
    assert_eq!(committed.len(), 4);
    for (pair, [account, namespace, personal, org]) in
        committed[..4].as_chunks::<2>().0.iter().zip(people)
    {
        assert_batch(&pair[0], &personal_records([account, namespace, personal]));
        assert_batch(
            &pair[1],
            &[person_record(WriteOperation::AddPerson, tenant, org)],
        );
    }
}

fn personal_records([account, tenant, person]: [Uuid; 3]) -> [OperationWriteRecord; 3] {
    [
        expected_record(
            WriteOperation::CreateAccount,
            WriteScope::Account(account.to_string()),
            "account",
            account,
        ),
        expected_record(
            WriteOperation::CreateTenant,
            WriteScope::Tenant(tenant.to_string()),
            "tenant",
            tenant,
        ),
        person_record(WriteOperation::AddPerson, &tenant.to_string(), person),
    ]
}

fn person_record(operation: WriteOperation, tenant: &str, person: Uuid) -> OperationWriteRecord {
    expected_record(
        operation,
        WriteScope::Tenant(tenant.to_owned()),
        "person",
        person,
    )
}

fn expected_record(
    operation: WriteOperation,
    scope: WriteScope,
    kind: &str,
    id: Uuid,
) -> OperationWriteRecord {
    let object = RecordRef::builder().kind(kind).id(id).build();
    let refs = vec![Refs::builder().record(Some(object)).build()];
    OperationWriteRecord::builder()
        .operation(operation)
        .scope(scope)
        .caller(None)
        .space_id(None)
        .refs(refs)
        .build()
}

fn same_batch(actual: &[OperationWriteRecord], expected: &[OperationWriteRecord]) -> bool {
    actual.len() == expected.len()
        && actual.iter().zip(expected).all(|(actual, expected)| {
            actual.operation == expected.operation
                && actual.caller.is_none()
                && expected.caller.is_none()
                && actual.scope == expected.scope
                && actual.space_id == expected.space_id
                && actual.refs == expected.refs
        })
}

fn assert_batch(actual: &[OperationWriteRecord], expected: &[OperationWriteRecord]) {
    assert!(
        same_batch(actual, expected),
        "actual: {actual:#?}\nexpected: {expected:#?}"
    );
}

fn assert_overlap_records(records: &Records, tenant: &str, [bob, carol]: [[Uuid; 4]; 2]) {
    let committed = records.lock().unwrap().clone();
    assert_eq!(committed.iter().flatten().count(), 8);
    assert_eq!(committed.iter().filter(|batch| batch.is_empty()).count(), 4);
    let mut remaining: Vec<_> = committed.iter().filter(|batch| !batch.is_empty()).collect();
    assert_eq!(remaining.len(), 4);
    for expected in [
        personal_records([bob[0], bob[1], bob[2]]).to_vec(),
        personal_records([carol[0], carol[1], carol[2]]).to_vec(),
        vec![person_record(WriteOperation::AddPerson, tenant, bob[3])],
        vec![person_record(WriteOperation::AddPerson, tenant, carol[3])],
    ] {
        let index = remaining
            .iter()
            .position(|actual| same_batch(actual, &expected))
            .unwrap_or_else(|| panic!("missing batch {expected:#?}; remaining {remaining:#?}"));
        remaining.remove(index);
    }
    assert!(remaining.is_empty());
}

async fn assert_personal_alias_refused(
    auth: &AuthState,
    fixture: &Fixture,
    namespace: Uuid,
) -> Result<()> {
    let org_tenant = auth.org_tenant.get().unwrap();
    for (slug, check_snapshot) in [("dave", false), ("robert", true)] {
        auth.library
            .run_write(async |write| {
                change_tenant(
                    write,
                    None,
                    &namespace.to_string(),
                    TenantDetails::new(
                        "Bob namespace".into(),
                        TenantSlug::try_from(slug.to_owned())?,
                    )?,
                    TenantKind::Personal,
                )
                .await
            })
            .await?;
        let before = if check_snapshot {
            Some(account_sync_snapshot(auth).await?)
        } else {
            None
        };
        let error = apply_users(
            auth,
            fixture,
            &["alice", "bob", "carol", "dave"],
            org_tenant,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(error.downcast_ref::<TenantError>(), Some(TenantError::SlugTaken { suggestion }) if suggestion == "dave-2"),
            "{error:#}"
        );
        assert!(format!("{error:#}").contains("could not provision account for username dave"));
        if let Some(before) = before {
            assert_eq!(account_sync_snapshot(auth).await?, before);
        }
    }
    Ok(())
}

async fn account_sync_snapshot(auth: &AuthState) -> Result<BTreeMap<String, Vec<Value>>> {
    let mut state = BTreeMap::new();
    for table in [
        "account",
        "account_person",
        "space_tenant",
        "space_tenant_slug",
        "space_person",
        "member",
    ] {
        let mut rows: Vec<_> = account_rows(auth, table)
            .await?
            .iter()
            .map(|row| Value::from_query_result(row, ""))
            .collect::<Result<_, _>>()?;
        rows.sort_by_key(Value::to_string);
        state.insert(table.to_owned(), rows);
    }
    Ok(state)
}

async fn account_rows(auth: &AuthState, table: &str) -> Result<Vec<sea_orm::QueryResult>> {
    Ok(auth
        .database
        .connection()
        .query_all(Query::select().column(Asterisk).from(Alias::new(table)))
        .await?)
}

#[derive(Clone, Default)]
struct SyncReads(Arc<Mutex<Vec<&'static str>>>);

impl SyncReads {
    async fn steady(
        auth: &AuthState,
        users: &UsersFileAccounts,
        tenant: &str,
        count: usize,
    ) -> Result<usize> {
        let reads = Self::default();
        users
            .apply(auth, tenant)
            .with_subscriber(Dispatch::new(
                tracing_subscriber::registry().with(reads.clone()),
            ))
            .await?;
        let trace = reads.0.lock().unwrap().clone();
        eprintln!("steady sync ({count} users): {trace:?}");
        assert_eq!(trace.iter().filter(|name| **name == "begin").count(), 1);
        assert!(!trace.contains(&"execute_raw"));
        let queries = trace
            .iter()
            .filter(|name| name.starts_with("query_"))
            .count();
        assert!(queries > 0, "query spans must be observed");
        Ok(queries)
    }
}

impl<S: Subscriber> Layer<S> for SyncReads {
    fn on_new_span(&self, attributes: &Attributes<'_>, _id: &Id, _context: LayerContext<'_, S>) {
        let metadata = attributes.metadata();
        if metadata.target() == "sea_orm::database::transaction"
            && matches!(
                metadata.name(),
                "begin" | "query_one_raw" | "query_all_raw" | "execute_raw"
            )
        {
            self.0.lock().unwrap().push(metadata.name());
        }
    }
}

async fn assert_account_rows(auth: &AuthState, username: &str) -> Result<[Uuid; 4]> {
    let [id, tenant, personal] = personal_account_ids(auth, username).await?;
    let tenants = account_rows(auth, "space_tenant").await?;
    let namespace = tenants
        .iter()
        .find(|row| row.try_get::<Uuid>("", "id").unwrap() == tenant)
        .unwrap();
    assert_eq!(namespace.try_get::<String>("", "slug")?, username);
    assert_eq!(
        namespace.try_get::<Uuid>("", "creator_person_id")?,
        personal
    );
    assert!(account_rows(auth, "account_identity").await?.is_empty());
    let links = account_rows(auth, "account_person").await?;
    let transaction = auth.database.connection().begin().await?;
    let people = people_in_tenant(&transaction, &tenant.to_string()).await?;
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].id, personal.to_string());
    assert_eq!(people[0].username, username);
    let links: Vec<_> = links
        .iter()
        .filter(|row| row.try_get::<Uuid>("", "account_id").unwrap() == id)
        .collect();
    assert_eq!(links.len(), 2);
    let org_tenant = auth.org_tenant.get().unwrap();
    let link = links
        .iter()
        .find(|row| row.try_get::<Uuid>("", "tenant_id").unwrap().to_string() == org_tenant)
        .unwrap();
    let org: Uuid = link.try_get("", "person_id")?;
    let org_person = lorebay_core::person_by_id(&transaction, org_tenant, &org.to_string())
        .await?
        .unwrap();
    assert_eq!(org_person.username, username);
    assert_eq!(
        link.try_get::<Option<String>>("", "role")?.as_deref(),
        Some("member")
    );
    assert_ne!(id, personal);
    assert_ne!(id, org);
    assert_ne!(personal, org);
    assert_ne!(tenant, id);
    assert_ne!(tenant, personal);
    assert_ne!(tenant, org);
    for key in [id, tenant, personal, org] {
        assert_eq!(key.get_version_num(), 7);
    }
    transaction.commit().await?;
    Ok([id, tenant, personal, org])
}

fn assert_account_defaults(account: &sea_orm::QueryResult) -> Result<()> {
    assert_eq!(account.try_get::<String>("", "time_zone")?, "UTC");
    assert!(
        account
            .try_get::<Option<DateTimeWithTimeZone>>("", "username_confirmed_at")?
            .is_some()
    );
    assert!(
        account
            .try_get::<DateTimeWithTimeZone>("", "created_at")?
            .timestamp_millis()
            > 0
    );
    let fields = Value::from_query_result(account, "")?;
    for column in
        "email email_key email_verified_at signed_out_before photo_object_id".split_whitespace()
    {
        assert_eq!(fields.get(column), Some(&Value::Null), "{column}");
    }
    Ok(())
}

async fn personal_account_ids(auth: &AuthState, username: &str) -> Result<[Uuid; 3]> {
    let accounts = account_rows(auth, "account").await?;
    let matching: Vec<_> = accounts
        .iter()
        .filter(|row| row.try_get::<String>("", "name").unwrap() == username)
        .collect();
    assert_eq!(matching.len(), 1);
    let account = matching[0];
    let id: Uuid = account.try_get("", "id")?;
    let tenant: Uuid = account.try_get("", "namespace_tenant_id")?;
    assert_account_defaults(account)?;
    let links = account_rows(auth, "account_person").await?;
    let links: Vec<_> = links
        .iter()
        .filter(|row| {
            row.try_get::<Uuid>("", "account_id").unwrap() == id
                && row.try_get::<Uuid>("", "tenant_id").unwrap() == tenant
        })
        .collect();
    assert_eq!(links.len(), 1);
    let personal: Uuid = links[0].try_get("", "person_id")?;
    assert_eq!(links[0].try_get::<Uuid>("", "tenant_id")?, tenant);
    assert!(links[0].try_get::<Option<String>>("", "role")?.is_none());
    Ok([id, tenant, personal])
}

#[tokio::test]
async fn sync_people_adds_org_person_at_next_start_when_stopped_between_writes() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |mut auth, source_parts| {
        let tenant = auth.org_tenant.get().unwrap().to_owned();
        let records = Records::default();
        let mut parts = Parts::default();
        parts.insert(auth.identity.clone());
        parts.insert(auth.database.clone());
        parts.insert(auth.database.connection().clone());
        parts.insert(auth.clock.clone());
        parts.insert(auth.agent_timers.clone());
        parts.insert(auth.bases.clone());
        parts.insert(auth.token_verifier.clone());
        let caller = caller_resolver(&parts, WEB_API_SURFACE)?;
        let accounts = account_rows(&auth, "account").await?.len();
        auth.library = rollback_library(&fixture, &auth.database, records.clone()).await?;
        let error = apply_users(&auth, &fixture, SNAPSHOT, &tenant)
            .await
            .unwrap_err();
        assert_eq!(error.root_cause().to_string(), COMMIT_REFUSED);
        assert!(format!("{error:#}").contains("could not provision account for username bob"));
        assert_no_bob(&auth).await?;
        assert_eq!(account_rows(&auth, "account").await?.len(), accounts);
        assert!(records.lock().unwrap().is_empty());
        auth.library = observed_library(
            &fixture,
            &auth.database,
            records.clone(),
            Commit::FailScope(WriteScope::Tenant(tenant.clone())),
            caller,
        )
        .await?;
        let error = apply_users(&auth, &fixture, SNAPSHOT, &tenant)
            .await
            .unwrap_err();
        assert_eq!(error.root_cause().to_string(), COMMIT_REFUSED);
        assert!(format!("{error:#}").contains("could not add username bob to the org"));
        let before = interrupted_bob(&auth, &records, accounts).await?;
        auth.library = recording_library(&fixture, &auth.database, records.clone()).await?;
        let users = apply_users(&auth, &fixture, SNAPSHOT, &tenant).await?;
        let committed = records.lock().unwrap().clone();
        assert_eq!(committed.len(), 4);
        let bob = assert_account_rows(&auth, "bob").await?;
        let carol = assert_account_rows(&auth, "carol").await?;
        assert_provisions(&committed, &tenant, [bob, carol]);
        assert_eq!(account_rows(&auth, "account").await?.len(), accounts + 2);
        assert!(
            account_rows(&auth, "account")
                .await?
                .iter()
                .any(|row| row.try_get::<Uuid>("", "id").unwrap() == before)
        );
        assert_bob_added_once(&auth, &source_parts, users).await
    })
    .await
    .unwrap();
    fixture.close().await;
}

async fn assert_bob_added_once(
    auth: &AuthState,
    source_parts: &Parts,
    users: Arc<UsersFileAccounts>,
) -> Result<()> {
    let bob_auth = with_account_store(auth, source_parts, users).await?;
    let bob_token = log_in_as(&bob_auth, "bob").await?;
    let listed = request(&bob_auth, Method::GET, PEOPLE, Some(&bob_token)).await?;
    assert_eq!(listed.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&to_bytes(listed.into_body(), 65536).await?)?;
    assert_eq!(
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["username"] == "bob")
            .count(),
        1
    );
    Ok(())
}

async fn interrupted_bob(auth: &AuthState, records: &Records, accounts: usize) -> Result<Uuid> {
    assert_eq!(account_rows(auth, "account").await?.len(), accounts + 1);
    let [id, namespace, personal] = personal_account_ids(auth, "bob").await?;
    let links = account_rows(auth, "account_person").await?;
    assert_eq!(links.len(), 3);
    assert_eq!(
        links
            .iter()
            .filter(|row| row.try_get::<Uuid>("", "account_id").unwrap() == id)
            .count(),
        1
    );
    let committed = records.lock().unwrap().clone();
    assert_eq!(committed.len(), 1);
    assert_batch(&committed[0], &personal_records([id, namespace, personal]));
    let transaction = auth.database.connection().begin().await?;
    let org_people = people_in_tenant(&transaction, auth.org_tenant.get().unwrap()).await?;
    assert_eq!(org_people.len(), 1);
    assert_eq!(org_people[0].username, "alice");
    transaction.commit().await?;
    Ok(id)
}

async fn assert_no_bob(auth: &AuthState) -> Result<()> {
    for (table, column) in [
        ("account", "name"),
        ("space_tenant", "slug"),
        ("space_tenant_slug", "slug"),
        ("space_person", "username"),
    ] {
        assert!(
            account_rows(auth, table)
                .await?
                .iter()
                .all(|row| row.try_get::<String>("", column).unwrap() != "bob")
        );
    }
    assert_eq!(account_rows(auth, "account_person").await?.len(), 2);
    Ok(())
}

async fn assert_sync_active(
    auth: &AuthState,
    caller: &Caller,
    space: &str,
    token: &str,
) -> Result<()> {
    let transaction = auth.database.connection().begin().await?;
    let people = people_in_tenant(&transaction, &caller.tenant_id).await?;
    assert_eq!(people.len(), 3);
    assert!(people.iter().all(|person| person.removed_at.is_none()));
    transaction.commit().await?;
    assert_sync_access(auth, caller, space, token, Some(SpaceRole::Owner)).await?;
    Ok(())
}

async fn assert_steady_snapshot_sync(
    auth: &AuthState,
    fixture: &Fixture,
    tenant: &str,
    records: &Records,
) -> Result<()> {
    let slug = fixture.config.org.slug_or_default();
    let users = load_users_file(&fixture.directory.path().join("users.json"), slug).await?;
    let one_user_reads = SyncReads::steady(auth, &users, tenant, 1).await?;
    assert!(records.lock().unwrap().is_empty());
    apply_users(auth, fixture, SNAPSHOT, tenant).await?;
    assert_eq!(records.lock().unwrap().len(), 4);
    let snapshot = load_snapshot(fixture, SNAPSHOT).await?;
    let three_user_reads = SyncReads::steady(auth, &snapshot, tenant, SNAPSHOT.len()).await?;
    assert_eq!(
        one_user_reads, three_user_reads,
        "reads must stay bounded within one batch"
    );
    assert_eq!(records.lock().unwrap().len(), 4);
    Ok(())
}

async fn assert_sync_keeps_account_member(
    auth: &AuthState,
    fixture: &Fixture,
    caller: &Caller,
    space: &str,
    records: &Records,
) -> Result<()> {
    let original = lorebay_core::person_by_id(
        auth.database.connection(),
        &caller.tenant_id,
        &caller.person_id,
    )
    .await?
    .unwrap();
    auth.library
        .run_write(async |write| {
            lorebay_core::change_person(
                write,
                &caller.tenant_id,
                &caller.person_id,
                PersonDetails::new("org-alice".into(), original.name.clone())?,
            )
            .await
        })
        .await?;
    let before = records.lock().unwrap().len();
    apply_users(auth, fixture, SNAPSHOT, &caller.tenant_id).await?;
    let transaction = auth.database.connection().begin().await?;
    let person = lorebay_core::person_by_id(&transaction, &caller.tenant_id, &caller.person_id)
        .await?
        .unwrap();
    assert_eq!(person.id, original.id);
    assert_eq!(person.username, "org-alice");
    assert_eq!(person.name, original.name);
    assert_eq!(person.created_at, original.created_at);
    assert!(person.removed_at.is_none());
    let reference = resolve_space(&transaction, caller, space).await?;
    assert_eq!(
        read_role(&transaction, &caller.person_id, &reference.id).await?,
        Some(SpaceRole::Owner)
    );
    transaction.commit().await?;
    assert_eq!(records.lock().unwrap().len(), before);
    auth.library
        .run_write(async |write| {
            lorebay_core::change_person(
                write,
                &caller.tenant_id,
                &caller.person_id,
                PersonDetails::new(original.username, original.name)?,
            )
            .await
        })
        .await?;
    Ok(())
}

async fn remove_and_restore(
    (auth, fixture): (&AuthState, &Fixture),
    caller: &Caller,
    (space, token): (&str, &str),
    created_at: i64,
) -> Result<()> {
    let linked = assert_account_rows(auth, "alice").await?;
    assert_eq!(linked[3].to_string(), caller.person_id);
    auth.library
        .run_write(async |write| {
            lorebay_core::change_person(
                write,
                &caller.tenant_id,
                &caller.person_id,
                PersonDetails::new("alice".into(), "Historical Alice".into())?,
            )
            .await
        })
        .await?;
    apply_users(auth, fixture, WITHOUT_ALICE, &caller.tenant_id).await?;
    assert_sync_access(auth, caller, space, token, None).await?;
    assert_eq!(assert_account_rows(auth, "alice").await?, linked);
    apply_users(auth, fixture, SNAPSHOT, &caller.tenant_id).await?;
    assert_eq!(assert_account_rows(auth, "alice").await?, linked);
    let transaction = auth.database.connection().begin().await?;
    let reference = resolve_space(&transaction, caller, space).await?;
    let restored = people_in_tenant(&transaction, &caller.tenant_id)
        .await?
        .into_iter()
        .find(|person| person.id == caller.person_id)
        .context("missing restored person")?;
    assert!(restored.created_at >= created_at);
    assert_eq!(restored.name, "Historical Alice");
    assert!(!restored.left);
    assert!(restored.removed_at.is_none());
    assert_eq!(
        read_role(&transaction, &caller.person_id, &reference.id).await?,
        None
    );
    transaction.commit().await?;
    Ok(())
}

async fn assert_sync_access(
    auth: &AuthState,
    caller: &Caller,
    space: &str,
    token: &str,
    role: Option<SpaceRole>,
) -> Result<()> {
    let transaction = auth.database.connection().begin().await?;
    let reference = resolve_space(&transaction, caller, space).await?;
    assert_eq!(
        read_role(&transaction, &caller.person_id, &reference.id).await?,
        role
    );
    transaction.commit().await?;
    assert_eq!(
        request(auth, Method::GET, PEOPLE, Some(token))
            .await?
            .status(),
        role.map_or(StatusCode::UNAUTHORIZED, |_| StatusCode::OK)
    );
    Ok(())
}

#[tokio::test]
async fn sync_people_removes_by_link_and_restores_the_linked_person_among_username_matches() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |mut auth, _| {
        let tenant = auth.org_tenant.get().context("missing org")?.to_owned();
        let token = log_in(&auth).await?;
        let original = people_in_tenant(auth.database.connection(), &tenant)
            .await?
            .remove(0);
        let rows = sign_in_rows(&auth).await?;
        assert_eq!(rows.len(), 1);
        let account = personal_account_ids(&auth, "alice").await?[0].to_string();
        assert_eq!(rows[0]["account_id"], account);
        assert_ne!(account, original.id);
        let caller = Caller {
            sign_in_device: None,
            account_id: None,
            person_id: original.id.clone(),
            person_sign_in_id: None,
            tenant_id: tenant.clone(),
            agent: None,
            agent_sign_in_id: None,
            agent_session_key: None,
            channel: None,
            tenant_kind: TenantKind::Org,
            org_role: Some(lorebay_core::OrgRole::Member),
        };
        let space =
            create_space_as_owner(&auth.library, &caller, NewSpace::new("Team".into(), None)?)
                .await?;
        apply_users(&auth, &fixture, SNAPSHOT, &tenant).await?;
        assert_sync_retains_survivor(&auth, &fixture).await?;
        let removed =
            assert_alice_removed(&mut auth, &fixture, &caller, &space.slug, &token).await?;
        let unlinked =
            assert_unlinked_alice_survives_sync(&auth, &fixture, &original, &removed).await?;
        let mut config = fixture.config.clone();
        config.users_file = Some(fixture.directory.path().join("users.json"));
        start_then_stop(config).await?;
        let restored_at = active_synced_person_created_at(&auth, &original).await?;
        assert!(restored_at > original.created_at);
        assert_sync_history(&auth, &unlinked, &unlinked).await?;
        assert_sync_access(&auth, &caller, &space.slug, &token, None).await?;
        assert_cli_removed_problem(&auth, &token).await?;
        let person = Uuid::parse_str(&original.id)?;
        assert_eq!(assert_account_rows(&auth, "alice").await?[3], person);
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

async fn assert_alice_removed(
    auth: &mut AuthState,
    fixture: &Fixture,
    caller: &Caller,
    space: &str,
    token: &str,
) -> Result<lorebay_core::Person> {
    let tenant = &caller.tenant_id;
    let records = Records::default();
    let library = auth.library.clone();
    auth.library = recording_library(fixture, &auth.database, records.clone()).await?;
    apply_users(auth, fixture, WITHOUT_ALICE, tenant).await?;
    assert_sync_access(auth, caller, space, token, None).await?;
    assert_cli_removed_problem(auth, token).await?;
    let removed = lorebay_core::person_by_id(auth.database.connection(), tenant, &caller.person_id)
        .await?
        .unwrap();
    assert!(removed.removed_at.is_some());
    let committed = records.lock().unwrap().clone();
    assert_eq!(committed.len(), 1);
    let person = Uuid::parse_str(&caller.person_id)?;
    let removal = person_record(WriteOperation::RemovePerson, tenant, person);
    assert_batch(&committed[0], &[removal]);
    auth.library = library;
    Ok(removed)
}

async fn assert_sync_retains_survivor(auth: &AuthState, fixture: &Fixture) -> Result<()> {
    let tenant = auth.org_tenant.get().unwrap();
    let slug = fixture.config.org.slug_or_default();
    let retained = sign_in_rows(auth).await?;
    assert_eq!(retained.len(), 1);
    let users = load_users_file(&fixture.directory.path().join("users.json"), slug).await?;
    users.apply(auth, tenant).await?;
    assert_credentials(auth, &retained).await?;
    let people = people_in_tenant(auth.database.connection(), tenant).await?;
    let removed = people
        .iter()
        .filter(|person| person.removed_at.is_some())
        .count();
    assert_eq!(removed, 2);
    apply_users(auth, fixture, SNAPSHOT, tenant).await?;
    assert_credentials(auth, &retained).await?;
    Ok(())
}

async fn assert_unlinked_alice_survives_sync(
    auth: &AuthState,
    fixture: &Fixture,
    original: &lorebay_core::Person,
    removed: &lorebay_core::Person,
) -> Result<lorebay_core::Person> {
    let tenant = &original.tenant_id;
    let id = "019b0200-0000-7000-8000-000000000001";
    let namesake = auth
        .library
        .run_write(async |write| add_org_alice(write, tenant, id, "Replacement Alice").await)
        .await?;
    assert!(id < original.id.as_str());
    apply_users(auth, fixture, WITHOUT_ALICE, tenant).await?;
    let active = lorebay_core::person_by_id(auth.database.connection(), tenant, id)
        .await?
        .unwrap();
    assert!(active.removed_at.is_none());
    assert_eq!(
        active_synced_person_created_at(auth, &namesake).await?,
        namesake.created_at
    );
    assert_sync_history(auth, original, removed).await?;
    auth.library
        .run_write(async |write| lorebay_core::remove_person(write, tenant, id).await)
        .await
        .map_err(Into::into)
}

async fn assert_sync_history(
    auth: &AuthState,
    original: &lorebay_core::Person,
    removed: &lorebay_core::Person,
) -> Result<()> {
    let history = lorebay_core::person_by_id(
        auth.database.connection(),
        &original.tenant_id,
        &original.id,
    )
    .await?
    .unwrap();
    assert_eq!(history.removed_at, removed.removed_at);
    assert_eq!(history.created_at, original.created_at);
    assert_eq!(history.name, original.name);
    assert_eq!(history.username, original.username);
    assert_eq!(history.left, removed.left);
    Ok(())
}

async fn remove_original_alice(
    auth: &AuthState,
    tenant: &str,
) -> Result<(lorebay_core::Person, lorebay_core::Person)> {
    let original = people_in_tenant(auth.database.connection(), tenant)
        .await?
        .remove(0);
    let removed = auth
        .library
        .run_write(async |write| lorebay_core::remove_person(write, tenant, &original.id).await)
        .await?;
    Ok((original, removed))
}

async fn sign_in_rows(auth: &AuthState) -> Result<Vec<Value>> {
    use sea_orm::prelude::DateTimeWithTimeZone;
    auth.database
        .connection()
        .query_all(
            Query::select()
                .from(Alias::new("person_sign_in"))
                .column(Asterisk)
                .order_by(Alias::new("id"), sea_orm::Order::Asc),
        )
        .await?
        .into_iter()
        .map(|row| {
            Ok(json!({
                "id": row.try_get::<Uuid>("", "id")?,
                "account_id": row.try_get::<Uuid>("", "account_id")?,
                "refresh_token_hash": row.try_get::<String>("", "refresh_token_hash")?,
                "created_at": row.try_get::<DateTimeWithTimeZone>("", "created_at")?,
                "expires_at": row.try_get::<DateTimeWithTimeZone>("", "expires_at")?
            }))
        })
        .collect()
}

async fn assert_cli_removed_problem(auth: &AuthState, token: &str) -> Result<()> {
    let response = request(auth, Method::GET, PEOPLE, Some(token)).await?;
    assert_eq!(response.headers()["www-authenticate"], "Bearer");
    let body = credential_body(response, StatusCode::UNAUTHORIZED).await?;
    assert_eq!(body["code"], "cli_sign_in.ended");
    assert_eq!(body["exit_code"], 3);
    assert!(
        body["detail"]
            .as_str()
            .unwrap()
            .contains("ended because you were removed from this org"),
        "{body}"
    );
    Ok(())
}

async fn assert_credentials(auth: &AuthState, retained: &[Value]) -> Result<()> {
    assert_eq!(sign_in_rows(auth).await?, retained);
    use sea_orm::sea_query::{Expr, ExprTrait};
    for table in ["agent_sign_in", "oauth_code", "device_sign_in_request"] {
        let mut query = Query::select();
        query.expr(Expr::value(1).count()).from(Alias::new(table));
        if table == "device_sign_in_request" {
            query.and_where(Expr::col(Alias::new("status")).ne("used"));
        }
        let row = auth
            .database
            .connection()
            .query_one(&query)
            .await?
            .context("missing credential count")?;
        assert_eq!(row.try_get_by_index::<i64>(0)?, 0, "{table}");
    }
    Ok(())
}

#[tokio::test]
async fn sync_people_keeps_active_identity_after_direct_person_writer_commits() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |auth, _| {
        let tenant = auth.org_tenant.get().context("missing org")?.to_owned();
        let (original, _) = remove_original_alice(&auth, &tenant).await?;
        let options = DatabaseOptions::from_url(
            fixture
                .config
                .database_url
                .clone()
                .context("missing database URL")?,
        )?;
        let observer = options.connect_for_migrations().await?;
        let records = Records::default();
        let actor = sync_actor(&fixture, &auth, &options, &records).await?;
        let database = actor.database.clone();
        let users = load_users_file(
            &fixture.directory.path().join("users.json"),
            fixture.config.org.slug_or_default(),
        )
        .await?;
        if observer.get_database_backend() == DbBackend::Sqlite {
            set_sqlite_busy_timeout(actor.database.connection(), 0).await?;
        }
        let transaction = auth.database.begin_write().await?;
        let outcome = auth
            .library
            .run_write_in_transaction(&transaction, async |write| {
                add_org_alice(write, &tenant, &original.id, "alice").await
            })
            .await?;
        let syncing = sync_against_writer(actor, users, &observer, &tenant).await?;
        auth.library
            .finish_write(
                transaction,
                &outcome.records,
                outcome.rate_limit_reservation,
            )
            .await?;
        syncing.await??;
        assert_eq!(outcome.value.tenant_id, original.tenant_id);
        assert_eq!(outcome.value.id, original.id);
        assert_eq!(outcome.value.name, original.name);
        assert!(outcome.value.created_at >= original.created_at);
        assert_eq!(
            active_synced_person_created_at(&auth, &original).await?,
            outcome.value.created_at
        );
        let committed = records.lock().unwrap().clone();
        assert_eq!(committed.len(), 1);
        assert!(committed[0].is_empty());
        database.connection().clone().close().await?;
        observer.close().await?;
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

async fn add_org_alice(
    write: &mut lorebay_core::Write<'_>,
    tenant: &str,
    id: &str,
    name: &str,
) -> Result<lorebay_core::Person, lorebay_core::PersonError> {
    add_person(
        write,
        tenant,
        TenantKind::Org,
        id,
        PersonDetails::new("alice".into(), name.into())?,
    )
    .await
}

fn assert_member_sync_result(
    removing: bool,
    person: &lorebay_core::Person,
    original: &lorebay_core::Person,
) {
    assert_eq!(person.removed_at.is_some(), removing);
    if removing {
        assert_eq!(person.created_at, original.created_at);
    } else {
        assert!(person.created_at >= original.created_at);
    }
}

async fn active_synced_person_created_at(
    auth: &AuthState,
    expected: &lorebay_core::Person,
) -> Result<i64> {
    let active = lorebay_core::active_person_by_username(
        auth.database.connection(),
        &expected.tenant_id,
        "alice",
    )
    .await?
    .context("missing active identity")?;
    assert_eq!(active.id, expected.id);
    assert_eq!(active.name, expected.name);
    assert!(active.removed_at.is_none());
    Ok(active.created_at)
}

async fn sync_against_writer(
    actor: AuthState,
    users: Arc<UsersFileAccounts>,
    observer: &sea_orm::DatabaseConnection,
    tenant: &str,
) -> Result<JoinHandle<Result<()>>> {
    let boundary = WriteBoundary::default();
    let sqlite = observer.get_database_backend() == DbBackend::Sqlite;
    if sqlite {
        let error = users
            .apply(&actor, tenant)
            .with_subscriber(boundary.dispatch())
            .await
            .unwrap_err();
        assert_sqlite_busy(error.as_ref());
        boundary.wait(1).await?;
        set_sqlite_busy_timeout(actor.database.connection(), 1000).await?;
    }
    let tenant = tenant.to_owned();
    let syncing = tokio::spawn(
        async move { users.apply(&actor, &tenant).await }.with_subscriber(boundary.dispatch()),
    );
    if sqlite {
        boundary.wait(2).await?;
    } else {
        wait_for_person_tenant_lock(observer).await?;
    }
    assert!(!syncing.is_finished());
    Ok(syncing)
}

pub(super) const CREDENTIAL_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
pub(super) const CREDENTIAL_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
pub(super) const CREDENTIAL_REDIRECT: &str = "http://127.0.0.1:49152/callback";

pub(super) type CredentialCall<'a> = (Method, &'a str, Value, Option<&'a str>);

pub(super) async fn credential_request(
    auth: &AuthState,
    call: CredentialCall<'_>,
) -> Result<Response> {
    credential_request_with_device(auth, call, None).await
}

pub(super) async fn credential_request_with_device(
    auth: &AuthState,
    call: CredentialCall<'_>,
    device: Option<&str>,
) -> Result<Response> {
    let (method, path, body, token) = call;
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
        .extension(ListenerKind::Internal)
        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
        .extension(ClientIp([127, 0, 0, 1].into()))
        .header("content-type", content_type);
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    if let Some(device) = device {
        request = request.header("Lorebay-Device", device);
    }
    let settings = ProblemSettings::builder()
        .exit_codes(ExitCodes::Include)
        .host(auth.library.settings().server_name.clone())
        .build();
    Ok(apply_problems(
        lorebay_auth::routes()
            .merge(lorebay_auth::oauth_routes())
            .merge(lorebay_auth::session_routes())
            .route("/me/sessions", lorebay_auth::create_session_route())
            .merge(lorebay_auth::cli_sign_in_routes())
            .merge(lorebay_auth::consent_request_routes().route(
                "/namespaces/{namespace}/sign-ins",
                lorebay_auth::consent_decision_route(),
            ))
            .merge(lorebay_auth::link_routes())
            .with_state(auth.clone()),
        settings,
    )
    .oneshot(request.body(Body::from(body))?)
    .await?)
}

pub(super) async fn credential_body(response: Response, expected: StatusCode) -> Result<Value> {
    let status = response.status();
    let body: Value = if expected == StatusCode::NO_CONTENT {
        Value::Null
    } else {
        serde_json::from_slice(&to_bytes(response.into_body(), 65536).await?)?
    };
    assert_eq!(status, expected);
    Ok(body.get("data").cloned().unwrap_or(body))
}

async fn credential_timeout(response: Response, oauth: bool) -> Result<Value> {
    assert_eq!(response.headers()["retry-after"], "1");
    if !oauth {
        return credential_body(response, StatusCode::SERVICE_UNAVAILABLE).await;
    }
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(response.headers()["pragma"], "no-cache");
    let body: Value = serde_json::from_slice(&to_bytes(response.into_body(), 65536).await?)?;
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Server busy",
            "status": 503,
            "code": "server.timeout",
            "detail": "Lorebay is busy. Try again in a moment.",
            "exit_code": 8
        })
    );
    Ok(body)
}

async fn credential_step(
    auth: &AuthState,
    observer: &DatabaseConnection,
    call: CredentialCall<'_>,
    expected: StatusCode,
) -> Result<Value> {
    let operation = format!("{} {}", call.0, call.1);
    credential_step_removing(auth, observer, call, expected, None)
        .await
        .context(operation)
}

#[expect(
    clippy::too_many_lines,
    reason = "one ordered credential-lock fixture including the agent graph link mode"
)]
async fn credential_step_removing(
    auth: &AuthState,
    observer: &DatabaseConnection,
    call: CredentialCall<'_>,
    expected: StatusCode,
    removed: Option<&str>,
) -> Result<Value> {
    let postgres = observer.get_database_backend() == DbBackend::Postgres;
    let (accounts, links, sqlite) = if postgres {
        (
            Some(credential_holder(auth, "account").await?),
            Some(credential_holder(auth, "account_person").await?),
            None,
        )
    } else {
        (None, None, Some(credential_tables(observer).await?))
    };
    if let Some(person) = removed {
        set_person_removed(
            links.as_ref().or(sqlite.as_ref()).unwrap(),
            person,
            Some("2026-01-01T00:00:00+00:00".parse()?),
        )
        .await?;
    }
    // Untraced first calls must not cache the begin span as disabled.
    let _untraced = Dispatch::new(NoSubscriber::default());
    let boundary = WriteBoundary::default();
    let actor = auth.clone();
    let (method, path, body, token) = call;
    let is_oauth = path == "/oauth/token";
    // First authorization_code exchange locks the account link FOR NO KEY UPDATE to serialize the live cap.
    let is_first_code_exchange = is_oauth
        && body.get("grant_type").and_then(Value::as_str) == Some("authorization_code")
        && expected == StatusCode::OK;
    let link_mode = if path.ends_with("/disconnect") || is_first_code_exchange {
        "FOR NO KEY UPDATE"
    } else {
        "FOR SHARE"
    };
    let path = path.to_owned();
    let token = token.map(str::to_owned);
    let running = tokio::spawn(
        async move { credential_request(&actor, (method, &path, body, token.as_deref())).await }
            .with_subscriber(boundary.dispatch()),
    );
    if postgres {
        assert_account_before_tenant(
            auth.database.connection(),
            Uuid::parse_str(auth.org_tenant.get().unwrap())?,
            "FOR KEY SHARE",
        )
        .await?;
    } else {
        boundary.wait(1).await?;
    }
    assert!(!running.is_finished());
    if expected == StatusCode::SERVICE_UNAVAILABLE {
        let response = running.await??;
        for holder in [accounts, links, sqlite].into_iter().flatten() {
            holder.rollback().await?;
        }
        return credential_timeout(response, is_oauth).await;
    }
    if let Some(accounts) = accounts {
        credential_link_waiter(auth, observer, accounts, link_mode).await?;
    }
    for holder in [links, sqlite].into_iter().flatten() {
        holder.commit().await?;
    }
    credential_body(running.await??, expected).await
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no LOCK TABLE builder"
)]
async fn credential_link_waiter(
    auth: &AuthState,
    observer: &DatabaseConnection,
    accounts: DatabaseTransaction,
    link_mode: &str,
) -> Result<()> {
    let tables = credential_tables(observer).await?;
    accounts.rollback().await?;
    wait_for_database_lock_waiters(auth.database.connection(), 1, |waiting| {
        waiting[0].contains("space_tenant") && waiting[0].contains("FOR KEY SHARE")
    })
    .await?;
    tables.commit().await?;
    wait_for_database_lock_waiters(auth.database.connection(), 1, |waiting| {
        waiting[0].contains("\"account_person\"") && waiting[0].contains(link_mode)
    })
    .await?;
    assert_tenant_held(
        observer,
        Uuid::parse_str(auth.org_tenant.get().unwrap())?,
        LockType::Update,
    )
    .await?;
    let probe = observer.begin().await?;
    let available = probe.execute_unprepared("LOCK TABLE oauth_client, person_sign_in, agent_sign_in, oauth_code, device_sign_in_request, refresh_token_history IN EXCLUSIVE MODE NOWAIT").await;
    probe.rollback().await?;
    available.context("credential relation locked before account-person link")?;
    Ok(())
}

pub(super) async fn credential_holder(
    auth: &AuthState,
    table: &str,
) -> Result<DatabaseTransaction> {
    let holder = auth
        .database
        .connection()
        .begin_with_config(
            Some(IsolationLevel::ReadCommitted),
            Some(AccessMode::ReadWrite),
        )
        .await?;
    holder
        .query_all(
            Query::select()
                .column(Asterisk)
                .from(Alias::new(table))
                .lock(LockType::Update),
        )
        .await?;
    Ok(holder)
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no LOCK TABLE builder"
)]
pub(super) async fn credential_tables(
    observer: &DatabaseConnection,
) -> Result<DatabaseTransaction> {
    let holder = observer
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await?;
    if observer.get_database_backend() == DbBackend::Postgres {
        holder
            .execute_unprepared("LOCK TABLE person_sign_in, oauth_code IN SHARE MODE")
            .await?;
        for table in [
            "space_tenant",
            "oauth_client",
            "person_sign_in",
            "agent_sign_in",
            "oauth_code",
            "device_sign_in_request",
        ] {
            holder
                .query_all(
                    Query::select()
                        .column(Asterisk)
                        .from(Alias::new(table))
                        .lock(LockType::Update),
                )
                .await?;
        }
    }
    Ok(holder)
}

async fn set_person_removed<C: ConnectionTrait>(
    connection: &C,
    person: &str,
    removed: Option<DateTimeWithTimeZone>,
) -> Result<()> {
    connection
        .execute(
            Query::update()
                .table(Alias::new("space_person"))
                .value(Alias::new("removed_at"), removed)
                .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(person)?)),
        )
        .await?;
    Ok(())
}

async fn set_tenant_deleted<C: ConnectionTrait>(
    connection: &C,
    tenant: &str,
    deleted: Option<DateTimeWithTimeZone>,
) -> Result<()> {
    connection
        .execute(
            Query::update()
                .table(Alias::new("space_tenant"))
                .value(Alias::new("deleted_at"), deleted)
                .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(tenant)?)),
        )
        .await?;
    Ok(())
}

pub(super) async fn credential_observer(fixture: &Fixture) -> Result<DatabaseConnection> {
    Ok(DatabaseOptions::from_url(
        fixture
            .config
            .database_url
            .clone()
            .context("missing database URL")?,
    )?
    .connect_for_migrations()
    .await?)
}

fn credential_bearer(tokens: &Value) -> &str {
    tokens["access_token"].as_str().unwrap()
}

struct RefreshPause {
    entered: Mutex<Option<oneshot::Sender<()>>>,
    resume: Mutex<mpsc::Receiver<()>>,
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for RefreshPause {
    fn on_close(&self, id: Id, context: LayerContext<'_, S>) {
        if context.span(&id).unwrap().metadata().name() == "query_one_raw"
            && let Some(entered) = self.entered.lock().unwrap().take()
        {
            entered.send(()).unwrap();
            self.resume
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum RotationTiming {
    PastWindow,
    WithinWindow,
}

async fn race_paused_refresh_with_rotation(
    auth: &AuthState,
    refresh: &Value,
    timing: RotationTiming,
) -> Result<(Response, Value)> {
    let (entered, observed) = oneshot::channel();
    let (release, resume) = mpsc::channel();
    let _untraced = Dispatch::new(NoSubscriber::default());
    let dispatch = Dispatch::new(tracing_subscriber::registry().with(RefreshPause {
        entered: Mutex::new(Some(entered)),
        resume: Mutex::new(resume),
    }));
    let actor = auth.clone();
    let input =
        json!({"grant_type":"refresh_token", "client_id":"lorebay-cli", "refresh_token":refresh});
    let losing = thread::spawn(move || {
        Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(
                credential_request(&actor, (Method::POST, "/oauth/token", input, None))
                    .with_subscriber(dispatch),
            )
    });
    let winner = credential_body(
        async {
            timeout(Duration::from_secs(5), observed).await??;
            credential_request(
                auth,
                (
                    Method::POST,
                    "/oauth/token",
                    json!({"grant_type": "refresh_token", "client_id": "lorebay-cli", "refresh_token": refresh}),
                    None,
                ),
            )
            .await
        }
        .await?,
        StatusCode::OK,
    )
    .await;
    if timing == RotationTiming::PastWindow && winner.is_ok() {
        let prior = refresh.as_str().context("missing refresh str")?;
        age_rotated_at(auth, prior).await?;
    }
    let _ = release.send(());
    let resumed = spawn_blocking(move || {
        losing
            .join()
            .map_err(|_| anyhow::anyhow!("refresh thread panicked"))?
    })
    .await??;
    Ok((resumed, winner?))
}

#[tokio::test]
async fn credentials_replay_revokes_rotation_committed_between_discovery_reads() {
    let fixture = Fixture::new().await;
    if fixture.postgres.is_none() {
        fixture.close().await;
        return;
    }
    with_auth(&fixture, async |auth, _| {
        let tokens = cli_credentials(&auth, "alice").await?;
        let refresh = tokens["refresh_token"].clone();
        let (grace_res, renewed) =
            race_paused_refresh_with_rotation(&auth, &refresh, RotationTiming::WithinWindow)
                .await?;
        let grace = credential_body(grace_res, StatusCode::OK).await?;
        assert_eq!(grace["refresh_token"], renewed["refresh_token"]);
        credential_body(
            request(
                &auth,
                Method::GET,
                PEOPLE,
                Some(credential_bearer(&renewed)),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;

        let tokens_late = cli_credentials(&auth, "alice").await?;
        let refresh_late = tokens_late["refresh_token"].clone();
        let (refused, renewed_late) =
            race_paused_refresh_with_rotation(&auth, &refresh_late, RotationTiming::PastWindow)
                .await?;
        assert_eq!(
            credential_body(refused, StatusCode::BAD_REQUEST).await?["error"],
            "invalid_grant"
        );
        credential_body(
            request(
                &auth,
                Method::GET,
                PEOPLE,
                Some(credential_bearer(&renewed_late)),
            )
            .await?,
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        credential_grant_refusal(
            &auth,
            json!({
                "grant_type": "refresh_token",
                "client_id": "lorebay-cli",
                "refresh_token": renewed_late["refresh_token"],
            }),
            StatusCode::BAD_REQUEST,
            "invalid_grant",
        )
        .await?;
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

pub(super) const SESSION_DEVICE: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

pub(super) fn credential_authorization(auth: &AuthState, client: &str) -> Value {
    json!({"request": {
        "client_id": client,
        "redirect_uri": CREDENTIAL_REDIRECT,
        "response_type": "code",
        "code_challenge": CREDENTIAL_CHALLENGE,
        "code_challenge_method": "S256",
        "resource": format!("{}/team", auth.bases.mcp.as_str().trim_end_matches('/'))
    }, "decision": "connect", "posts": false})
}

async fn credential_code(
    auth: &AuthState,
    observer: &DatabaseConnection,
    client: &str,
    bearer: &str,
) -> Result<Value> {
    let issued = credential_step(
        auth,
        observer,
        (
            Method::POST,
            "/namespaces/team/sign-ins",
            credential_authorization(auth, client),
            Some(bearer),
        ),
        StatusCode::CREATED,
    )
    .await?;
    let redirect = Url::parse(issued["redirect"].as_str().context("missing redirect")?)?;
    let code = redirect
        .query_pairs()
        .find(|(key, _)| key == "code")
        .context("missing code")?
        .1
        .into_owned();
    Ok(
        json!({"grant_type":"authorization_code", "client_id":client, "code":code,
        "redirect_uri":CREDENTIAL_REDIRECT, "code_verifier":CREDENTIAL_VERIFIER}),
    )
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one OAuth and CLI credential scenario under tenant lock"
)]
async fn credentials_keep_oauth_code_rotation_replay_and_revoke_under_tenant_lock() {
    let fixture = Fixture::new().await;
    if fixture.postgres.is_none() {
        fixture.close().await;
        return;
    }
    with_mounted_with(&fixture, ProcessRole::Serve, Vec::new(), async |mounted| {
        let (auth, source_parts) = (mounted.auth, mounted.parts);
        let observer = credential_observer(&fixture).await?;
        let org = auth.org_tenant.get().context("missing org")?.to_owned();
        let deleted_at = Some("2026-01-01T00:00:00+00:00".parse::<DateTimeWithTimeZone>()?);
        let bearer = log_in(&auth).await?;
        let registered = credential_body(credential_request(&auth, (Method::POST, "/oauth/register", json!({"client_name":"Worker", "redirect_uris":[CREDENTIAL_REDIRECT], "token_endpoint_auth_method":"none"}), None)).await?, StatusCode::CREATED).await?;
        let client = registered["client_id"].as_str().context("missing client")?;
        assert_authorization_removal(&auth, &observer, &bearer, client).await?;

        let code = credential_code(&auth, &observer, client, &bearer).await?;
        let mut invalid = code.clone();
        invalid["code_verifier"] = json!("wrong-verifier-that-is-still-valid-and-long-enough");
        let refused = credential_body(credential_request(&auth, (Method::POST, "/oauth/token", invalid, None)).await?, StatusCode::BAD_REQUEST).await?;
        assert_eq!(refused["error"], "invalid_grant");
        let tokens = credential_step(&auth, &observer, (Method::POST, "/oauth/token", code.clone(), None), StatusCode::OK).await?;
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        let missing = credential_refusal(&fixture, (&auth, &source_parts), &tokens, client).await?;
        set_tenant_deleted(&observer, &org, None).await?;
        let person = people_in_tenant(auth.database.connection(), &org).await?.remove(0);
        auth.library.run_write(async |write| lorebay_core::change_person(write, &person.tenant_id, &person.id, PersonDetails::new("renamed".into(), person.name.clone())?).await).await?;
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        assert_eq!(credential_body(credential_request(&missing, (Method::GET, PEOPLE, json!({}), Some(credential_bearer(&tokens)))).await?, StatusCode::NOT_FOUND).await?["code"], "not_found.generic");
        set_tenant_deleted(&observer, &org, None).await?;
        auth.library.run_write(async |write| lorebay_core::change_person(write, &person.tenant_id, &person.id, PersonDetails::new(person.username.clone(), person.name.clone())?).await).await?;
        auth.library.run_write(async |write| lorebay_core::remove_person(write, &person.tenant_id, &person.id).await).await?;
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        credential_body(credential_request(&missing, (Method::GET, PEOPLE, json!({}), Some(credential_bearer(&tokens)))).await?, StatusCode::UNAUTHORIZED).await?;
        set_tenant_deleted(&observer, &org, None).await?;
        auth.library.run_write(async |write| add_person(write, &person.tenant_id, TenantKind::Org, &person.id, PersonDetails::new(person.username.clone(), person.name.clone())?).await).await?;

        let mut invalid = code.clone();
        invalid["code_verifier"] = json!("wrong-verifier-that-is-still-valid-and-long-enough");
        credential_body(credential_request(&missing, (Method::POST, "/oauth/token", invalid, None)).await?, StatusCode::BAD_REQUEST).await?;
        let replay = credential_step(&auth, &observer, (Method::POST, "/oauth/token", code, None), StatusCode::BAD_REQUEST).await?;
        assert_eq!(replay["error"], "invalid_grant");
        credential_body(credential_request(&auth, (Method::GET, PEOPLE, json!({}), Some(credential_bearer(&tokens)))).await?, StatusCode::UNAUTHORIZED).await?;

        let code = credential_code(&auth, &observer, client, &bearer).await?;
        let tokens = credential_body(credential_request(&missing, (Method::POST, "/oauth/token", code, None)).await?, StatusCode::OK).await?;
        let refresh = json!({"grant_type":"refresh_token", "client_id":client, "refresh_token":tokens["refresh_token"]});
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        credential_grant_refusal(&missing, refresh.clone(), StatusCode::NOT_FOUND, "not_found.generic").await?;
        set_tenant_deleted(&observer, &org, None).await?;
        let rotated = credential_step(&auth, &observer, (Method::POST, "/oauth/token", refresh.clone(), None), StatusCode::OK).await?;
        assert_ne!(tokens["refresh_token"], rotated["refresh_token"]);
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        credential_grant_refusal(&missing, refresh.clone(), StatusCode::BAD_REQUEST, "invalid_grant").await?;
        set_tenant_deleted(&observer, &org, None).await?;
        let grace = credential_step(&auth, &observer, (Method::POST, "/oauth/token", refresh.clone(), None), StatusCode::OK).await?;
        assert_eq!(grace["refresh_token"], rotated["refresh_token"]);
        age_rotated_at(&auth, refresh["refresh_token"].as_str().unwrap()).await?;
        let replay = credential_step(&auth, &observer, (Method::POST, "/oauth/token", refresh, None), StatusCode::BAD_REQUEST).await?;
        assert_eq!(replay["error"], "invalid_grant");
        credential_body(credential_request(&auth, (Method::GET, PEOPLE, json!({}), Some(credential_bearer(&rotated)))).await?, StatusCode::UNAUTHORIZED).await?;

        let cli_tokens = cli_credentials(&auth, "alice").await?;
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        let cli_missing = credential_refusal(&fixture, (&auth, &source_parts), &cli_tokens, "lorebay-cli").await?;
        set_tenant_deleted(&observer, &org, None).await?;
        auth.library.run_write(async |write| lorebay_core::change_person(write, &person.tenant_id, &person.id, PersonDetails::new("renamed".into(), person.name.clone())?).await).await?;
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        assert_eq!(credential_body(credential_request(&cli_missing, (Method::GET, PEOPLE, json!({}), Some(credential_bearer(&cli_tokens)))).await?, StatusCode::NOT_FOUND).await?["code"], "not_found.generic");
        set_tenant_deleted(&observer, &org, None).await?;
        auth.library.run_write(async |write| lorebay_core::change_person(write, &person.tenant_id, &person.id, PersonDetails::new(person.username.clone(), person.name.clone())?).await).await?;
        auth.library.run_write(async |write| lorebay_core::remove_person(write, &person.tenant_id, &person.id).await).await?;
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        credential_body(credential_request(&cli_missing, (Method::GET, PEOPLE, json!({}), Some(credential_bearer(&cli_tokens)))).await?, StatusCode::UNAUTHORIZED).await?;
        set_tenant_deleted(&observer, &org, None).await?;
        auth.library.run_write(async |write| add_person(write, &person.tenant_id, TenantKind::Org, &person.id, PersonDetails::new(person.username.clone(), person.name.clone())?).await).await?;
        let cli_refresh = json!({"grant_type":"refresh_token", "client_id":"lorebay-cli", "refresh_token":cli_tokens["refresh_token"]});
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        credential_grant_refusal(&cli_missing, cli_refresh.clone(), StatusCode::NOT_FOUND, "not_found.generic").await?;
        set_tenant_deleted(&observer, &org, None).await?;
        let timed = credential_step(&auth, &observer, (Method::POST, "/oauth/token", cli_refresh.clone(), None), StatusCode::SERVICE_UNAVAILABLE).await?;
        assert_eq!(timed["code"], "server.timeout");
        let cli_rotated = credential_step(&auth, &observer, (Method::POST, "/oauth/token", cli_refresh.clone(), None), StatusCode::OK).await?;
        assert_ne!(cli_tokens["refresh_token"], cli_rotated["refresh_token"]);
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        credential_grant_refusal(&cli_missing, cli_refresh.clone(), StatusCode::BAD_REQUEST, "invalid_grant").await?;
        set_tenant_deleted(&observer, &org, None).await?;
        let cli_grace = credential_step(&auth, &observer, (Method::POST, "/oauth/token", cli_refresh.clone(), None), StatusCode::OK).await?;
        assert_eq!(cli_grace["refresh_token"], cli_rotated["refresh_token"]);
        age_rotated_at(&auth, cli_refresh["refresh_token"].as_str().unwrap()).await?;
        let cli_replay = credential_step(&auth, &observer, (Method::POST, "/oauth/token", cli_refresh, None), StatusCode::BAD_REQUEST).await?;
        assert_eq!(cli_replay["error"], "invalid_grant");
        let ended_resp = credential_request(&auth, (Method::GET, PEOPLE, json!({}), Some(credential_bearer(&cli_rotated)))).await?;
        assert_eq!(ended_resp.headers()["www-authenticate"], "Bearer");
        let ended_cli = credential_body(ended_resp, StatusCode::UNAUTHORIZED).await?;
        assert_eq!(ended_cli["code"], "cli_sign_in.ended");
        assert_eq!(ended_cli["exit_code"], 3);
        assert!(ended_cli["detail"].as_str().unwrap().contains("ended because its refresh token was reused"));
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        let ended_on_missing = credential_body(credential_request(&cli_missing, (Method::GET, PEOPLE, json!({}), Some(credential_bearer(&cli_rotated)))).await?, StatusCode::UNAUTHORIZED).await?;
        assert_eq!(ended_on_missing["code"], "cli_sign_in.ended");
        let rotated_refresh = json!({"grant_type":"refresh_token", "client_id":"lorebay-cli", "refresh_token":cli_rotated["refresh_token"]});
        credential_grant_refusal(&cli_missing, rotated_refresh, StatusCode::BAD_REQUEST, "invalid_grant").await?;
        let direct_refresh_resp = credential_request(&cli_missing, (Method::POST, "/me/sessions/refresh", json!({"refresh_token":cli_rotated["refresh_token"]}), None)).await?;
        assert_eq!(direct_refresh_resp.headers()["www-authenticate"], "Bearer");
        let direct_refresh = credential_body(direct_refresh_resp, StatusCode::UNAUTHORIZED).await?;
        assert_eq!(direct_refresh["code"], "auth.unauthorized");
        assert_eq!(direct_refresh["exit_code"], 3);
        set_tenant_deleted(&observer, &org, None).await?;

        use crate::sign_in_cleanup::timestamp_from;
        let idle_cli = cli_credentials(&auth, "alice").await?;
        let idle_hash = lorebay_types::sha256_hex(idle_cli["refresh_token"].as_str().unwrap());
        let idle_at = timestamp_from(auth.clock.now() - Duration::from_secs(90 * 86_400))?;
        observer.execute(Query::update().table(Alias::new("person_sign_in")).value(Alias::new("last_used_at"), idle_at).and_where(Expr::col(Alias::new("refresh_token_hash")).eq(idle_hash.clone()))).await?;
        auth.library.run_write(async |write| lorebay_core::remove_person(write, &person.tenant_id, &person.id).await).await?;
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        let idle_removed = credential_request(&auth, (Method::GET, PEOPLE, json!({}), Some(credential_bearer(&idle_cli)))).await?;
        assert_eq!(idle_removed.headers()["www-authenticate"], "Bearer");
        let idle_removed_body = credential_body(idle_removed, StatusCode::UNAUTHORIZED).await?;
        assert_eq!(idle_removed_body["code"], "auth.unauthorized");
        assert_eq!(idle_removed_body["exit_code"], 3);
        observer.execute(Query::delete().from_table(Alias::new("person_sign_in")).and_where(Expr::col(Alias::new("refresh_token_hash")).eq(idle_hash))).await?;
        let idle_erased = credential_request(&auth, (Method::GET, PEOPLE, json!({}), Some(credential_bearer(&idle_cli)))).await?;
        assert_eq!(idle_erased.headers()["www-authenticate"], "Bearer");
        let idle_erased_body = credential_body(idle_erased, StatusCode::UNAUTHORIZED).await?;
        assert_eq!(idle_erased_body["code"], "auth.unauthorized");
        assert_eq!(idle_erased_body["exit_code"], 3);
        set_tenant_deleted(&observer, &org, None).await?;
        auth.library.run_write(async |write| add_person(write, &person.tenant_id, TenantKind::Org, &person.id, PersonDetails::new(person.username.clone(), person.name.clone())?).await).await?;

        let code = credential_code(&auth, &observer, client, &bearer).await?;
        let tokens = credential_step(&auth, &observer, (Method::POST, "/oauth/token", code, None), StatusCode::OK).await?;
        let start = credential_body(credential_request(&auth, (Method::GET, "/namespaces/team/session-start", json!({}), Some(credential_bearer(&tokens)))).await?, StatusCode::OK).await?;
        assert!(start.get("agent").is_none());
        let connection = start["connection"].as_str().context("missing connection")?;
        credential_step(&auth, &observer, (Method::POST, &format!("/namespaces/team/sign-ins/{connection}/disconnect"), json!({"confirm":true}), Some(&bearer)), StatusCode::OK).await?;
        observer.close().await?;
        Ok(())
    }).await.unwrap();
    fixture.close().await;
}

pub(super) async fn credential_grant_refusal(
    auth: &AuthState,
    input: Value,
    status: StatusCode,
    error: &str,
) -> Result<()> {
    let body = credential_body(
        credential_request(auth, (Method::POST, "/oauth/token", input, None)).await?,
        status,
    )
    .await?;
    assert_eq!(body["error"], error);
    Ok(())
}

async fn assert_authorization_removal(
    auth: &AuthState,
    observer: &DatabaseConnection,
    bearer: &str,
    client: &str,
) -> Result<()> {
    let person = people_in_tenant(auth.database.connection(), auth.org_tenant.get().unwrap())
        .await?
        .remove(0);
    let before = account_rows(auth, "oauth_code").await?.len();
    let mut approval = credential_authorization(auth, client);
    approval["decision"] = json!("connect");
    let refusal = credential_step_removing(
        auth,
        observer,
        (
            Method::POST,
            "/namespaces/team/sign-ins",
            approval,
            Some(bearer),
        ),
        StatusCode::UNAUTHORIZED,
        Some(&person.id),
    )
    .await?;
    assert_eq!(refusal["code"], "auth.unauthorized");
    assert_eq!(account_rows(auth, "oauth_code").await?.len(), before);
    set_person_removed(observer, &person.id, None).await?;
    Ok(())
}

#[derive(Clone, Debug)]
struct DenyCreateCliSignIn;

impl CallerPolicy for DenyCreateCliSignIn {
    fn permissions<'a>(
        &'a self,
        transaction: &'a sea_orm::DatabaseTransaction,
        caller: &'a lorebay_core::Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        lorebay_core::AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        if call.operation == CallOperation::Write(WriteOperation::CreateCliSignIn) {
            return Box::pin(ready(Ok(Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.policy_refused")
                    .sentence("Policy refused this write.")
                    .build(),
            ))));
        }
        Box::pin(ready(Ok(Allowance::Allowed)))
    }
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "one bound device sign-in scenario")]
async fn credentials_keep_bound_device_slowdown_and_exchange_under_tenant_lock() {
    let mut fixture = Fixture::new().await;
    fixture.config.identity.device_poll_interval_seconds = 60;
    with_auth(&fixture, async |mut auth, _| {
        let records = Records::default();
        auth.library = recording_library(&fixture, &auth.database, records.clone()).await?;
        let observer = credential_observer(&fixture).await?;
        let bearer = log_in(&auth).await?;
        records.lock().unwrap().clear();
        let global_holder = if fixture.postgres.is_some() {
            let transaction = observer.begin().await?;
            transaction.query_all(Query::select().column(Asterisk).from(Alias::new("space_tenant")).lock(LockType::Update)).await?;
            Some(transaction)
        } else { None };
        let codes = credential_body(credential_request(&auth, (Method::POST, "/oauth/device", json!({"client_id":"lorebay-cli"}), None)).await?, StatusCode::OK).await?;
        let user_code = codes["user_code"].as_str().unwrap();
        let decision_path = format!("/me/device-requests/{user_code}");
        let input = json!({"grant_type":"urn:ietf:params:oauth:grant-type:device_code", "client_id":"lorebay-cli", "device_code":codes["device_code"]});
        let pending = credential_body(credential_request(&auth, (Method::POST, "/oauth/token", input.clone(), None)).await?, StatusCode::BAD_REQUEST).await?;
        assert_eq!(pending["error"], "authorization_pending");
        if let Some(transaction) = global_holder { transaction.commit().await?; }
        let person = people_in_tenant(auth.database.connection(), auth.org_tenant.get().unwrap()).await?.remove(0);
        let refusal = credential_step_removing(&auth, &observer, (Method::POST, &decision_path, json!({"decision":"confirm","namespace":"team"}), Some(&bearer)), StatusCode::UNAUTHORIZED, Some(&person.id)).await?;
        assert_eq!(refusal["code"], "auth.unauthorized");
        set_person_removed(&observer, &person.id, None).await?;
        let allowed_library = auth.library.clone();
        auth.library = recording_library_with_policy(&fixture, &auth.database, records.clone(), Arc::new(DenyCreateCliSignIn)).await?;
        let policy_refusal = credential_body(credential_request(&auth, (Method::POST, &decision_path, json!({"decision":"confirm","namespace":"team"}), Some(&bearer))).await?, StatusCode::FORBIDDEN).await?;
        assert_eq!(policy_refusal["code"], "test.policy_refused");
        credential_body(credential_request(&auth, (Method::GET, &decision_path, Value::Null, Some(&bearer))).await?, StatusCode::OK).await?;
        auth.library = allowed_library;
        credential_step(&auth, &observer, (Method::POST, &decision_path, json!({"decision":"confirm","namespace":"team"}), Some(&bearer)), StatusCode::OK).await?;
        let committed = records.lock().unwrap().clone();
        assert_eq!(committed.len(), 1);
        assert_eq!(committed[0].len(), 1);
        assert_eq!(committed[0][0].operation, WriteOperation::CreateCliSignIn);
        assert_eq!(committed[0][0].caller.as_ref().map(|caller| caller.person_id.as_str()), Some(person.id.as_str()));
        assert_eq!(committed[0][0].scope, WriteScope::Tenant(auth.org_tenant.get().unwrap().to_owned()));
        assert_eq!(committed[0][0].space_id, None);
        assert_eq!(committed[0][0].refs.len(), 1);
        assert_eq!(committed[0][0].refs[0].record.as_ref().map(|record| record.kind.as_str()), Some("device_request"));
        let personal_codes = credential_body(credential_request(&auth, (Method::POST, "/oauth/device", json!({"client_id":"lorebay-cli"}), None)).await?, StatusCode::OK).await?;
        let namespaces = credential_body(credential_request(&auth, (Method::GET, "/namespaces", Value::Null, Some(&bearer))).await?, StatusCode::OK).await?;
        let personal_id = namespaces["items"][0]["id"].as_str().context("missing Personal namespace")?;
        let browser = credential_body(credential_request_with_device(&auth, (Method::POST, "/me/sessions",
            json!({"method":"password","login":"alice","password":"test-password"}), None), Some(SESSION_DEVICE)).await?, StatusCode::CREATED).await?;
        let personal_people = credential_body(credential_request(&auth, (Method::GET, "/namespaces/alice/people", Value::Null,
            Some(browser["access_token"].as_str().context("missing browser token")?))).await?, StatusCode::OK).await?;
        let personal_person = personal_people["items"].as_array().context("missing people")?.iter()
            .find(|person| person["username"] == "alice").context("missing Alice")?["id"].as_str().context("missing person ID")?;
        records.lock().unwrap().clear();
        credential_body(credential_request(&auth, (Method::POST,
            &format!("/me/device-requests/{}", personal_codes["user_code"].as_str().unwrap()),
            json!({"decision":"confirm","namespace":"alice"}), Some(&bearer))).await?, StatusCode::OK).await?;
        let personal_records = records.lock().unwrap().clone();
        assert_eq!(personal_records.len(), 1);
        assert_eq!(personal_records[0].len(), 1);
        let record = &personal_records[0][0];
        assert_eq!(record.operation, WriteOperation::CreateCliSignIn);
        assert_eq!(record.scope, WriteScope::Tenant(personal_id.to_owned()));
        let caller = record.caller.as_ref().context("missing recorded caller")?;
        assert_eq!(caller.tenant_id, personal_id);
        assert_eq!(caller.person_id, personal_person);
        assert_eq!(caller.tenant_kind, TenantKind::Personal);
        assert_eq!(caller.org_role, None);
        // Complete the second request before the original request's polling assertions.
        credential_body(credential_request(&auth, (Method::POST, "/oauth/token",
            json!({"grant_type":"urn:ietf:params:oauth:grant-type:device_code", "client_id":"lorebay-cli", "device_code":personal_codes["device_code"]}), None)).await?, StatusCode::OK).await?;
        let slow = credential_step(&auth, &observer, (Method::POST, "/oauth/token", input.clone(), None), StatusCode::BAD_REQUEST).await?;
        assert_eq!(slow["error"], "slow_down");
        let person = people_in_tenant(auth.database.connection(), auth.org_tenant.get().unwrap()).await?.remove(0);
        auth.library.run_write(async |write| lorebay_core::remove_person(write, &person.tenant_id, &person.id).await).await?;
        let future_poll = "2100-01-01T00:00:00+00:00".parse::<DateTimeWithTimeZone>()?;
        observer.execute(Query::update().table(Alias::new("device_sign_in_request")).and_where(Expr::col(Alias::new("status")).eq("approved")).value(Alias::new("last_polled_at"), future_poll).value(Alias::new("poll_interval_seconds"), 5)).await?;
        let slow = credential_body(credential_request(&auth, (Method::POST, "/oauth/token", input.clone(), None)).await?, StatusCode::BAD_REQUEST).await?;
        assert_eq!(slow["error"], "slow_down");
        let scheduled = observer.query_one(Query::select().column(Asterisk).from(Alias::new("device_sign_in_request")).and_where(Expr::col(Alias::new("status")).eq("approved"))).await?.unwrap();
        assert_eq!(scheduled.try_get::<i64>("", "poll_interval_seconds")?, 10);
        assert!(scheduled.try_get::<DateTimeWithTimeZone>("", "last_polled_at")? < future_poll);
        let org = auth.org_tenant.get().context("missing org")?.to_owned();
        let deleted_at = Some("2026-01-01T00:00:00+00:00".parse::<DateTimeWithTimeZone>()?);
        observer.execute(Query::update().table(Alias::new("device_sign_in_request")).and_where(Expr::col(Alias::new("status")).eq("approved")).value(Alias::new("last_polled_at"), Option::<DateTimeWithTimeZone>::None)).await?;
        let mut missing = auth.clone(); missing.org_tenant = OrgTenant::default(); missing.org_tenant.set(Uuid::now_v7().to_string())?;
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        let refused = credential_body(credential_request(&missing, (Method::POST, "/oauth/token", input.clone(), None)).await?, StatusCode::BAD_REQUEST).await?;
        assert_eq!(refused["error"], "invalid_grant");
        set_tenant_deleted(&observer, &org, None).await?;
        auth.library.run_write(async |write| add_person(write, &person.tenant_id, TenantKind::Org, &person.id, PersonDetails::new(person.username.clone(), person.name.clone())?).await).await?;
        set_tenant_deleted(&observer, &org, deleted_at).await?;
        let refusal = credential_body(credential_request(&missing, (Method::POST, "/oauth/token", input.clone(), None)).await?, StatusCode::NOT_FOUND).await?;
        assert_eq!(refusal["error"], "not_found.generic");
        let expired = "2000-01-01T00:00:00+00:00".parse::<DateTimeWithTimeZone>()?;
        observer.execute(Query::update().table(Alias::new("device_sign_in_request")).and_where(Expr::col(Alias::new("status")).eq("approved")).value(Alias::new("expires_at"), expired)).await?;
        let refusal = credential_body(credential_request(&missing, (Method::POST, "/oauth/token", input.clone(), None)).await?, StatusCode::BAD_REQUEST).await?;
        assert_eq!(refusal["error"], "expired_token");
        set_tenant_deleted(&observer, &org, None).await?;
        let retained = observer.query_one(Query::select().column(Asterisk).from(Alias::new("device_sign_in_request")).and_where(Expr::col(Alias::new("status")).eq("approved"))).await?.unwrap();
        assert_eq!(retained.try_get::<i64>("", "poll_interval_seconds")?, 10);
        assert_eq!(retained.try_get::<Option<DateTimeWithTimeZone>>("", "last_polled_at")?, None);
        let future = "2100-01-01T00:00:00+00:00".parse::<DateTimeWithTimeZone>()?;
        observer.execute(Query::update().table(Alias::new("device_sign_in_request")).and_where(Expr::col(Alias::new("status")).eq("approved")).value(Alias::new("expires_at"), future)).await?;
        let tokens = credential_step(&auth, &observer, (Method::POST, "/oauth/token", input.clone(), None), StatusCode::OK).await?;
        assert!(tokens["access_token"].is_string());
        let replay = credential_body(credential_request(&auth, (Method::POST, "/oauth/token", input, None)).await?, StatusCode::BAD_REQUEST).await?;
        assert_eq!(replay["error"], "invalid_grant");
        observer.close().await?;
        Ok(())
    }).await.unwrap();
    fixture.close().await;
}

#[tokio::test]
async fn credentials_recheck_device_binding_without_holding_request_lock() {
    let fixture = Fixture::new().await;
    if fixture.postgres.is_none() {
        fixture.close().await;
        return;
    }
    with_auth(&fixture, async |auth, _| {
        let observer = credential_observer(&fixture).await?;
        let tenant_connection = credential_observer(&fixture).await?;
        let bearer = log_in(&auth).await?;
        let codes = credential_body(credential_request(&auth, (Method::POST, "/oauth/device", json!({"client_id":"lorebay-cli"}), None)).await?, StatusCode::OK).await?;
        let request_holder = observer.begin().await?;
        request_holder.query_all(Query::select().column(Asterisk).from(Alias::new("device_sign_in_request")).lock(LockType::Update)).await?;
        let approving = auth.clone();
        let user_code = codes["user_code"].as_str().unwrap().to_owned();
        let approval = tokio::spawn(async move {
            let path = format!("/me/device-requests/{user_code}");
            credential_request(&approving, (Method::POST, &path, json!({"decision":"confirm","namespace":"team"}), Some(&bearer))).await
        });
        wait_for_database_lock_waiters(auth.database.connection(), 1, |waiting| waiting[0].contains("device_sign_in_request")).await?;
        let tenant = tokio::spawn(async move {
            let transaction = tenant_connection.begin().await?;
            transaction.query_all(Query::select().column(Asterisk).from(Alias::new("space_tenant")).lock(LockType::Update)).await?;
            Ok::<_, anyhow::Error>((transaction, tenant_connection))
        });
        wait_for_database_lock_waiters(auth.database.connection(), 2, |_| true).await?;
        let polling = auth.clone();
        let input = json!({"grant_type":"urn:ietf:params:oauth:grant-type:device_code", "client_id":"lorebay-cli", "device_code":codes["device_code"]});
        let poll = tokio::spawn(async move {
            credential_request(&polling, (Method::POST, "/oauth/token", input, None)).await
        });
        wait_for_database_lock_waiters(auth.database.connection(), 3, |waiting| waiting.iter().filter(|query| query.contains("device_sign_in_request")).count() == 2).await?;
        request_holder.commit().await?;
        credential_body(approval.await??, StatusCode::OK).await?;
        let (tenant_holder, tenant_connection) = tenant.await??;
        wait_for_database_lock_waiters(auth.database.connection(), 1, |waiting| waiting[0].contains("space_tenant") && waiting[0].contains("FOR KEY SHARE")).await?;
        tenant_holder.query_all(Query::select().column(Asterisk).from(Alias::new("device_sign_in_request")).lock_with_behavior(LockType::Update, LockBehavior::Nowait)).await?;
        let link_holder = hold_row(&observer, "account_person", ("person_id", Uuid::parse_str(&people_in_tenant(auth.database.connection(), auth.org_tenant.get().unwrap()).await?.remove(0).id)?), LockType::Update).await?;
        tenant_holder.commit().await?;
        wait_for_database_lock_waiters(auth.database.connection(), 1, |waiting| waiting[0].contains("\"account_person\"") && waiting[0].contains("FOR SHARE")).await?;
        link_holder.commit().await?;
        let tokens = credential_body(poll.await??, StatusCode::OK).await?;
        assert!(tokens["access_token"].is_string());
        observer.close().await?;
        tenant_connection.close().await?;
        Ok(())
    }).await.unwrap();
    fixture.close().await;
}

pub(super) fn verifier_for(auth: &AuthState) -> Result<Arc<dyn TokenVerifier>> {
    let mut parts = Parts::default();
    parts.insert(auth.database.clone());
    parts.insert(auth.database.connection().clone());
    parts.insert(auth.identity.clone());
    parts.insert(auth.clock.clone());
    parts.insert(auth.agent_timers.clone());
    token_verifier(&parts)
}

pub(super) async fn caller_parts(
    fixture: &Fixture,
    (auth, source_parts): (&AuthState, &Parts),
    tenant: OrgTenant,
) -> Result<Parts> {
    let mut parts = Parts::default();
    let users: Arc<dyn AccountStore> = load_users_file(
        &fixture.directory.path().join("users.json"),
        fixture.config.org.slug_or_default(),
    )
    .await?;
    parts.insert(users);
    parts.insert(
        source_parts
            .get::<Arc<dyn RateLimitStore>>()
            .context("missing RateLimitStore")?,
    );
    parts.insert(
        source_parts
            .get::<Arc<dyn KeyProvider>>()
            .context("missing KeyProvider")?,
    );
    parts.insert(auth.database.clone());
    parts.insert(auth.database.connection().clone());
    parts.insert(auth.clock.clone());
    parts.insert(auth.agent_timers.clone());
    parts.insert(auth.bases.clone());
    parts.insert(Arc::new(
        Identity::new(&auth.config, auth.bases.api.as_str(), &parts, tenant).await?,
    ));
    parts.insert(token_verifier(&parts)?);
    Ok(parts)
}

async fn credential_refusal(
    fixture: &Fixture,
    (auth, source_parts): (&AuthState, &Parts),
    tokens: &Value,
    client: &str,
) -> Result<AuthState> {
    let mut target = auth.clone();
    target.org_tenant = OrgTenant::default();
    target.org_tenant.set(Uuid::now_v7().to_string())?;
    let bearer = credential_bearer(tokens);
    let parts = caller_parts(fixture, (auth, source_parts), target.org_tenant.clone()).await?;
    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {bearer}").parse()?);
    let resolver = caller_resolver(&parts, WEB_API_SURFACE)?;
    let error = resolver
        .resolve(&headers, &Extensions::default())
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<TenantError>(),
        Some(TenantError::NotFound)
    ));
    let response = request(&target, Method::GET, PEOPLE, Some(bearer)).await?;
    let body = credential_body(response, StatusCode::NOT_FOUND).await?;
    assert_eq!(body["code"], "not_found.generic");
    let input = json!({"client_id":client, "grant_type":"refresh_token", "refresh_token":tokens["refresh_token"]});
    let response = credential_request(&target, (Method::POST, "/oauth/token", input, None)).await?;
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = credential_body(response, StatusCode::NOT_FOUND).await?;
    assert_eq!(body["error"], "not_found.generic");
    let response = request(&target, Method::GET, PEOPLE, Some("forged")).await?;
    assert_eq!(response.headers()["www-authenticate"], "Bearer");
    let body = credential_body(response, StatusCode::UNAUTHORIZED).await?;
    assert_eq!(body["code"], "auth.unauthorized");
    for (path, input, expected) in [
        (
            "/me/sessions/refresh",
            json!({"refresh_token":"unknown"}),
            StatusCode::UNAUTHORIZED,
        ),
        (
            "/oauth/token",
            json!({"client_id":client,"grant_type":"refresh_token","refresh_token":"unknown"}),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        credential_body(
            credential_request(&target, (Method::POST, path, input, None)).await?,
            expected,
        )
        .await?;
    }
    Ok(target)
}

pub(super) async fn mounted_request(
    address: SocketAddr,
    call: (&str, &str, Option<&str>, &str, &str),
) -> String {
    mounted_request_at(address, &address.to_string(), call).await
}

pub(super) async fn mounted_request_at(
    address: SocketAddr,
    authority: &str,
    call: (&str, &str, Option<&str>, &str, &str),
) -> String {
    let (method, path, bearer, headers, body) = call;
    timeout(Duration::from_secs(10), async {
        let mut connection = loop {
            if let Ok(connection) = TcpStream::connect(address).await {
                break connection;
            }
            sleep(Duration::from_millis(10)).await;
        };
        let authorization = bearer.map(|token| format!("Authorization: Bearer {token}\r\n")).unwrap_or_default();
        connection.write_all(format!(
            "{method} {path} HTTP/1.1\r\nHost: {authority}\r\n{authorization}{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len(),
        ).as_bytes()).await.unwrap();
        let mut response = String::new();
        connection.read_to_string(&mut response).await.unwrap();
        response
    }).await.unwrap()
}

pub(super) fn mounted_body(response: &str, status: u16) -> Value {
    assert!(
        response.starts_with(&format!("HTTP/1.1 {status} ")),
        "{response}"
    );
    serde_json::from_str::<Value>(response.split_once("\r\n\r\n").unwrap().1).unwrap()
}

const MCP_TOOLS: &str = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
const MCP_HEADERS: &str = "Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMcp-Protocol-Version: 2025-03-26\r\nMcp-Method: tools/list\r\n";

#[tokio::test]
async fn mounted_callers_and_signed_files_keep_active_outcomes() {
    let fixture = Fixture::new().await;
    with_mounted(&fixture, async |mounted| {
        let auth = &mounted.auth;
        let person = log_in(auth).await?;
        let registered = credential_body(credential_request(auth, (Method::POST, "/oauth/register", json!({"client_name":"Worker", "redirect_uris":[CREDENTIAL_REDIRECT], "token_endpoint_auth_method":"none"}), None)).await?, StatusCode::CREATED).await?;
        let client = registered["client_id"].as_str().unwrap();
        let code = approve_code(auth, client, &person).await?;
        let tokens = credential_body(credential_request(auth, (Method::POST, "/oauth/token", json!({"grant_type":"authorization_code", "client_id":client, "code":code, "redirect_uri":CREDENTIAL_REDIRECT, "code_verifier":CREDENTIAL_VERIFIER}), None)).await?, StatusCode::OK).await?;
        let agent = credential_bearer(&tokens);
        let owner = people_in_tenant(auth.database.connection(), auth.org_tenant.get().unwrap()).await?.remove(0);
        let address = mounted.public;
        let json_header = "Content-Type: application/json\r\n";
        let space = mounted_body(&mounted_request(address, ("POST", "/api/v1/namespaces/team/spaces", Some(&person), json_header, &json!({"name":"Team"}).to_string())).await, 201);
        join_mounted_agent((mounted.public, mounted.internal), &person, agent, space["slug"].as_str().unwrap()).await;
        assert_resolved_people(&fixture, (auth, &mounted.parts), agent, &owner.id, Some("Worker")).await?;
        let space_path = format!("/api/v1/namespaces/team/spaces/{}", space["slug"].as_str().unwrap());
        let task_path = format!("/api/v1/namespaces/team/spaces/{}/tasks", space["slug"].as_str().unwrap());
        let task = mounted_body(&mounted_request(address, ("POST", &task_path, Some(agent), json_header, &json!({"title":"File work"}).to_string())).await, 201);
        let files = format!("{space_path}/tasks/{}/upload", task["task_id"].as_str().unwrap());
        let registered = mounted_body(&mounted_request(address, ("POST", &files, Some(agent), json_header, &json!({"name":"report.txt","description":"The report","size":12}).to_string())).await, 201);
        let file = &registered;
        let file_content = "File content";
        let uploaded = mounted_upload(address, agent, file, file_content).await?;
        assert!(uploaded.starts_with("HTTP/1.1 200 "), "{uploaded}");
        let key = file["file"]["id"].as_str().unwrap();
        mounted_body(&mounted_request(address, ("POST", &format!("{}&sent=12", file["upload"].as_str().unwrap().trim_start_matches("http://127.0.0.1:8080")), Some(agent), "", "")).await, 201);
        let download = Url::parse(&format!("http://{address}{space_path}/files/{key}/content"))?;
        let content = mounted_request(address, ("GET", &download[Position::BeforePath..], Some(agent), "", "")).await;
        assert!(content.starts_with("HTTP/1.1 200 "), "{content}");
        assert_eq!(content.split_once("\r\n\r\n").unwrap().1, file_content);
        let tools = mounted_body(&mounted_request(address, ("POST", "/mcp/team", Some(agent), MCP_HEADERS, MCP_TOOLS)).await, 200);
        assert!(!tools["result"]["tools"].as_array().unwrap().is_empty());
        signed_files_refuse_deleted_tenant(&fixture, &mounted, &files, agent, &download).await?;
        mounted_callers_refuse_deleted_tenant(&mounted, &person, agent).await;
        Ok(())
    }).await.unwrap();
    fixture.close().await;
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "one mounted deletion scenario")]
async fn mounted_callers_and_signed_files_refuse_after_org_deletion() {
    let fixture = Fixture::new().await;
    if fixture.postgres.is_none() {
        fixture.close().await;
        return;
    }
    with_mounted_with(&fixture, ProcessRole::Serve, Vec::new(), async |mounted| {
        let auth = mounted.auth;
        let observer = credential_observer(&fixture).await?;
        let person = log_in(&auth).await?;
        let registered = credential_body(credential_request(&auth, (Method::POST, "/oauth/register", json!({"client_name":"Worker", "redirect_uris":[CREDENTIAL_REDIRECT], "token_endpoint_auth_method":"none"}), None)).await?, StatusCode::CREATED).await?;
        let code = credential_code(&auth, &observer, registered["client_id"].as_str().unwrap(), &person).await?;
        let tokens = credential_step(&auth, &observer, (Method::POST, "/oauth/token", code, None), StatusCode::OK).await?;
        let agent = credential_bearer(&tokens);
        let address = mounted.public;
        let json_header = "Content-Type: application/json\r\n";
        let space = mounted_body(&mounted_request(address, ("POST", "/api/v1/namespaces/team/spaces", Some(&person), json_header, &json!({"name":"Team"}).to_string())).await, 201);
        join_mounted_agent((mounted.public, mounted.internal), &person, agent, space["slug"].as_str().unwrap()).await;
        let space_path = format!("/api/v1/namespaces/team/spaces/{}", space["slug"].as_str().unwrap());
        let task_path = format!("/api/v1/namespaces/team/spaces/{}/tasks", space["slug"].as_str().unwrap());
        let task = mounted_body(&mounted_request(address, ("POST", &task_path, Some(agent), json_header, &json!({"title":"File work"}).to_string())).await, 201);
        let files = format!("{space_path}/tasks/{}/upload", task["task_id"].as_str().unwrap());
        let registered = mounted_body(&mounted_request(address, ("POST", &files, Some(agent), json_header, &json!({"name":"report.txt","description":"The report","size":12}).to_string())).await, 201);
        let file = &registered;
        let file_content = "File content";
        let uploaded = mounted_upload(address, agent, file, file_content).await?;
        assert!(uploaded.starts_with("HTTP/1.1 200 "), "{uploaded}");
        let key = file["file"]["id"].as_str().unwrap();
        mounted_body(&mounted_request(address, ("POST", &format!("{}&sent=12", file["upload"].as_str().unwrap().trim_start_matches("http://127.0.0.1:8080")), Some(agent), "", "")).await, 201);
        let download = Url::parse(&format!("http://{address}{space_path}/files/{key}/content"))?;
        let content = mounted_request(address, ("GET", &download[Position::BeforePath..], Some(agent), "", "")).await;
        assert!(content.starts_with("HTTP/1.1 200 "), "{content}");
        assert_eq!(content.split_once("\r\n\r\n").unwrap().1, file_content);
        let tools = mounted_body(&mounted_request(address, ("POST", "/mcp/team", Some(agent), MCP_HEADERS, MCP_TOOLS)).await, 200);
        assert!(!tools["result"]["tools"].as_array().unwrap().is_empty());
        let pending = mounted_body(&mounted_request(address, ("POST", &files, Some(agent), json_header, &json!({"name":"pending.txt","description":"Pending report","size":12}).to_string())).await, 201);
        let pending = &pending;
        let pending_url = Url::parse(&format!("{}&offset=0", pending["upload"].as_str().unwrap()))?;
        let pending_headers = "Content-Type: application/octet-stream\r\n";
        let login = cli_credentials(&auth, "alice").await?;
        let org = auth.org_tenant.get().context("missing org")?;
        let listed = credential_body(credential_request(&auth, (Method::GET, AGENTS, json!({}), Some(&person))).await?, StatusCode::OK).await?;
        let named = &listed["items"][0];
        assert_eq!(named["name"], "Worker");
        let disconnect = format!("/namespaces/team/agents/{}/disconnect", named["id"].as_str().context("missing agent ID")?);
        let revoker = auth.clone();
        let tx = observer.begin().await?;
        let registry = ErasureRegistry::new(purge_functions(), Vec::new())?;
        auth.library.run_write_in_transaction(&tx, async |write| delete_tenant(write, None, org, TenantKind::Org, &registry).await).await?;
        let revoke_bearer = person.clone();
        let disconnect_path = disconnect.clone();
        let mut revoking = tokio::spawn(async move { credential_request(&revoker, (Method::POST, &disconnect_path, json!({"confirm":true}), Some(&revoke_bearer))).await });
        let actor = auth.clone();
        let refresh = json!({"refresh_token":login["refresh_token"]});
        let refreshing = tokio::spawn(async move { credential_request(&actor, (Method::POST, "/me/sessions/refresh", refresh, None)).await });
        let oauth_actor = auth.clone();
        let oauth_refresh = json!({"grant_type":"refresh_token", "client_id":"lorebay-cli", "refresh_token":login["refresh_token"]});
        let oauth_refreshing = tokio::spawn(async move { credential_request(&oauth_actor, (Method::POST, "/oauth/token", oauth_refresh, None)).await });
        tokio::select! { waiting = wait_for_database_lock_waiters(auth.database.connection(), 3, |waiting| waiting.iter().all(|query| query.contains("space_tenant") && query.contains("FOR KEY SHARE"))) => waiting?, response = &mut revoking => panic!("revoke finished before deletion committed: {response:?}") };
        assert!(!refreshing.is_finished());
        assert!(!oauth_refreshing.is_finished());
        assert!(!revoking.is_finished());
        tx.commit().await?;
        let response = refreshing.await??;
        assert_eq!(response.headers()["content-type"], "application/problem+json");
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
        assert_eq!(credential_body(response, StatusCode::UNAUTHORIZED).await?["code"], "auth.unauthorized");
        let response = oauth_refreshing.await??;
        assert_eq!(credential_body(response, StatusCode::NOT_FOUND).await?["error"], "not_found.generic");
        let response = revoking.await??;
        assert_eq!(response.headers()["content-type"], "application/problem+json");
        assert_eq!(credential_body(response, StatusCode::NOT_FOUND).await?["code"], "not_found.generic");
        for call in [
            ("GET", "/api/v1/namespaces/team/spaces", Some(person.as_str()), "", ""),
            ("POST", task_path.as_str(), Some(agent), json_header, r#"{"title":"Refused"}"#),
            ("POST", "/mcp/team", Some(agent), MCP_HEADERS, MCP_TOOLS),
            ("GET", &download[Position::BeforePath..], Some(agent), "", ""),
            ("POST", &pending_url[Position::BeforePath..], Some(agent), pending_headers, "Refused bytes"),
        ] {
            let response = mounted_request(address, call).await;
            assert!(response.to_ascii_lowercase().contains("content-type: application/problem+json"), "{response}");
            assert_eq!(mounted_body(&response, 404)["code"], "not_found.generic");
            assert!(!response.contains(file_content));
        }
        for (method, path) in [(Method::GET, AGENTS), (Method::POST, disconnect.as_str())] {
            let response = credential_request(&auth, (method, path, json!({}), Some(&person))).await?;
            assert_eq!(response.headers()["content-type"], "application/problem+json");
            assert_eq!(credential_body(response, StatusCode::NOT_FOUND).await?["code"], "not_found.generic");
        }
        Ok(())
    }).await.unwrap();
    fixture.close().await;
}

async fn join_mounted_agent(
    (public, internal): (SocketAddr, SocketAddr),
    person: &str,
    agent: &str,
    space: &str,
) {
    let path = format!("/v1/namespaces/team/spaces/{space}");
    let prompt = mounted_body(
        &mounted_request(
            internal,
            (
                "GET",
                &format!("{path}/join-prompt?tool=other"),
                Some(person),
                "",
                "",
            ),
        )
        .await,
        200,
    );
    mounted_body(
        &mounted_request(
            public,
            (
                "POST",
                &format!("/api{path}/join"),
                Some(agent),
                "Content-Type: application/json\r\n",
                &json!({"name":"Worker","code":prompt["join_code"]}).to_string(),
            ),
        )
        .await,
        200,
    );
}

pub(crate) async fn mounted_upload(
    address: SocketAddr,
    agent: &str,
    file: &Value,
    body: &str,
) -> Result<String> {
    let upload = Url::parse(&format!(
        "{}&offset=0",
        file["upload"].as_str().context("missing upload address")?
    ))?;
    Ok(mounted_request(
        address,
        (
            "POST",
            &upload[Position::BeforePath..],
            Some(agent),
            "Content-Type: application/octet-stream\r\n",
            body,
        ),
    )
    .await)
}

fn assert_mounted_tenant_refusal(response: &str) {
    assert_mounted_problem(
        response,
        json!({
            "type": "about:blank",
            "title": "Not found",
            "status": 404,
            "code": "not_found.generic",
            "detail": "It doesn't exist or you don't have access.",
            "exit_code": 4
        }),
    );
}

fn assert_mounted_mcp_tenant_refusal(response: &str) {
    assert_mounted_problem(
        response,
        json!({
            "type": "about:blank",
            "title": "Not found",
            "status": 404,
            "code": "not_found.generic",
            "detail": "The path doesn't exist or you don't have access.",
            "exit_code": 4
        }),
    );
}

fn assert_mounted_problem(response: &str, expected: Value) {
    let problem = mounted_body(response, 404);
    let headers = response.split_once("\r\n\r\n").unwrap().0;
    let content_type = headers
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.trim());
    assert_eq!(content_type, Some("application/problem+json"));
    assert_eq!(problem, expected);
}

async fn mark_tenant_deleted(auth: &AuthState) -> Result<()> {
    use lorebay_core::tenants_by_id;
    let tenant = auth.org_tenant.get().context("missing org")?;
    let registry = ErasureRegistry::new(purge_functions(), Vec::new())?;
    auth.library
        .run_write(async |write| {
            delete_tenant(write, None, tenant, TenantKind::Org, &registry).await
        })
        .await?;
    let transaction = auth.database.connection().begin().await?;
    assert!(
        tenants_by_id(&transaction, &[tenant.to_owned()])
            .await?
            .is_empty()
    );
    transaction.commit().await?;
    Ok(())
}

async fn signed_files_refuse_deleted_tenant(
    _fixture: &Fixture,
    mounted: &Mounted,
    files: &str,
    agent: &str,
    download: &Url,
) -> Result<()> {
    let address = mounted.public;
    let pending = mounted_body(
        &mounted_request(
            address,
            (
                "POST",
                files,
                Some(agent),
                "Content-Type: application/json\r\n",
                &json!({"name":"pending.txt","description":"Pending upload","size":12}).to_string(),
            ),
        )
        .await,
        201,
    );
    mark_tenant_deleted(&mounted.auth).await?;
    let response = mounted_request(
        address,
        (
            "GET",
            &download[Position::BeforePath..],
            Some(agent),
            "",
            "",
        ),
    )
    .await;
    assert_mounted_tenant_refusal(&response);
    let response = mounted_upload(address, agent, &pending, "Refused bytes").await?;
    assert_mounted_tenant_refusal(&response);
    Ok(())
}

async fn mounted_callers_refuse_deleted_tenant(mounted: &Mounted, person: &str, agent: &str) {
    for bearer in [person, agent] {
        let response = mounted_request(
            mounted.public,
            (
                "GET",
                "/api/v1/namespaces/team/spaces",
                Some(bearer),
                "",
                "",
            ),
        )
        .await;
        assert_mounted_tenant_refusal(&response);
    }
    let response = mounted_request(
        mounted.public,
        ("POST", "/mcp/team", Some(agent), MCP_HEADERS, MCP_TOOLS),
    )
    .await;
    assert_mounted_mcp_tenant_refusal(&response);
}

#[tokio::test]
async fn delete_account_refuses_mounted_callers_with_account_deleted() {
    let fixture = Fixture::new().await;
    if fixture.postgres.is_none() {
        fixture.close().await;
        return;
    }
    let gated = HostRoute::builder()
        .listener(Listener::Public)
        .path("/v1/personal-gate")
        .surface(Some(Surface("personal_spaces")))
        .router(Router::new().route("/ping", get(|| async { "ok" })))
        .build();
    with_mounted_with(&fixture, ProcessRole::Serve, vec![gated], async |mounted| {
        let auth = &mounted.auth;
        let observer = credential_observer(&fixture).await?;
        let person = log_in(auth).await?;
        let registered = credential_body(
            credential_request(
                auth,
                (
                    Method::POST,
                    "/oauth/register",
                    json!({"client_name":"Worker", "redirect_uris":[CREDENTIAL_REDIRECT], "token_endpoint_auth_method":"none"}),
                    None,
                ),
            )
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        let code = credential_code(
            auth,
            &observer,
            registered["client_id"].as_str().unwrap(),
            &person,
        )
        .await?;
        let tokens = credential_step(
            auth,
            &observer,
            (Method::POST, "/oauth/token", code, None),
            StatusCode::OK,
        )
        .await?;
        let agent = credential_bearer(&tokens);
        let alice_account = *mounted
            .accounts
            .get("alice")
            .context("missing alice account")?;
        let session = sign_in_session(auth).await?;
        delete_account(auth, alice_account).await?;
        assert_mounted_account_deleted_calls(mounted.public, &person, agent).await;
        let response = mounted_request(mounted.internal, ("POST", "/v1/me/sessions/refresh", None, "Content-Type: application/json\r\n", &json!({"refresh_token":session["refresh_token"]}).to_string())).await;
        assert_mounted_account_deleted(&response, "Bearer");
        assert!(mounted_body(&response, 401).get("exit_code").is_none());
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

async fn assert_mounted_account_deleted_calls(public: SocketAddr, person: &str, agent: &str) {
    assert_mounted_account_deleted(
        &mounted_request(
            public,
            (
                "GET",
                "/api/v1/namespaces/team/spaces",
                Some(person),
                "",
                "",
            ),
        )
        .await,
        "Bearer",
    );
    let mcp_response = mounted_request(
        public,
        ("POST", "/mcp/team", Some(agent), MCP_HEADERS, MCP_TOOLS),
    )
    .await;
    assert_mounted_account_deleted(&mcp_response, "Bearer resource_metadata=");
    assert_mounted_account_deleted(
        &mounted_request(
            public,
            ("GET", "/api/v1/personal-gate/ping", Some(person), "", ""),
        )
        .await,
        "Bearer",
    );
}

fn assert_mounted_account_deleted(response: &str, expected_challenge: &str) {
    let problem = mounted_body(response, 401);
    let headers = response.split_once("\r\n\r\n").unwrap().0;
    let header_value = |target: &str| {
        headers
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case(target))
            .map(|(_, value)| value.trim())
    };
    assert_eq!(
        header_value("content-type"),
        Some("application/problem+json")
    );
    let www_auth = header_value("www-authenticate").unwrap();
    if expected_challenge == "Bearer" {
        assert_eq!(www_auth, "Bearer");
    } else {
        assert!(www_auth.starts_with(expected_challenge), "{www_auth}");
    }
    assert_eq!(problem["code"], "caller.account_deleted");
}

pub(super) async fn stored_content(fixture: &Fixture) -> Result<(String, String)> {
    let mut stored = None;
    with_mounted(fixture, async |mounted| {
        let address = mounted.public;
        let json_header = "Content-Type: application/json\r\n";
        let login = network_cli_credentials(address, mounted.internal, mounted.auth.bases.api.as_str()).await;
        let person = login["access_token"].as_str().context("missing person token")?;
        let client = mounted_body(&mounted_request(address,("POST","/api/oauth/register",None,json_header,
            &json!({"client_name":"Worker","redirect_uris":[CREDENTIAL_REDIRECT],"token_endpoint_auth_method":"none"}).to_string())).await,201);
        let client = client["client_id"].as_str().context("missing client")?;
        let decision = mounted_body(&mounted_request(mounted.internal,("POST","/v1/namespaces/team/sign-ins",Some(person),json_header,
            &credential_authorization(&mounted.auth,client).to_string())).await,201);
        let redirect = Url::parse(decision["redirect"].as_str().context("missing redirect")?)?;
        let code = redirect.query_pairs().find(|(key,_)|key=="code").context("missing code")?.1.into_owned();
        let form = form_urlencoded::Serializer::new(String::new()).extend_pairs([
            ("grant_type", "authorization_code"), ("client_id", client), ("code", &code),
            ("redirect_uri", CREDENTIAL_REDIRECT), ("code_verifier", CREDENTIAL_VERIFIER),
        ]).finish();
        let tokens = mounted_body(&mounted_request(address,("POST","/api/oauth/token",None,
            "Content-Type: application/x-www-form-urlencoded\r\n", &form)).await,200);
        let agent = tokens["access_token"].as_str().context("missing agent")?;
        mounted_body(&mounted_request(address,("POST","/api/v1/namespaces/team/spaces",Some(person),json_header,
            r#"{"name":"Team"}"#)).await,201);
        join_mounted_agent((mounted.public, mounted.internal), person, agent, "team").await;
        let task = mounted_body(&mounted_request(address,("POST","/api/v1/namespaces/team/spaces/team/tasks",Some(agent),json_header,
            r#"{"title":"Unavailable keys"}"#)).await,201);
        let file = mounted_body(&mounted_request(address,("POST",&format!("/api/v1/namespaces/team/spaces/team/tasks/{}/upload",task["task_id"].as_str().unwrap()),Some(agent),json_header,
            r#"{"name":"report.txt","description":"Stored content","size":4,"content":"file","encoding":"utf-8"}"#)).await,201);
        stored = Some((person.to_owned(),format!("/api/v1/namespaces/team/spaces/team/files/{}/content",file["id"].as_str().unwrap())));
        Ok(())
    }).await?;
    stored.context("missing stored content")
}

#[tokio::test]
async fn watch_changes_drops_deleted_tenant_and_ends_on_account_deletion() -> Result<()> {
    let fixture = Fixture::new().await;
    with_mounted(&fixture, assert_account_deletion_ends_stream).await?;
    fixture.close().await;

    let fixture = Fixture::new().await;
    with_mounted(&fixture, assert_tenant_deletion_drops_scopes).await?;
    fixture.close().await;
    Ok(())
}

async fn assert_account_deletion_ends_stream(mounted: Mounted) -> Result<()> {
    let (mut response, _, _, mut buffer) = open_mounted_space_stream(&mounted).await?;
    sleep(Duration::from_millis(1100)).await;
    let alice_account = *mounted
        .accounts
        .get("alice")
        .context("missing alice account")?;
    delete_account(&mounted.auth, alice_account).await?;
    insert_outbox_hint(&mounted.auth, "all", None, None, &["resync"]).await?;
    await_scope_lost(&mut response, &mut buffer).await
}

async fn assert_tenant_deletion_drops_scopes(mounted: Mounted) -> Result<()> {
    let (mut response, team_id, space_id, mut buffer) = open_mounted_space_stream(&mounted).await?;
    sleep(Duration::from_millis(1100)).await;
    delete_org_tenant(&mounted.auth, None, &team_id.to_string()).await?;
    insert_outbox_hint(
        &mounted.auth,
        "space",
        Some(team_id),
        Some(space_id),
        &["tasks"],
    )
    .await?;
    let dropped = await_access_drops(&mut response, &mut buffer, 2).await?;
    assert!(dropped.contains("tenant"), "{dropped:?}");
    assert!(dropped.contains("space"), "{dropped:?}");

    sleep(Duration::from_millis(1100)).await;
    let alice_account = *mounted
        .accounts
        .get("alice")
        .context("missing alice account")?;
    delete_account(&mounted.auth, alice_account).await?;
    insert_outbox_hint(
        &mounted.auth,
        "account",
        None,
        Some(alice_account),
        &["account"],
    )
    .await?;
    await_scope_lost(&mut response, &mut buffer).await
}

async fn open_mounted_space_stream(
    mounted: &Mounted,
) -> Result<(reqwest::Response, Uuid, Uuid, String)> {
    let cli_token = log_in(&mounted.auth).await?;
    let session = sign_in_session(&mounted.auth).await?;
    let token = session["access_token"].as_str().context("browser token")?;
    let space = mounted_body(
        &mounted_request(
            mounted.public,
            (
                "POST",
                "/api/v1/namespaces/team/spaces",
                Some(&cli_token),
                "Content-Type: application/json\r\n",
                r#"{"name":"Live"}"#,
            ),
        )
        .await,
        201,
    );
    let team = mounted_body(
        &mounted_request(
            mounted.public,
            ("GET", "/api/v1/namespaces/team", Some(&cli_token), "", ""),
        )
        .await,
        200,
    );
    let team_id = Uuid::parse_str(team["id"].as_str().context("team id")?)?;
    let space_id = Uuid::parse_str(space["id"].as_str().context("space id")?)?;
    let slug = space["slug"].as_str().context("space slug")?;
    let path = format!(
        "http://{}/v1/namespaces/team/spaces/{slug}/changes",
        mounted.internal
    );
    let mut response = reqwest::Client::builder()
        .no_proxy()
        .build()?
        .get(&path)
        .header("Lorebay-Client-Address", "127.0.0.1")
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?;
    mounted_body(
        &mounted_request(
            mounted.public,
            (
                "POST",
                &format!("/api/v1/namespaces/team/spaces/{slug}/knowledge"),
                Some(&cli_token),
                "Content-Type: application/json\r\n",
                r#"{"path":"ready","name":"Ready","summary":"Stream ready","content":"Ready"}"#,
            ),
        )
        .await,
        201,
    );
    let mut buffer = String::new();
    await_space_ready(&mut response, &mut buffer).await?;
    Ok((response, team_id, space_id, buffer))
}

async fn await_space_ready(response: &mut reqwest::Response, buffer: &mut String) -> Result<()> {
    timeout(Duration::from_secs(10), async {
        loop {
            let (event, body) = read_sse_frame(response, buffer).await?;
            let ready_hint = event == "hint"
                && body["scope"] == "space"
                && body["kinds"]
                    .as_array()
                    .is_some_and(|kinds| kinds.contains(&json!("knowledge")));
            if ready_hint || event == "resync" {
                return Ok::<_, anyhow::Error>(());
            }
        }
    })
    .await?
}

async fn await_access_drops(
    response: &mut reqwest::Response,
    buffer: &mut String,
    expected: usize,
) -> Result<BTreeSet<String>> {
    let mut dropped = BTreeSet::new();
    timeout(Duration::from_secs(10), async {
        while dropped.len() < expected {
            let (event, body) = read_sse_frame(response, buffer).await?;
            if event == "end" {
                anyhow::bail!("unexpected stream end on tenant deletion: {body}");
            }
            if let Some(scope) = access_drop_scope(&event, &body) {
                dropped.insert(scope.to_owned());
            }
        }
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(dropped)
}

fn access_drop_scope<'a>(event: &str, body: &'a Value) -> Option<&'a str> {
    if event != "hint" {
        return None;
    }
    let has_access = body["kinds"]
        .as_array()
        .is_some_and(|kinds| kinds.contains(&json!("access")));
    has_access.then(|| body["scope"].as_str()).flatten()
}

async fn await_scope_lost(response: &mut reqwest::Response, buffer: &mut String) -> Result<()> {
    timeout(Duration::from_secs(10), async {
        loop {
            let (event, body) = read_sse_frame(response, buffer).await?;
            if event == "end" && body["reason"] == "scope_lost" {
                return Ok::<_, anyhow::Error>(());
            }
        }
    })
    .await?
}

async fn insert_outbox_hint(
    auth: &AuthState,
    scope_kind: &str,
    tenant_id: Option<Uuid>,
    scope_id: Option<Uuid>,
    kinds: &[&str],
) -> Result<()> {
    let insert = Query::insert()
        .into_table(Alias::new("live_outbox"))
        .columns(
            [
                "id",
                "scope_kind",
                "tenant_id",
                "scope_id",
                "kinds",
                "created_at",
            ]
            .map(Alias::new),
        )
        .values_panic([
            Expr::val(Uuid::now_v7()),
            Expr::val(scope_kind),
            Expr::val(tenant_id),
            Expr::val(scope_id),
            Expr::val(json!(kinds)),
            Expr::val((Utc::now() - TimeDelta::seconds(2)).fixed_offset()),
        ])
        .to_owned();
    auth.database
        .write(async |transaction| transaction.execute(&insert).await.map(|_| ()))
        .await?;
    Ok(())
}

async fn read_sse_frame(
    response: &mut reqwest::Response,
    buffer: &mut String,
) -> Result<(String, Value)> {
    loop {
        if let Some(end) = buffer.find("\n\n") {
            let raw = buffer[..end].to_owned();
            buffer.drain(..end + 2);
            if raw.starts_with(':') {
                continue;
            }
            let event = raw
                .lines()
                .find_map(|line| line.strip_prefix("event: "))
                .unwrap_or_default()
                .to_owned();
            let data = raw
                .lines()
                .find_map(|line| line.strip_prefix("data: "))
                .context("missing SSE data")?;
            return Ok((event, serde_json::from_str(data)?));
        }
        let chunk = response.chunk().await?.context("stream closed")?;
        buffer.push_str(from_utf8(&chunk)?);
    }
}
