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
    Caller, NewSpace, PersonDetails, SpaceRole, add_person, create_space_as_owner,
    people_in_tenant, read_role, resolve_space,
};
use lorebay_database::{Database, DatabaseOptions, is_database_timeout};
use lorebay_server::Server;
use lorebay_types::Parts;
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{ConnectionTrait, DbBackend, TransactionTrait};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tower::ServiceExt;
use tracing::instrument::WithSubscriber;
use uuid::Uuid;

use crate::helpers::{Fixture, WriteBoundary, seed_library, wait_for_database_lock_waiters};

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
    let serving = tokio::spawn(builder.run());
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
        let actors = [
            sync_actor(&fixture, &auth, &options).await?,
            sync_actor(&fixture, &auth, &options).await?,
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
        for task in &syncing {
            assert!(!task.is_finished());
        }
        auth.database.commit_write(transaction).await?;
        for task in syncing {
            task.await??;
        }
        assert_synced_people(&auth, &tenant_id, &bob_id).await?;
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
) -> Result<AuthState> {
    let mut actor = original.clone();
    actor.database = Database::connect(options).await?;
    actor.library = seed_library(fixture, &actor.database).await?;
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
