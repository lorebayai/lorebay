use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::Router;
use axum::http::{Method, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_auth::{
    AccountInbound, AuthState, ClaimsConfig, Config, OidcProvider, SignInCapabilities, SignInKind,
    SignInMethod, SignUpMode,
};
use lorebay_types::{Clock, Released, Secret, Surface};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, RecordingAccountStore, TestDatabase, approved_device_code, auth_json,
    auth_request, auth_request_with_headers, past_org_id, response_json, token, token_sid,
    wait_for_events, with_database,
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
async fn cancelled_approved_device_code_cannot_exchange() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth) = profile_account(db).await?;
        let browser = browser_device(&auth, 2).await?;
        let codes = auth_json(
            &auth,
            (Method::POST, "/oauth/device"),
            json!({"client_id":"lorebay-cli"}),
            None,
            StatusCode::OK,
        )
        .await?;
        let device_code = codes["device_code"].as_str().context("device")?;
        let user_code = codes["user_code"].as_str().context("user_code")?;
        let path = format!("/me/device-requests/{user_code}");
        auth_json(
            &auth,
            (Method::POST, &path),
            json!({"decision":"confirm", "namespace":"org-a"}),
            Some(token(&browser)?),
            StatusCode::OK,
        )
        .await?;
        let cancelled = auth_request(
            &auth,
            Method::DELETE,
            "/oauth/device",
            json!({"client_id":"lorebay-cli", "device_code":device_code}),
            None,
        )
        .await?;
        assert_eq!(cancelled.status(), StatusCode::NO_CONTENT);
        let refused = poll_device(&auth, device_code, StatusCode::BAD_REQUEST).await?;
        assert_eq!(refused["error"], "access_denied");
        let gone = auth_json(
            &auth,
            (Method::GET, &path),
            Value::Null,
            Some(token(&browser)?),
            StatusCode::NOT_FOUND,
        )
        .await?;
        assert_eq!(gone["code"], "not_found.generic");
        Ok(())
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
async fn sign_out_everywhere_else_ends_cli_sign_in_without_other_browser() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth) = profile_account(db).await?;
        let current = browser_device(&auth, 2).await?;
        let bearer = token(&current)?;
        let code = approved_device_code(&auth, bearer, None).await?;
        let cli = poll_device(&auth, &code, StatusCode::OK).await?;
        let listed = auth_json(
            &auth,
            (Method::GET, "/me/sessions"),
            Value::Null,
            Some(bearer),
            StatusCode::OK,
        )
        .await?;
        assert!(listed["items"][0]["last_used_at"].is_string());
        let ended = auth_json(
            &auth,
            (Method::DELETE, "/me/sessions/others"),
            Value::Null,
            Some(bearer),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(
            ended["ended"],
            json!({"browsers":0,"cli_sign_ins":1,"tokens":0})
        );
        auth_json(
            &auth,
            (Method::GET, "/me/profile"),
            Value::Null,
            Some(token(&cli)?),
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        let events = wait_for_events(auth.database.connection(), 1, |event| {
            event.kind == "account.signed_out_elsewhere"
        })
        .await?;
        assert_eq!(json!(events[0].metadata)["ended"], json!(["cli_sign_ins"]));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn sign_out_everywhere_else_ends_personal_token_without_other_browser() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth) = profile_token_account(db).await?;
        let current = browser_device(&auth, 2).await?;
        let bearer = token(&current)?;
        let created = auth_json(
            &auth,
            (Method::POST, "/namespaces/org-a/tokens"),
            json!({"name": "script"}),
            Some(bearer),
            StatusCode::CREATED,
        )
        .await?;
        let secret = created["secret"].as_str().context("secret")?;
        let ended = auth_json(
            &auth,
            (Method::DELETE, "/me/sessions/others"),
            Value::Null,
            Some(bearer),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(
            ended["ended"],
            json!({"browsers":0,"cli_sign_ins":0,"tokens":1})
        );
        auth_json(
            &auth,
            (Method::GET, "/me/profile"),
            Value::Null,
            Some(secret),
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        let events = wait_for_events(auth.database.connection(), 1, |event| {
            event.kind == "account.signed_out_elsewhere"
        })
        .await?;
        assert_eq!(json!(events[0].metadata)["ended"], json!(["tokens"]));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn sign_out_everywhere_else_refuses_with_only_ended_personal_token() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth) = profile_token_account(db).await?;
        let current = browser_device(&auth, 2).await?;
        let bearer = token(&current)?;
        auth_json(
            &auth,
            (Method::POST, "/namespaces/org-a/tokens"),
            json!({"name": "ended"}),
            Some(bearer),
            StatusCode::CREATED,
        )
        .await?;
        auth_json(
            &auth,
            (Method::POST, "/namespaces/org-a/tokens/ended/revoke"),
            Value::Null,
            Some(bearer),
            StatusCode::OK,
        )
        .await?;
        let refused = auth_json(
            &auth,
            (Method::DELETE, "/me/sessions/others"),
            Value::Null,
            Some(bearer),
            StatusCode::CONFLICT,
        )
        .await?;
        assert_eq!(refused["code"], "sign_out.only_browser");
        profile(&auth, bearer).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn sign_out_everywhere_else_refuses_with_only_expired_personal_token() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_token_account(db).await?;
        let current = browser_device(&auth, 2).await?;
        let bearer = token(&current)?;
        auth_json(
            &auth,
            (Method::POST, "/namespaces/org-a/tokens"),
            json!({"name": "expired"}),
            Some(bearer),
            StatusCode::CREATED,
        )
        .await?;
        auth_json(
            &auth,
            (Method::DELETE, "/sign-in"),
            Value::Null,
            Some(bearer),
            StatusCode::OK,
        )
        .await?;
        harness
            .clock
            .set(harness.clock.now() + Duration::from_secs(31 * 86_400));
        let next = browser_device(&auth, 3).await?;
        let refused = auth_json(
            &auth,
            (Method::DELETE, "/me/sessions/others"),
            Value::Null,
            Some(token(&next)?),
            StatusCode::CONFLICT,
        )
        .await?;
        assert_eq!(refused["code"], "sign_out.only_browser");
        profile(&auth, token(&next)?).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn sign_out_everywhere_else_refuses_with_only_this_browser() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth) = profile_account(db).await?;
        let current = browser_device(&auth, 2).await?;
        let bearer = token(&current)?;
        let refused = auth_json(
            &auth,
            (Method::DELETE, "/me/sessions/others"),
            Value::Null,
            Some(bearer),
            StatusCode::CONFLICT,
        )
        .await?;
        assert_eq!(refused["code"], "sign_out.only_browser");
        profile(&auth, bearer).await?;
        Ok(())
    })
    .await
}

pub(super) async fn poll_device(auth: &AuthState, code: &str, status: StatusCode) -> Result<Value> {
    let request = json!({"grant_type":"urn:ietf:params:oauth:grant-type:device_code", "client_id":"lorebay-cli", "device_code":code});
    auth_json(auth, (Method::POST, "/oauth/token"), request, None, status).await
}

#[tokio::test]
async fn request_holds_hosted_session_at_second_step_when_token_names_passkey() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let auth = &account.harness.state;
        account.harness.store.require_second_step();
        let now = auth.clock.now().duration_since(UNIX_EPOCH)?.as_secs();
        let hosted = account.issue(now, json!(["passkey"]), now).await?;
        register_browser(auth, hosted.expose()).await?;

        let held = auth_json(
            auth,
            (Method::GET, "/me/profile"),
            Value::Null,
            Some(hosted.expose()),
            StatusCode::FORBIDDEN,
        )
        .await?;

        assert_eq!(held["code"], "session.second_step_required");
        account.guard.finish().await
    })
    .await
}

async fn appearance_of(auth: &AuthState, bearer: &str) -> Result<Value> {
    auth_json(
        auth,
        (Method::GET, "/me/appearance"),
        Value::Null,
        Some(bearer),
        StatusCode::OK,
    )
    .await
}

#[tokio::test]
async fn create_session_records_named_provider_when_hosted() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let auth = &account.harness.state;
        let bearer = hosted_token(&account, 0).await?;

        let started = auth_json(
            auth,
            (Method::POST, "/me/sessions"),
            json!({"method":"hosted", "provider":"google", "language":"en", "language_detected":"en"}),
            Some(bearer.expose()),
            StatusCode::CREATED,
        )
        .await?;

        assert_eq!(started["session"]["method"], "google");
        assert_eq!(listed_method(auth, bearer.expose()).await?, "google");
        let appearance = appearance_of(auth, bearer.expose()).await?;
        assert_eq!((&appearance["language"], &appearance["revision"]), (&json!("en"), &json!(1)));
        auth_json(
            auth,
            (Method::POST, "/me/sessions"),
            json!({"method":"hosted", "language":"zz"}),
            Some(bearer.expose()),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        let cleared = auth_json(
            auth,
            (Method::PATCH, "/me/appearance"),
            json!({"language": null}),
            Some(bearer.expose()),
            StatusCode::OK,
        )
        .await?;
        assert_eq!((&cleared["language"], &cleared["revision"]), (&Value::Null, &json!(2)));
        let repeated = auth_json(
            auth,
            (Method::POST, "/me/sessions"),
            json!({"method":"hosted", "language":"en"}),
            Some(bearer.expose()),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(repeated["session"]["method"], "google");
        let after_repeat = appearance_of(auth, bearer.expose()).await?;
        assert_eq!((&after_repeat["language"], &after_repeat["revision"]), (&Value::Null, &json!(2)));
        account.guard.finish().await
    })
    .await
}

async fn profile_token_account(db: &TestDatabase) -> Result<(AuthHarness, AuthState)> {
    let mut harness = AuthHarness::new(db).await?;
    harness.state = harness.with_released(
        &harness.state,
        Released::builder()
            .surfaces(HashSet::from([Surface("tokens")]))
            .build(),
    )?;
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
    Ok((harness, auth))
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

async fn listed_method(auth: &AuthState, bearer: &str) -> Result<Value> {
    let listed = auth_json(
        auth,
        (Method::GET, "/me/sessions"),
        Value::Null,
        Some(bearer),
        StatusCode::OK,
    )
    .await?;
    Ok(listed["items"][0]["method"].clone())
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

pub(super) struct OidcSignIn;

impl SignInMethod for OidcSignIn {
    fn capabilities(&self) -> SignInCapabilities {
        let providers = ["google", "cli_sign_in", "agent_sign_in"]
            .map(|id| OidcProvider::builder().id(id).name(id).build());
        SignInCapabilities::builder()
            .kind(SignInKind::Oidc)
            .providers(providers.to_vec())
            .build()
    }

    fn name(&self) -> &str {
        "oidc"
    }

    fn routes(&self) -> Router<AuthState> {
        Router::new()
    }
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
    let methods: Vec<Arc<dyn SignInMethod>> = vec![Arc::new(OidcSignIn)];
    Arc::get_mut(&mut harness.parts)
        .context("harness parts already shared")?
        .insert(methods);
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

pub(super) async fn hosted_token(account: &HostedAccount, age: u64) -> Result<Secret<String>> {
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

pub(super) async fn register_browser(auth: &AuthState, bearer: &str) -> Result<Value> {
    auth_json(
        auth,
        (Method::POST, "/me/sessions"),
        json!({"method":"hosted"}),
        Some(bearer),
        StatusCode::CREATED,
    )
    .await
}
