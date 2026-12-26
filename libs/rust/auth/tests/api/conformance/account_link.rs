use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use lorebay_auth::{NewOrg, OrgPersonJoin, OrgRole, add_org_person, create_org};
use lorebay_core::{ActorChannel, Caller, TenantDetails, TenantKind, TenantSlug};
use lorebay_http::IdempotencyKey;
use lorebay_types::Secret;
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use super::super::helpers::{
    auth_request, auth_request_with_headers, cli_sign_in, create_browser_session, response_json,
    token,
};
use super::driver::IdentityDriver;
use super::make_database;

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
    driver: &IdentityDriver,
    named: &str,
    bearer: &str,
    key: IdempotencyKey,
) -> Result<(StatusCode, Value)> {
    let response = auth_request_with_headers(
        driver.state(),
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

/// Asks, signs in again for the challenge and repeats the request.
/// Returns the new sign-in's bearer, the key and the answer.
async fn confirmed(
    driver: &IdentityDriver,
    username: &str,
    named: &str,
) -> Result<(String, IdempotencyKey, Value)> {
    let session = create_browser_session(driver.state(), username).await?;
    let key = IdempotencyKey::mint();
    let (status, refusal) = ask(driver, named, token(&session)?, key).await?;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refusal}");
    assert_eq!(refusal["code"], "session.fresh_sign_in_required");
    let sign_in = json!({"method": "password", "login": username, "password": PASSWORD,
        "fresh_challenge": refusal["challenge"]});
    let response =
        auth_request(driver.state(), Method::POST, "/me/sessions", sign_in, None).await?;
    let session = response_json(response, StatusCode::CREATED).await?;
    let bearer = token(&session)?.to_owned();
    let (status, answer) = ask(driver, named, &bearer, key).await?;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    Ok((bearer, key, answer))
}

#[tokio::test]
async fn create_setup_link_changes_nothing_when_sign_in_is_not_fresh() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let person = server.add_bob(driver).await?;
        let bob = create_browser_session(driver.state(), "bob").await?;
        let alice = create_browser_session(driver.state(), "alice").await?;
        driver.take_events();
        let (status, refusal) =
            ask(driver, &person, token(&alice)?, IdempotencyKey::mint()).await?;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(refusal["code"], "session.fresh_sign_in_required");
        assert_eq!(account(driver, "bob").await?, Some(server.bob));
        assert_eq!(profile_status(driver, token(&bob)?).await?, StatusCode::OK);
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

        let (_, _, answer) = confirmed(driver, "alice", &person).await?;

        assert_eq!(answer["account"]["username"], "bob");
        let code = link_code(&answer)?;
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
        let given: Vec<_> = driver
            .take_events()
            .into_iter()
            .filter(|event| event.kind == "person.setup_link_given")
            .collect();
        let actors = given.iter().map(|event| event.actor.as_ref());
        let actors: Vec<_> = actors.map(|actor| actor.map(|one| one.person_id)).collect();
        assert_eq!(actors, [Some(server.alice_person)]);
        assert!(given[0].metadata["setup_link"].is_string());
        assert!(!serde_json::to_string(&given)?.contains(&code));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_omits_address_when_request_repeats() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let person = server.add_bob(driver).await?;
        let (bearer, key, _) = confirmed(driver, "alice", &person).await?;

        let (status, repeated) = ask(driver, &person, &bearer, key).await?;

        assert_eq!(status, StatusCode::CREATED, "{repeated}");
        assert!(repeated.get("setup_link").is_none());
        assert!(repeated["notice"].is_string());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_returns_admin_only_when_member_names_another() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        server.add_bob(driver).await?;
        let bob = create_browser_session(driver.state(), "bob").await?;

        let (status, refusal) = ask(driver, "alice", token(&bob)?, IdempotencyKey::mint()).await?;

        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(refusal["code"], "setup_link.admin_only");
        assert_eq!(account(driver, "alice").await?, Some(server.alice));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_setup_link_returns_not_found_when_caller_is_outside_server_org() -> Result<()> {
    make_database(async |driver| {
        let server = Server::new(driver).await?;
        let bob = create_browser_session(driver.state(), "bob").await?;

        let (status, refusal) = ask(driver, "alice", token(&bob)?, IdempotencyKey::mint()).await?;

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

        let (_, _, answer) = confirmed(driver, "bob", "bob").await?;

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

        let (status, refusal) = ask(driver, "bob", agent.expose(), IdempotencyKey::mint()).await?;

        assert_eq!(status, StatusCode::FORBIDDEN);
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
        let (_, _, first) = confirmed(driver, "alice", &person).await?;

        confirmed(driver, "alice", &person).await?;

        let state = driver.state_releasing(&["sign_in"])?;
        let path = format!("/me/setup-links/by-code?code={}", link_code(&first)?);
        let response = auth_request(&state, Method::GET, &path, Value::Null, None).await?;
        let read = response_json(response, StatusCode::CONFLICT).await?;
        assert_eq!(read["code"], "setup_link.ended");
        Ok(())
    })
    .await
}
