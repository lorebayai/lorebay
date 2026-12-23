use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_auth::{
    AccountInbound, AuthState, ClaimsConfig, Config, SecondStepPass, SessionsEnd, SignUpMode,
};
use lorebay_http::IdempotencyKey;
use lorebay_types::{Clock, Secret};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, RecordingAccountStore, TestDatabase, aligned_now, approved_device_code, auth_json,
    auth_request_with_headers, past_org_id, response_json, token, token_sid, token_sub,
    verify_token, wait_for_events, with_database,
};

lorebay_testkit::identity_fixture!();

#[tokio::test]
async fn change_profile_without_org_from_browser() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let harness = &account.harness;
        let browser = hosted_token(&account, 0).await?;
        register_browser(&harness.state, browser.expose()).await?;
        assert_profile_change(&harness.state, browser.expose()).await?;
        account.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn change_profile_without_org_from_cli() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let harness = &account.harness;
        let auth = &harness.state;
        let browser = hosted_token(&account, 0).await?;
        register_browser(auth, browser.expose()).await?;
        let codes = auth_json(auth, (Method::POST, "/oauth/device"),
            json!({"client_id":"lorebay-cli"}), None, StatusCode::OK).await?;
        let path = format!("/me/device-requests/{}", codes["user_code"].as_str().context("code")?);
        auth_json(auth, (Method::POST, &path), json!({"decision":"confirm"}),
            Some(browser.expose()), StatusCode::OK).await?;
        let cli = auth_json(auth, (Method::POST, "/oauth/token"),
            json!({"grant_type":"urn:ietf:params:oauth:grant-type:device_code", "client_id":"lorebay-cli", "device_code":codes["device_code"]}),
            None, StatusCode::OK).await?;
        assert_profile_change(auth, token(&cli)?).await?;
        account.guard.finish().await
    }).await
}

#[tokio::test]
async fn end_others_refuses_first_use_of_hosted_session_before_cutoff() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let harness = &account.harness;
        let auth = &harness.state;
        let current = hosted_token(&account, 0).await?;
        let other = hosted_token(&account, 0).await?;
        let delayed = hosted_token(&account, 60).await?;
        register_browser(auth, current.expose()).await?;
        register_browser(auth, other.expose()).await?;
        auth_json(
            auth,
            (Method::DELETE, "/me/sessions/others"),
            Value::Null,
            Some(current.expose()),
            StatusCode::OK,
        )
        .await?;
        let refused = auth_json(
            auth,
            (Method::POST, "/me/sessions"),
            json!({"method":"hosted"}),
            Some(delayed.expose()),
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        assert_eq!(refused["code"], "session.ended");
        account.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn end_one_browser_records_delete_session_and_one_signed_out() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        for target in ["id", "current"] {
            let current = browser_device(&auth, 2).await?;
            let other = browser_device(&auth, 3).await?;
            let ending = if target == "id" {
                token_sid(&other)?.to_string()
            } else {
                target.to_owned()
            };
            harness.take_records();
            let ended = auth_json(
                &auth,
                (Method::DELETE, &format!("/me/sessions/{ending}")),
                Value::Null,
                Some(token(&current)?),
                StatusCode::OK,
            )
            .await?;
            assert_eq!(
                ended,
                json!({"outcome":"done","ended":{"browsers":1,"cli_sign_ins":0,"tokens":0}})
            );
            assert_eq!(
                format!("{:?}", harness.take_records()[0][0].operation),
                "DeleteSession"
            );
            let (ended, kept) = if target == "id" {
                (&other, &current)
            } else {
                (&current, &other)
            };
            let refused = auth_json(
                &auth,
                (Method::GET, "/me/profile"),
                Value::Null,
                Some(token(ended)?),
                StatusCode::UNAUTHORIZED,
            )
            .await?;
            assert_eq!(refused["code"], "session.ended");
            profile(&auth, token(kept)?).await?;
        }
        let events = wait_for_events(auth.database.connection(), 2, |event| {
            event.kind == "account.signed_out"
        })
        .await?;
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| json!(event.metadata)
            == json!({"browser":"chrome","system":"linux","ended":["browsers"]})));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn end_others_records_one_signed_out_elsewhere() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth) = profile_account(db).await?;
        let current = browser_device(&auth, 2).await?;
        browser_device(&auth, 3).await?;
        auth_json(
            &auth,
            (Method::DELETE, "/me/sessions/others"),
            Value::Null,
            Some(token(&current)?),
            StatusCode::OK,
        )
        .await?;
        let events = wait_for_events(auth.database.connection(), 1, |event| {
            event.kind == "account.signed_out_elsewhere"
        })
        .await?;
        assert_eq!(events.len(), 1);
        assert_eq!(
            json!(events[0].metadata),
            json!({"browser":"chrome","system":"linux","ended":["browsers"]})
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn sign_out_everywhere_else_ends_approved_device_requests() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth) = profile_account(db).await?;
        let current = browser_device(&auth, 2).await?;
        browser_device(&auth, 3).await?;
        let bearer = token(&current)?;
        let code = approved_device_code(&auth, bearer, None).await?;
        let target = (Method::DELETE, "/me/sessions/others");
        let ended = auth_json(&auth, target, Value::Null, Some(bearer), StatusCode::OK).await?;
        assert_eq!(ended["ended"]["cli_sign_ins"], 0);
        let refused = poll_device(&auth, &code, StatusCode::BAD_REQUEST).await?;
        assert_eq!(refused["error"], "invalid_grant");
        let fresh = approved_device_code(&auth, bearer, None).await?;
        token(&poll_device(&auth, &fresh, StatusCode::OK).await?).map(|_| ())
    })
    .await
}

#[tokio::test]
async fn recovery_ends_approved_device_requests() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        harness.clock.set(aligned_now()? - Duration::from_secs(1));
        let browser = browser_device(&auth, 2).await?;
        let code = approved_device_code(&auth, token(&browser)?, None).await?;
        let account = token_sub(&browser)?;
        let cutoff = harness.clock.now().into();
        AccountInbound::new(auth.clone())
            .delete_account_sessions(account, None, SessionsEnd::PasswordRecovered, cutoff)
            .await?;
        let refused = poll_device(&auth, &code, StatusCode::BAD_REQUEST).await?;
        assert_eq!(refused["error"], "invalid_grant");
        Ok(())
    })
    .await
}

pub(super) async fn poll_device(auth: &AuthState, code: &str, status: StatusCode) -> Result<Value> {
    let request = json!({"grant_type":"urn:ietf:params:oauth:grant-type:device_code", "client_id":"lorebay-cli", "device_code":code});
    auth_json(auth, (Method::POST, "/oauth/token"), request, None, status).await
}

#[tokio::test]
async fn end_others_calls_account_store_once_when_request_is_replayed() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let auth = &account.harness.state;
        let current = hosted_token(&account, 0).await?;
        let other = hosted_token(&account, 0).await?;
        let current_session = register_browser(auth, current.expose()).await?;
        register_browser(auth, other.expose()).await?;
        let session_id = current_session["session"]["id"]
            .as_str()
            .context("session ID")?;
        let key = IdempotencyKey::mint();
        let expected = [(session_id.to_owned(), key)];

        for _ in 0..2 {
            let response = auth_request_with_headers(
                auth,
                (Method::DELETE, "/me/sessions/others"),
                Value::Null,
                Some(current.expose()),
                &[("Idempotency-Key", &key.get().to_string())],
            )
            .await?;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(account.harness.store.ended_other_sessions(), expected);
        }
        account.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn end_others_signs_out_other_browser_when_account_store_fails() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let auth = &account.harness.state;
        let current = hosted_token(&account, 0).await?;
        let other = hosted_token(&account, 0).await?;
        register_browser(auth, current.expose()).await?;
        register_browser(auth, other.expose()).await?;
        account.harness.store.fail_end_other_sessions();

        auth_json(
            auth,
            (Method::DELETE, "/me/sessions/others"),
            Value::Null,
            Some(current.expose()),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(account.harness.store.ended_other_sessions().len(), 1);
        let refused = auth_json(
            auth,
            (Method::GET, "/me/profile"),
            Value::Null,
            Some(other.expose()),
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        assert_eq!(refused["code"], "session.ended");
        account.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn change_session_ends_other_browsers_still_at_second_step() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let auth = &account.harness.state;
        let now = auth.clock.now().duration_since(UNIX_EPOCH)?.as_secs();
        let passed = hosted_token(&account, 0).await?;
        let unpassed = hosted_token(&account, 0).await?;
        let passkey = account.issue(now, json!(["passkey"]), now).await?;
        let current = hosted_token(&account, 0).await?;
        let change = async |bearer: &Secret<String>| {
            let session = register_browser(auth, bearer.expose()).await?;
            let id = Uuid::parse_str(session["session"]["id"].as_str().context("session")?)?;
            let verified = verify_token(&account.harness.parts, bearer.expose()).await?;
            let account = Uuid::parse_str(&verified.context("verified")?.account)?;
            Ok::<_, anyhow::Error>((account, id))
        };
        let inbound = AccountInbound::new(auth.clone());
        let (account_id, passed_id) = change(&passed).await?;
        inbound
            .change_session(account_id, passed_id, SecondStepPass::Passed)
            .await?;
        let (_, unpassed_id) = change(&unpassed).await?;
        change(&passkey).await?;
        let (_, current_id) = change(&current).await?;

        let changed = inbound
            .change_session(account_id, current_id, SecondStepPass::Passed)
            .await?;

        assert_eq!(changed.ended.context("ended")?.sessions, [unpassed_id]);
        for bearer in [&passed, &passkey, &current] {
            profile(auth, bearer.expose()).await?;
        }
        let events = wait_for_events(auth.database.connection(), 5, |event| {
            event.kind.starts_with("account.")
        })
        .await?;
        assert!(
            events.iter().all(|event| matches!(
                event.kind.as_str(),
                "account.created" | "account.signed_in"
            ))
        );
        account.guard.finish().await
    })
    .await
}

pub(super) async fn profile_account(db: &TestDatabase) -> Result<(AuthHarness, AuthState)> {
    let harness = AuthHarness::new(db).await?;
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
    Ok((harness, auth))
}

pub(super) async fn browser_device(auth: &AuthState, device: u8) -> Result<Value> {
    response_json(
        auth_request_with_headers(
            auth,
            (Method::POST, "/me/sessions"),
            json!({"method":"password", "login":"alice", "password":"test-password"}),
            None,
            &[
                ("Lorebay-Device", &URL_SAFE_NO_PAD.encode([device; 32])),
                (
                    "Lorebay-Client-Agent",
                    "Mozilla/5.0 (X11; Linux x86_64) Chrome/130.0",
                ),
            ],
        )
        .await?,
        StatusCode::CREATED,
    )
    .await
}

async fn profile(auth: &AuthState, bearer: &str) -> Result<Value> {
    auth_json(
        auth,
        (Method::GET, "/me/profile"),
        Value::Null,
        Some(bearer),
        StatusCode::OK,
    )
    .await
}

async fn assert_profile_change(auth: &AuthState, bearer: &str) -> Result<()> {
    let changed = auth_json(
        auth,
        (Method::PATCH, "/me/profile"),
        json!({"name":"Carol Changed", "time_zone":"Europe/Berlin"}),
        Some(bearer),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(changed["outcome"], "done");
    assert_eq!(changed["name"], "Carol Changed");
    assert_eq!(changed["time_zone"], "Europe/Berlin");
    let mut expected = changed;
    expected
        .as_object_mut()
        .context("profile")?
        .remove("outcome");
    assert_eq!(profile(auth, bearer).await?, expected);
    Ok(())
}

pub(super) struct HostedAccount {
    pub(super) harness: AuthHarness,
    issuer: identity_fixture::FakeIssuer,
    pub(super) guard: identity_fixture::IssuerGuard,
    key: identity_fixture::TestSigningKey,
    subject: Value,
}

pub(super) async fn org_free_account(db: &TestDatabase) -> Result<HostedAccount> {
    let mut harness = AuthHarness::new(db).await?;
    let (issuer, guard) = identity_fixture::FakeIssuer::start().await?;
    let key = identity_fixture::TestSigningKey::new("profile")?;
    issuer.publish(&[&key]);
    let store = Arc::new(identity_fixture::FakeHostedStore::new(issuer.url.clone()));
    harness.store = Arc::new(RecordingAccountStore::new(store.clone()));
    harness
        .configure(
            Config::builder()
                .hash_key(Secret::from("0".repeat(64)))
                .sign_up(SignUpMode::Open)
                .issuers(vec![
                    issuer.config(
                        ClaimsConfig::builder()
                            .fresh_methods(vec!["password".to_owned()])
                            .fresh_auth_time(true)
                            .build(),
                    ),
                ])
                .build(),
            harness.store.clone(),
            vec![],
        )
        .await?;
    store.bind(AccountInbound::new(harness.state.clone()))?;
    let created = store
        .request(
            "create",
            json!({"username":"carol","email":"carol@example.com","password":"test-password"}),
        )
        .await?;
    Ok(HostedAccount {
        harness,
        issuer,
        guard,
        key,
        subject: created["subject"].clone(),
    })
}

async fn hosted_token(account: &HostedAccount, age: u64) -> Result<Secret<String>> {
    let now = account
        .harness
        .state
        .clock
        .now()
        .duration_since(UNIX_EPOCH)?
        .as_secs();
    account.issue(now, json!(["password"]), now - age).await
}

impl HostedAccount {
    pub(super) async fn issue(
        &self,
        now: u64,
        amr: Value,
        auth_time: u64,
    ) -> Result<Secret<String>> {
        self.issuer.issue(&self.key, &json!({"iss":self.issuer.url,"aud":"identity-conformance","sub":self.subject,
            "sid":Uuid::now_v7().to_string(),"iat":now,"exp":now+3600,"amr":amr,"auth_time":auth_time,
            "email":"carol@example.com","email_verified":true,"preferred_username":"carol","name":"Carol"})).await
    }
}

async fn register_browser(auth: &AuthState, bearer: &str) -> Result<Value> {
    auth_json(
        auth,
        (Method::POST, "/me/sessions"),
        json!({"method":"hosted"}),
        Some(bearer),
        StatusCode::CREATED,
    )
    .await
}
