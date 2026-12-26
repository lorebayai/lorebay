use std::collections::BTreeMap;
use std::future::ready;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    FlowMode, NewOrg, PasswordChangeReason, change_account_stop, create_org, delete_account,
    deleting_accounts_in, give_server_admin_link, join_server_admins, keyed_hash,
};
use lorebay_core::{
    AccountCall, ActorChannel, AllowAll, Allowance, CallContext, CallOperation, Caller,
    CallerPolicy, CliSignInEndReason, Event, Refusal, RefusalKind, TenantDetails, TenantSlug,
    WriteOperation,
};
use lorebay_http::{ApiTime, IdempotencyKey};
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::helpers::{
    InMemoryAccountMap, TestDatabase, answer_after, assert_cli_ended_http, auth_json, auth_request,
    auth_request_with_headers, create_browser_session, hold_row, probe_nowait, response_json,
    token, until, wait_for_database_lock_waiters, wait_for_events, with_database,
};
use super::driver::IdentityDriver;
use super::email_change::{hosted_driver, outside_claims, sign_in_hosted};

const PASSWORD: &str = "a-new-password";
const DEVICE: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";

struct Recovery {
    bearer: Secret<String>,
    claims: Value,
    reference: String,
}

/// A Host that stopped allowing password changes.
struct NoPasswordChange;

impl CallerPolicy for NoPasswordChange {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow_account<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        call: &'a AccountCall,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let answer = if call.operation == CallOperation::Write(WriteOperation::ChangePassword) {
            Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.password_refused")
                    .sentence("Password changes are refused.")
                    .build(),
            )
        } else {
            Allowance::Allowed
        };
        ready(Ok(answer)).boxed()
    }

    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        AllowAll.allow(transaction, call)
    }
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

async fn change_email(driver: &IdentityDriver, bearer: &Secret<String>) -> Result<Response> {
    let key = IdempotencyKey::mint().get().to_string();
    auth_request_with_headers(
        driver.state(),
        (Method::PATCH, "/me/profile"),
        json!({"email": "new@example.com"}),
        Some(bearer.expose()),
        &[("Idempotency-Key", &key)],
    )
    .await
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

async fn set_again(driver: &IdentityDriver, account: &str, password: &str) -> Result<()> {
    driver
        .account_store()
        .set_password(
            None,
            account,
            Secret::from(password.to_owned()),
            None,
            IdempotencyKey::mint(),
            PasswordChangeReason::Recovery,
        )
        .await?;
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
    let password = Secret::from("test-password".to_owned());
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

/// The code of a setup link for alice, given by a reset, which also deletes the password.
async fn setup_code(driver: &IdentityDriver) -> Result<String> {
    let (org, alice) = create_org_for_alice(driver).await?;
    let code = give_server_admin_link(driver.state(), &org, alice, async |_| Ok(true))
        .await?
        .context("link")?;
    Ok(code.expose().clone())
}

/// A signed-out set of a password on a server that released `sign_in` and not `recovery`.
pub(super) async fn patch_by_code(
    driver: &IdentityDriver,
    code: &str,
    password: &str,
) -> Result<Response> {
    let state = driver.state_releasing(&["sign_in"])?;
    let key = IdempotencyKey::mint().get().to_string();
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
        let key = IdempotencyKey::mint();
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
        assert_unproven(change(&driver, &recovery, PASSWORD, IdempotencyKey::mint()).await?)
            .await?;
        assert_eq!(driver.recording_store().password_changes(), [key]);
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_answers_after_next_second_starts_when_recovery_is_hosted() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let next_second = driver.state().clock.now() + Duration::from_secs(1);
        driver.set_time(next_second - Duration::from_millis(1));
        let recovery = recover(&driver, "alice").await?;

        let ending = change(&driver, &recovery, PASSWORD, IdempotencyKey::mint());
        let database = driver.state().database.connection();
        let event = (database, "account.password_changed");
        let done = answer_after(ending, event, || driver.set_time(next_second)).await?;

        response_json(done, StatusCode::OK).await?;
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
            let response =
                patch_password(&driver, bearer.expose(), body, IdempotencyKey::mint()).await?;
            assert_unproven(response).await?;
        }

        driver.set_time(driver.state().clock.now() + Duration::from_secs(1801));
        assert_unproven(change(&driver, &recovery, PASSWORD, IdempotencyKey::mint()).await?)
            .await?;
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
        let response =
            patch_password(&driver, refreshed.expose(), body, IdempotencyKey::mint()).await?;
        assert_unproven(response).await?;
        assert!(driver.recording_store().password_changes().is_empty());
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_sets_password_by_setup_code_when_recovery_is_off() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let code = setup_code(&driver).await?;

        let response = patch_by_code(&driver, &code, PASSWORD).await?;

        let body = response_json(response, StatusCode::OK).await?;
        assert!(body["session"]["access_token"].is_string(), "{body}");
        assert_password(&driver, "alice", PASSWORD).await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_by_setup_code_ends_sign_ins_and_keeps_agents() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let alice = account_id(&driver, "alice").await?.to_string();
        let code = setup_code(&driver).await?;
        // The link stays live when she gets a password back and signs in again.
        set_again(&driver, &alice, "test-password").await?;
        let browser = create_browser_session(driver.state(), "alice").await?;
        let (cli, agent) = driver.credentials("alice").await?;

        let response = patch_by_code(&driver, &code, PASSWORD).await?;

        let body = response_json(response, StatusCode::OK).await?;
        let ended = json!({"browsers": 1, "cli_sign_ins": 1, "tokens": 0});
        assert_eq!((&body["outcome"], &body["ended"]), (&json!("done"), &ended));
        for field in ["access_token", "refresh_token", "expires_at"] {
            assert!(body["session"][field].is_string(), "{body}");
        }
        let database = driver.state().database.connection();
        let changed = |event: &Event| event.kind == "account.password_changed";
        let events = wait_for_events(database, 1, changed).await?;
        let vias: Vec<_> = events.iter().map(|event| &event.metadata["via"]).collect();
        assert_eq!(vias, ["setup_link"]);
        for (bearer, status) in [
            (token(&browser)?, StatusCode::UNAUTHORIZED),
            // A live agent is refused for being no person, not for its sign-in.
            (agent.expose(), StatusCode::FORBIDDEN),
        ] {
            let request = (Method::GET, "/me/profile");
            auth_json(driver.state(), request, Value::Null, Some(bearer), status).await?;
        }
        let reason = CliSignInEndReason::Reset;
        assert_cli_ended_http(driver.state(), "/me/profile", cli.expose(), reason).await?;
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
async fn change_password_returns_validation_failed_for_setup_code_password_length() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let code = setup_code(&driver).await?;

        for (password, sentence) in [
            ("short".to_owned(), "Use at least 12 characters."),
            ("p".repeat(129), "Use at most 128 characters."),
        ] {
            let response = patch_by_code(&driver, &code, &password).await?;

            let status = StatusCode::UNPROCESSABLE_ENTITY;
            let problem = assert_refused(response, status, "validation.failed").await?;
            assert_eq!(problem["errors"][0]["detail"], sentence, "{problem}");
        }
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_returns_validation_failed_when_setup_code_is_blank() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;

        let response = patch_by_code(&driver, " ", PASSWORD).await?;

        let status = StatusCode::UNPROCESSABLE_ENTITY;
        let problem = assert_refused(response, status, "validation.failed").await?;
        assert_eq!(problem["errors"][0]["field"], "code", "{problem}");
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
async fn delete_account_ends_setup_link_at_once() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let alice = account_id(&driver, "alice").await?;
        let code = setup_code(&driver).await?;

        delete_account(driver.state(), alice).await?;

        let response = patch_by_code(&driver, &code, PASSWORD).await?;
        assert_refused(response, StatusCode::CONFLICT, "setup_link.ended").await?;
        let state = driver.state_releasing(&["sign_in"])?;
        let path = format!("/me/setup-links/by-code?code={code}");
        let request = (Method::GET, path.as_str());
        let status = StatusCode::CONFLICT;
        let read = auth_json(&state, request, Value::Null, None, status).await?;
        assert_eq!(read["code"], "setup_link.ended", "{read}");
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn give_server_admin_link_refuses_stopped_account() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let (org, _) = create_org_for_alice(&driver).await?;
        let bob = account_id(&driver, "bob").await?;
        let library = &driver.state().library;
        library
            .run_write(async |write| change_account_stop(write, bob, true).await)
            .await?;

        let given = give_server_admin_link(driver.state(), &org, bob, async |_| Ok(true)).await;

        let error = given.err().context("a stopped account got a link")?;
        assert_eq!(
            error.to_string(),
            "This account was stopped on this server."
        );
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn join_server_admins_refuses_account_being_deleted() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let (org, _) = create_org_for_alice(&driver).await?;
        let admins = BTreeMap::from([("dana".to_owned(), "Dana".to_owned())]);
        let map = InMemoryAccountMap::default();
        let joined = join_server_admins(driver.state(), &org, &admins, &map).await?;
        delete_account(driver.state(), joined["dana"]).await?;

        let again = join_server_admins(driver.state(), &org, &admins, &map).await;

        let error = again.err().context("an account being deleted joined")?;
        let sentence = "Server admin Dana (dana): this account is being deleted";
        assert_eq!(error.to_string(), sentence);
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_returns_feature_unsupported_when_branch_is_not_built() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _, _) = sign_in_hosted(&driver, "alice").await?;
        // With `sign_in` released, a code's refusal comes from the store holding no passwords.
        let state = driver.state_releasing(&["recovery", "sign_in"])?;
        for body in [
            json!({"password": PASSWORD, "code": "setup-code"}),
            json!({"password": PASSWORD}),
        ] {
            let key = IdempotencyKey::mint().get().to_string();
            let response = auth_request_with_headers(
                &state,
                (Method::PATCH, "/me/password"),
                body,
                Some(bearer.expose()),
                &[("Idempotency-Key", &key)],
            )
            .await?;
            let status = StatusCode::NOT_IMPLEMENTED;
            assert_refused(response, status, "server.feature_unsupported").await?;
        }
        let body = json!({"password": PASSWORD, "code": null, "recovery_reference": "reference"});
        let response =
            patch_password(&driver, bearer.expose(), body, IdempotencyKey::mint()).await?;
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        assert_refused(response, status, "validation.failed").await?;
        // A key is checked only once a branch takes the call.
        let response = auth_request_with_headers(
            &state,
            (Method::PATCH, "/me/password"),
            json!({"password": PASSWORD}),
            Some(bearer.expose()),
            &[("Idempotency-Key", "not-a-key")],
        )
        .await?;
        let status = StatusCode::NOT_IMPLEMENTED;
        assert_refused(response, status, "server.feature_unsupported").await?;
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
            let response = patch_password(&driver, bearer, body, IdempotencyKey::mint()).await?;
            let status = StatusCode::FORBIDDEN;
            assert_refused(response, status, "session.second_step_required").await?;
        }
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_returns_validation_failed_when_idempotency_key_is_missing() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let recovery = recover(&driver, "alice").await?;
        let body = json!({"password": PASSWORD, "recovery_reference": recovery.reference});
        let response = auth_request(
            driver.state(),
            Method::PATCH,
            "/me/password",
            body,
            Some(recovery.bearer.expose()),
        )
        .await?;
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        let problem = assert_refused(response, status, "validation.failed").await?;
        assert_eq!(problem["detail"], "Send an Idempotency-Key to do this.");
        assert!(driver.recording_store().password_changes().is_empty());
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_returns_validation_failed_with_store_sentence() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let recovery = recover(&driver, "alice").await?;
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        let short = change(&driver, &recovery, "short", IdempotencyKey::mint()).await?;
        let problem = assert_refused(short, status, "validation.failed").await?;
        assert_eq!(problem["detail"], "Use at least 12 characters.");
        let same = change(&driver, &recovery, "test-password", IdempotencyKey::mint()).await?;
        let problem = assert_refused(same, status, "password.unchanged").await?;
        assert_eq!(
            problem["detail"],
            "Choose a password you don't use here already."
        );

        let good = change(&driver, &recovery, PASSWORD, IdempotencyKey::mint()).await?;
        response_json(good, StatusCode::OK).await?;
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
        let current = create_browser_session(driver.state(), "alice").await?;
        seed_proof(&driver, session_id(&current)?, "reference").await?;
        driver.take_events();

        let body = json!({"password": PASSWORD, "recovery_reference": "reference"});
        let response =
            patch_password(&driver, token(&current)?, body, IdempotencyKey::mint()).await?;
        assert_eq!(
            response_json(response, StatusCode::OK).await?["ended"],
            json!({"browsers": 1, "cli_sign_ins": 1, "tokens": 0})
        );
        assert_eq!(password_changed_events(&driver), 1);
        assert_password(&driver, "alice", PASSWORD).await?;
        for (bearer, status) in [
            (token(&other)?, StatusCode::UNAUTHORIZED),
            (cli.expose(), StatusCode::UNAUTHORIZED),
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

#[tokio::test]
async fn change_password_returns_policy_refusal_when_change_is_no_longer_allowed() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let current = create_browser_session(driver.state(), "alice").await?;
        seed_proof(&driver, session_id(&current)?, "reference").await?;
        let body = json!({"password": PASSWORD, "recovery_reference": "reference"});
        let key = IdempotencyKey::mint();
        let done = patch_password(&driver, token(&current)?, body.clone(), key).await?;
        response_json(done, StatusCode::OK).await?;

        let refusing = driver.state_with_policy(Arc::new(NoPasswordChange))?;
        // The right is checked before any proof is asked for.
        let unproven = json!({"password": PASSWORD});
        for (body, key) in [(body, key), (unproven, IdempotencyKey::mint())] {
            let response = auth_request_with_headers(
                &refusing,
                (Method::PATCH, "/me/password"),
                body,
                Some(token(&current)?),
                &[("Idempotency-Key", &key.get().to_string())],
            )
            .await?;
            assert_refused(response, StatusCode::FORBIDDEN, "test.password_refused").await?;
        }
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_waits_for_older_session_without_holding_later_one() -> Result<()> {
    with_database(async |db| {
        // Only Postgres locks rows.
        let Some(observer) = &db.observer else {
            return Ok(());
        };
        let driver = database_driver(db).await?;
        let older = create_browser_session(driver.state(), "alice").await?;
        let current = create_browser_session(driver.state(), "alice").await?;
        let later = session_id(&current)?;
        seed_proof(&driver, later, "reference").await?;
        // Credential cleanup takes an account's sessions in ID order, so it can hold this one.
        let older = ("id", session_id(&older)?);
        let held = hold_row(observer, "session", older, LockType::NoKeyUpdate).await?;
        let body = json!({"password": PASSWORD, "recovery_reference": "reference"});
        let change = patch_password(&driver, token(&current)?, body, IdempotencyKey::mint());
        let probe = async {
            wait_for_database_lock_waiters(db.database.connection(), 1, |_| true).await?;
            let later = ("id", later);
            assert!(probe_nowait(observer, "session", later, LockType::NoKeyUpdate).await?);
            held.commit().await?;
            Ok::<_, anyhow::Error>(())
        };
        let (change, probe) = tokio::join!(change, probe);
        probe?;
        response_json(change?, StatusCode::OK).await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_returns_in_progress_until_store_settles() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let recovery = recover(&driver, "alice").await?;
        let subject = &recovery.claims["sub"];
        driver
            .provider_request(
                "refuse_next",
                json!({"subject": subject, "refusal": "lost_answer"}),
            )
            .await?;
        let key = IdempotencyKey::mint();
        let status = StatusCode::SERVICE_UNAVAILABLE;
        let first = change(&driver, &recovery, PASSWORD, key).await?;
        assert_eq!(first.headers()["retry-after"], "1");
        assert_refused(first, status, "idempotency.in_progress").await?;
        assert_unproven(change(&driver, &recovery, PASSWORD, IdempotencyKey::mint()).await?)
            .await?;
        // The key stands for its first password, whatever comes with it next.
        let settled = change(&driver, &recovery, "another-password", key).await?;
        let done = response_json(settled, StatusCode::OK).await?;
        let repeat = change(&driver, &recovery, "a-third-password", key).await?;
        assert_eq!(response_json(repeat, StatusCode::OK).await?, done);
        assert_password(&driver, "alice", PASSWORD).await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_returns_in_progress_when_another_key_holds_claim() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (other, _, _) = sign_in_hosted(&driver, "alice").await?;
        let recovery = recover(&driver, "alice").await?;
        let (entered, resume) = driver.recording_store().hold_next_password_change();
        let first = change(&driver, &recovery, PASSWORD, IdempotencyKey::mint());
        let second = async {
            entered.await?;
            let response = change(&driver, &recovery, PASSWORD, IdempotencyKey::mint()).await?;
            let status = StatusCode::SERVICE_UNAVAILABLE;
            assert_refused(response, status, "idempotency.in_progress").await?;
            let email = change_email(&driver, &other).await?;
            assert_refused(email, status, "idempotency.in_progress").await?;
            let _ = resume.send(());
            Ok::<_, anyhow::Error>(())
        };
        let (first, second) = tokio::join!(first, second);
        second?;
        response_json(first?, StatusCode::OK).await?;
        assert_eq!(driver.recording_store().password_changes().len(), 1);
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_returns_in_progress_when_email_change_holds_claim() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (other, _, _) = sign_in_hosted(&driver, "alice").await?;
        let recovery = recover(&driver, "alice").await?;
        let (entered, resume) = driver.recording_store().hold_next_email_change();
        let email = change_email(&driver, &other);
        let reset = async {
            entered.await?;
            let response = change(&driver, &recovery, PASSWORD, IdempotencyKey::mint()).await?;
            let status = StatusCode::SERVICE_UNAVAILABLE;
            assert_eq!(response.headers()["retry-after"], "1");
            assert_refused(response, status, "idempotency.in_progress").await?;
            let _ = resume.send(());
            Ok::<_, anyhow::Error>(())
        };
        let (email, reset) = tokio::join!(email, reset);
        reset?;
        response_json(email?, StatusCode::OK).await?;
        assert!(driver.recording_store().password_changes().is_empty());
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn create_session_returns_recovery_proof_only_on_first_use() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _) = link_token(&driver, "alice").await?;
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        let late = Some(in_seconds(&driver, 3601));
        let problem = hosted_session(&driver, &bearer, late, status).await?;
        assert_eq!(problem["errors"][0]["field"], "recovery_expires_at");

        let deadline = in_seconds(&driver, 1800);
        let first = hosted_session(
            &driver,
            &bearer,
            Some(deadline.clone()),
            StatusCode::CREATED,
        )
        .await?;
        assert_eq!(first["session"]["method"], "recovery");
        assert_eq!(first["recovery_expires_at"], deadline);
        assert_eq!(first["recovery_reference"].as_str().map(str::len), Some(43));
        let repeat = hosted_session(&driver, &bearer, Some(deadline), StatusCode::OK).await?;
        assert_eq!(repeat.get("recovery_reference"), None);

        // A session first recorded without the claim never gains a proof.
        let (bearer, _) = link_token(&driver, "bob").await?;
        hosted_session(&driver, &bearer, None, StatusCode::CREATED).await?;
        let deadline = Some(in_seconds(&driver, 1800));
        let recorded = hosted_session(&driver, &bearer, deadline, StatusCode::OK).await?;
        assert_eq!(recorded.get("recovery_reference"), None);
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
        hosted_session(&driver, &bearer, None, StatusCode::CREATED).await?;
        let deadline = Some(in_seconds(&driver, 1800));
        let recorded = hosted_session(&driver, &bearer, deadline, StatusCode::OK).await?;
        assert_eq!(recorded.get("recovery_reference"), None);
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn create_session_returns_session_ended_when_recovery_token_names_no_session() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let mut claims = outside_claims(&driver, "alice", "password").await?;
        claims
            .as_object_mut()
            .context("claims")?
            .remove("platform_session");
        let bearer = driver.issue(&claims).await?;
        let deadline = Some(in_seconds(&driver, 1800));
        let status = StatusCode::UNAUTHORIZED;
        let problem = hosted_session(&driver, &bearer, deadline, status).await?;
        assert_eq!(problem["code"], "session.ended");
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
async fn create_session_returns_feature_unsupported_outside_hosted_recovery() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (bearer, _) = link_token(&driver, "alice").await?;
        let deadline = in_seconds(&driver, 1800);
        let status = StatusCode::NOT_IMPLEMENTED;
        let problem = auth_json(
            &driver.state_without_recovery()?,
            (Method::POST, "/me/sessions"),
            json!({"method": "hosted", "recovery_expires_at": deadline, "fresh_challenge": 7}),
            Some(bearer.expose()),
            status,
        )
        .await?;
        assert_eq!(problem["code"], "server.feature_unsupported");

        driver.recording_store().set_recovery_mode(FlowMode::Run);
        let problem = hosted_session(&driver, &bearer, Some(deadline), status).await?;
        assert_eq!(problem["code"], "server.feature_unsupported");
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn create_session_returns_sign_in_failed_when_password_changes_after_check() -> Result<()> {
    with_database(async |db| {
        let driver = IdentityDriver::database(db).await?;
        let password = Secret::from("test-password".to_owned());
        let account = driver
            .account_store()
            .check_password(None, "alice", &password)
            .await?
            .context("account")?;
        let ways = driver.account_store().ways_to_sign_in(&account).await?;
        let set_at = ways.password.and_then(|way| way.set_at).context("set at")?;
        let (checked, resume) = driver.recording_store().hold_next_password_check();
        let sign_in = auth_request(
            driver.state(),
            Method::POST,
            "/me/sessions",
            json!({"method": "password", "login": "alice", "password": "test-password"}),
            None,
        );
        let change = async {
            checked.await?;
            // As after the server's clock steps back.
            driver.set_time(SystemTime::from(set_at));
            driver
                .account_store()
                .set_password(
                    None,
                    &account,
                    Secret::from(PASSWORD.to_owned()),
                    None,
                    IdempotencyKey::mint(),
                    PasswordChangeReason::Recovery,
                )
                .await?;
            let _ = resume.send(());
            Ok::<_, anyhow::Error>(())
        };
        let (sign_in, change) = tokio::join!(sign_in, change);
        change?;
        let status = StatusCode::UNAUTHORIZED;
        assert_refused(sign_in?, status, "sign_in.failed").await?;
        driver.finish().await
    })
    .await
}

async fn patch_settings_password(
    driver: &IdentityDriver,
    bearer: &str,
    body: Value,
    key: IdempotencyKey,
) -> Result<Response> {
    let state = driver.state_releasing(&["sign_in_security"])?;
    auth_request_with_headers(
        &state,
        (Method::PATCH, "/me/password"),
        body,
        Some(bearer),
        &[("Idempotency-Key", &key.get().to_string())],
    )
    .await
}

async fn fresh_settings_session(
    driver: &IdentityDriver,
    initial_bearer: &str,
    key: IdempotencyKey,
    password: &str,
) -> Result<Value> {
    let body = json!({"password": password});
    let refused = patch_settings_password(driver, initial_bearer, body, key).await?;
    let problem = assert_refused(
        refused,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await?;
    let challenge = problem["challenge"].as_str().context("fresh challenge")?;
    auth_json(
        driver.state(),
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
        let key = IdempotencyKey::mint();
        let current = fresh_settings_session(&driver, token(&other)?, key, PASSWORD).await?;
        driver.take_events();

        let body = json!({"password": PASSWORD});
        let done = response_json(
            patch_settings_password(&driver, token(&current)?, body.clone(), key).await?,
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
            (agent.expose(), StatusCode::FORBIDDEN),
        ] {
            let request = (Method::GET, "/me/profile");
            auth_json(driver.state(), request, Value::Null, Some(bearer), status).await?;
        }
        // Repeating the same key replays without another event or fresh challenge.
        let repeat = patch_settings_password(&driver, token(&current)?, body.clone(), key).await?;
        assert_eq!(response_json(repeat, StatusCode::OK).await?, done);
        let after_repeat = wait_for_events(database, 1, changed).await?;
        assert_eq!(after_repeat.len(), 1);
        // A different key needs a fresh sign-in again when the window is zero.
        let next = patch_settings_password(&driver, token(&current)?, body, IdempotencyKey::mint())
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

#[tokio::test]
async fn change_password_from_settings_refuses_reused_key_from_other_session() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let other = create_browser_session(driver.state(), "alice").await?;
        let key = IdempotencyKey::mint();
        let current = fresh_settings_session(&driver, token(&other)?, key, PASSWORD).await?;
        let body = json!({"password": PASSWORD});
        let done = patch_settings_password(&driver, token(&current)?, body.clone(), key).await?;
        response_json(done, StatusCode::OK).await?;

        let second = auth_json(
            driver.state(),
            (Method::POST, "/me/sessions"),
            json!({"method": "password", "login": "alice", "password": PASSWORD}),
            None,
            StatusCode::CREATED,
        )
        .await?;
        let reused = patch_settings_password(&driver, token(&second)?, body, key).await?;
        assert_refused(
            reused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "idempotency.key_reused",
        )
        .await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_from_settings_refuses_invalid_and_unchanged_passwords() -> Result<()> {
    with_database(async |db| {
        let driver = database_driver(db).await?;
        let other = create_browser_session(driver.state(), "alice").await?;
        let short_key = IdempotencyKey::mint();
        let fresh = fresh_settings_session(&driver, token(&other)?, short_key, "short").await?;
        let short = patch_settings_password(
            &driver,
            token(&fresh)?,
            json!({"password": "short"}),
            short_key,
        )
        .await?;
        let problem =
            assert_refused(short, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await?;
        assert_eq!(
            problem["errors"][0]["detail"],
            "Use at least 12 characters."
        );

        let same_key = IdempotencyKey::mint();
        let fresh =
            fresh_settings_session(&driver, token(&other)?, same_key, "test-password").await?;
        let same = patch_settings_password(
            &driver,
            token(&fresh)?,
            json!({"password": "test-password"}),
            same_key,
        )
        .await?;
        assert_refused(same, StatusCode::UNPROCESSABLE_ENTITY, "password.unchanged").await?;
        assert_password(&driver, "alice", "test-password").await?;
        driver.finish().await
    })
    .await
}

async fn fresh_hosted_settings_session(
    driver: &IdentityDriver,
    initial_bearer: &str,
    key: IdempotencyKey,
    password: &str,
) -> Result<(Secret<String>, Value)> {
    let body = json!({"password": password});
    let refused = patch_settings_password(driver, initial_bearer, body, key).await?;
    let problem = assert_refused(
        refused,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await?;
    let challenge = problem["challenge"].as_str().context("fresh challenge")?;
    driver.set_time(driver.state().clock.now() + Duration::from_secs(1));
    let claims = outside_claims(driver, "alice", "password").await?;
    let fresh = driver.issue(&claims).await?;
    auth_json(
        driver.state(),
        (Method::POST, "/me/sessions"),
        json!({"method": "hosted", "fresh_challenge": challenge}),
        Some(fresh.expose()),
        StatusCode::CREATED,
    )
    .await?;
    Ok((fresh, claims))
}

#[tokio::test]
async fn change_password_from_settings_hands_off_to_hosted_store() -> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (other, _, _) = sign_in_hosted(&driver, "alice").await?;
        let key = IdempotencyKey::mint();
        let body = json!({"password": PASSWORD});
        let (fresh, mut claims) =
            fresh_hosted_settings_session(&driver, other.expose(), key, PASSWORD).await?;
        driver.take_events();

        let done = response_json(
            patch_settings_password(&driver, fresh.expose(), body.clone(), key).await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(done["outcome"], "done");
        assert_eq!(done["ended"]["browsers"], 1);
        let events: Vec<_> = driver
            .take_events()
            .into_iter()
            .filter(|event| event.kind == "account.password_changed")
            .collect();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].metadata["via"], "settings");
        assert_eq!(driver.recording_store().password_changes(), [key]);
        assert_password(&driver, "alice", PASSWORD).await?;
        let repeat = patch_settings_password(&driver, fresh.expose(), body.clone(), key).await?;
        assert_eq!(response_json(repeat, StatusCode::OK).await?, done);
        assert_eq!(driver.recording_store().password_changes(), [key]);
        // Retrying the completed key from a different browser session is refused as reused.
        claims["platform_session"] = json!(Uuid::now_v7().to_string());
        let second = driver.issue(&claims).await?;
        auth_json(
            driver.state(),
            (Method::POST, "/me/sessions"),
            json!({"method": "hosted"}),
            Some(second.expose()),
            StatusCode::CREATED,
        )
        .await?;
        let reused = patch_settings_password(&driver, second.expose(), body, key).await?;
        assert_refused(
            reused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "idempotency.key_reused",
        )
        .await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_from_settings_waits_for_older_session_without_holding_later_one()
-> Result<()> {
    with_database(async |db| {
        // Only Postgres locks rows.
        let Some(observer) = &db.observer else {
            return Ok(());
        };
        let driver = database_driver(db).await?;
        let older = create_browser_session(driver.state(), "alice").await?;
        let key = IdempotencyKey::mint();
        let current = fresh_settings_session(&driver, token(&older)?, key, PASSWORD).await?;
        let later = session_id(&current)?;
        let older = ("id", session_id(&older)?);
        let held = hold_row(observer, "session", older, LockType::NoKeyUpdate).await?;
        let change = patch_settings_password(
            &driver,
            token(&current)?,
            json!({"password": PASSWORD}),
            key,
        );
        let probe = async {
            wait_for_database_lock_waiters(db.database.connection(), 1, |_| true).await?;
            let later = ("id", later);
            assert!(probe_nowait(observer, "session", later, LockType::NoKeyUpdate).await?);
            held.commit().await?;
            Ok::<_, anyhow::Error>(())
        };
        let (change, probe) = tokio::join!(change, probe);
        probe?;
        response_json(change?, StatusCode::OK).await?;
        driver.finish().await
    })
    .await
}

#[tokio::test]
async fn change_password_from_settings_returns_provider_sign_in_required_when_store_asks()
-> Result<()> {
    with_database(async |db| {
        let driver = hosted_driver(db).await?;
        let (initial, _, subject) = sign_in_hosted(&driver, "alice").await?;
        let key = IdempotencyKey::mint();
        let body = json!({"password": PASSWORD});
        let (fresh, _) =
            fresh_hosted_settings_session(&driver, initial.expose(), key, PASSWORD).await?;
        driver
            .provider_request(
                "refuse_next",
                json!({"subject": subject, "refusal": "provider_sign_in_required"}),
            )
            .await?;

        let response = patch_settings_password(&driver, fresh.expose(), body, key).await?;
        assert_refused(
            response,
            StatusCode::FORBIDDEN,
            "session.provider_sign_in_required",
        )
        .await?;
        assert_password(&driver, "alice", "test-password").await?;
        driver.finish().await
    })
    .await
}
