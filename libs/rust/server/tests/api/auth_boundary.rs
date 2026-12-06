use std::fs;
use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::response::Response;
use lorebay_auth::{
    AuthState, FileUserStore, Identity, OrgTenant, UserStore, WEB_API_SURFACE, begin_org_write,
    caller_resolver, hash_password, sync_people,
};
use lorebay_core::{
    Caller, NewSpace, PersonDetails, SpaceRole, TenantKind, WriteOperation, WriteScope, add_person,
    create_space_as_owner, people_in_tenant, read_role, resolve_space,
};
use lorebay_database::{Database, DatabaseOptions, is_database_timeout};
use lorebay_server::{Server, ServerCommand};
use lorebay_types::Parts;
use sea_orm::sea_query::{Alias, Asterisk, Func, Query};
use sea_orm::{ConnectionTrait, DbBackend, TransactionTrait};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tower::ServiceExt;
use tracing::instrument::WithSubscriber;
use uuid::Uuid;

use crate::helpers::{
    Fixture, Records, WriteBoundary, assert_sqlite_busy, recording_library,
    set_sqlite_busy_timeout, start_then_stop, wait_for_database_lock_waiters,
    wait_for_person_tenant_lock,
};

const PASSWORD: &str = "test-password";

#[tokio::test]
async fn sync_people_refuses_empty_snapshot_without_removing_people_or_credentials() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |auth| {
        let token = log_in(&auth).await?;
        let tenant_id = auth.org_tenant.get().context("missing org")?;
        let transaction = auth.database.connection().begin().await?;
        let people = people_in_tenant(&transaction, tenant_id).await?;
        assert_eq!(people.len(), 1);
        let person_id = people[0].id.clone();
        transaction.commit().await?;
        let caller = Caller {
            person_id: person_id.clone(),
            tenant_id: tenant_id.to_owned(),
            agent_name: None,
            tenant_kind: TenantKind::Org,
        };
        let space = create_space_as_owner(
            &auth.library,
            &caller,
            NewSpace::new("Team".into(), "Shared work".into())?,
        )
        .await?;
        let error = sync_people(&auth, &EmptyUsers, tenant_id)
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("user store returned no usernames"));
        let transaction = auth.database.connection().begin().await?;
        let people = people_in_tenant(&transaction, tenant_id).await?;
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].id, person_id);
        assert_eq!(people[0].removed_at, None);
        let reference = resolve_space(&transaction, &caller, &space.key).await?;
        assert_eq!(
            read_role(&transaction, &person_id, &reference.id).await?,
            Some(SpaceRole::Owner)
        );
        transaction.commit().await?;
        let response = request(&auth, Method::GET, "/users", Some(&token)).await?;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = serde_json::from_slice(&to_bytes(response.into_body(), 65536).await?)?;
        assert_eq!(body["data"][0]["username"], "alice");
        auth.database.connection().clone().close().await?;
        let error = sync_people(&auth, &EmptyUsers, tenant_id)
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("user store returned no usernames"));
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

#[tokio::test]
async fn person_bearer_is_unauthorized_without_org_even_when_database_is_closed() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |mut auth| {
        let token = log_in(&auth).await?;
        let mut parts = Parts::default();
        let users: Arc<dyn UserStore> =
            Arc::new(FileUserStore::load(&fixture.directory.path().join("users.json")).await?);
        parts.insert(users);
        parts.insert(auth.rate_limits.clone());
        let org_tenant = OrgTenant::default();
        auth.identity = Arc::new(Identity::new(
            &auth.config,
            &auth.public_url,
            fixture.directory.path(),
            &parts,
            org_tenant.clone(),
        )?);
        auth.org_tenant = org_tenant;
        parts.insert(auth.identity.clone());
        parts.insert(auth.database.connection().clone());
        let resolver = caller_resolver(&parts, WEB_API_SURFACE)?;
        auth.database.connection().clone().close().await?;
        let response = request(&auth, Method::GET, "/users", Some(&token)).await?;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
        let body: Value = serde_json::from_slice(&to_bytes(response.into_body(), 65536).await?)?;
        assert_eq!(body["code"], "auth.unauthorized");
        let mut headers = HeaderMap::new();
        headers.insert("authorization", format!("Bearer {token}").parse()?);
        assert!(resolver.resolve(&headers).await?.is_none());
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

#[derive(Debug)]
struct EmptyUsers;

impl UserStore for EmptyUsers {
    fn usernames(&self) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn verify(&self, _username: &str, _password: &str) -> Result<bool> {
        Ok(false)
    }
}

async fn with_auth(
    fixture: &Fixture,
    run: impl AsyncFnOnce(AuthState) -> Result<()>,
) -> Result<()> {
    let path = fixture.directory.path().join("users.json");
    fs::write(
        &path,
        json!([{"username":"alice", "password_hash":hash_password(PASSWORD)?.expose()}])
            .to_string(),
    )?;
    let mut config = fixture.config.clone();
    config.users_file = Some(path);
    config.listen_address = "127.0.0.1:0".parse()?;
    config.internal_listen_address = Some("127.0.0.1:0".parse()?);
    config.render_listen_address = Some("127.0.0.1:0".parse()?);
    let (send_auth, receive_auth) = oneshot::channel();
    let builder = Server::builder(config).workers(vec![Box::new(move |parts, _| {
        send_auth
            .send(lorebay_auth::state(parts)?)
            .map_err(|_| anyhow::anyhow!("auth receiver closed"))?;
        Ok(Box::pin(async {}))
    })]);
    let serving = tokio::spawn(builder.command(ServerCommand::Serve).run());
    let result = match receive_auth.await {
        Ok(auth) => run(auth).await,
        Err(error) => {
            serving.await??;
            return Err(error.into());
        }
    };
    serving.abort();
    match serving.await {
        Ok(result) => result?,
        Err(error) if error.is_cancelled() => {}
        Err(error) => return Err(error.into()),
    }
    result
}

async fn log_in(auth: &AuthState) -> Result<String> {
    let response = request(auth, Method::POST, "/sign-in", None).await?;
    anyhow::ensure!(response.status() == StatusCode::OK, "sign-in failed");
    let body: Value = serde_json::from_slice(&to_bytes(response.into_body(), 65536).await?)?;
    Ok(body["data"]["access_token"]
        .as_str()
        .context("missing access token")?
        .to_owned())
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
        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
        .header("content-type", "application/json");
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let request = request.body(Body::from(
        json!({"username":"alice", "password":PASSWORD}).to_string(),
    ))?;
    Ok(lorebay_auth::routes()
        .with_state(auth.clone())
        .oneshot(request)
        .await?)
}

#[tokio::test]
async fn overlapping_syncs_keep_one_person_id_per_username() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |auth| {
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
        let actors = [
            sync_actor(&fixture, &auth, &options, &records).await?,
            sync_actor(&fixture, &auth, &options, &records).await?,
        ];
        let databases = actors.each_ref().map(|actor| actor.database.clone());
        let boundary = WriteBoundary::default();
        let transaction = begin_org_write(&auth.database).await?;
        let bob_id = Uuid::now_v7().to_string();
        auth.library
            .run_write_in_transaction(&transaction, async |write| {
                add_person(
                    write,
                    &tenant_id,
                    TenantKind::Org,
                    &bob_id,
                    PersonDetails::new("bob".into(), "bob".into())?,
                )
                .await
            })
            .await?;
        let syncing = actors.map(|actor| {
            let tenant_id = tenant_id.clone();
            tokio::spawn(
                async move { sync_people(&actor, &Snapshot, &tenant_id).await }
                    .with_subscriber(boundary.dispatch()),
            )
        });
        if observer.get_database_backend() == DbBackend::Postgres {
            wait_for_database_lock_waiters(&observer, 2).await?;
        } else {
            boundary.wait(2).await?;
        }
        assert!(syncing.iter().all(|task| !task.is_finished()));
        auth.database.commit_write(transaction).await?;
        for task in syncing {
            task.await??;
        }
        assert_synced_people(&auth, &tenant_id, &bob_id).await?;
        assert_overlap_records(&records);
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

#[derive(Debug)]
struct Snapshot;

impl UserStore for Snapshot {
    fn usernames(&self) -> Result<Vec<String>> {
        Ok(["alice", "bob", "carol"].map(str::to_owned).to_vec())
    }

    fn verify(&self, _username: &str, _password: &str) -> Result<bool> {
        Ok(false)
    }
}

async fn assert_synced_people(auth: &AuthState, tenant_id: &str, bob_id: &str) -> Result<()> {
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
        if username == "bob" {
            assert_eq!(matching[0].id, bob_id);
        }
    }
    transaction.commit().await?;
    Ok(())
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
    with_auth(&fixture, async |auth| {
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

#[derive(Debug)]
struct WithoutAlice;

impl UserStore for WithoutAlice {
    fn usernames(&self) -> Result<Vec<String>> {
        Ok(vec!["bob".into(), "carol".into()])
    }
    fn verify(&self, _username: &str, _password: &str) -> Result<bool> {
        Ok(false)
    }
}

#[tokio::test]
async fn sync_people_forwards_add_remove_and_restore_records_with_original_effects() {
    use crate::helpers::{Records, recording_library, rollback_library};
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |mut auth| {
        let token = log_in(&auth).await?;
        let tenant = auth.org_tenant.get().context("missing org")?.to_owned();
        let transaction = auth.database.connection().begin().await?;
        let alice = people_in_tenant(&transaction, &tenant).await?.remove(0);
        transaction.commit().await?;
        let caller = Caller {
            person_id: alice.id.clone(),
            tenant_id: tenant.clone(),
            agent_name: None,
            tenant_kind: TenantKind::Org,
        };
        let space = create_space_as_owner(
            &auth.library,
            &caller,
            NewSpace::new("Team".into(), "Work".into())?,
        )
        .await?;
        let records = Records::default();
        auth.library = recording_library(&fixture, &auth.database, records.clone()).await?;
        sync_people(&auth, &Snapshot, &tenant).await?;
        assert_eq!(records.lock().unwrap().len(), 2);
        sync_people(&auth, &Snapshot, &tenant).await?;
        assert_eq!(records.lock().unwrap().len(), 2);
        let library = auth.library.clone();
        auth.library = rollback_library(&fixture, &auth.database, records.clone()).await?;
        let error = sync_people(&auth, &WithoutAlice, &tenant)
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("commit refused by host adapter"));
        assert_eq!(records.lock().unwrap().len(), 2);
        assert_sync_active(&auth, &caller, &space.key, &token).await?;
        auth.library = library;
        remove_and_restore(&auth, &caller, &space.key, &token, alice.created_at).await?;
        assert_sync_records(&records, &tenant, &alice.id);
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

fn assert_sync_records(records: &Records, tenant: &str, alice: &str) {
    let committed = records.lock().unwrap().clone();
    assert_eq!(committed.len(), 5);
    for (record, (operation, person)) in committed.iter().map(|records| &records[0]).zip([
        (WriteOperation::AddPerson, None),
        (WriteOperation::AddPerson, None),
        (WriteOperation::ChangePerson, Some(alice)),
        (WriteOperation::RemovePerson, Some(alice)),
        (WriteOperation::AddPerson, Some(alice)),
    ]) {
        assert_eq!(record.operation, operation);
        assert_eq!(record.scope, WriteScope::Tenant(tenant.to_owned()));
        assert!(record.caller.is_none());
        assert_eq!(record.refs[0].record.as_ref().unwrap().kind, "person");
        if let Some(person) = person {
            assert_eq!(
                record.refs[0].record.as_ref().unwrap().id.to_string(),
                person
            );
        }
    }
}

fn assert_overlap_records(records: &Records) {
    let committed = records.lock().unwrap().clone();
    assert_eq!(committed.iter().flatten().count(), 1);
    assert_eq!(
        committed
            .iter()
            .filter(|records| records.is_empty())
            .count(),
        3
    );
    assert_eq!(
        committed.iter().flatten().next().unwrap().operation,
        WriteOperation::AddPerson
    );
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

async fn remove_and_restore(
    auth: &AuthState,
    caller: &Caller,
    space: &str,
    token: &str,
    created_at: i64,
) -> Result<()> {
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
    sync_people(auth, &WithoutAlice, &caller.tenant_id).await?;
    assert_sync_access(auth, caller, space, token, None).await?;
    sync_people(auth, &Snapshot, &caller.tenant_id).await?;
    let transaction = auth.database.connection().begin().await?;
    let reference = resolve_space(&transaction, caller, space).await?;
    let restored = people_in_tenant(&transaction, &caller.tenant_id)
        .await?
        .into_iter()
        .find(|person| person.id == caller.person_id)
        .context("missing restored person")?;
    assert_eq!(restored.created_at, created_at);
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
        request(auth, Method::GET, "/users", Some(token))
            .await?
            .status(),
        role.map_or(StatusCode::UNAUTHORIZED, |_| StatusCode::OK)
    );
    Ok(())
}

#[tokio::test]
async fn sync_people_removes_active_duplicate_and_refuses_ambiguous_startup() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |mut auth| {
        let tenant = auth.org_tenant.get().context("missing org")?.to_owned();
        let _original_token = log_in(&auth).await?;
        let (original, removed) = remove_original_alice(&auth, &tenant).await?;
        let retained = sign_in_rows(&auth).await?;
        assert_eq!(retained.len(), 1);
        assert_eq!(retained[0]["account_id"], original.id);
        let id = "019b0200-0000-7000-8000-000000000001".to_owned();
        auth.library
            .run_write(async |write| add_org_alice(write, &tenant, &id, "Replacement Alice").await)
            .await?;
        let token = log_in(&auth).await?;
        assert_duplicate_fixture(&auth, &original, &id, &retained).await?;
        let caller = Caller {
            person_id: id.clone(),
            tenant_id: tenant.clone(),
            agent_name: None,
            tenant_kind: TenantKind::Org,
        };
        let space = create_space_as_owner(
            &auth.library,
            &caller,
            NewSpace::new("Team".into(), "Work".into())?,
        )
        .await?;
        let records = Records::default();
        auth.library = recording_library(&fixture, &auth.database, records.clone()).await?;
        sync_people(&auth, &WithoutAlice, &tenant).await?;
        assert_sync_access(&auth, &caller, &space.key, &token, None).await?;
        assert_sync_history(&auth, &original, &removed).await?;
        assert_credentials(&auth, &retained).await?;
        assert_ambiguous_startup(&fixture, &auth, &tenant, &retained).await?;
        assert_sync_access(&auth, &caller, &space.key, &token, None).await?;
        assert_eq!(
            records
                .lock()
                .unwrap()
                .iter()
                .flatten()
                .filter(|r| r.operation == WriteOperation::RemovePerson)
                .count(),
            1
        );
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

async fn assert_ambiguous_startup(
    fixture: &Fixture,
    auth: &AuthState,
    tenant: &str,
    retained: &[Value],
) -> Result<()> {
    let facts = |people: Vec<lorebay_core::Person>| {
        people
            .into_iter()
            .map(|p| (p.id, p.username, p.name, p.created_at, p.removed_at, p.left))
            .collect::<Vec<_>>()
    };
    let before = facts(people_in_tenant(auth.database.connection(), tenant).await?);
    let mut config = fixture.config.clone();
    config.users_file = Some(fixture.directory.path().join("users.json"));
    let error = start_then_stop(config).await.unwrap_err();
    let diagnostic = format!("{error:#}");
    assert!(diagnostic.contains("alice"), "{diagnostic}");
    assert!(diagnostic.contains("ambiguous restoration"), "{diagnostic}");
    assert_eq!(
        facts(people_in_tenant(auth.database.connection(), tenant).await?),
        before
    );
    assert_credentials(auth, retained).await?;
    Ok(())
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
                "random_id": row.try_get::<Uuid>("", "random_id")?,
                "refresh_token_hash": row.try_get::<String>("", "refresh_token_hash")?,
                "created_at": row.try_get::<DateTimeWithTimeZone>("", "created_at")?,
                "expires_at": row.try_get::<DateTimeWithTimeZone>("", "expires_at")?
            }))
        })
        .collect()
}

async fn assert_credentials(auth: &AuthState, retained: &[Value]) -> Result<()> {
    assert_eq!(sign_in_rows(auth).await?, retained);
    use sea_orm::sea_query::{Expr, ExprTrait};
    for table in ["agent_sign_in", "oauth_code", "device_sign_in_request"] {
        let row = auth
            .database
            .connection()
            .query_one(
                Query::select()
                    .expr(Expr::value(1).count())
                    .from(Alias::new(table)),
            )
            .await?
            .context("missing credential count")?;
        assert_eq!(row.try_get_by_index::<i64>(0)?, 0, "{table}");
    }
    Ok(())
}

async fn assert_duplicate_fixture(
    auth: &AuthState,
    original: &lorebay_core::Person,
    id: &str,
    retained: &[Value],
) -> Result<()> {
    let people = people_in_tenant(auth.database.connection(), &original.tenant_id).await?;
    assert_eq!(
        people.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        [id, original.id.as_str()]
    );
    assert!(people[0].removed_at.is_none());
    assert!(people[1].removed_at.is_some());
    let sign_ins = sign_in_rows(auth).await?;
    assert_eq!(sign_ins.len(), 2);
    assert!(sign_ins.iter().any(|row| row["account_id"] == id));
    assert!(sign_ins.contains(&retained[0]));

    Ok(())
}

#[tokio::test]
async fn sync_people_keeps_active_identity_after_direct_person_writer_commits() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |auth| {
        let tenant = auth.org_tenant.get().context("missing org")?.to_owned();
        let (original, removed) = remove_original_alice(&auth, &tenant).await?;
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
        let users = FileUserStore::load(&fixture.directory.path().join("users.json")).await?;
        if observer.get_database_backend() == DbBackend::Sqlite {
            set_sqlite_busy_timeout(actor.database.connection(), 0).await?;
        }
        let id = Uuid::now_v7().to_string();
        let (transaction, outcome) = begin_direct_alice(&auth, &tenant, &id).await?;
        let syncing = sync_against_writer(actor, users, &observer, &tenant).await?;
        auth.library
            .finish_write(
                transaction,
                &outcome.records,
                Some(outcome.pending_deletions),
            )
            .await?;
        syncing.await??;
        assert_sync_history(&auth, &original, &removed).await?;
        assert_sync_keeps_person(&auth, &outcome.value).await?;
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

async fn assert_sync_keeps_person(auth: &AuthState, person: &lorebay_core::Person) -> Result<()> {
    let active = lorebay_core::active_person_by_username(
        auth.database.connection(),
        &person.tenant_id,
        "alice",
    )
    .await?
    .context("missing active identity")?;
    assert_eq!(active.id, person.id);
    assert_eq!(active.name, "Direct Alice");
    assert_eq!(active.created_at, person.created_at);
    Ok(())
}

async fn begin_direct_alice(
    auth: &AuthState,
    tenant: &str,
    id: &str,
) -> Result<(
    sea_orm::DatabaseTransaction,
    lorebay_core::WriteOutcome<lorebay_core::Person>,
)> {
    let transaction = auth.database.begin_write().await?;
    let outcome = auth
        .library
        .run_write_in_transaction(&transaction, async |write| {
            add_org_alice(write, tenant, id, "Direct Alice").await
        })
        .await?;
    Ok((transaction, outcome))
}

async fn sync_against_writer(
    actor: AuthState,
    users: FileUserStore,
    observer: &sea_orm::DatabaseConnection,
    tenant: &str,
) -> Result<JoinHandle<Result<()>>> {
    let boundary = WriteBoundary::default();
    let sqlite = observer.get_database_backend() == DbBackend::Sqlite;
    if sqlite {
        let error = sync_people(&actor, &users, tenant)
            .with_subscriber(boundary.dispatch())
            .await
            .unwrap_err();
        assert_sqlite_busy(error.as_ref());
        boundary.wait(1).await?;
        set_sqlite_busy_timeout(actor.database.connection(), 1000).await?;
    }
    let tenant = tenant.to_owned();
    let syncing = tokio::spawn(
        async move { sync_people(&actor, &users, &tenant).await }
            .with_subscriber(boundary.dispatch()),
    );
    if sqlite {
        boundary.wait(2).await?;
    } else {
        wait_for_person_tenant_lock(observer).await?;
    }
    assert!(!syncing.is_finished());
    Ok(syncing)
}
