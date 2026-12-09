use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use anyhow::{Context, Result};
use axum::body::to_bytes;
use axum::http::{Method, StatusCode};
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use lorebay_auth::{AuthState, UsersFileAccounts};
use lorebay_types::Bases;
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, InMemoryAccountMap, MAX_RESPONSE_BODY_BYTES, TestDatabase, auth_request,
    cli_sign_in, default_bases, load_users_into, past_org_id, with_database,
};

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
        verify_shared_key(&a.state, &b.state, token).await?;
        assert_foreign_issuer_refused(db, &a, accounts, org_id).await
    })
    .await
}

async fn verify_shared_key(a: &AuthState, b: &AuthState, token: &str) -> Result<()> {
    let jwks_a = read_jwks(a).await?;
    let jwks_b = read_jwks(b).await?;
    assert_eq!(jwks_a.keys.len(), 1);
    assert_eq!(jwks_a, jwks_b);

    let mut validation = Validation::new(Algorithm::ES256);
    validation.set_issuer(&["http://127.0.0.1:8080/api"]);
    validation.set_audience(&["lorebay-web-api"]);
    let key = DecodingKey::from_jwk(&jwks_a.keys[0])?;
    decode::<Value>(token, &key, &validation)?;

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
    let refused = auth_request(
        &a.state,
        Method::GET,
        "/namespaces/org-a/people",
        json!({}),
        Some(foreign_token),
    )
    .await?;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(refused.headers()["www-authenticate"], "Bearer");
    let problem: Value =
        serde_json::from_slice(&to_bytes(refused.into_body(), MAX_RESPONSE_BODY_BYTES).await?)?;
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
