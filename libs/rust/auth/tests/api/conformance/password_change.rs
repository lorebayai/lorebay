use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_auth::{
    AuthState, FlowMode, NewOrg, create_org, delete_account, deleting_accounts_in,
    give_server_admin_link, keyed_hash, signed_in_by_recovery_since_in,
};
use lorebay_core::{ActorChannel, Event, TenantDetails, TenantSlug};
use lorebay_database::begin_read;
use lorebay_http::{ApiTime, IdempotencyKey};
use lorebay_types::Secret;
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::helpers::{
    TestDatabase, auth_json, auth_request_with_headers, create_browser_session, new_key,
    response_json, token, until, wait_for_events, with_database,
};
use super::driver::IdentityDriver;
use super::email_change::{hosted_driver, outside_claims, sign_in_hosted};

const PASSWORD: &str = "a-new-password";
const DEVICE: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";

struct Recovery {
    bearer: Secret<String>,
    claims: Value,
    created: Value,
    reference: String,
}

fn in_seconds(driver: &IdentityDriver, seconds: i64) -> Value {
    let now = DateTime::<Utc>::from(driver.state().clock.now());
    json!(ApiTime(now + TimeDelta::seconds(seconds)))
}

/// An outside token from a one-time link, which is no fresh sign-in method.
async fn link_token(driver: &IdentityDriver, username: &str) -> Result<(Secret<String>, Value)> {
    let claims = outside_claims(driver, username, "otp").await?;
    Ok((driver.issue(&claims).await?, claims))
}

async fn hosted_session(
    driver: &IdentityDriver,
    bearer: &Secret<String>,
    deadline: Option<Value>,
    expected: StatusCode,
) -> Result<Value> {
    let mut body = json!({"method": "hosted"});
    if let Some(deadline) = deadline {
        body["recovery_expires_at"] = deadline;
    }
    auth_json(
        driver.state(),
        (Method::POST, "/me/sessions"),
        body,
        Some(bearer.expose()),
        expected,
    )
    .await
}

async fn recover(driver: &IdentityDriver, username: &str) -> Result<Recovery> {
    let (bearer, claims) = link_token(driver, username).await?;
    let deadline = in_seconds(driver, 1800);
    let created = hosted_session(driver, &bearer, Some(deadline), StatusCode::CREATED).await?;
    let reference = created["recovery_reference"]
        .as_str()
        .context("reference")?
        .to_owned();
    Ok(Recovery {
        bearer,
        claims,
        created,
        reference,
    })
}

async fn patch_password(
    driver: &IdentityDriver,
    bearer: &str,
    body: Value,
    key: IdempotencyKey,
) -> Result<Response> {
    auth_request_with_headers(
        driver.state(),
        (Method::PATCH, "/me/password"),
        body,
        Some(bearer),
        &[("Idempotency-Key", &key.get().to_string())],
    )
    .await
}

async fn change(
    driver: &IdentityDriver,
    recovery: &Recovery,
    password: &str,
    key: IdempotencyKey,
) -> Result<Response> {
    let body = json!({"password": password, "recovery_reference": recovery.reference});
    patch_password(driver, recovery.bearer.expose(), body, key).await
}

fn session_id(session: &Value) -> Result<Uuid> {
    let id = session["session"]["id"].as_str().context("session")?;
    Ok(Uuid::parse_str(id)?)
}

async fn assert_refused(response: Response, status: StatusCode, code: &str) -> Result<Value> {
    let problem = response_json(response, status).await?;
    assert_eq!(problem["code"], code, "{problem}");
    Ok(problem)
}

async fn assert_unproven(response: Response) -> Result<()> {
    assert_refused(
        response,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await?;
    Ok(())
}

async fn assert_password(driver: &IdentityDriver, username: &str, password: &str) -> Result<()> {
    let password = Secret::from(password.to_owned());
    let account = driver
        .account_store()
        .check_password(None, username, &password)
        .await?;
    assert!(account.is_some(), "password was not set");
    Ok(())
}

fn password_changed_events(driver: &IdentityDriver) -> usize {
    driver
        .take_events()
        .iter()
        .filter(|event| event.kind == "account.password_changed")
        .count()
}

async fn account_id(driver: &IdentityDriver, username: &str) -> Result<Uuid> {
    let password = Secret::from(driver.password().to_owned());
    let account = driver
        .account_store()
        .check_password(None, username, &password)
        .await?
        .context("account")?;
    Ok(Uuid::parse_str(&account)?)
}

/// An agent signs in only where its person is in an org.
async fn create_org_for_alice(driver: &IdentityDriver) -> Result<(String, Uuid)> {
    let alice = account_id(driver, "alice").await?;
    let slug = TenantSlug::try_from("recovery-org".to_owned())?;
    let org = NewOrg::builder()
        .details(TenantDetails::new("Recovery org".into(), slug)?)
        .creator(alice)
        .channel(ActorChannel::WebApi)
        .build();
    let created = create_org(driver.state(), org).await?;
    driver.state().org_tenant.set(created.tenant.id.clone())?;
    Ok((created.tenant.id, alice))
}

async fn create_personal_token(
    driver: &IdentityDriver,
    bearer: &str,
    name: &str,
) -> Result<String> {
    let state = driver.state_releasing(&["tokens"])?;
    let created = auth_json(
        &state,
        (Method::POST, "/namespaces/recovery-org/tokens"),
        json!({"name": name}),
        Some(bearer),
        StatusCode::CREATED,
    )
    .await?;
    Ok(created["secret"].as_str().context("secret")?.to_owned())
}

async fn assert_password_changed_ended(driver: &IdentityDriver, expected: &[&str]) -> Result<()> {
    let database = driver.state().database.connection();
    let events = wait_for_events(database, 1, |event| {
        event.kind == "account.password_changed"
    })
    .await?;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].metadata["ended"], json!(expected));
    Ok(())
}

/// Clears the stored password so `give_server_admin_link` issues a link without ending tokens.
async fn clear_password(driver: &IdentityDriver, account: Uuid) -> Result<()> {
    let state = driver.state();
    let delete = Query::delete()
        .from_table(Alias::new("account_password"))
        .and_where(Expr::col(Alias::new("account_id")).eq(account))
        .to_owned();
    let transaction = state.database.begin_write().await?;
    transaction.execute(&delete).await?;
    state.database.commit_write(transaction).await?;
    Ok(())
}

/// A signed-out set of a password on a server that released `sign_in` and not `recovery`.
pub(super) async fn patch_by_code(
    driver: &IdentityDriver,
    code: &str,
    password: &str,
) -> Result<Response> {
    let state = driver.state_releasing(&["sign_in"])?;
    let key = new_key().get().to_string();
    auth_request_with_headers(
        &state,
        (Method::PATCH, "/me/password"),
        json!({"password": password, "code": code}),
        None,
        &[("Idempotency-Key", &key), ("Lorebay-Device", DEVICE)],
    )
    .await
}

/// The server has no way to give this proof where it runs recovery, so the row gets one directly.
async fn seed_proof(driver: &IdentityDriver, session: Uuid, reference: &str) -> Result<()> {
    let state = driver.state();
    let deadline = DateTime::<Utc>::from(state.clock.now()) + TimeDelta::hours(1);
    let update = Query::update()
        .table(Alias::new("session"))
        .value(
            Alias::new("recovery_hash"),
            keyed_hash(state, "auth.recovery_reference", reference),
        )
        .value(Alias::new("recovery_expires_at"), deadline)
        .and_where(Expr::col(Alias::new("id")).eq(session))
        .to_owned();
    let transaction = state.database.begin_write().await?;
    transaction.execute(&update).await?;
    state.database.commit_write(transaction).await?;
    Ok(())
}

async fn database_driver(db: &TestDatabase) -> Result<IdentityDriver> {
    let driver = IdentityDriver::database(db).await?;
    driver.recording_store().set_recovery_mode(FlowMode::Run);
    Ok(driver)
}

#[tokio::test]
async fn change_password_sets_through_store_when_session_holds_recovery_proof() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let recovery = recover(&driver, "alice").await?;
        driver.take_events();
        let key = new_key();
        let done = response_json(
            change(&driver, &recovery, PASSWORD, key).await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(
            done,
            json!({"outcome": "done", "ended": {"browsers": 0, "cli_sign_ins": 0, "tokens": 0}})
        );
        assert_eq!(password_changed_events(&driver), 1);
        assert_password(&driver, "alice", PASSWORD).await?;

        let repeat = change(&driver, &recovery, PASSWORD, key).await?;
        assert_eq!(response_json(repeat, StatusCode::OK).await?, done);
        assert_unproven(change(&driver, &recovery, PASSWORD, new_key()).await?).await?;
        assert_eq!(driver.recording_store().password_changes(), [key]);
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_returns_fresh_sign_in_required_when_recovery_is_not_trusted() -> Result<()>
{
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (other, _, _) = sign_in_hosted(&driver, "bob").await?;
        let recovery = recover(&driver, "alice").await?;
        let reference = &recovery.reference;
        for (bearer, body) in [
            (
                &other,
                json!({"password": PASSWORD, "recovery_reference": reference}),
            ),
            (&recovery.bearer, json!({"password": PASSWORD})),
            (
                &recovery.bearer,
                json!({"password": PASSWORD, "recovery_reference": "wrong"}),
            ),
        ] {
            let response = patch_password(&driver, bearer.expose(), body, new_key()).await?;
            assert_unproven(response).await?;
        }

        driver.set_time(driver.state().clock.now() + Duration::from_secs(1801));
        assert_unproven(change(&driver, &recovery, PASSWORD, new_key()).await?).await?;
        // A refreshed token for the same session does not extend the deadline.
        let mut claims = recovery.claims.clone();
        claims["exp"] = json!(
            driver
                .state()
                .clock
                .now()
                .duration_since(UNIX_EPOCH)?
                .as_secs()
                + 3600
        );
        let refreshed = driver.issue(&claims).await?;
        let deadline = Some(in_seconds(&driver, 600));
        let repeat = hosted_session(&driver, &refreshed, deadline, StatusCode::OK).await?;
        assert_eq!(repeat.get("recovery_reference"), None);
        let body = json!({"password": PASSWORD, "recovery_reference": reference});
        let response = patch_password(&driver, refreshed.expose(), body, new_key()).await?;
        assert_unproven(response).await?;
        assert!(driver.recording_store().password_changes().is_empty());
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn create_session_returns_validation_failed_when_recovery_token_has_fresh_method()
-> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let claims = outside_claims(&driver, "alice", "password").await?;
        let bearer = driver.issue(&claims).await?;
        let deadline = Some(in_seconds(&driver, 1800));
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        let problem = hosted_session(&driver, &bearer, deadline, status).await?;
        assert_eq!(problem["code"], "validation.failed");
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn create_session_returns_validation_failed_past_hour_from_token_sign_in() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let mut claims = outside_claims(&driver, "alice", "otp").await?;
        let signed_in = driver.state().clock.now() - Duration::from_secs(3000);
        claims["auth_time"] = json!(signed_in.duration_since(UNIX_EPOCH)?.as_secs());
        let bearer = driver.issue(&claims).await?;
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        let late = Some(in_seconds(&driver, 601));
        let problem = hosted_session(&driver, &bearer, late, status).await?;
        assert_eq!(problem["code"], "validation.failed");

        let within = Some(in_seconds(&driver, 600));
        hosted_session(&driver, &bearer, within, StatusCode::CREATED).await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_sets_password_by_setup_code_when_recovery_is_off() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let (org, alice) = create_org_for_alice(&driver).await?;
        let browser = create_browser_session(driver.state(), "alice").await?;
        let personal = create_personal_token(&driver, token(&browser)?, "setup-token").await?;
        clear_password(&driver, alice).await?;
        let code = give_server_admin_link(driver.state(), &org, alice, async |_| Ok(false))
            .await?
            .context("link")?;
        driver.take_events();

        let response = patch_by_code(&driver, code.expose(), PASSWORD).await?;

        let body = response_json(response, StatusCode::OK).await?;
        assert_eq!(
            body["ended"],
            json!({"browsers": 1, "cli_sign_ins": 0, "tokens": 1})
        );
        assert!(body["session"]["access_token"].is_string(), "{body}");
        assert_password_changed_ended(&driver, &["tokens", "browsers"]).await?;
        assert_password(&driver, "alice", PASSWORD).await?;
        auth_json(
            driver.state(),
            (Method::GET, "/me/profile"),
            Value::Null,
            Some(&personal),
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_returns_not_found_when_setup_code_is_unknown() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;

        let response = patch_by_code(&driver, "unknown-code", PASSWORD).await?;

        assert_refused(response, StatusCode::NOT_FOUND, "not_found.generic").await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn delete_account_removes_setup_link_that_names_account() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let (org, _) = create_org_for_alice(&driver).await?;
        let bob = account_id(&driver, "bob").await?;
        give_server_admin_link(driver.state(), &org, bob, async |_| Ok(true)).await?;
        let job = driver.start_account_job(db).await?;

        delete_account(driver.state(), bob).await?;

        let database = driver.state().database.connection();
        until(Duration::from_secs(30), || async {
            let deleting = deleting_accounts_in(database, &[bob]).await?;
            Ok(deleting.is_empty().then_some(()))
        })
        .await?;
        job.stop().await;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_returns_second_step_required_when_recovery_session_awaits_it() -> Result<()>
{
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let recovery = recover(&driver, "alice").await?;
        driver.recording_store().require_second_step();
        let reference = &recovery.reference;
        for body in [
            json!({"password": PASSWORD}),
            json!({"password": PASSWORD, "recovery_reference": reference}),
        ] {
            let bearer = recovery.bearer.expose();
            let response = patch_password(&driver, bearer, body, new_key()).await?;
            let status = StatusCode::FORBIDDEN;
            assert_refused(response, status, "session.second_step_required").await?;
        }
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_ends_other_credentials_and_keeps_agents() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        create_org_for_alice(&driver).await?;
        let other = create_browser_session(driver.state(), "alice").await?;
        let (cli, agent) = driver.credentials("alice").await?;
        let personal = create_personal_token(&driver, token(&other)?, "recovery-token").await?;
        let current = create_browser_session(driver.state(), "alice").await?;
        seed_proof(&driver, session_id(&current)?, "reference").await?;
        driver.take_events();

        let key = new_key();
        let body = json!({"password": PASSWORD, "recovery_reference": "reference"});
        let expected_ended = json!({"browsers": 1, "cli_sign_ins": 1, "tokens": 1});
        for _ in 0..2 {
            let response = patch_password(&driver, token(&current)?, body.clone(), key).await?;
            assert_eq!(
                response_json(response, StatusCode::OK).await?["ended"],
                expected_ended
            );
        }
        assert_password_changed_ended(&driver, &["tokens", "browsers", "cli_sign_ins"]).await?;
        assert_password(&driver, "alice", PASSWORD).await?;
        for (bearer, status) in [
            (token(&other)?, StatusCode::UNAUTHORIZED),
            (cli.expose(), StatusCode::UNAUTHORIZED),
            (personal.as_str(), StatusCode::UNAUTHORIZED),
            (token(&current)?, StatusCode::OK),
            // A live agent is refused for being no person, not for its sign-in.
            (agent.expose(), StatusCode::FORBIDDEN),
        ] {
            let request = (Method::GET, "/me/profile");
            auth_json(driver.state(), request, Value::Null, Some(bearer), status).await?;
        }
        driver.finish().await
    })
    .await
}

async fn patch_settings_password(
    state: &AuthState,
    bearer: &str,
    body: Value,
    key: IdempotencyKey,
) -> Result<Response> {
    auth_request_with_headers(
        state,
        (Method::PATCH, "/me/password"),
        body,
        Some(bearer),
        &[("Idempotency-Key", &key.get().to_string())],
    )
    .await
}

async fn fresh_settings_session(
    state: &AuthState,
    initial_bearer: &str,
    key: IdempotencyKey,
    password: &str,
) -> Result<Value> {
    let body = json!({"password": password});
    let refused = patch_settings_password(state, initial_bearer, body, key).await?;
    let problem = assert_refused(
        refused,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await?;
    let challenge = problem["challenge"].as_str().context("fresh challenge")?;
    auth_json(
        state,
        (Method::POST, "/me/sessions"),
        json!({
            "method": "password",
            "login": "alice",
            "password": "test-password",
            "fresh_challenge": challenge,
        }),
        None,
        StatusCode::CREATED,
    )
    .await
}

#[tokio::test]
async fn change_password_from_settings_ends_other_browsers_and_keeps_cli_and_agents() -> Result<()>
{
    with_database(async |db| {
        let driver = database_driver(db).await?;
        create_org_for_alice(&driver).await?;
        let other = create_browser_session(driver.state(), "alice").await?;
        let (cli, agent) = driver.credentials("alice").await?;
        let personal = create_personal_token(&driver, token(&other)?, "settings-token").await?;
        let key = new_key();
        let mut state = driver.state_releasing(&["sign_in_security"])?;
        state.settings.fresh_sign_in_for = Duration::ZERO;
        let current = fresh_settings_session(&state, token(&other)?, key, PASSWORD).await?;
        driver.take_events();

        let body = json!({"password": PASSWORD});
        let done = response_json(
            patch_settings_password(&state, token(&current)?, body.clone(), key).await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(
            done,
            json!({"outcome": "done", "ended": {"browsers": 1, "cli_sign_ins": 0, "tokens": 0}})
        );
        assert_password(&driver, "alice", PASSWORD).await?;
        let database = driver.state().database.connection();
        let changed = |event: &Event| event.kind == "account.password_changed";
        let events = wait_for_events(database, 1, changed).await?;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].metadata["via"], "settings");
        for (bearer, status) in [
            (token(&other)?, StatusCode::UNAUTHORIZED),
            (token(&current)?, StatusCode::OK),
            (cli.expose(), StatusCode::OK),
            (personal.as_str(), StatusCode::OK),
            (agent.expose(), StatusCode::FORBIDDEN),
        ] {
            let request = (Method::GET, "/me/profile");
            auth_json(driver.state(), request, Value::Null, Some(bearer), status).await?;
        }
        // Repeating the same key replays without another event or fresh challenge.
        let repeat = patch_settings_password(&state, token(&current)?, body.clone(), key).await?;
        assert_eq!(response_json(repeat, StatusCode::OK).await?, done);
        let after_repeat = wait_for_events(database, 1, changed).await?;
        assert_eq!(after_repeat.len(), 1);
        // A different key needs a fresh sign-in again when the window is zero.
        let next = patch_settings_password(&state, token(&current)?, body, new_key()).await?;
        assert_refused(
            next,
            StatusCode::FORBIDDEN,
            "session.fresh_sign_in_required",
        )
        .await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_clears_proof_on_kept_session() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let state = driver.state_releasing(&["sign_in_security"])?;
        let session = create_browser_session(&state, "alice").await?;
        let bearer = token(&session)?;
        let changed =
            patch_settings_password(&state, bearer, json!({"password":PASSWORD}), new_key())
                .await?;
        response_json(changed, StatusCode::OK).await?;
        let next = patch_settings_password(
            &state,
            bearer,
            json!({"password":"another-new-password"}),
            new_key(),
        )
        .await?;
        assert_refused(
            next,
            StatusCode::FORBIDDEN,
            "session.fresh_sign_in_required",
        )
        .await?;
        driver.finish().await
    })
    .await
}

async fn profile_account_id(driver: &IdentityDriver, bearer: &Secret<String>) -> Result<Uuid> {
    let profile = auth_json(
        driver.state(),
        (Method::GET, "/me/profile"),
        Value::Null,
        Some(bearer.expose()),
        StatusCode::OK,
    )
    .await?;
    Ok(Uuid::parse_str(
        profile["id"].as_str().context("profile id")?,
    )?)
}

#[tokio::test]
async fn signed_in_by_recovery_since_reads_recovery_sign_ins_of_one_account() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let start = DateTime::<Utc>::from(driver.state().clock.now());
        let (alice_bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        let (bob_bearer, _, _) = sign_in_hosted(&driver, "bob").await?;
        let alice = profile_account_id(&driver, &alice_bearer).await?;
        let bob = profile_account_id(&driver, &bob_bearer).await?;
        let connection = driver.state().database.connection();
        let tx = begin_read(connection).await?;
        assert!(!signed_in_by_recovery_since_in(&tx, alice, start).await?);
        tx.commit().await?;

        let recovery = recover(&driver, "alice").await?;
        let signed_in_at: ApiTime =
            serde_json::from_value(recovery.created["session"]["signed_in_at"].clone())?;
        let signed_in_at = signed_in_at.0;
        let tx = begin_read(connection).await?;
        assert!(signed_in_by_recovery_since_in(&tx, alice, signed_in_at).await?);
        assert!(
            !signed_in_by_recovery_since_in(&tx, alice, signed_in_at + TimeDelta::nanoseconds(1))
                .await?
        );
        assert!(
            !signed_in_by_recovery_since_in(&tx, alice, signed_in_at + TimeDelta::milliseconds(1))
                .await?
        );
        assert!(!signed_in_by_recovery_since_in(&tx, bob, start).await?);
        tx.commit().await?;

        auth_json(
            driver.state(),
            (Method::DELETE, "/me/sessions/current"),
            Value::Null,
            Some(recovery.bearer.expose()),
            StatusCode::OK,
        )
        .await?;
        let tx = begin_read(connection).await?;
        assert!(signed_in_by_recovery_since_in(&tx, alice, signed_in_at).await?);
        tx.commit().await?;
        driver.finish().await
    })
    .await
}
