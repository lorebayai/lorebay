use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::body::to_bytes;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use lorebay_auth::{AuthState, ProfileChange, UsersFileAccounts, change_profile, token_verifier};
use lorebay_core::{TenantSlug, person_by_id};
use lorebay_types::Bases;
use sea_orm::TransactionTrait;
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, InMemoryAccountMap, MAX_RESPONSE_BODY_BYTES, TestDatabase, agent_sign_in,
    auth_request, cli_sign_in, create_browser_session, default_bases, load_users_into, past_org_id,
    resolve_agent, response_json, token, until, verify_token, with_database,
};

const API_BASE: &str = "http://127.0.0.1:8080/api";

#[tokio::test]
async fn identity_new_reuses_signing_key_stored_in_database() -> Result<()> {
    with_database(async |db| {
        let org_id = past_org_id(1);
        let dir = tempfile::tempdir()?;
        let counter = AtomicUsize::new(0);
        let accounts = load_users_into(
            dir.path(),
            &counter,
            Arc::new(InMemoryAccountMap::default()),
            "org-a",
            &["alice"],
        )
        .await?;

        let a = AuthHarness::open_with(
            db,
            None,
            default_bases()?,
            Some(accounts.clone()),
            Some(org_id),
        )
        .await?;
        a.create_org(org_id, "org-a").await?;
        accounts.apply(&a.state, &org_id.to_string()).await?;
        let b = AuthHarness::open_with(
            db,
            Some(a.key_file.clone()),
            default_bases()?,
            None,
            Some(org_id),
        )
        .await?;

        let sign_in = cli_sign_in(&a.state, "alice").await?;
        let token = sign_in["access_token"]
            .as_str()
            .context("missing access_token")?;
        verify_shared_key(&a, &b.state, token).await?;
        assert_foreign_issuer_refused(db, &a, accounts, org_id).await
    })
    .await
}

#[tokio::test]
async fn token_outlives_username_rename() -> Result<()> {
    with_database(async |db| {
        let org_a = past_org_id(1);
        let harness = AuthHarness::new(db).await?;
        harness.create_org(org_a, "org-a").await?;
        let (auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
        let alice_account = account_id_of(&harness, "alice").await?;
        let cli = cli_sign_in(&auth_a, "alice").await?;
        let cli_token = token(&cli)?;
        let (_, agent) = agent_sign_in(&auth_a, cli_token, "s1-agent").await?;
        let agent_token = token(&agent)?;
        let person_id = harness.people_in(&org_a.to_string()).await?[0].id.clone();

        let cli_before = verify_token(&parts_a, cli_token)
            .await?
            .context("missing cli verified before rename")?;
        assert_eq!(cli_before.account, alice_account.to_string());
        assert_eq!(cli_before.audience, API_BASE);
        let agent_before = verify_token(&parts_a, agent_token)
            .await?
            .context("missing agent verified before rename")?;
        assert_eq!(agent_before.account, alice_account.to_string());
        assert_eq!(agent_before.audience, API_BASE);

        rename_and_wait(db, &harness, alice_account, (org_a, &person_id), "alicia").await?;

        let cli_res = auth_request(
            &auth_a,
            Method::GET,
            "/namespaces/org-a/people",
            json!({}),
            Some(cli_token),
        )
        .await?;
        assert_eq!(cli_res.status(), StatusCode::OK);
        let caller = resolve_agent(&parts_a, agent_token)
            .await?
            .context("missing agent caller after rename")?;
        assert!(caller.agent().is_ok());
        assert_eq!(caller.person_id, person_id);
        let cli_after = verify_token(&parts_a, cli_token)
            .await?
            .context("missing cli verified after rename")?;
        assert_eq!(cli_after.account, cli_before.account);
        assert_eq!(cli_after.session, cli_before.session);
        let agent_after = verify_token(&parts_a, agent_token)
            .await?
            .context("missing agent verified after rename")?;
        assert_eq!(agent_after.account, agent_before.account);
        assert_eq!(agent_after.session, agent_before.session);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn verify_token_returns_none_when_browser_refresh_replayed() -> Result<()> {
    with_database(async |db| {
        let org_a = past_org_id(1);
        let harness = AuthHarness::new(db).await?;
        harness.create_org(org_a, "org-a").await?;
        let (auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
        let alice_account = account_id_of(&harness, "alice").await?;
        let session = create_browser_session(&auth_a, "alice").await?;
        let browser_token = token(&session)?;
        let session_id = session["session"]["id"]
            .as_str()
            .context("missing session id")?;
        let refresh_token = session["refresh_token"]
            .as_str()
            .context("missing refresh_token")?;

        let verified = verify_token(&parts_a, browser_token)
            .await?
            .context("expected verified browser session")?;
        assert_eq!(verified.account, alice_account.to_string());
        assert_eq!(verified.session, session_id);
        assert_eq!(verified.method, "password");
        assert_eq!(verified.audience, API_BASE);

        response_json(
            auth_request(
                &auth_a,
                Method::POST,
                "/sign-in/refresh",
                json!({ "refresh_token": refresh_token }),
                None,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let replay = auth_request(
            &auth_a,
            Method::POST,
            "/sign-in/refresh",
            json!({ "refresh_token": refresh_token }),
            None,
        )
        .await?;
        assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
        assert!(verify_token(&parts_a, browser_token).await?.is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn verify_token_returns_none_when_cli_sign_in_logged_out() -> Result<()> {
    with_database(async |db| {
        let org_a = past_org_id(1);
        let harness = AuthHarness::new(db).await?;
        harness.create_org(org_a, "org-a").await?;
        let (auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
        let cli = cli_sign_in(&auth_a, "alice").await?;
        let cli_token = token(&cli)?;
        assert!(verify_token(&parts_a, cli_token).await?.is_some());
        let logout = auth_request(
            &auth_a,
            Method::DELETE,
            "/sign-in",
            json!({}),
            Some(cli_token),
        )
        .await?;
        assert_eq!(logout.status(), StatusCode::OK);
        assert!(verify_token(&parts_a, cli_token).await?.is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn verify_access_token_takes_token_until_sixty_seconds_past_expiry() -> Result<()> {
    with_database(async |db| {
        let org_a = past_org_id(1);
        let harness = AuthHarness::new(db).await?;
        let t_secs = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let t = UNIX_EPOCH + Duration::from_secs(t_secs);
        harness.clock.set(t);
        harness.create_org(org_a, "org-a").await?;
        let (auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
        let cli = cli_sign_in(&auth_a, "alice").await?;
        let cli_token = token(&cli)?;
        let (client_id, initial) = agent_sign_in(&auth_a, cli_token, "s4-agent").await?;
        let refreshed = response_json(
            auth_request(
                &auth_a,
                Method::POST,
                "/oauth/token",
                json!({
                    "grant_type": "refresh_token",
                    "client_id": client_id,
                    "refresh_token": initial["refresh_token"]
                }),
                None,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let agent_token = token(&refreshed)?;

        harness.clock.set(t + Duration::from_secs(959));
        let ok_res = auth_request(
            &auth_a,
            Method::GET,
            "/namespaces/org-a/people",
            json!({}),
            Some(cli_token),
        )
        .await?;
        assert_eq!(ok_res.status(), StatusCode::OK);
        assert!(resolve_agent(&parts_a, agent_token).await?.is_some());

        harness.clock.set(t + Duration::from_secs(960));
        let refused = auth_request(
            &auth_a,
            Method::GET,
            "/namespaces/org-a/people",
            json!({}),
            Some(cli_token),
        )
        .await?;
        assert_unauthorized_problem(refused).await?;
        assert!(resolve_agent(&parts_a, agent_token).await?.is_none());
        Ok(())
    })
    .await
}

async fn verify_shared_key(a: &AuthHarness, b: &AuthState, token: &str) -> Result<()> {
    let jwks_a = read_jwks(&a.state).await?;
    let jwks_b = read_jwks(b).await?;
    assert_eq!(jwks_a.keys.len(), 1);
    assert_eq!(jwks_a, jwks_b);

    let mut validation = Validation::new(Algorithm::ES256);
    validation.set_issuer(&[API_BASE]);
    validation.set_audience(&[API_BASE]);
    let key = DecodingKey::from_jwk(&jwks_a.keys[0])?;
    decode::<Value>(token, &key, &validation)?;

    let verifier = token_verifier(&a.parts)?;
    assert_eq!(verifier.capabilities().issuers, vec![API_BASE]);
    let verified = verify_token(&a.parts, token)
        .await?
        .context("missing verified token from local verifier")?;
    assert_eq!(verified.audience, API_BASE);

    let response = auth_request(
        b,
        Method::GET,
        "/namespaces/org-a/people",
        json!({}),
        Some(token),
    )
    .await?;
    assert_eq!(response.status(), StatusCode::OK);
    Ok(())
}

async fn assert_foreign_issuer_refused(
    db: &TestDatabase,
    a: &AuthHarness,
    accounts: Arc<UsersFileAccounts>,
    org_id: Uuid,
) -> Result<()> {
    let other_bases = Bases::builder()
        .web(Url::parse("https://other.example.com/")?)
        .api(Url::parse("https://other.example.com/api/")?)
        .mcp(Url::parse("https://other.example.com/mcp/")?)
        .previews(None)
        .build();
    let c = AuthHarness::open_with(
        db,
        Some(a.key_file.clone()),
        other_bases,
        Some(accounts),
        Some(org_id),
    )
    .await?;
    let sign_in = cli_sign_in(&c.state, "alice").await?;
    let foreign_token = sign_in["access_token"]
        .as_str()
        .context("missing access_token")?;
    assert!(verify_token(&a.parts, foreign_token).await?.is_none());
    let refused = auth_request(
        &a.state,
        Method::GET,
        "/namespaces/org-a/people",
        json!({}),
        Some(foreign_token),
    )
    .await?;
    assert_unauthorized_problem(refused).await
}

async fn rename_and_wait(
    db: &TestDatabase,
    harness: &AuthHarness,
    account_id: Uuid,
    (org_a, person_id): (Uuid, &str),
    new_username: &str,
) -> Result<()> {
    change_profile(
        &harness.state,
        account_id,
        ProfileChange::builder()
            .username(TenantSlug::try_from(new_username.to_owned())?)
            .build(),
    )
    .await?;
    let runner = harness.start_job(db).await?;
    until(Duration::from_secs(10), || async {
        let tx = harness.state.database.connection().begin().await?;
        let person = person_by_id(&tx, &org_a.to_string(), person_id).await?;
        tx.commit().await?;
        Ok(person.filter(|p| p.username == new_username).map(|_| ()))
    })
    .await?;
    runner.stop().await;
    Ok(())
}

async fn account_id_of(harness: &AuthHarness, username: &str) -> Result<Uuid> {
    let personal = harness.personal_tenant(username).await?;
    harness.account_id_from_records(&personal.id)
}

async fn assert_unauthorized_problem(response: Response) -> Result<()> {
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()["www-authenticate"], "Bearer");
    let problem: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), MAX_RESPONSE_BODY_BYTES).await?)?;
    assert_eq!(problem["code"], "auth.unauthorized");
    Ok(())
}

async fn read_jwks(state: &AuthState) -> Result<JwkSet> {
    let response = auth_request(state, Method::GET, "/oauth/jwks", json!({}), None).await?;
    assert_eq!(response.status(), StatusCode::OK);
    Ok(serde_json::from_slice(
        &to_bytes(response.into_body(), MAX_RESPONSE_BODY_BYTES).await?,
    )?)
}
