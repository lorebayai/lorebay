use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use lorebay_auth::{ClaimsConfig, EmailChangeAddress, EmailChangeReason, FlowMode};
use lorebay_http::IdempotencyKey;
use lorebay_types::Secret;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::helpers::{
    TestDatabase, auth_json, auth_request_with_headers, new_key, response_json, token,
    with_database,
};
use super::driver::IdentityDriver;

pub(super) async fn hosted_driver(db: &TestDatabase) -> Result<IdentityDriver> {
    let driver = IdentityDriver::hosted(
        db,
        ClaimsConfig::builder()
            .session("platform_session")
            .amr("authentication")
            .fresh_methods(vec!["password".to_owned()])
            .fresh_auth_time(true)
            .build(),
        None,
    )
    .await?;
    driver.set_time(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
    Ok(driver)
}

pub(super) async fn outside_claims(
    driver: &IdentityDriver,
    username: &str,
    method: &str,
) -> Result<Value> {
    let check = driver
        .provider_request(
            "check",
            json!({"username": username, "password": "test-password"}),
        )
        .await?;
    let now = driver
        .state()
        .clock
        .now()
        .duration_since(UNIX_EPOCH)?
        .as_secs();
    Ok(json!({
        "iss": driver.issuer()?.url, "aud": "identity-conformance", "sub": check["subject"],
        "platform_session": Uuid::now_v7().to_string(), "iat": now, "exp": now + 3600,
        "authentication": [method], "auth_time": now, "email": check["email"],
        "email_verified": true, "preferred_username": username, "name": username,
    }))
}

pub(super) async fn sign_in_hosted(
    driver: &IdentityDriver,
    username: &str,
) -> Result<(Secret<String>, String, String)> {
    let claims = outside_claims(driver, username, "password").await?;
    let subject = claims["sub"].as_str().context("subject")?.to_owned();
    let outside = driver.issue(&claims).await?;
    let created = auth_json(
        driver.state(),
        (Method::POST, "/me/sessions"),
        json!({"method": "hosted"}),
        Some(outside.expose()),
        StatusCode::CREATED,
    )
    .await?;
    let session = created["session"]["id"]
        .as_str()
        .context("session")?
        .to_owned();
    Ok((outside, session, subject))
}

async fn cli_bearer(driver: &IdentityDriver, browser: &str) -> Result<String> {
    let codes = auth_json(
        driver.state(),
        (Method::POST, "/oauth/device"),
        json!({"client_id": "lorebay-cli"}),
        None,
        StatusCode::OK,
    )
    .await?;
    let path = format!(
        "/me/device-requests/{}",
        codes["user_code"].as_str().context("code")?
    );
    auth_json(
        driver.state(),
        (Method::POST, &path),
        json!({"decision": "confirm"}),
        Some(browser),
        StatusCode::OK,
    )
    .await?;
    let tokens = auth_json(
        driver.state(),
        (Method::POST, "/oauth/token"),
        json!({"grant_type": "urn:ietf:params:oauth:grant-type:device_code", "client_id": "lorebay-cli", "device_code": codes["device_code"]}),
        None,
        StatusCode::OK,
    )
    .await?;
    Ok(token(&tokens)?.to_owned())
}

async fn patch_email(
    driver: &IdentityDriver,
    bearer: &str,
    body: Value,
    key: IdempotencyKey,
) -> Result<Response> {
    auth_request_with_headers(
        driver.state(),
        (Method::PATCH, "/me/profile"),
        body,
        Some(bearer),
        &[("Idempotency-Key", &key.get().to_string())],
    )
    .await
}

async fn get_profile(driver: &IdentityDriver, bearer: &str) -> Result<Value> {
    auth_json(
        driver.state(),
        (Method::GET, "/me/profile"),
        Value::Null,
        Some(bearer),
        StatusCode::OK,
    )
    .await
}

#[tokio::test]
async fn change_profile_hands_email_to_store_when_store_offers_email_change() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, session, _) = sign_in_hosted(&driver, "alice").await?;
        let account = get_profile(&driver, bearer.expose()).await?["id"]
            .as_str()
            .context("id")?
            .to_owned();
        let key1 = new_key();
        let first = response_json(
            patch_email(&driver, bearer.expose(), json!({"email": " First@EXAMPLE.com "}), key1).await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(first["outcome"], "done");
        assert_eq!(first["email"], "alice@example.com");
        assert_eq!(
            first["email_change"],
            json!({"new_address": "first@example.com", "confirmed": [], "links_sent": ["alice@example.com", "first@example.com"]})
        );
        let calls = driver.recording_store().email_changes();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].has_credential);
        assert_eq!((&calls[0].account_id, calls[0].session_id.as_deref()), (&account, Some(session.as_str())));
        assert_eq!((calls[0].key, calls[0].reason, calls[0].email.as_str()), (key1, EmailChangeReason::Profile, "first@example.com"));
        let read = get_profile(&driver, bearer.expose()).await?;
        assert_eq!(read["email"], "alice@example.com");
        assert_eq!(read["email_change"], json!({"new_address": "first@example.com", "confirmed": []}));
        let replay1 = response_json(
            patch_email(&driver, bearer.expose(), json!({"email": "first@example.com"}), key1).await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(replay1["email_change"], first["email_change"]);
        assert_eq!(driver.recording_store().email_changes().len(), 1);
        let second = response_json(
            patch_email(&driver, bearer.expose(), json!({"email": "second@example.com"}), new_key()).await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(
            second["email_change"],
            json!({"new_address": "second@example.com", "confirmed": [], "links_sent": ["first@example.com", "second@example.com"]})
        );
        let superseded = response_json(
            patch_email(&driver, bearer.expose(), json!({"email": "first@example.com"}), key1).await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(superseded["email_change"], json!({"new_address": "second@example.com", "confirmed": []}));
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_profile_returns_email_unavailable_when_another_account_holds_it() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        let refused = response_json(
            patch_email(
                &driver,
                bearer.expose(),
                json!({"email": "bob@example.com"}),
                new_key(),
            )
            .await?,
            StatusCode::CONFLICT,
        )
        .await?;
        assert_eq!(refused["code"], "profile.email_unavailable");
        assert_eq!(
            get_profile(&driver, bearer.expose()).await?["email_change"],
            Value::Null
        );
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_profile_returns_browser_only_when_cli_sign_in_changes_hosted_email() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (browser, _, _) = sign_in_hosted(&driver, "alice").await?;
        let cli = cli_bearer(&driver, browser.expose()).await?;
        let refused = response_json(
            patch_email(
                &driver,
                &cli,
                json!({"email": "new@example.com"}),
                new_key(),
            )
            .await?,
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(refused["code"], "caller.browser_only");
        assert!(driver.recording_store().email_changes().is_empty());
        assert_eq!(
            get_profile(&driver, &cli).await?["email_change"],
            Value::Null
        );
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_profile_expires_pending_email_change_after_24_hours() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        let key = new_key();
        let first = response_json(
            patch_email(
                &driver,
                bearer.expose(),
                json!({"email": "first@example.com"}),
                key,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert!(first["email_change"]["links_sent"].is_array());
        driver.set_time(driver.state().clock.now() + Duration::from_secs(24 * 3600 + 1));
        let (bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        assert_eq!(
            get_profile(&driver, bearer.expose()).await?["email_change"],
            Value::Null
        );
        let replay = response_json(
            patch_email(
                &driver,
                bearer.expose(),
                json!({"email": "first@example.com"}),
                key,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(replay["email_change"], Value::Null);
        assert_eq!(driver.recording_store().email_changes().len(), 1);
        let unkeyed = response_json(
            auth_request_with_headers(
                driver.state(),
                (Method::PATCH, "/me/profile"),
                json!({"email": "second@example.com"}),
                Some(bearer.expose()),
                &[],
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(unkeyed["outcome"], "done");
        assert_eq!(unkeyed["email_change"]["new_address"], "second@example.com");
        assert!(unkeyed["email_change"]["links_sent"].is_array());
        assert_eq!(driver.recording_store().email_changes().len(), 2);
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn get_profile_reports_store_confirmed_address_with_browser_credential_only() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        let cli = cli_bearer(&driver, bearer.expose()).await?;
        response_json(
            patch_email(
                &driver,
                bearer.expose(),
                json!({"email": "first@example.com"}),
                new_key(),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        driver
            .recording_store()
            .set_email_change_confirmed(vec![EmailChangeAddress::Current]);

        let browser_profile = get_profile(&driver, bearer.expose()).await?;
        assert_eq!(
            browser_profile["email_change"],
            json!({"new_address": "first@example.com", "confirmed": ["alice@example.com"]})
        );

        let cli_profile = get_profile(&driver, &cli).await?;
        assert_eq!(
            cli_profile["email_change"],
            json!({"new_address": "first@example.com", "confirmed": ["alice@example.com"]})
        );
        assert_eq!(
            driver.recording_store().email_change_confirmation_reads(),
            vec![true, true, false]
        );
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_profile_withholds_cli_credential_when_email_change_runs_in_run_mode() -> Result<()>
{
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (browser, _, _) = sign_in_hosted(&driver, "alice").await?;
        let cli = cli_bearer(&driver, browser.expose()).await?;
        driver
            .recording_store()
            .set_email_change_mode(FlowMode::Run);

        let refused = response_json(
            patch_email(
                &driver,
                &cli,
                json!({"email": "new@example.com"}),
                new_key(),
            )
            .await?,
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(refused["code"], "session.provider_sign_in_required");
        let calls = driver.recording_store().email_changes();
        assert_eq!(calls.len(), 1);
        assert!(!calls[0].has_credential);
        driver.finish().await
    })
    .await
}
