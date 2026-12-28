use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::DateTime;
use lorebay_auth::{AccountInbound, ClaimsConfig, EmailChangeReason, FlowMode};
use lorebay_http::{ApiTime, IdempotencyKey};
use lorebay_types::Secret;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::helpers::{
    TestDatabase, auth_json, auth_request_with_headers, create_browser_session, new_key,
    response_json, token, with_database,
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
async fn change_profile_returns_validation_failed_when_email_comes_with_other_fields() -> Result<()>
{
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        for (body, sentence) in [
            (
                json!({"email": "new@example.com", "name": "Alice"}),
                "Change the email in a call of its own.",
            ),
            (
                json!({"email": "not-an-address"}),
                "Enter an email address such as maya@example.com.",
            ),
        ] {
            let refused = response_json(
                patch_email(&driver, bearer.expose(), body, new_key()).await?,
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
            assert_eq!(refused["code"], "validation.failed");
            assert_eq!(refused["detail"], sentence);
        }
        assert!(driver.recording_store().email_changes().is_empty());
        assert_eq!(
            get_profile(&driver, bearer.expose()).await?["email_change"],
            Value::Null
        );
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
async fn change_profile_returns_locked_when_the_store_limits_email_changes() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        let retry_at = DateTime::from_timestamp(1_800_003_600, 0).context("retry_at")?;
        driver
            .recording_store()
            .limit_email_changes(Duration::from_secs(3600), ApiTime(retry_at));
        // A claim the first try left would answer the second `idempotency.in_progress`.
        for _ in 0..2 {
            let answer = patch_email(
                &driver,
                bearer.expose(),
                json!({"email": "new@example.com"}),
                new_key(),
            )
            .await?;
            assert_eq!(answer.headers()["retry-after"], "3600");
            let refused = response_json(answer, StatusCode::TOO_MANY_REQUESTS).await?;
            assert_eq!(refused["code"], "sign_in.locked");
            assert_eq!(refused["retry_at"], "2027-01-15T09:00:00.000Z");
        }
        let profile = get_profile(&driver, bearer.expose()).await?;
        assert_eq!(profile["email"], "alice@example.com");
        assert_eq!(profile["email_change"], Value::Null);
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_profile_returns_provider_sign_in_required_when_store_asks() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, subject) = sign_in_hosted(&driver, "alice").await?;
        driver
            .provider_request(
                "refuse_next",
                json!({"subject": subject, "refusal": "provider_sign_in_required"}),
            )
            .await?;
        let refused = response_json(
            patch_email(
                &driver,
                bearer.expose(),
                json!({"email": "new@example.com"}),
                new_key(),
            )
            .await?,
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(refused["code"], "session.provider_sign_in_required");
        assert_eq!(
            refused["detail"],
            "Sign in with your identity provider before changing this."
        );
        assert_eq!(
            get_profile(&driver, bearer.expose()).await?["email_change"],
            Value::Null
        );
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_profile_keeps_address_until_store_reports_both_confirmations() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        let account = Uuid::parse_str(
            get_profile(&driver, bearer.expose()).await?["id"]
                .as_str()
                .context("id")?,
        )?;
        response_json(
            patch_email(
                &driver,
                bearer.expose(),
                json!({"email": "new@example.com"}),
                new_key(),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let pending = get_profile(&driver, bearer.expose()).await?;
        assert_eq!(pending["email"], "alice@example.com");
        assert_eq!(pending["email_change"]["new_address"], "new@example.com");
        driver.set_time(driver.state().clock.now() + Duration::from_secs(1));
        AccountInbound::new(driver.state().clone())
            .change_account_email(
                account,
                "new@example.com",
                driver.state().clock.now().into(),
            )
            .await?;
        let confirmed = get_profile(&driver, bearer.expose()).await?;
        assert_eq!(confirmed["email"], "new@example.com");
        assert_eq!(confirmed["email_change"], Value::Null);
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_profile_returns_feature_unsupported_when_store_offers_no_email_change() -> Result<()>
{
    with_database(async |db| {
        let driver = IdentityDriver::database(db).await?;
        let session = create_browser_session(driver.state(), "alice").await?;
        let refused = response_json(
            patch_email(
                &driver,
                token(&session)?,
                json!({"email": "new@example.com"}),
                new_key(),
            )
            .await?,
            StatusCode::NOT_IMPLEMENTED,
        )
        .await?;
        assert_eq!(refused["code"], "server.feature_unsupported");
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
async fn change_profile_accepts_cli_sign_in_when_email_change_is_run() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        driver.recording_store().set_email_change_mode(FlowMode::Run);
        let (browser, _, _) = sign_in_hosted(&driver, "alice").await?;
        let cli = cli_bearer(&driver, browser.expose()).await?;
        let changed = response_json(
            patch_email(&driver, &cli, json!({"email": "new@example.com"}), new_key()).await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(
            changed["email_change"],
            json!({"new_address": "new@example.com", "confirmed": [], "links_sent": ["alice@example.com", "new@example.com"]})
        );
        let calls = driver.recording_store().email_changes();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].session_id, None);
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_profile_returns_in_progress_until_store_settles() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, subject) = sign_in_hosted(&driver, "alice").await?;
        driver
            .provider_request("refuse_next", json!({"subject": subject, "refusal": "lost_answer"}))
            .await?;
        let key = new_key();
        let first = patch_email(&driver, bearer.expose(), json!({"email": "new@example.com"}), key).await?;
        assert_eq!(first.headers()["retry-after"], "1");
        let refused = response_json(first, StatusCode::SERVICE_UNAVAILABLE).await?;
        assert_eq!(refused["code"], "idempotency.in_progress");
        let settled = response_json(
            patch_email(&driver, bearer.expose(), json!({"email": "new@example.com"}), key).await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(
            settled["email_change"],
            json!({"new_address": "new@example.com", "confirmed": [], "links_sent": ["alice@example.com", "new@example.com"]})
        );
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_profile_returns_in_progress_when_another_change_is_running() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        let (entered, resume) = driver.recording_store().hold_next_email_change();
        let first = patch_email(
            &driver,
            bearer.expose(),
            json!({"email": "one@example.com"}),
            new_key(),
        );
        let second = async {
            entered.await?;
            let resp = patch_email(
                &driver,
                bearer.expose(),
                json!({"email": "two@example.com"}),
                new_key(),
            )
            .await?;
            assert_eq!(resp.headers()["retry-after"], "1");
            let refused = response_json(resp, StatusCode::SERVICE_UNAVAILABLE).await?;
            assert_eq!(refused["code"], "idempotency.in_progress");
            assert_eq!(driver.recording_store().email_changes().len(), 1);
            let _ = resume.send(());
            Ok::<_, anyhow::Error>(())
        };
        let (first_resp, second_res) = tokio::join!(first, second);
        second_res?;
        let ok = response_json(first_resp?, StatusCode::OK).await?;
        assert_eq!(ok["email_change"]["new_address"], "one@example.com");
        assert!(ok["email_change"]["links_sent"].is_array());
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
async fn change_profile_returns_in_progress_when_call_loses_its_claim() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        let (entered, resume) = driver.recording_store().hold_next_email_change();
        let first = patch_email(
            &driver,
            bearer.expose(),
            json!({"email": "one@example.com"}),
            new_key(),
        );
        let second = async {
            entered.await?;
            driver.set_time(driver.state().clock.now() + Duration::from_secs(31));
            let resp = response_json(
                patch_email(
                    &driver,
                    bearer.expose(),
                    json!({"email": "two@example.com"}),
                    new_key(),
                )
                .await?,
                StatusCode::OK,
            )
            .await?;
            assert_eq!(resp["email_change"]["new_address"], "two@example.com");
            let _ = resume.send(());
            Ok::<_, anyhow::Error>(())
        };
        let (first_resp, second_res) = tokio::join!(first, second);
        second_res?;
        let first_resp = first_resp?;
        assert_eq!(first_resp.headers()["retry-after"], "1");
        let refused = response_json(first_resp, StatusCode::SERVICE_UNAVAILABLE).await?;
        assert_eq!(refused["code"], "idempotency.in_progress");
        assert_eq!(
            get_profile(&driver, bearer.expose()).await?["email_change"],
            json!({"new_address": "two@example.com", "confirmed": []})
        );
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_profile_skips_waiting_row_when_retry_follows_confirmation() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, subject) = sign_in_hosted(&driver, "alice").await?;
        let account = Uuid::parse_str(
            get_profile(&driver, bearer.expose()).await?["id"]
                .as_str()
                .context("id")?,
        )?;
        driver
            .provider_request(
                "refuse_next",
                json!({"subject": subject, "refusal": "lost_answer"}),
            )
            .await?;
        let key = new_key();
        let first = patch_email(
            &driver,
            bearer.expose(),
            json!({"email": "new@example.com"}),
            key,
        )
        .await?;
        assert_eq!(first.status(), StatusCode::SERVICE_UNAVAILABLE);
        driver.set_time(driver.state().clock.now() + Duration::from_secs(1));
        AccountInbound::new(driver.state().clone())
            .change_account_email(
                account,
                "new@example.com",
                driver.state().clock.now().into(),
            )
            .await?;
        driver.set_time(driver.state().clock.now() + Duration::from_secs(1));
        let settled = response_json(
            patch_email(
                &driver,
                bearer.expose(),
                json!({"email": "new@example.com"}),
                key,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(settled["email"], "new@example.com");
        assert_eq!(settled["email_change"], Value::Null);
        assert_eq!(
            get_profile(&driver, bearer.expose()).await?["email_change"],
            Value::Null
        );
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_account_email_clears_waiting_change_when_store_time_is_not_later() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        let profile = get_profile(&driver, bearer.expose()).await?;
        let account = Uuid::parse_str(profile["id"].as_str().context("id")?)?;
        let inbound = AccountInbound::new(driver.state().clone());
        let requested = driver.state().clock.now();
        let behind = requested - Duration::from_secs(1);
        let ask = async |address: &str| {
            let body = json!({"email": address});
            let answer = patch_email(&driver, bearer.expose(), body, new_key()).await?;
            response_json(answer, StatusCode::OK).await
        };
        ask("one@example.com").await?;

        inbound
            .change_account_email(account, "one@example.com", behind.into())
            .await?;

        let confirmed = get_profile(&driver, bearer.expose()).await?;
        assert_eq!(confirmed["email_change"], Value::Null);
        driver.set_time(requested + Duration::from_secs(1));
        ask("two@example.com").await?;
        inbound
            .change_account_email(account, "one@example.com", behind.into())
            .await?;
        let waiting = get_profile(&driver, bearer.expose()).await?;
        assert_eq!(waiting["email_change"]["new_address"], "two@example.com");
        driver.finish().await
    })
    .await
}
