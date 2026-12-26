use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::{AuthState, NewOrg, OrgPersonJoin, OrgRole, add_org_person, create_org};
use lorebay_core::{
    ActorChannel, AllowAll, Allowance, CallContext, CallOperation, Caller, CallerPolicy, Refusal,
    RefusalKind, TenantDetails, TenantKind, TenantSlug, WriteOperation, WriteScope,
};
use lorebay_http::IdempotencyKey;
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use super::super::fresh_sign_in::{
    assert_step_state, confirm_step, get_step, start_step, step_paths,
};
use super::super::helpers::{
    auth_json, auth_request, auth_request_with_headers, cli_sign_in, create_browser_session,
    pending_device_code, response_json, token,
};
use super::driver::IdentityDriver;
use super::make_database;
use super::password_change::patch_by_code;

const PASSWORD: &str = "test-password";

/// A server whose org alice administers. Bob has an account on it.
struct Server {
    org: Uuid,
    alice: Uuid,
    alice_person: Uuid,
    bob: Uuid,
}

impl Server {
    async fn new(driver: &IdentityDriver) -> Result<Self> {
        let alice = account(driver, "alice").await?.context("alice")?;
        let bob = account(driver, "bob").await?.context("bob")?;
        let slug = TenantSlug::try_from("acme".to_owned())?;
        let org = NewOrg::builder()
            .details(TenantDetails::new("Acme".into(), slug)?)
            .creator(alice)
            .channel(ActorChannel::WebApi)
            .build();
        let created = create_org(driver.state(), org).await?;
        driver.state().org_tenant.set(created.tenant.id.clone())?;
        driver.take_events();
        Ok(Self {
            org: created.tenant.id.parse()?,
            alice,
            alice_person: created.person.id.parse()?,
            bob,
        })
    }

    /// Adds bob as a member and returns their person ID.
    async fn add_bob(&self, driver: &IdentityDriver) -> Result<String> {
        let caller = Caller::builder()
            .account_id(Some(self.alice.to_string()))
            .tenant_id(self.org.to_string())
            .tenant_kind(TenantKind::Org)
            .org_role(Some(OrgRole::Admin))
            .agent(None)
            .agent_sign_in_id(None)
            .person_id(self.alice_person.to_string())
            .channel(Some(ActorChannel::Web))
            .build();
        let join = OrgPersonJoin::builder()
            .tenant_id(self.org)
            .actor_account_id(self.alice)
            .target_account_id(self.bob)
            .username("bob")
            .name("Bob")
            .role(OrgRole::Member)
            .caller(caller)
            .build();
        let person = add_org_person(driver.state(), join).await?;
        driver.take_events();
        Ok(person.id)
    }
}

/// The account a username and the first password still sign in to.
async fn account(driver: &IdentityDriver, username: &str) -> Result<Option<Uuid>> {
    let password = Secret::from(PASSWORD.to_owned());
    let account = driver
        .account_store()
        .check_password(None, username, &password)
        .await?;
    Ok(account.map(|id| id.parse()).transpose()?)
}

async fn ask(
    state: &AuthState,
    named: &str,
    bearer: &str,
    key: IdempotencyKey,
) -> Result<(StatusCode, Value)> {
    let response = auth_request_with_headers(
        state,
        (
            Method::POST,
            &format!("/server/accounts/{named}/setup-links"),
        ),
        Value::Null,
        Some(bearer),
        &[("Idempotency-Key", &key.get().to_string())],
    )
    .await?;
    let status = response.status();
    Ok((status, response_json(response, status).await?))
}

fn link_code(answer: &Value) -> Result<String> {
    let url = Url::parse(answer["setup_link"]["url"].as_str().context("setup link")?)?;
    let (_, code) = url.query_pairs().next().context("code")?;
    Ok(code.into_owned())
}

async fn profile_status(driver: &IdentityDriver, bearer: &str) -> Result<StatusCode> {
    let request = auth_request(
        driver.state(),
        Method::GET,
        "/me/profile",
        Value::Null,
        Some(bearer),
    );
    Ok(request.await?.status())
}

fn positive_window(driver: &IdentityDriver) -> AuthState {
    let mut state = driver.state().clone();
    state.settings.fresh_sign_in_for = Duration::from_secs(600);
    state
}

async fn personal_cli(state: &AuthState, username: &str) -> Result<Value> {
    let browser = create_browser_session(state, username).await?;
    let (path, device_code) = pending_device_code(state).await?;
    auth_json(
        state,
        (Method::POST, &path),
        json!({"decision":"confirm", "namespace":username}),
        Some(token(&browser)?),
        StatusCode::OK,
    )
    .await?;
    auth_json(
        state,
        (Method::POST, "/oauth/token"),
        json!({
            "grant_type":"urn:ietf:params:oauth:grant-type:device_code",
            "client_id":"lorebay-cli","device_code":device_code,
        }),
        None,
        StatusCode::OK,
    )
    .await
}

async fn confirmed(
    state: &AuthState,
    username: &str,
    named: &str,
) -> Result<(String, IdempotencyKey, Value)> {
    let cli = personal_cli(state, username).await?;
    let bearer = token(&cli)?;
    let key = IdempotencyKey::mint();
    let (status, refusal) = ask(state, named, bearer, key).await?;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refusal}");
    assert_eq!(refusal["code"], "session.fresh_sign_in_required");

    let challenge = refusal["challenge"]
        .as_str()
        .context("missing setup link challenge")?;
    let step = start_step(state, bearer, challenge, StatusCode::OK).await?;
    let uri = Url::parse(
        step["verification_uri"]
            .as_str()
            .context("missing confirmation page")?,
    )?;
    assert_eq!(uri.path(), "/sign-in/code");
    let (poll, device) = step_paths(&step)?;
    let browser = create_browser_session(state, username).await?;
    let browser = token(&browser)?;
    let details = get_step(state, &device, browser, StatusCode::OK).await?;
    assert!(
        details["step"]["label"]
            .as_str()
            .is_some_and(|label| label.starts_with("making a setup link for "))
    );
    confirm_step(state, &device, browser, StatusCode::OK).await?;
    assert_step_state(state, &poll, bearer, "confirmed").await?;

    let (status, answer) = ask(state, named, bearer, key).await?;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    Ok((bearer.to_owned(), key, answer))
}

async fn read_link(driver: &IdentityDriver, code: &str, expected: StatusCode) -> Result<Value> {
    let state = driver.state_releasing(&["sign_in"])?;
    let path = format!("/me/setup-links/by-code?code={code}");
    let response = auth_request(&state, Method::GET, &path, Value::Null, None).await?;
    response_json(response, expected).await
}

#[tokio::test]
async fn create_setup_link_changes_nothing_when_sign_in_is_not_fresh() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let person = server.add_bob(driver).await?;
        let bob = create_browser_session(driver.state(), "bob").await?;
        let state = positive_window(driver);
        let alice = personal_cli(&state, "alice").await?;
        let bob_cli = cli_sign_in(&state, "bob").await?;
        driver.take_events();
        let (status, refusal) =
            ask(&state, &person, token(&alice)?, IdempotencyKey::mint()).await?;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(refusal["code"], "session.fresh_sign_in_required");
        assert_eq!(account(driver, "bob").await?, Some(server.bob));
        assert!(refusal["challenge"].is_string());
        for sign_in in [&bob, &bob_cli] {
            assert_eq!(
                profile_status(driver, token(sign_in)?).await?,
                StatusCode::OK
            );
        }
        assert!(driver.take_events().is_empty());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_resets_sign_in_and_keeps_agents() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let person = server.add_bob(driver).await?;
        let browser = create_browser_session(driver.state(), "bob").await?;
        let cli = cli_sign_in(driver.state(), "bob").await?;
        let (_, agent) = driver.credentials("bob").await?;
        driver.take_events();

        let (_, _, answer) = confirmed(&positive_window(driver), "alice", &person).await?;

        assert_eq!(answer["account"]["id"], server.bob.to_string());
        assert_eq!(answer["account"]["person_id"], person);
        assert_eq!(answer["account"]["username"], "bob");
        let code = link_code(&answer)?;
        let opened = read_link(driver, &code, StatusCode::OK).await?;
        let expires: DateTime<Utc> =
            serde_json::from_value(answer["setup_link"]["expires_at"].clone())?;
        assert_eq!(opened["expires_at"], answer["setup_link"]["expires_at"]);
        assert_eq!(
            expires - DateTime::<Utc>::from(driver.state().clock.now()),
            TimeDelta::hours(72)
        );
        assert_eq!(account(driver, "bob").await?, None);
        for ended in [token(&browser)?, token(&cli)?] {
            assert_eq!(
                profile_status(driver, ended).await?,
                StatusCode::UNAUTHORIZED
            );
        }
        assert!(
            driver
                .state()
                .token_verifier
                .verify(&agent)
                .await?
                .is_some()
        );
        assert_setup_link_event(driver, &server, &person, &opened["id"], &code)?;
        response_json(
            patch_by_code(driver, &code, "a newly chosen password").await?,
            StatusCode::OK,
        )
        .await?;
        let ended = read_link(driver, &code, StatusCode::CONFLICT).await?;
        assert_eq!(ended["code"], "setup_link.ended");
        Ok(())
    })
    .await
}

fn assert_setup_link_event(
    driver: &IdentityDriver,
    server: &Server,
    person: &str,
    link: &Value,
    code: &str,
) -> Result<()> {
    let events: Vec<_> = driver
        .take_events()
        .into_iter()
        .filter(|event| event.kind == "person.setup_link_given")
        .collect();
    let [given] = events.as_slice() else {
        anyhow::bail!("expected one setup link audit event");
    };
    assert_eq!(
        given.actor.as_ref().map(|actor| actor.person_id),
        Some(server.alice_person)
    );
    assert_eq!(
        given
            .refs
            .record
            .as_ref()
            .context("audit target")?
            .id
            .to_string(),
        person
    );
    assert_eq!(&given.metadata["setup_link"], link);
    assert!(!serde_json::to_string(given)?.contains(code));
    Ok(())
}

#[tokio::test]
async fn create_setup_link_omits_address_when_request_repeats() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let person = server.add_bob(driver).await?;
        let state = positive_window(driver);
        let (bearer, key, first) = confirmed(&state, "alice", &person).await?;
        driver.take_events();

        let (status, repeated) = ask(&state, &server.bob.to_string(), &bearer, key).await?;

        assert_eq!(status, StatusCode::CREATED, "{repeated}");
        assert!(repeated.get("setup_link").is_none());
        assert!(repeated["notice"].is_string());
        assert_eq!(repeated["account"], first["account"]);
        assert!(driver.take_events().is_empty());
        let (status, mismatched) = ask(&state, "alice", &bearer, key).await?;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(mismatched["code"], "idempotency.key_reused");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_returns_admin_only_when_member_names_another() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        server.add_bob(driver).await?;
        let state = positive_window(driver);
        let bob = personal_cli(&state, "bob").await?;

        let (status, refusal) = ask(&state, "alice", token(&bob)?, IdempotencyKey::mint()).await?;

        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(refusal["code"], "setup_link.admin_only");
        assert!(refusal.get("challenge").is_none());
        assert_eq!(account(driver, "alice").await?, Some(server.alice));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_returns_not_found_when_caller_is_outside_server_org() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let state = positive_window(driver);
        let bob = personal_cli(&state, "bob").await?;

        let (status, refusal) = ask(&state, "alice", token(&bob)?, IdempotencyKey::mint()).await?;

        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(refusal["code"], "not_found.generic");
        assert_eq!(account(driver, "alice").await?, Some(server.alice));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_gives_own_link_to_member_after_fresh_sign_in() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        server.add_bob(driver).await?;

        let (_, _, answer) = confirmed(&positive_window(driver), "bob", "bob").await?;

        assert_eq!(answer["account"]["id"], server.bob.to_string());
        assert!(answer["setup_link"]["url"].is_string(), "{answer}");
        assert_eq!(account(driver, "bob").await?, None);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_returns_person_only_when_agent_calls() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        server.add_bob(driver).await?;
        let (_, agent) = driver.credentials("alice").await?;

        let refusal = auth_json(
            driver.state(),
            (Method::POST, "/server/accounts/bob/setup-links"),
            Value::Null,
            Some(agent.expose()),
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(refusal["code"], "setup_link.person_only");
        assert_eq!(account(driver, "bob").await?, Some(server.bob));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_ends_earlier_link() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let person = server.add_bob(driver).await?;
        let state = positive_window(driver);
        let (bearer, _, first) = confirmed(&state, "alice", &person).await?;
        let code = link_code(&first)?;
        let (status, refusal) = ask(&state, &person, &bearer, IdempotencyKey::mint()).await?;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(refusal["code"], "session.fresh_sign_in_required");
        read_link(driver, &code, StatusCode::OK).await?;

        let (_, _, second) = confirmed(&state, "alice", &person).await?;
        let read = read_link(driver, &code, StatusCode::CONFLICT).await?;
        assert_eq!(read["code"], "setup_link.ended");
        let expires: DateTime<Utc> =
            serde_json::from_value(second["setup_link"]["expires_at"].clone())?;
        driver.set_time(expires.into());
        let read = read_link(driver, &link_code(&second)?, StatusCode::CONFLICT).await?;
        assert_eq!(read["code"], "setup_link.ended");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_refuses_browser_delivery() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        server.add_bob(driver).await?;
        let state = positive_window(driver);
        let browser = create_browser_session(&state, "alice").await?;
        let refusal = auth_json(
            &state,
            (Method::POST, "/server/accounts/bob/setup-links"),
            Value::Null,
            Some(token(&browser)?),
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(refusal["code"], "setup_link.person_only");
        assert_eq!(account(driver, "bob").await?, Some(server.bob));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_own_setup_link_records_outside_org_self_reset() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let (_, _, answer) = confirmed(&positive_window(driver), "bob", "bob").await?;
        read_link(driver, &link_code(&answer)?, StatusCode::OK).await?;
        let records = driver.take_records();
        let resets: Vec<_> = records
            .iter()
            .flatten()
            .filter(|record| record.operation == WriteOperation::CreateSetupLink)
            .collect();
        let [record] = resets.as_slice() else {
            anyhow::bail!("expected one setup link operation record");
        };
        assert_eq!(record.scope, WriteScope::Account(server.bob.to_string()));
        assert!(record.event_kind.is_none());
        assert!(record.metadata.is_empty());
        assert!(
            driver
                .take_events()
                .iter()
                .all(|event| event.operation != "CreateSetupLink")
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_requires_key_at_positive_window() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let state = positive_window(driver);
        let cli = personal_cli(&state, "alice").await?;
        let refusal = auth_json(
            &state,
            (Method::POST, "/server/accounts/alice/setup-links"),
            Value::Null,
            Some(token(&cli)?),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(refusal["code"], "validation.failed");
        assert_eq!(refusal["errors"][0]["field"], "Idempotency-Key");
        assert_eq!(refusal["errors"][0]["code"], "required");
        assert!(refusal.get("challenge").is_none());
        assert_eq!(account(driver, "alice").await?, Some(server.alice));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_refuses_id_with_a_different_current_username_holder() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let state = positive_window(driver);
        let cli = personal_cli(&state, "alice").await?;
        let namespace = driver.personal_tenant("bob").await?.id.parse::<Uuid>()?;
        let selector = server.alice.to_string();
        seed_legacy_username(&state, namespace, &selector).await?;

        let (status, refused) =
            ask(&state, &selector, token(&cli)?, IdempotencyKey::mint()).await?;

        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(refused["code"], "not_found.generic");
        assert_eq!(account(driver, "alice").await?, Some(server.alice));
        Ok(())
    })
    .await
}

/// Modern username writes refuse UUID-shaped slugs, but stored rows can still have them.
async fn seed_legacy_username(state: &AuthState, tenant: Uuid, slug: &str) -> Result<()> {
    let transaction = state.database.begin_write().await?;
    for (table, column) in [("space_tenant", "id"), ("space_tenant_slug", "tenant_id")] {
        transaction
            .execute(
                &Query::update()
                    .table(Alias::new(table))
                    .value(Alias::new("slug"), slug.to_owned())
                    .and_where(Expr::col(Alias::new(column)).eq(tenant))
                    .to_owned(),
            )
            .await?;
    }
    transaction.commit().await?;
    Ok(())
}

struct DenyOrgReset(Uuid);

impl CallerPolicy for DenyOrgReset {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let decision = if call.operation == CallOperation::Write(WriteOperation::CreateSetupLink)
            && call.caller.tenant_id == self.0.to_string()
        {
            Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.setup_link_refused")
                    .sentence("Account setup links are refused.")
                    .build(),
            )
        } else {
            Allowance::Allowed
        };
        Box::pin(async move { Ok(decision) })
    }
}

#[tokio::test]
async fn create_setup_link_applies_server_org_policy_to_replay() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let person = server.add_bob(driver).await?;
        let (bearer, key, _) = confirmed(&positive_window(driver), "alice", &person).await?;
        let state = driver.state_with_policy(Arc::new(DenyOrgReset(server.org)))?;

        let (status, refused) = ask(&state, &person, &bearer, key).await?;

        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(refused["code"], "test.setup_link_refused");
        assert!(refused.get("setup_link").is_none());
        Ok(())
    })
    .await
}
