use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::Router;
use axum::http::{Method, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use lorebay_auth::{
    AccountInbound, AuthState, ClaimsConfig, Config, FlowMode, OidcProvider, SecondStepPass,
    SessionsEnd, SignInCapabilities, SignInKind, SignInMethod, SignUpMode,
};
use lorebay_http::{ApiTime, DEFAULT_WRITE_REPLAY, IdempotencyKey};
use lorebay_testkit::mark_passkey_session;
use lorebay_types::{Clock, Secret};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, RecordingAccountStore, TestDatabase, aligned_now, answer_after,
    approved_device_code, assert_verifies_without_waiting, auth_json, auth_request,
    auth_request_with_headers, before_next_hour, create_browser_session, past_org_id,
    pending_device_code, response_json, token, token_sid, token_sub, verify_token, wait_for_events,
    with_database,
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
async fn verify_token_accepts_outside_session_without_waiting_when_its_row_is_held() -> Result<()> {
    with_database(async |db| {
        // Only Postgres locks one row rather than the database.
        let Some(observer) = db.observer.as_ref() else {
            return Ok(());
        };
        let account = org_free_account(db).await?;
        let harness = &account.harness;
        let t0 = before_next_hour()?;
        harness.clock.set(t0);
        let bearer = hosted_token(&account, 0).await?;
        let session = register_browser(&harness.state, bearer.expose()).await?;
        let id = Uuid::parse_str(session["session"]["id"].as_str().context("session")?)?;
        harness.clock.set(t0 + Duration::from_secs(120));
        let row = ("session", id);
        assert_verifies_without_waiting(&harness.parts, bearer.expose(), observer, row).await?;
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
async fn reopened_confirmed_device_code_reports_already_used() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice", "bob"]).await?;
        let browser = browser_device(&auth, 2).await?;
        let other = create_browser_session(&auth, "bob").await?;
        let codes = auth_json(
            &auth,
            (Method::POST, "/oauth/device"),
            json!({"client_id":"lorebay-cli"}),
            None,
            StatusCode::OK,
        )
        .await?;
        let path = format!(
            "/me/device-requests/{}",
            codes["user_code"].as_str().context("code")?
        );
        auth_json(
            &auth,
            (Method::POST, &path),
            json!({"decision":"confirm", "namespace":"org-a"}),
            Some(token(&browser)?),
            StatusCode::OK,
        )
        .await?;
        poll_device(
            &auth,
            codes["device_code"].as_str().context("device")?,
            StatusCode::OK,
        )
        .await?;
        let reused = auth_json(
            &auth,
            (Method::GET, &path),
            Value::Null,
            Some(token(&browser)?),
            StatusCode::CONFLICT,
        )
        .await?;
        assert_eq!(reused["code"], "sign_in.already_used");
        let hidden = auth_json(
            &auth,
            (Method::GET, &path),
            Value::Null,
            Some(token(&other)?),
            StatusCode::NOT_FOUND,
        )
        .await?;
        assert_eq!(hidden["code"], "not_found.generic");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn cancelled_device_code_cannot_be_confirmed() -> Result<()> {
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
        let cancelled = auth_request(
            &auth,
            Method::DELETE,
            "/oauth/device",
            json!({"client_id":"lorebay-cli", "device_code":device_code}),
            None,
        )
        .await?;
        assert_eq!(cancelled.status(), StatusCode::NO_CONTENT);
        let gone = auth_json(
            &auth,
            (Method::GET, &format!("/me/device-requests/{user_code}")),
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
async fn end_others_answers_after_next_second_starts_when_sign_in_is_hosted() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let harness = &account.harness;
        let auth = &harness.state;
        let next_second = aligned_now()? + Duration::from_secs(1);
        harness.clock.set(next_second - Duration::from_millis(1));
        let current = hosted_token(&account, 0).await?;
        let other = hosted_token(&account, 0).await?;
        register_browser(auth, current.expose()).await?;
        register_browser(auth, other.expose()).await?;

        let ending = auth_json(
            auth,
            (Method::DELETE, "/me/sessions/others"),
            Value::Null,
            Some(current.expose()),
            StatusCode::OK,
        );
        let event = (auth.database.connection(), "account.signed_out_elsewhere");
        answer_after(ending, event, || harness.clock.set(next_second)).await?;

        let again = hosted_token(&account, 0).await?;
        register_browser(auth, again.expose()).await?;
        account.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn recovery_refuses_first_use_of_hosted_sign_in_from_same_second() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let harness = &account.harness;
        let auth = &harness.state;
        harness
            .clock
            .set(aligned_now()? + Duration::from_millis(500));
        let recorded = hosted_token(&account, 0).await?;
        let unused = hosted_token(&account, 0).await?;
        register_browser(auth, recorded.expose()).await?;
        let verified = verify_token(&harness.parts, recorded.expose()).await?;
        let id = Uuid::parse_str(&verified.context("verified")?.account)?;
        let cutoff = harness.clock.now().into();
        AccountInbound::new(auth.clone())
            .delete_account_sessions(id, None, SessionsEnd::PasswordRecovered, cutoff)
            .await?;

        let refused = auth_json(
            auth,
            (Method::POST, "/me/sessions"),
            json!({"method":"hosted"}),
            Some(unused.expose()),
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
async fn read_device_request_finds_code_when_typed_with_spaces() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth) = profile_account(db).await?;
        let browser = browser_device(&auth, 2).await?;
        let (path, _) = pending_device_code(&auth).await?;
        let (base, code) = path.rsplit_once('/').context("missing user code")?;
        let typed = format!("{base}/%20{}%20", code.replace('-', "%20"));
        let target = (Method::GET, typed.as_str());
        let bearer = Some(token(&browser)?);
        let details = auth_json(&auth, target, Value::Null, bearer, StatusCode::OK).await?;
        assert_eq!(details["user_code"], code);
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
        let key = IdempotencyKey::mint(DEFAULT_WRITE_REPLAY);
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
        let outside = account.issue(now, json!(["passkey"]), now).await?;
        let passkey = own_passkey_session(auth).await?;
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
        let (_, outside_id) = change(&outside).await?;
        let (_, current_id) = change(&current).await?;

        let changed = inbound
            .change_session(account_id, current_id, SecondStepPass::Passed)
            .await?;

        let mut ended = [unpassed_id, outside_id];
        ended.sort_unstable();
        assert_eq!(changed.ended.context("ended")?.sessions, ended);
        for bearer in [passed.expose(), token(&passkey)?, current.expose()] {
            profile(auth, bearer).await?;
        }
        let events = wait_for_events(auth.database.connection(), 6, |event| {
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

#[tokio::test]
async fn create_session_keeps_amr_method_when_hosted_provider_is_absent() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let auth = &account.harness.state;
        let bearer = hosted_token(&account, 0).await?;

        let started = register_browser(auth, bearer.expose()).await?;

        assert_eq!(started["session"]["method"], "password");
        assert_eq!(listed_method(auth, bearer.expose()).await?, "password");
        account.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn create_session_returns_validation_failed_when_hosted_provider_is_unlisted() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let auth = &account.harness.state;
        let bearer = hosted_token(&account, 0).await?;
        let refused = async |body: Value| {
            let refusal = auth_json(
                auth,
                (Method::POST, "/me/sessions"),
                body,
                Some(bearer.expose()),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
            assert_eq!(refusal["errors"][0]["field"], "provider", "{refusal}");
            Ok::<_, anyhow::Error>(())
        };
        for provider in [json!("github"), Value::Null, json!(""), json!(7)] {
            refused(json!({"method":"hosted", "provider":provider})).await?;
        }

        register_browser(auth, bearer.expose()).await?;

        refused(json!({"method":"hosted", "provider":"github"})).await?;
        refused(
            json!({"method":"password", "login":"carol", "password":"test-password",
            "provider":"google"}),
        )
        .await?;
        account.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn create_session_returns_validation_failed_when_recovery_claim_names_provider() -> Result<()>
{
    with_database(async |db| {
        let account = org_free_account(db).await?;
        account.harness.store.set_recovery_mode(FlowMode::Hosted);
        let auth = &account.harness.state;
        let now = auth.clock.now().duration_since(UNIX_EPOCH)?.as_secs();
        let link = account.issue(now, json!(["otp"]), now).await?;
        let deadline = DateTime::<Utc>::from(auth.clock.now() + Duration::from_secs(1800));

        let refusal = auth_json(
            auth,
            (Method::POST, "/me/sessions"),
            json!({"method":"hosted", "provider":"google",
                "recovery_expires_at":ApiTime(deadline)}),
            Some(link.expose()),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;

        assert_eq!(refusal["errors"][0]["field"], "provider", "{refusal}");
        account.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn create_session_returns_validation_failed_when_hosted_provider_is_reserved() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        let auth = &account.harness.state;
        let bearer = hosted_token(&account, 0).await?;

        for provider in ["cli_sign_in", "agent_sign_in"] {
            let refusal = auth_json(
                auth,
                (Method::POST, "/me/sessions"),
                json!({"method":"hosted", "provider":provider}),
                Some(bearer.expose()),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
            assert_eq!(refusal["errors"][0]["field"], "provider", "{refusal}");
        }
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

async fn own_passkey_session(auth: &AuthState) -> Result<Value> {
    let session = auth_json(
        auth,
        (Method::POST, "/me/sessions"),
        json!({"method":"password", "login":"carol", "password":"test-password"}),
        None,
        StatusCode::CREATED,
    )
    .await?;
    let write = auth.database.begin_write().await?;
    mark_passkey_session(&write, token_sid(&session)?).await?;
    auth.database.commit_write(write).await?;
    Ok(session)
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
