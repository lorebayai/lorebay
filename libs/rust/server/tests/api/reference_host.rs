use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, ensure};
use lorebay_auth::TenantDeletionError;
use lorebay_core::lock_tenant_for_deletion;
use lorebay_database::{Database, DatabaseOptions};
use lorebay_testkit::{
    AuthKind, IsolationLedger as Ledger, NamespaceMode, PersonHandle, RunningServer, TestConfig,
    TokenHandle, assert_isolation_problem as problem, isolation_text as text,
    read_isolation_json as read, run_isolation_sweep_with_peer, two_tenants,
};
use reqwest::{Method, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use uuid::Uuid;

use self::confirmation::{SlugMismatch, confirmed_org};
use crate::helpers::reference_host::{
    DEVICE, body, foreign_person, namespace, start, start_with_fresh_sign_in,
};

#[path = "../../examples/reference_host/org_deletion/confirmation.rs"]
mod confirmation;

const EXPECTED_HOST_ROUTES: &[&str] = &[
    "DELETE /v1/ref/namespaces/{namespace}",
    "GET /v1/ref/namespaces/{namespace}/deletion-preview",
    "GET /v1/ref/namespaces/{namespace}/facts",
    "POST /v1/ref/orgs",
    "POST /v1/ref/orgs/{org}/people",
    "POST /v1/ref/vendor-keys",
];

fn assert_host_cases_complete(ledger: &Ledger) -> Result<()> {
    for key in EXPECTED_HOST_ROUTES {
        ensure!(ledger.contains(*key), "missing host route: {key}");
    }
    Ok(())
}

#[tokio::test]
async fn isolation_sweep_org_and_user_namespace() -> Result<()> {
    let config = TestConfig::from_environment(NamespaceMode::OrgAndPersonal);
    let server = start(config).await?;
    let result = async {
        let fixture = two_tenants(&server).await?;
        let org_a = fixture.org_a.as_ref().context("missing org_a")?;
        let created = create_org(&server, &fixture.carol).await?;
        let org_b = namespace(&created["tenant"])?;
        let ledger = run_isolation_sweep_with_peer(&server, &fixture, &org_b).await?;
        foreign_person(&server, &fixture.alice, org_a, &fixture.carol, &org_b).await?;
        foreign_person(&server, &fixture.carol, &org_b, &fixture.alice, org_a).await?;
        Ok::<_, anyhow::Error>(ledger)
    }
    .await;
    server.finish().await?;
    let ledger = result?;
    assert_host_cases_complete(&ledger)?;
    Ok(())
}

async fn create_org(server: &RunningServer, owner: &PersonHandle) -> Result<Value> {
    let cli = server
        .host
        .mint_token(owner, &owner.personal, AuthKind::CliDevice)
        .await?;
    body(
        server
            .client
            .post(format!("{}/v1/ref/orgs", server.public_api))
            .bearer_auth(&cli.bearer)
            .json(&json!({"name":"Independent org","slug":format!("second-{}",Uuid::now_v7().simple())}))
            .send()
            .await?,
        StatusCode::CREATED,
    )
    .await
}

#[tokio::test]
async fn operation_needing_a_fresh_sign_in_refuses_an_old_one() -> Result<()> {
    let config = TestConfig::from_environment(NamespaceMode::PersonalOnly);
    let (server, sign, _) = start_with_fresh_sign_in(config).await?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let subject = Uuid::now_v7();
    let original_sid = Uuid::now_v7();
    let old = sign((subject, original_sid), now - 3600)?;

    body(
        register_hosted_session(&server, &old).await?,
        StatusCode::CREATED,
    )
    .await?;
    let key = Uuid::now_v7().to_string();
    let refusal = body(
        write_vendor_key(&server, &old, &key, "Reports").await?,
        StatusCode::FORBIDDEN,
    )
    .await?;
    assert_eq!(refusal["code"], "session.fresh_sign_in_required");
    assert_eq!(refusal["exit_code"], 5);
    let renewed = sign((subject, original_sid), now)?;
    body(
        register_hosted_session(&server, &renewed).await?,
        StatusCode::OK,
    )
    .await?;
    problem(
        write_vendor_key(&server, &renewed, &key, "Reports").await?,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await?;

    let fresh = sign((subject, Uuid::now_v7()), now)?;
    body(
        register_hosted_session(&server, &fresh).await?,
        StatusCode::CREATED,
    )
    .await?;
    let done = body(
        write_vendor_key(&server, &fresh, &key, "Reports").await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(done["outcome"], "done");
    server.finish().await
}

#[tokio::test]
async fn fresh_sign_in_write_replays_idempotency_key_and_refuses_mismatch() -> Result<()> {
    let config = TestConfig::from_environment(NamespaceMode::PersonalOnly);
    let (server, sign, _) = start_with_fresh_sign_in(config).await?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let subject = Uuid::now_v7();
    let old = sign((subject, Uuid::now_v7()), now - 3600)?;
    let fresh = sign((subject, Uuid::now_v7()), now)?;
    body(
        register_hosted_session(&server, &old).await?,
        StatusCode::CREATED,
    )
    .await?;
    body(
        register_hosted_session(&server, &fresh).await?,
        StatusCode::CREATED,
    )
    .await?;

    let key = Uuid::now_v7().to_string();
    let (first, repeat) = tokio::try_join!(
        write_vendor_key(&server, &fresh, &key, "Reports"),
        write_vendor_key(&server, &fresh, &key, "Reports"),
    )?;
    let first = body(first, StatusCode::OK).await?;
    assert_eq!(first["outcome"], "done");
    assert_eq!(body(repeat, StatusCode::OK).await?, first);
    problem(
        write_vendor_key(&server, &fresh, &key, "Exports").await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await?;
    assert_eq!(
        body(
            write_vendor_key(&server, &old, &key, "Reports").await?,
            StatusCode::OK
        )
        .await?,
        first
    );
    server.finish().await
}

#[tokio::test]
async fn signed_out_session_is_refused_with_session_ended() -> Result<()> {
    let config = TestConfig::from_environment(NamespaceMode::PersonalOnly);
    let (server, sign, _) = start_with_fresh_sign_in(config).await?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let subject = Uuid::now_v7();
    let fresh = sign((subject, Uuid::now_v7()), now)?;
    body(
        register_hosted_session(&server, &fresh).await?,
        StatusCode::CREATED,
    )
    .await?;
    let first = body(
        write_vendor_key(&server, &fresh, &Uuid::now_v7().to_string(), "Reports").await?,
        StatusCode::OK,
    )
    .await?;

    body(
        server
            .request(Method::DELETE, "/v1/sign-in", Some(&fresh))
            .send()
            .await?,
        StatusCode::OK,
    )
    .await?;
    let next_key = Uuid::now_v7().to_string();
    problem(
        write_vendor_key(&server, &fresh, &next_key, "Reports").await?,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await?;
    let replacement = sign((subject, Uuid::now_v7()), now)?;
    body(
        register_hosted_session(&server, &replacement).await?,
        StatusCode::CREATED,
    )
    .await?;
    let second = body(
        write_vendor_key(&server, &replacement, &next_key, "Reports").await?,
        StatusCode::OK,
    )
    .await?;
    assert_ne!(text(&second, "id")?, text(&first, "id")?);
    server.finish().await
}

async fn register_hosted_session(
    server: &RunningServer,
    token: &TokenHandle,
) -> Result<reqwest::Response> {
    Ok(server
        .request(Method::POST, "/v1/me/sessions", Some(token))
        .header("Lorebay-Device", DEVICE)
        .json(&json!({"method":"hosted"}))
        .send()
        .await?)
}

async fn write_vendor_key(
    server: &RunningServer,
    token: &TokenHandle,
    key: &str,
    label: &str,
) -> Result<reqwest::Response> {
    Ok(server
        .request(Method::POST, "/v1/ref/vendor-keys", Some(token))
        .header("Idempotency-Key", key)
        .json(&json!({"label":label}))
        .send()
        .await?)
}

#[tokio::test]
async fn delete_org_repeat_answers_first_outcome_and_spares_new_org_at_address() -> Result<()> {
    let config = TestConfig::from_environment(NamespaceMode::PersonalOnly);
    let (server, sign, database_url) = start_with_fresh_sign_in(config).await?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let token = sign((Uuid::now_v7(), Uuid::now_v7()), now)?;
    let session = server
        .request(Method::POST, "/v1/me/sessions", Some(&token))
        .header("Lorebay-Device", DEVICE)
        .json(&json!({"method":"hosted"}));
    body(session.send().await?, StatusCode::CREATED).await?;

    let slug = "deletable-org";
    let path = format!("/v1/ref/namespaces/{slug}");
    let create = |slug: &str| {
        server
            .request(Method::POST, "/v1/ref/orgs", Some(&token))
            .json(&json!({"name":"Deletable org","slug":slug}))
            .send()
    };
    let original = body(create(slug).await?, StatusCode::CREATED).await?;
    read(&server, &format!("{path}/deletion-preview"), &token).await?;

    let key = Uuid::now_v7().to_string();
    let delete = |confirm: &str| {
        server
            .request(Method::DELETE, &path, Some(&token))
            .header("Idempotency-Key", &key)
            .json(&json!({"confirm_slug":confirm}))
            .send()
    };
    let first = body(delete(slug).await?, StatusCode::OK).await?;
    assert_eq!(first["outcome"], "done");
    assert_eq!(first["id"], original["tenant"]["id"]);
    assert_eq!(body(delete(slug).await?, StatusCode::OK).await?, first);
    let (status, reused) = (StatusCode::UNPROCESSABLE_ENTITY, "idempotency.key_reused");
    problem(delete("other").await?, status, reused).await?;

    let database = Database::connect(&DatabaseOptions::from_url(database_url.into())?).await?;
    let tx = database.begin_write().await?;
    let claim = Query::delete()
        .from_table(Alias::new("space_tenant_slug"))
        .and_where(Expr::col(Alias::new("slug")).eq(slug))
        .to_owned();
    assert_eq!(tx.execute(&claim).await?.rows_affected(), 1);
    database.commit_write(tx).await?;
    let replacement = body(create(slug).await?, StatusCode::CREATED).await?;
    problem(delete(slug).await?, status, reused).await?;
    read(&server, &format!("{path}/facts"), &token).await?;

    body(create("other-org").await?, StatusCode::CREATED).await?;
    let tx = database.begin_write().await?;
    let id = text(&replacement["tenant"], "id")?.to_owned();
    lock_tenant_for_deletion(&tx, &id).await?;
    for stale in ["old-org", "other-org"] {
        let error = confirmed_org(&tx, &id, stale).await.unwrap_err();
        assert!(
            matches!(error, TenantDeletionError::Unavailable(error) if error.is::<SlugMismatch>())
        );
    }
    assert_eq!(confirmed_org(&tx, &id, slug).await?.id, id);
    tx.rollback().await?;
    database.connection().clone().close().await?;
    server.finish().await
}
